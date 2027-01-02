//! The name and the picture a user gives themselves, and who sees the picture.
//!
//! A picture is one data URL in `users/<id>/picture.txt`. It is a record of its own because `user.json` is read
//! at every access check, and no blob because a blob belongs to a chat and is read with the rights of that chat.
//! `User::picture` says whether there is one: a picture without it is left over and is never shown.

use super::*;

pub(super) const KIND: &str = "user_picture";
/// The longest data URL a store takes, whatever the setting `auth.max_picture_kb` says
const MAX_TEXT: usize = 4 * 1024 * 1024;

fn file(id: &str) -> PathBuf {
    user_dir(id).join("picture.txt")
}

pub(super) fn check(text: &str) -> Result<()> {
    let known = ["png", "jpeg", "webp"].iter().any(|kind| text.strip_prefix("data:image/").and_then(|rest| rest.strip_prefix(kind)).is_some_and(|rest| rest.starts_with(";base64,")));
    anyhow::ensure!(known && text.len() <= MAX_TEXT, "Not a user's picture");
    Ok(())
}

pub(super) fn native(id: &str) -> Result<Option<String>> {
    read_picture(&file(id))
}

pub(super) fn read_picture(file: &std::path::Path) -> Result<Option<String>> {
    match std::fs::read_to_string(file) {
        Ok(text) => check(&text).map(|()| Some(text)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

pub(super) fn write_native(id: &str, text: &str) -> Result<()> {
    write_picture(&file(id), text)
}

pub(super) fn write_picture(file: &std::path::Path, text: &str) -> Result<()> {
    check(text)?;
    std::fs::create_dir_all(file.parent().context("folder")?)?;
    Ok(crate::memory::write_whole(file, text.as_bytes())?)
}

pub(super) fn remove_picture(file: &std::path::Path) -> Result<()> {
    match std::fs::remove_file(file) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

pub(super) fn version_of(text: &str) -> String {
    cluaiz_security::api_keys::hash_key(text).chars().take(16).collect()
}

/// The user's picture and its version
pub fn picture(id: &str) -> Result<Option<(String, String)>> {
    let Some(version) = user(id)?.and_then(|user| user.picture) else { return Ok(None) };
    let text = if records::default_files_primary()? { native(id)? } else { records::get(KIND, id)? };
    Ok(text.map(|text| (version, text)))
}

/// Changes what was sent of the user's name and picture; `Some(None)` removes the picture. The caller has
/// checked that the data URL holds an image
pub fn change_profile(id: &str, name: Option<String>, picture: Option<Option<String>>) -> Result<User> {
    anyhow::ensure!(valid_id(id), "not a user id: {id}");
    let _write = USER_FILES.lock().unwrap_or_else(|error| error.into_inner());
    let mut user = make_user(id)?;
    if let Some(name) = name {
        user.name = name;
    }
    if let Some(Some(text)) = &picture {
        check(text)?;
        records::put_native(KIND, id, &personal_org(id), text)?;
        write_native(id, text)?;
    }
    if let Some(picture) = &picture {
        user.picture = picture.as_deref().map(version_of);
    }
    save_user(&user)?;
    if picture == Some(None) {
        records::delete_native(KIND, id)?;
        remove_picture(&file(id))?;
    }
    Ok(user)
}

/// Whether the people of `org` see the picture of `user`, who is one of them. Anybody can make an organisation
/// and add anybody to it, so that alone shows nothing
pub fn shows_picture(user: &User, org: &Org) -> bool {
    org.owner == user.id || user.joined.contains(&org.id)
}

/// Whether `caller` sees the picture of the user `id`: their own, and that of a colleague
pub fn may_see_picture(caller: &str, id: &str) -> Result<bool> {
    if caller == id {
        return Ok(true);
    }
    let Some(user) = user(id)? else { return Ok(false) };
    Ok(orgs_of(caller)?.iter().any(|org| org.role_of(id).is_some() && shows_picture(&user, org)))
}
