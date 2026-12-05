//! OpenID Connect sign-in for teams: a bearer token that is a JWT signed by the configured issuer (the
//! App or a proxy got it from the identity provider) is the user `u_oidc_<hash of the subject>`. Verified
//! as OpenID Connect Core 1.0 asks (https://openid.net/specs/openid-connect-core-1_0.html, section 3.1.3.7,
//! read 2026-12-05): RS256 signature by a key of the issuer's JWKS (found through
//! `<issuer>/.well-known/openid-configuration`, kept `auth.oidc.jwks_cache_seconds`), `iss` equal to the
//! issuer, `aud` containing the audience, `exp` in the future and `nbf` (when given) in the past.
//! Off while `auth.oidc.issuer` is empty. The Engine has no login page.

use base64::Engine as _;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

/// A verified token's user
#[derive(Debug, Clone, PartialEq)]
pub struct OidcUser {
    pub subject: String,
    /// The value of `auth.oidc.role_claim`, when the token has it
    pub role: Option<String>,
}

impl OidcUser {
    /// The memory user id: `u_oidc_` and 16 hex digits of the subject's hash (a subject may hold any characters)
    pub fn user_id(&self) -> String {
        let hash = ring::digest::digest(&ring::digest::SHA256, self.subject.as_bytes());
        format!("u_oidc_{}", hash.as_ref().iter().take(8).map(|b| format!("{b:02x}")).collect::<String>())
    }
}

/// Keys of the issuer by `kid`: (modulus, exponent), and when they were read
static JWKS: LazyLock<Mutex<Option<(Instant, HashMap<String, (Vec<u8>, Vec<u8>)>)>>> = LazyLock::new(|| Mutex::new(None));

fn b64(text: &str) -> Option<Vec<u8>> {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(text.trim_end_matches('=')).ok()
}

/// The keys of a JWKS document
fn parse_jwks(jwks: &Value) -> HashMap<String, (Vec<u8>, Vec<u8>)> {
    jwks["keys"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|k| k["kty"] == "RSA")
        .filter_map(|k| Some((k["kid"].as_str().unwrap_or_default().to_string(), (b64(k["n"].as_str()?)?, b64(k["e"].as_str()?)?))))
        .collect()
}

async fn keys(settings: &cluaiz_core::OidcSettings) -> anyhow::Result<HashMap<String, (Vec<u8>, Vec<u8>)>> {
    if let Some((at, keys)) = JWKS.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        if at.elapsed() < Duration::from_secs(settings.jwks_cache_seconds) {
            return Ok(keys.clone());
        }
    }
    let client = reqwest::Client::builder().timeout(Duration::from_secs(10)).build()?;
    let discovery: Value = client.get(format!("{}/.well-known/openid-configuration", settings.issuer.trim_end_matches('/'))).send().await?.error_for_status()?.json().await?;
    let uri = discovery["jwks_uri"].as_str().ok_or_else(|| anyhow::anyhow!("the issuer's discovery has no jwks_uri"))?;
    let jwks: Value = client.get(uri).send().await?.error_for_status()?.json().await?;
    let keys = parse_jwks(&jwks);
    *JWKS.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), keys.clone()));
    Ok(keys)
}

/// Checks a JWT against keys and settings at the time `now` (seconds since 1970); the user, or why not
pub fn check(token: &str, keys: &HashMap<String, (Vec<u8>, Vec<u8>)>, settings: &cluaiz_core::OidcSettings, now: i64) -> Result<OidcUser, String> {
    let parts: Vec<&str> = token.split('.').collect();
    let [header, payload, signature] = parts[..] else { return Err("not a JWT".into()) };
    let header: Value = b64(header).and_then(|b| serde_json::from_slice(&b).ok()).ok_or("the JWT header is not JSON")?;
    if header["alg"] != "RS256" {
        return Err(format!("alg {} is not RS256", header["alg"]));
    }
    let kid = header["kid"].as_str().unwrap_or_default();
    let (n, e) = keys.get(kid).or_else(|| (keys.len() == 1).then(|| keys.values().next()).flatten()).ok_or("no key of the issuer has this kid")?;
    let signature = b64(signature).ok_or("the signature is not base64url")?;
    let signed = format!("{}.{}", parts[0], parts[1]);
    ring::signature::RsaPublicKeyComponents { n, e }
        .verify(&ring::signature::RSA_PKCS1_2048_8192_SHA256, signed.as_bytes(), &signature)
        .map_err(|_| "the signature does not verify")?;
    let claims: Value = b64(payload).and_then(|b| serde_json::from_slice(&b).ok()).ok_or("the JWT payload is not JSON")?;
    if claims["iss"].as_str() != Some(settings.issuer.trim_end_matches('/')) && claims["iss"].as_str() != Some(settings.issuer.as_str()) {
        return Err("iss is not the configured issuer".into());
    }
    let aud_ok = match &claims["aud"] {
        Value::String(a) => *a == settings.audience,
        Value::Array(list) => list.iter().any(|a| a == settings.audience.as_str()),
        _ => false,
    };
    if !aud_ok {
        return Err("aud does not name the configured audience".into());
    }
    if claims["exp"].as_i64().is_none_or(|exp| exp <= now) {
        return Err("the token has expired".into());
    }
    if claims["nbf"].as_i64().is_some_and(|nbf| nbf > now) {
        return Err("the token is not valid yet".into());
    }
    let subject = claims["sub"].as_str().filter(|s| !s.is_empty()).ok_or("the token has no sub")?.to_string();
    let role = (!settings.role_claim.is_empty()).then(|| claims[settings.role_claim.as_str()].as_str().map(str::to_string)).flatten();
    Ok(OidcUser { subject, role })
}

/// The user of a bearer token when OpenID Connect is on and the token verifies; None otherwise (the
/// reason is logged at debug level)
pub async fn verify(token: &str) -> Option<OidcUser> {
    let settings = cluaiz_core::Settings::current().auth.oidc;
    if settings.issuer.trim().is_empty() || token.split('.').count() != 3 {
        return None;
    }
    let keys = match keys(&settings).await {
        Ok(keys) => keys,
        Err(e) => {
            tracing::warn!("⚠️ [Auth] OpenID Connect keys not read from {}: {:#}", settings.issuer, e);
            return None;
        }
    };
    let now = chrono::Utc::now().timestamp();
    check(token, &keys, &settings, now).map_err(|why| tracing::debug!("🔒 [Auth] OpenID Connect token refused: {why}")).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 2048-bit RSA test key (PKCS#8 DER, base64) made for this test only, and its modulus
    const KEY: &str = "MIIEvAIBADANBgkqhkiG9w0BAQEFAASCBKYwggSiAgEAAoIBAQDTol5uWH7/ZtBm9zAOUM6VGWjhK9ZXSHWzy9MVSnD9LOcvt5hzf4a5XtfqnRjP/F42zVT3sjaJqOIS+T8jO4Ni4oFV0ZPsXUo4E/SLgUhHnY+AMn76Ypi6xdph65TS09BKFTWLZca43gfW48jV9lywo2gybeKYBT1s71CELbi+iq884sVBwStDnLDi6QpsPQNlzau1pi0t7sNb/JzvEuM8aksXo3/NLtoTw3p/mUJI2qh9mYBhZ2vQs0sUgELSIT6DJ43nESbdiOfj1LVv1v2ptCnvfAG9fPOcAP/rDRBVWFKralPDyxo5qPgHErnkjWQWSbo15RlS8gxQedLyTJTxAgMBAAECggEAF1oPTCLy6WzPcksUaAH513kZKd5fzVv7E9KZ2RuwjbkIjer21Qi1ZYsd7T72G837mdWsilPFYYlrX59VvIYetFisn3rrdO1iyP8HsOR8JJ3RtZosyWU7d8Fo3DzlvCEf1qrSMI5Tf/bM2+Tgtl4zolB3iPf3xKEwYs6hvmH6pHh+50l3iP/I4VbT9JBrF4k5XsnIpJsF9mjv/++aiRAQD2bonNJbESLM0pdoTEfn0nsqLIyP7khKZvjdR75RzgSLhx9N/aLC3MzYtcNWCae2MrER207SOw8TQeRQajyLtkNCz9RZvfxxYQm51vv1zx1WHdBEajSsMk+G7hCk4QfBmQKBgQDs7KFmx1Z56xyX6RUM5O2m6XtWALyBQh15Z7L1gBP2xtihrrnFp3WZeNM59GbRW4JTvQHfl04nL36TP+EOzw2RdT8P8zJpECdpzTbPnaquiu3Xo8j4jXVw24ODeFatO49daNWvIr+e44e0mKigvJ896JLOB2T3jMsRrZDN6j3EOQKBgQDkrHiwmyAFvg8u/rD+vP1CmRasOzptqDalXoleV3s/p03yim0FbI/Y/C18q6umx+rgyIyZ7nhZcxvClZT5lD/lH8GgUOwcIZoZTSoDpZpWSJZgp77Jqgv4DiURw7dm/QW8KLW21ea6C8v6KA6aI09HFUvTWl91wn990AWqa42GeQKBgGgcp+RhTlfvADalHzH2W5SQXzlww2VNp2QVNKf7K0qzILkT7eC0cNILLU73XkM7oi6oDO2zMI25qjaMyJpYVE8KJbcdmJZgmeE9Y4uibkGbHV84QvUuPGBmpgkc1YH0fVB/4/69F1V8CMNMnjVcDeIHlJNi3nSF8yqGie5is9fJAoGAEEmonwutkDslYbeKa9qSP3ggAUyGsODWY5kEN9ALW1FTX/80HLrK1C3CH6sqosqClFg0i5JMyDJGu+ljnxNMKcnFROH+r1JFY5/3aiMVhyfMbj4EfOC70YNQaJ+EJLXI/sn3h3pc4MuOT9cikyAIuYtuxzMcsYqVAiUbAjR+9CECgYBoBecp37EIyKty7T5FqG7+I2QDg4Jn1Mug4C8GMJDcHoXGO4uiKTVXxe0npObSzI+KhLPsntvluXTSdwasdcoTnXZ85gNE07aX7eJl/qAuvvUCj97dKkmn0ZonNwK41TNMreKI5eS32aAUM8rR2tiSjZ4sG14pX1J8JvS4daB03g==";
    const N: &str = "06Jeblh-_2bQZvcwDlDOlRlo4SvWV0h1s8vTFUpw_SznL7eYc3-GuV7X6p0Yz_xeNs1U97I2iajiEvk_IzuDYuKBVdGT7F1KOBP0i4FIR52PgDJ--mKYusXaYeuU0tPQShU1i2XGuN4H1uPI1fZcsKNoMm3imAU9bO9QhC24voqvPOLFQcErQ5yw4ukKbD0DZc2rtaYtLe7DW_yc7xLjPGpLF6N_zS7aE8N6f5lCSNqofZmAYWdr0LNLFIBC0iE-gyeN5xEm3Yjn49S1b9b9qbQp73wBvXzznAD_6w0QVVhSq2pTw8saOaj4BxK55I1kFkm6NeUZUvIMUHnS8kyU8Q";

    fn settings() -> cluaiz_core::OidcSettings {
        cluaiz_core::OidcSettings { issuer: "https://id.example".into(), audience: "cluaiz".into(), role_claim: "role".into(), ..Default::default() }
    }

    fn sign(header: Value, claims: Value) -> String {
        let enc = |v: &Value| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(v.to_string());
        let signed = format!("{}.{}", enc(&header), enc(&claims));
        let der = base64::engine::general_purpose::STANDARD.decode(KEY).unwrap();
        let pair = ring::signature::RsaKeyPair::from_pkcs8(&der).unwrap();
        let mut sig = vec![0u8; pair.public().modulus_len()];
        pair.sign(&ring::signature::RSA_PKCS1_SHA256, &ring::rand::SystemRandom::new(), signed.as_bytes(), &mut sig).unwrap();
        format!("{signed}.{}", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(sig))
    }

    #[test]
    fn tokens_are_checked_for_signature_issuer_audience_and_time() {
        let keys = parse_jwks(&serde_json::json!({ "keys": [{ "kty": "RSA", "kid": "k1", "n": N, "e": "AQAB" }] }));
        let now = 1_800_000_000;
        let header = serde_json::json!({ "alg": "RS256", "kid": "k1" });
        let good = serde_json::json!({ "iss": "https://id.example", "aud": "cluaiz", "sub": "alice@acme", "exp": now + 60, "role": "member" });
        let user = check(&sign(header.clone(), good.clone()), &keys, &settings(), now).unwrap();
        assert_eq!((user.subject.as_str(), user.role.as_deref()), ("alice@acme", Some("member")));
        assert!(user.user_id().starts_with("u_oidc_") && user.user_id().len() == 23);
        let with = |k: &str, v: Value| {
            let mut c = good.clone();
            c[k] = v;
            sign(header.clone(), c)
        };
        assert_eq!(check(&with("aud", serde_json::json!(["other"])), &keys, &settings(), now).unwrap_err(), "aud does not name the configured audience");
        assert!(check(&with("aud", serde_json::json!(["x", "cluaiz"])), &keys, &settings(), now).is_ok());
        assert_eq!(check(&with("iss", serde_json::json!("https://evil")), &keys, &settings(), now).unwrap_err(), "iss is not the configured issuer");
        assert_eq!(check(&with("exp", serde_json::json!(now - 1)), &keys, &settings(), now).unwrap_err(), "the token has expired");
        assert_eq!(check(&with("nbf", serde_json::json!(now + 100)), &keys, &settings(), now).unwrap_err(), "the token is not valid yet");
        // A changed payload with the old signature does not verify
        let token = sign(header.clone(), good.clone());
        let mut parts: Vec<String> = token.split('.').map(str::to_string).collect();
        parts[1] = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(with("sub", serde_json::json!("mallory")).split('.').nth(1).map(|p| b64(p).unwrap()).unwrap());
        assert_eq!(check(&parts.join("."), &keys, &settings(), now).unwrap_err(), "the signature does not verify");
        assert_eq!(check(&sign(serde_json::json!({ "alg": "HS256" }), good), &keys, &settings(), now).unwrap_err(), "alg \"HS256\" is not RS256");
    }
}
