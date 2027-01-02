//! `users.update` and `users.picture`: the name and picture a person gives themselves. They are kept by the
//! Engine, so every device of the person and every colleague sees the same ones.

use super::orgs::{blocking, failed};
use super::sessions::user_of;
use crate::cep::CallCtx;
use base64::Engine as _;
use cluaiz_agents::memory::directory;
use cluaiz_cep::{Call, CepError, Meta, Registry, Scope};
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer};
use serde_json::json;

/// A small file can open to a very large image: no side is longer
const MAX_SIDE: u32 = 2048;

/// `null` and a field that is left out are two things here
pub(super) fn sent<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Option<String>>, D::Error> {
    Option::deserialize(value).map(Some)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Update {
    /// The caller's shown name, 1 to 100 characters in one line; leave out to keep it
    #[serde(default)]
    name: Option<String>,
    /// The caller's picture: a data URL (`data:image/webp;base64,…`) of a PNG, JPEG or WebP image, at most `auth.max_picture_kb` (200) KB and 2048 pixels a side; null removes it; leave out to keep it
    #[serde(default, deserialize_with = "sent")]
    #[schemars(with = "Option<String>")]
    picture: Option<Option<String>>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Picture {
    /// The user; default: the caller
    #[serde(default)]
    user_id: Option<String>,
}

fn bad(message: &str) -> CepError {
    CepError::invalid_params(message, Vec::new(), None)
}

/// Refuses what is not a small PNG, JPEG or WebP image. The bytes say what it is; the type the URL names must
/// be the same. SVG is refused, as it can hold scripts
pub(super) fn check_picture(url: &str) -> Result<(), CepError> {
    let wrong = || bad("A picture is a base64 data URL of a PNG, JPEG or WebP image, and names the type its data has");
    let limit = u64::from(cluaiz_core::Settings::current().auth.max_picture_kb.clamp(1, cluaiz_core::MAX_PICTURE_KB)) * 1024;
    let (kind, data) = url.strip_prefix("data:image/").and_then(|rest| rest.split_once(";base64,")).ok_or_else(wrong)?;
    // 4 characters are 3 bytes, so a much too large text is not decoded
    let about = data.len() as u64 / 4 * 3;
    if about > limit + 3 {
        return Err(CepError::too_large(limit, about));
    }
    let bytes = base64::engine::general_purpose::STANDARD.decode(data).map_err(|_| wrong())?;
    if bytes.len() as u64 > limit {
        return Err(CepError::too_large(limit, bytes.len() as u64));
    }
    let format = match kind {
        "png" => image::ImageFormat::Png,
        "jpeg" => image::ImageFormat::Jpeg,
        "webp" => image::ImageFormat::WebP,
        _ => return Err(wrong()),
    };
    if image::guess_format(&bytes).ok() != Some(format) {
        return Err(wrong());
    }
    let (width, height) = image::io::Reader::with_format(std::io::Cursor::new(&bytes), format).into_dimensions().map_err(|_| wrong())?;
    if width.max(height) > MAX_SIDE || width.min(height) == 0 {
        return Err(bad("A picture is at most 2048 pixels wide and high"));
    }
    Ok(())
}

pub fn register(registry: &mut Registry<CallCtx>) {
    registry
        .add(
            "users.update",
            Meta::new(Scope::Write, "Changes the caller's own name and picture, which their devices and colleagues see")
                .no_mcp()
                .error(-32602, "invalid_params", "Nothing was sent, the name is empty or too long, or the picture is not a PNG, JPEG or WebP image of the type it names; nothing was changed")
                .error(-32006, "too_large", "The picture is over `auth.max_picture_kb` (`data.limit` and `data.got` in bytes); nothing was changed")
                .example(json!({ "name": "Sita Devi", "picture": "data:image/webp;base64,UklGRh4AAABXRUJQ…" }), json!({ "user": { "id": "u_3f9ac01d5e7b2468", "name": "Sita Devi", "created": "2027-01-01T10:00:00.000Z", "picture": "9f2b61c07de4a853" } })),
            |_: CallCtx, call: Call, p: Update| async move {
                let user = user_of(&call);
                let name = p.name.map(|name| super::invites::name_of(Some(name))).transpose()?;
                if name.as_deref() == Some("") || (name.is_none() && p.picture.is_none()) {
                    return Err(bad("Send `name` (1 to 100 characters), `picture` or both"));
                }
                blocking(move || {
                    if let Some(Some(url)) = &p.picture {
                        check_picture(url)?;
                    }
                    Ok(json!({ "user": directory::change_profile(&user, name, p.picture).map_err(failed)? }))
                })
                .await
            },
        )
        .add(
            "users.picture",
            Meta::new(Scope::Read, "The picture of the caller, or of a person in one of the caller's organisations")
                .no_mcp()
                .error(-32004, "user_not_found", "No such user, or one whose picture the caller may not see")
                .example(json!({ "user_id": "u_3f9ac01d5e7b2468" }), json!({ "user_id": "u_3f9ac01d5e7b2468", "version": "9f2b61c07de4a853", "picture": "data:image/webp;base64,UklGRh4AAABXRUJQ…" })),
            |_: CallCtx, call: Call, p: Picture| async move {
                let caller = user_of(&call);
                let user = p.user_id.unwrap_or_else(|| caller.clone());
                blocking(move || {
                    if !directory::may_see_picture(&caller, &user).map_err(failed)? {
                        return Err(CepError::not_found("user_not_found", "No user with this id in your organisations shows you a picture"));
                    }
                    let (version, picture) = directory::picture(&user).map_err(failed)?.unzip();
                    Ok(json!({ "user_id": user, "version": version, "picture": picture }))
                })
                .await
            },
        );
}
