//! `users.update` and `users.picture`: the name, picture and banner a user gives themselves. They are kept by the
//! Engine, so every device of the user and every colleague sees the same ones.

use super::orgs::{blocking, failed, Empty};
use super::sessions::user_of;
use crate::cep::CallCtx;
use base64::Engine as _;
use cluaiz_agents::memory::directory::{self, Profile, UserPicture};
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
    /// The caller's banner, as `picture`
    #[serde(default, deserialize_with = "sent")]
    #[schemars(with = "Option<String>")]
    banner: Option<Option<String>>,
    /// A word the App draws the banner from while it has no picture, at most 200 bytes; the Engine only keeps it. Empty removes it
    #[serde(default)]
    banner_pattern: Option<String>,
}

#[derive(Clone, Copy, Default, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Which {
    #[default]
    Picture,
    Banner,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Picture {
    /// The user; default: the caller
    #[serde(default)]
    user_id: Option<String>,
    /// `picture` (default) or `banner`
    #[serde(default)]
    which: Which,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetAssistant {
    /// Everything the App keeps for the Assistant, at most 64 KB of JSON; it takes the place of what was there
    settings: serde_json::Map<String, serde_json::Value>,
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
            "users.assistant",
            Meta::new(Scope::Read, "The settings of the caller's Assistant, as the App saved them; null when there are none yet")
                .no_mcp()
                .example(json!({}), json!({ "settings": { "words": "Short answers", "every": true } })),
            |_: CallCtx, call: Call, _: Empty| async move {
                let user = user_of(&call);
                blocking(move || Ok(json!({ "settings": directory::assistant_settings(&user).map_err(failed)? }))).await
            },
        )
        .add(
            "users.set_assistant",
            Meta::new(Scope::Write, "Keeps the settings of the caller's Assistant for all their devices; nobody else reads them")
                .no_mcp()
                .error(-32006, "too_large", "The settings are over 64 KB (`data.limit` and `data.got` in bytes); nothing was changed")
                .example(json!({ "settings": { "words": "Short answers", "every": true } }), json!({ "settings": { "words": "Short answers", "every": true } })),
            |_: CallCtx, call: Call, p: SetAssistant| async move {
                let (user, settings) = (user_of(&call), serde_json::Value::Object(p.settings));
                blocking(move || {
                    let (limit, got) = (directory::MAX_ASSISTANT_BYTES, serde_json::to_string_pretty(&settings).map_err(failed)?.len());
                    if got > limit {
                        return Err(CepError::too_large(limit as u64, got as u64));
                    }
                    directory::set_assistant_settings(&user, &settings).map_err(failed)?;
                    Ok(json!({ "settings": settings }))
                })
                .await
            },
        )
        .add(
            "users.update",
            Meta::new(Scope::Write, "Changes the caller's own name, picture and banner, which their devices and colleagues see")
                .no_mcp()
                .error(-32602, "invalid_params", "Nothing was sent, the name is empty or too long, or a picture is not a PNG, JPEG or WebP image of the type it names; nothing was changed")
                .error(-32006, "too_large", "A picture is over `auth.max_picture_kb` (`data.limit` and `data.got` in bytes); nothing was changed")
                .example(json!({ "name": "Sita Devi", "picture": "data:image/webp;base64,UklGRh4AAABXRUJQ…" }), json!({ "user": { "id": "u_3f9ac01d5e7b2468", "name": "Sita Devi", "created": "2027-01-01T10:00:00.000Z", "picture": "9f2b61c07de4a853" } })),
            |_: CallCtx, call: Call, p: Update| async move {
                let user = user_of(&call);
                let name = p.name.map(|name| super::invites::name_of(Some(name))).transpose()?;
                let nothing = name.is_none() && p.picture.is_none() && p.banner.is_none() && p.banner_pattern.is_none();
                if name.as_deref() == Some("") || nothing || p.banner_pattern.as_ref().is_some_and(|word| word.len() > 200) {
                    return Err(bad("Send at least one of `name` (1 to 100 characters), `picture`, `banner` and `banner_pattern` (at most 200 bytes)"));
                }
                blocking(move || {
                    for url in [&p.picture, &p.banner].into_iter().flatten().flatten() { check_picture(url)?; }
                    let change = Profile { name, picture: p.picture, banner: p.banner, banner_pattern: p.banner_pattern };
                    Ok(json!({ "user": directory::change_profile(&user, change).map_err(failed)? }))
                })
                .await
            },
        )
        .add(
            "users.picture",
            Meta::new(Scope::Read, "The picture or banner of the caller, or of a user in one of the caller's organisations; with a banner comes `pattern`, the word it is drawn from while there is no picture")
                .no_mcp()
                .error(-32004, "user_not_found", "No such user, or one whose picture the caller may not see")
                .example(json!({ "user_id": "u_3f9ac01d5e7b2468" }), json!({ "user_id": "u_3f9ac01d5e7b2468", "version": "9f2b61c07de4a853", "picture": "data:image/webp;base64,UklGRh4AAABXRUJQ…" })),
            |_: CallCtx, call: Call, p: Picture| async move {
                let caller = user_of(&call);
                let user = p.user_id.unwrap_or_else(|| caller.clone());
                let which = match p.which { Which::Picture => UserPicture::Photo, Which::Banner => UserPicture::Banner };
                blocking(move || {
                    if !directory::may_see_picture(&caller, &user).map_err(failed)? {
                        return Err(CepError::not_found("user_not_found", "No user with this id in your organisations shows you a picture"));
                    }
                    let (version, picture) = which.read(&user).map_err(failed)?.unzip();
                    let mut reply = json!({ "user_id": user, "version": version, "picture": picture });
                    if which == UserPicture::Banner {
                        reply["pattern"] = json!(directory::user(&user).map_err(failed)?.and_then(|user| user.banner_pattern));
                    }
                    Ok(reply)
                })
                .await
            },
        );
}
