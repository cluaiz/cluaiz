//! 🔒 Bearer Token Authentication & Security Middleware (`api/src/auth.rs`)
//! Validates session tokens and API tokens across endpoints, keeping /health public.

use axum::{
    extract::{Request, State},
    http::StatusCode,
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;
use std::sync::Arc;

use crate::state::AppState;

/// Who sent a request, as the auth middleware found it (a request extension). The session token, the
/// native pipe and any request while API authentication is off are the owner; a key from
/// `permission.json` is the user `u_token_<name>` (owner decision 2026-12-04). Auth on/off and which
/// tokens are valid are unchanged.
#[derive(Debug, Clone, PartialEq)]
pub enum Caller {
    Owner,
    Token(String),
    /// A user signed in by OpenID Connect (`auth_oidc`): their memory user id
    Oidc(String),
}

impl Caller {
    /// The CEP principal: the owner, or `token:<name>` with every scope but no owner-only methods
    pub fn principal(&self) -> cluaiz_cep::Principal {
        match self {
            Caller::Owner => cluaiz_cep::Principal::owner(),
            Caller::Token(name) => cluaiz_cep::Principal {
                id: format!("token:{name}"),
                scopes: cluaiz_cep::Scope::ALL.to_vec(),
                roots: None,
                on_denied: cluaiz_cep::OnDenied::Error,
                owner: false,
            },
            Caller::Oidc(user) => cluaiz_cep::Principal {
                // `user_of` makes `u_oidc_<hash>` of this again
                id: format!("oidc:{}", user.trim_start_matches("u_oidc_")),
                scopes: cluaiz_cep::Scope::ALL.to_vec(),
                roots: None,
                on_denied: cluaiz_cep::OnDenied::Error,
                owner: false,
            },
        }
    }

    /// The memory user: `u_owner`, or `u_token_<name>` (the same rule as CEP `user_of`)
    pub fn user(&self) -> String {
        match self {
            Caller::Owner => cluaiz_agents::memory::directory::LOCAL_USER.to_string(),
            Caller::Token(name) => format!("u_token_{}", name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).take(54).collect::<String>()),
            Caller::Oidc(user) => user.clone(),
        }
    }
}

/// Constant-time string comparison to prevent timing attacks
pub fn constant_time_compare(a: &str, b: &str) -> bool {
    let a_bytes = a.as_bytes();
    let b_bytes = b.as_bytes();
    if a_bytes.len() != b_bytes.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a_bytes.iter().zip(b_bytes.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Session token in the selected Cluaiz home; local clients use the same path.
/// EnvironmentManager preserves the default ~/.cluaiz path and portable/home overrides.
pub fn session_token_path() -> Option<std::path::PathBuf> {
    Some(
        cluaiz_core::EnvironmentManager::current()
            .global_dir
            .join("session.token"),
    )
}

/// Generates a session token on engine boot and writes it into the selected home.
pub fn initialize_session_token() -> String {
    let token = format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple());
    if let Some(token_file) = session_token_path() {
        if let Some(token_dir) = token_file.parent() {
            let _ = std::fs::create_dir_all(token_dir);
        }
        if std::fs::write(&token_file, &token).is_ok() {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&token_file, std::fs::Permissions::from_mode(0o600));
            }
            tracing::info!("🔒 [Auth] Initialized local session secret at {}", token_file.display());
        }
    }
    token
}

/// Extracts Bearer token from Authorization header if present
pub fn extract_bearer_token(req: &Request) -> Option<String> {
    req.headers()
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
        .map(|val| {
            let val_trimmed = val.trim();
            if val_trimmed.starts_with("Bearer ") {
                val_trimmed.trim_start_matches("Bearer ").trim().to_string()
            } else {
                val_trimmed.to_string()
            }
        })
}

/// Pure Bearer Token Authentication Middleware
pub async fn auth_middleware(
    State(state): State<Arc<AppState>>,
    mut req: Request,
    next: Next,
) -> Result<Response, Response> {
    // 0. Preflight OPTIONS requests always pass to CORS layer
    if req.method() == axum::http::Method::OPTIONS {
        return Ok(next.run(req).await);
    }

    let path = req.uri().path().to_string();

    // 1. Extract Bearer Token from Authorization header
    let bearer_token = extract_bearer_token(&req);

    let (mut is_authenticated, auth_enforced, mut caller) = {
        let schema = state.permission_schema.read().await;
        let (is_authed, caller) = match bearer_token.as_deref() {
            Some(token) if constant_time_compare(token, &state.session_token) => (true, Caller::Owner),
            Some(token) => match schema.api_auth.name_of(token) {
                Some(name) => (true, Caller::Token(name.to_string())),
                None => (false, Caller::Owner),
            },
            None => (false, Caller::Owner),
        };
        (is_authed, schema.api_auth.required, caller)
    };
    // A JWT of the configured OpenID Connect issuer (off while `auth.oidc.issuer` is empty)
    if !is_authenticated {
        if let Some(user) = match bearer_token.as_deref() {
            Some(token) => crate::auth_oidc::verify(token).await,
            None => None,
        } {
            (is_authenticated, caller) = (true, Caller::Oidc(user.user_id()));
        }
    }
    req.extensions_mut().insert(caller);

    // When API Authentication is disabled (required == false in permission.json), allow all routes freely
    if !auth_enforced {
        return Ok(next.run(req).await);
    }

    // 3. If request is authenticated with a valid token, allow immediately
    if is_authenticated {
        return Ok(next.run(req).await);
    }

    // 4. Public probe: health always passes
    let is_probe = path == "/health";
    if is_probe {
        return Ok(next.run(req).await);
    }

    // 5. Universal API Authentication enforcement:
    if auth_enforced {
        return Err(unauthorized_response(
            "API Authentication is required. Provide a valid Bearer token in the Authorization header.",
        ));
    }

    // 6. When API Auth is not enforced (local dev without tokens), allow naturally
    Ok(next.run(req).await)
}

fn unauthorized_response(msg: &str) -> Response {
    let body = Json(json!({
        "error": "Unauthorized",
        "message": msg
    }));
    (StatusCode::UNAUTHORIZED, body).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::Request;

    #[test]
    fn test_a_key_is_its_own_user_and_never_the_owner() {
        let owner = Caller::Owner.principal();
        assert!(owner.owner);
        assert_eq!(Caller::Owner.user(), "u_owner");
        let key = Caller::Token("ci-bot".into());
        let principal = key.principal();
        assert_eq!((principal.id.as_str(), principal.owner), ("token:ci-bot", false));
        assert!(principal.allow(cluaiz_cep::Scope::Admin, true).is_err(), "owner-only methods are refused");
        assert!(principal.allow(cluaiz_cep::Scope::Write, false).is_ok());
        assert_eq!(key.user(), "u_token_ci_bot");
        let person = Caller::Oidc("u_oidc_0123456789abcdef".into());
        assert_eq!((person.principal().id.as_str(), person.principal().owner, person.user().as_str()), ("oidc:0123456789abcdef", false, "u_oidc_0123456789abcdef"));
    }

    #[test]
    fn test_constant_time_compare() {
        assert!(constant_time_compare("secret_token_123", "secret_token_123"));
        assert!(!constant_time_compare("secret_token_123", "secret_token_456"));
        assert!(!constant_time_compare("short", "longer_string"));
    }

    #[test]
    fn test_extract_bearer_token() {
        let req = Request::builder()
            .header("Authorization", "Bearer cluaiz_test_key_999")
            .body(axum::body::Body::empty())
            .unwrap();
        assert_eq!(extract_bearer_token(&req), Some("cluaiz_test_key_999".to_string()));

        let req_raw = Request::builder()
            .header("Authorization", "raw_token_xyz")
            .body(axum::body::Body::empty())
            .unwrap();
        assert_eq!(extract_bearer_token(&req_raw), Some("raw_token_xyz".to_string()));

        let req_none = Request::builder()
            .body(axum::body::Body::empty())
            .unwrap();
        assert_eq!(extract_bearer_token(&req_none), None);
    }

    #[test]
    #[ignore = "writes only in an explicitly supplied isolated CLUAIZ_HOME / CLUAIZ_MEDIA_TEST_HOME"]
    fn test_session_token_persists_in_selected_environment() -> anyhow::Result<()> {
        let home = std::path::PathBuf::from(std::env::var("CLUAIZ_MEDIA_TEST_HOME")?);
        assert_eq!(std::env::var("CLUAIZ_HOME")?, home.to_string_lossy());
        assert!(
            home.is_absolute() && !home.exists(),
            "Fresh isolated home required"
        );
        let token = initialize_session_token();
        assert_eq!(token.len(), 64);
        let path = session_token_path().expect("selected Cluaiz home");
        assert_eq!(
            path.parent(),
            Some(cluaiz_core::EnvironmentManager::current().global_dir.as_path())
        );
        assert_eq!(
            std::fs::read_to_string(path).expect("written session token"),
            token
        );
        Ok(())
    }
}
