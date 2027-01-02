//! The name and the pictures a user gives themselves, and who sees them.
//!
//! A picture is an image file of its own, `users/<id>/picture.webp` (`.png`, `.jpg`), beside `user.json`, which is
//! read at every access check. It is no blob because a blob belongs to a chat and is read with the rights of that
//! chat. `User::picture` and `User::banner` say whether there is one: a file without it is left over and is never
//! shown. Calls and database records carry it as a data URL.

use super::*;
use base64::Engine as _;

/// Of a user: record kind and the name of the file
pub(super) const KINDS: [(&str, &str); 2] = [("user_picture", "picture"), ("user_banner", "banner")];
/// The longest data URL a store takes, whatever the setting `auth.max_picture_kb` says
const MAX_TEXT: usize = 4 * 1024 * 1024;
/// The type in the data URL, and the end of the file's name
const TYPES: [(&str, &str); 3] = [("webp", "webp"), ("png", "png"), ("jpeg", "jpg")];

/// Which picture of a user
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserPicture {
    Photo,
    Banner,
}

impl UserPicture {
    pub(super) fn of_kind(kind: &str) -> Option<Self> {
        [Self::Photo, Self::Banner].into_iter().find(|one| one.kind() == kind)
    }

    fn kind(self) -> &'static str {
        KINDS[self as usize].0
    }

    fn version(self, user: &mut User) -> &mut Option<String> {
        if self == Self::Photo { &mut user.picture } else { &mut user.banner }
    }

    pub(super) fn native(self, id: &str) -> Result<Option<String>> {
        read_picture(&user_dir(id), KINDS[self as usize].1)
    }

    pub(super) fn write_native(self, id: &str, text: &str) -> Result<()> {
        write_picture(&user_dir(id), KINDS[self as usize].1, text)
    }

    /// The picture and its version
    pub fn read(self, id: &str) -> Result<Option<(String, String)>> {
        let Some(version) = user(id)?.and_then(|mut user| self.version(&mut user).take()) else { return Ok(None) };
        let text = if records::default_files_primary()? { self.native(id)? } else { records::get(self.kind(), id)? };
        Ok(text.map(|text| (version, text)))
    }
}

/// The type and the bytes of a data URL
fn parts(text: &str) -> Option<(&'static str, &str)> {
    let (kind, data) = text.strip_prefix("data:image/")?.split_once(";base64,")?;
    TYPES.iter().find(|(name, _)| *name == kind).map(|(_, end)| (*end, data))
}

pub(super) fn check(text: &str) -> Result<()> {
    anyhow::ensure!(parts(text).is_some() && text.len() <= MAX_TEXT, "Not a picture");
    Ok(())
}

/// `<name>.webp`, `.png` or `.jpg` in `folder`, as a data URL
pub(super) fn read_picture(folder: &std::path::Path, name: &str) -> Result<Option<String>> {
    for (kind, end) in TYPES {
        match std::fs::read(folder.join(format!("{name}.{end}"))) {
            Ok(bytes) => return Ok(Some(format!("data:image/{kind};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(None)
}

/// Writes the image and takes away one of another type
pub(super) fn write_picture(folder: &std::path::Path, name: &str, text: &str) -> Result<()> {
    check(text)?;
    let (end, data) = parts(text).context("Not a picture")?;
    let bytes = base64::engine::general_purpose::STANDARD.decode(data).context("Not a picture")?;
    std::fs::create_dir_all(folder)?;
    crate::memory::write_whole(&folder.join(format!("{name}.{end}")), &bytes)?;
    remove_types(folder, name, Some(end))
}

pub(super) fn remove_picture(folder: &std::path::Path, name: &str) -> Result<()> {
    remove_types(folder, name, None)
}

fn remove_types(folder: &std::path::Path, name: &str, keep: Option<&str>) -> Result<()> {
    for (_, end) in TYPES.iter().filter(|(_, end)| keep != Some(end)) {
        match std::fs::remove_file(folder.join(format!("{name}.{end}"))) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error.into()),
            _ => {}
        }
    }
    Ok(())
}

pub(super) fn version_of(text: &str) -> String {
    cluaiz_security::api_keys::hash_key(text).chars().take(16).collect()
}

/// What to change in how a user shows themselves; None keeps it, `Some(None)` removes a picture
#[derive(Debug, Clone, Default)]
pub struct Profile {
    pub name: Option<String>,
    pub picture: Option<Option<String>>,
    pub banner: Option<Option<String>>,
    /// Empty removes it
    pub banner_pattern: Option<String>,
}

/// Changes what was sent of the user's name and pictures. The caller has checked that a data URL holds an image
pub fn change_profile(id: &str, change: Profile) -> Result<User> {
    anyhow::ensure!(valid_id(id), "not a user id: {id}");
    let _write = USER_FILES.lock().unwrap_or_else(|error| error.into_inner());
    let mut user = make_user(id)?;
    let pictures = [(UserPicture::Photo, change.picture), (UserPicture::Banner, change.banner)];
    for text in pictures.iter().filter_map(|(_, sent)| sent.as_ref()?.as_deref()) { check(text)?; }
    if let Some(name) = change.name {
        user.name = name;
    }
    if let Some(pattern) = change.banner_pattern {
        user.banner_pattern = Some(pattern).filter(|word| !word.is_empty());
    }
    for (which, sent) in &pictures {
        let Some(sent) = sent else { continue };
        if let Some(text) = sent {
            which.write_native(id, text)?;
            records::put_native(which.kind(), id, &personal_org(id), text)?;
        }
        *which.version(&mut user) = sent.as_deref().map(version_of);
    }
    save_user(&user)?;
    for (which, sent) in &pictures {
        if *sent == Some(None) {
            records::delete_native(which.kind(), id)?;
            remove_picture(&user_dir(id), KINDS[*which as usize].1)?;
        }
    }
    Ok(user)
}

/// Whether the users of `org` see the picture of `user`, who is one of them. Anybody can make an organisation
/// and add anybody to it, so that alone shows nothing
pub fn shows_picture(user: &User, org: &Org) -> bool {
    org.owner == user.id || user.joined.contains(&org.id)
}

/// Whether `caller` sees the pictures of the user `id`: their own, and those of a colleague
pub fn may_see_picture(caller: &str, id: &str) -> Result<bool> {
    if caller == id {
        return Ok(true);
    }
    let Some(user) = user(id)? else { return Ok(false) };
    Ok(orgs_of(caller)?.iter().any(|org| org.role_of(id).is_some() && shows_picture(&user, org)))
}
