//! The name and picture of a person: who changes them, who sees them, and what is no picture.
#[path = "support/home.rs"]
#[allow(dead_code)]
mod home;

use anyhow::{Context, Result};
use axum::{body::Body, http::Request};
use base64::Engine as _;
use home::{isolated, World, OWNER};
use serde_json::{json, Value};
use tower::ServiceExt;

/// A whole WebP image of one pixel
const WEBP: &str = "data:image/webp;base64,UklGRiIAAABXRUJQVlA4IBYAAAAwAQCdASoBAAEADsD+JaQAA3AAAAAA";

fn text(value: &Value, name: &str) -> String {
    value[name].as_str().unwrap_or_default().to_string()
}

fn url(kind: &str, bytes: &[u8]) -> String {
    format!("data:image/{kind};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))
}

fn image(width: u32, height: u32, format: image::ImageOutputFormat) -> Result<Vec<u8>> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(width, height).write_to(&mut bytes, format)?;
    Ok(bytes.into_inner())
}

fn png() -> Result<String> {
    Ok(url("png", &image(320, 320, image::ImageOutputFormat::Png)?))
}

struct Person {
    id: String,
    key: String,
}

async fn person(w: &World, name: &str) -> Result<Person> {
    let made = w.ok(OWNER, "tokens.create", json!({ "name": name })).await?;
    Ok(Person { id: text(&made, "user"), key: text(&made, "token") })
}

/// `org_team` of the Engine's owner with a head, a member and a viewer, and two people outside
async fn team(w: &World) -> Result<[Person; 5]> {
    w.ok(OWNER, "config.set", json!({ "section": "auth", "patch": { "max_api_keys": 12 } })).await?;
    w.ok(OWNER, "orgs.create", json!({ "name": "Team", "org_id": "org_team" })).await?;
    let people = [person(w, "sita").await?, person(w, "ravi").await?, person(w, "meera").await?, person(w, "ann").await?, person(w, "bob").await?];
    for (one, role) in people.iter().zip(["admin", "member", "viewer"]) {
        w.ok(OWNER, "orgs.add_member", json!({ "org_id": "org_team", "user_id": one.id, "role": role })).await?;
    }
    Ok(people)
}

async fn picture(w: &World, who: &str, of: &str) -> Result<Value> {
    Ok(w.ok(who, "users.picture", json!({ "user_id": of })).await?["picture"].clone())
}

/// The member `user` as `who` sees them in the organisation
async fn seen(w: &World, who: &str, org: &str, user: &str) -> Result<Value> {
    let org = w.ok(who, "orgs.get", json!({ "org_id": org })).await?;
    org["members"].as_array().context("members")?.iter().find(|one| one["user"] == user).cloned().context("member")
}

#[test]
fn a_person_changes_their_own_name_and_picture_for_every_device() -> Result<()> {
    isolated("a_person_changes_their_own_name_and_picture_for_every_device", |w| async move {
        let [head, member, viewer, ..] = team(&w).await?;
        let phone = text(&w.ok(OWNER, "tokens.create", json!({ "name": "meera-phone", "user": viewer.id })).await?, "token");
        // A viewer too: it is about themselves
        let changed = w.ok(&viewer.key, "users.update", json!({ "name": "  Meera Nair ", "picture": png()? })).await?["user"].clone();
        let version = text(&changed, "picture");
        assert_eq!((text(&changed, "id"), text(&changed, "name"), version.len()), (viewer.id.clone(), "Meera Nair".into(), 16));
        let again = World::started(&w.home);
        for world in [&w, &again] {
            let me = world.ok(&phone, "users.me", json!({})).await?["user"].clone();
            assert_eq!((text(&me, "name"), text(&me, "picture")), ("Meera Nair".into(), version.clone()));
            let own = world.ok(&phone, "users.picture", json!({})).await?;
            assert_eq!(own, json!({ "user_id": viewer.id, "version": version, "picture": png()? }));
        }
        for who in [OWNER, &head.key, &member.key] {
            let one = seen(&w, who, "org_team", &viewer.id).await?;
            assert_eq!((text(&one, "name"), text(&one, "picture"), picture(&w, who, &viewer.id).await?), ("Meera Nair".into(), version.clone(), json!(png()?)));
        }
        // Nobody names another person, the Engine's owner neither
        for who in [OWNER, &head.key, &member.key] {
            assert_eq!(w.no(who, "users.update", json!({ "user_id": viewer.id, "name": "Other" })).await?, "invalid_params");
        }
        w.ok(OWNER, "users.update", json!({ "name": "Asha", "picture": WEBP })).await?;
        let org = w.ok(&member.key, "orgs.get", json!({ "org_id": "org_team" })).await?;
        assert_eq!((text(&org, "owner_name"), text(&org, "owner_picture").len()), ("Asha".into(), 16));
        assert_eq!(picture(&w, &member.key, "u_owner").await?, WEBP);

        // One without the other, and a picture that is taken away
        assert_eq!(text(&w.ok(&viewer.key, "users.update", json!({ "name": "Meera" })).await?["user"], "picture"), version);
        let bare = w.ok(&viewer.key, "users.update", json!({ "picture": null })).await?["user"].clone();
        assert_eq!((text(&bare, "name"), bare.get("picture")), ("Meera".into(), None));
        assert_eq!(w.ok(&head.key, "users.picture", json!({ "user_id": viewer.id })).await?, json!({ "user_id": viewer.id, "version": null, "picture": null }));

        // A key that only reads changes nothing
        let reads = text(&w.ok(OWNER, "tokens.create", json!({ "name": "reads", "user": viewer.id, "scopes": ["read"] })).await?, "token");
        assert_eq!(w.no(&reads, "users.update", json!({ "name": "No" })).await?, "forbidden");
        w.ok(OWNER, "config.set", json!({ "section": "engine", "patch": { "api_auth": { "required": true } } })).await?;
        for (method, params) in [("users.update", json!({ "name": "No" })), ("users.picture", json!({ "user_id": viewer.id }))] {
            let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }).to_string();
            let request = Request::builder().method("POST").uri("/v1/cep").header("content-type", "application/json").body(Body::from(body))?;
            assert_eq!(w.router.clone().oneshot(request).await?.status().as_u16(), 401, "{method}");
        }
        assert_eq!(text(&w.ok(&viewer.key, "users.me", json!({})).await?["user"], "name"), "Meera");
        Ok(())
    })
}

#[test]
fn only_colleagues_see_a_picture() -> Result<()> {
    isolated("only_colleagues_see_a_picture", |w| async move {
        let [head, member, viewer, ann, bob] = team(&w).await?;
        for who in [OWNER, &head.key, &member.key, &ann.key] {
            w.ok(who, "users.update", json!({ "picture": WEBP })).await?;
        }
        for who in [OWNER, &member.key, &viewer.key] {
            assert_eq!(picture(&w, who, &head.id).await?, WEBP);
        }
        for outsider in [&ann.key, &bob.key] {
            for hidden in [head.id.as_str(), "u_owner", "u_nobody", "../escape"] {
                assert_eq!(w.no(outsider, "users.picture", json!({ "user_id": hidden })).await?, "user_not_found", "{hidden}");
            }
        }
        // The Engine's owner is no colleague of everybody
        assert_eq!(w.no(OWNER, "users.picture", json!({ "user_id": ann.id })).await?, "user_not_found");

        // Bob adds people to an organisation of his own: that alone shows him no picture
        w.ok(&bob.key, "orgs.create", json!({ "name": "Trap", "org_id": "org_trap" })).await?;
        for user in [head.id.as_str(), "u_owner", &ann.id] {
            w.ok(&bob.key, "orgs.add_member", json!({ "org_id": "org_trap", "user_id": user })).await?;
            assert_eq!(w.no(&bob.key, "users.picture", json!({ "user_id": user })).await?, "user_not_found");
            assert_eq!(seen(&w, &bob.key, "org_trap", user).await?["picture"], Value::Null);
        }
        // Ann goes to work there
        w.ok(&ann.key, "users.switch", json!({ "org_id": "org_trap" })).await?;
        assert_eq!(picture(&w, &bob.key, &ann.id).await?, WEBP);
        assert!(seen(&w, &bob.key, "org_trap", &ann.id).await?["picture"].is_string());
        // Ravi accepts an invitation
        let code = text(&w.ok(&bob.key, "invites.create", json!({ "org_id": "org_trap" })).await?, "code");
        assert_eq!(w.no(&bob.key, "users.picture", json!({ "user_id": member.id })).await?, "user_not_found");
        w.ok(&member.key, "invites.accept", json!({ "code": code })).await?;
        assert_eq!(picture(&w, &bob.key, &member.id).await?, WEBP);

        // Out of the organisation, out of sight
        w.ok(&head.key, "orgs.remove_member", json!({ "org_id": "org_team", "user_id": viewer.id })).await?;
        assert_eq!(w.no(&viewer.key, "users.picture", json!({ "user_id": head.id })).await?, "user_not_found");
        Ok(())
    })
}

#[test]
fn what_is_no_small_image_is_refused_and_changes_nothing() -> Result<()> {
    isolated("what_is_no_small_image_is_refused_and_changes_nothing", |w| async move {
        let [head, ..] = team(&w).await?;
        let before = w.ok(&head.key, "users.update", json!({ "name": "Sita", "picture": WEBP })).await?["user"].clone();
        let (png, jpeg) = (image(8, 8, image::ImageOutputFormat::Png)?, image(8, 8, image::ImageOutputFormat::Jpeg(80))?);
        let svg = b"<svg xmlns='http://www.w3.org/2000/svg'><script>alert(1)</script></svg>";
        let wrong = [
            url("svg+xml", svg), url("png", svg), url("webp", svg), url("jpeg", &png), url("png", &jpeg), url("gif", b"GIF89a"), url("png", b"GIF89a"),
            url("png", &png[..12]), url("png", b""), "data:image/png;base64,***".into(), "data:image/png,abc".into(), "https://example.com/a.png".into(), String::new(),
            url("png", &image(2049, 1, image::ImageOutputFormat::Png)?),
        ];
        for picture in wrong {
            assert_eq!(w.no(&head.key, "users.update", json!({ "name": "Changed", "picture": picture })).await?, "invalid_params", "{picture}");
        }
        for name in ["".to_string(), "   ".into(), "a\nb".into(), "a".repeat(101)] {
            assert_eq!(w.no(&head.key, "users.update", json!({ "name": name, "picture": url("png", &png) })).await?, "invalid_params", "{name}");
        }
        assert_eq!(w.no(&head.key, "users.update", json!({})).await?, "invalid_params");

        // The size is a setting of the owner
        let sized = |bytes: usize| url("png", &[png.as_slice(), &vec![0; bytes - png.len()]].concat());
        let refused = w.reply(&head.key, "users.update", json!({ "picture": sized(200 * 1024 + 1) })).await?["error"]["data"].clone();
        assert_eq!((text(&refused, "type"), &refused["limit"], &refused["got"]), ("too_large".into(), &json!(204_800), &json!(204_801)));
        assert_eq!(w.no(&head.key, "users.update", json!({ "picture": sized(900 * 1024) })).await?, "too_large");
        let limit = |kb: u32| json!({ "section": "auth", "patch": { "max_picture_kb": kb } });
        assert_eq!(w.no(&head.key, "config.set", limit(900)).await?, "forbidden");
        for kb in [0, 2049] {
            assert_eq!(w.no(OWNER, "config.set", limit(kb)).await?, "invalid_params");
        }
        let now = w.ok(&head.key, "users.me", json!({})).await?["user"].clone();
        assert_eq!((&now["name"], &now["picture"]), (&before["name"], &before["picture"]));
        assert_eq!(picture(&w, &head.key, &head.id).await?, WEBP);

        w.ok(&head.key, "users.update", json!({ "picture": sized(200 * 1024) })).await?;
        w.ok(&head.key, "users.update", json!({ "picture": url("jpeg", &jpeg) })).await?;
        w.ok(OWNER, "config.set", limit(1)).await?;
        assert_eq!(w.no(&head.key, "users.update", json!({ "picture": sized(1025) })).await?, "too_large");
        Ok(())
    })
}
