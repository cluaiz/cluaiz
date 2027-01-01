//! 🔒 Bearer Token Authentication & Security Middleware (`api/src/auth.rs`)
//! Validates session tokens and API tokens across endpoints, keeping /health public.

use axum::{
    extract::{Request, State},
    http::StatusCode,
    middleware::Next,
    response::Response,

};

use std::sync::Arc;

use crate::state::AppState;

/// Who sent a request, as the auth middleware found it (a request extension). The session token, the
/// native pipe and any request while API authentication is off are the owner; a key from
/// `permission.json` signs in the user it names (`ApiToken::user_id`). Auth on/off and which
/// tokens are valid are unchanged.
#[derive(Debug, Clone, PartialEq)]
pub enum Caller {
    Owner,
    Token(KeyCaller),
    /// A user signed in by OpenID Connect (`auth_oidc`): their memory user id
    Oidc(String),
    /// A person who holds an open invitation and no key yet: the invitation's id. They are no user, and
    /// reach nothing but `invites.show` and `invites.accept`
    Invited(String),
}

/// A request signed in with an API key: the key's name, its user and what it may call
#[derive(Debug, Clone, PartialEq)]
pub struct KeyCaller {
    pub name: String,
    pub user: String,
    /// Empty: every scope (as before per-key scopes)
    pub scopes: Vec<cluaiz_cep::Scope>,
    /// Empty: every CEP method group
    pub groups: Vec<String>,
}

impl KeyCaller {
    pub fn of(key: &cluaiz_security::ApiToken) -> Self {
        let scopes = cluaiz_cep::Scope::ALL.into_iter().filter(|s| key.scopes.iter().any(|k| k == s.name())).collect();
        Self { name: key.name.clone(), user: key.user_id(), scopes, groups: key.groups.clone() }
    }
}

impl Caller {
    /// Whether a request is the owner's: one the auth middleware did not see comes from the Engine itself
    pub fn owns(caller: Option<axum::extract::Extension<Caller>>) -> bool {
        caller.is_none_or(|axum::extract::Extension(caller)| caller == Caller::Owner)
    }

    /// The CEP principal: the owner, or `token:<name>` with every scope but no owner-only methods
    pub fn principal(&self) -> cluaiz_cep::Principal {
        match self {
            Caller::Owner => cluaiz_cep::Principal::owner(),
            Caller::Token(key) => cluaiz_cep::Principal {
                groups: (!key.groups.is_empty()).then(|| key.groups.clone()),
                id: format!("token:{}", key.name),
                user: self.user(),
                scopes: if key.scopes.is_empty() { cluaiz_cep::Scope::ALL.to_vec() } else { key.scopes.clone() },
                roots: None,
                on_denied: cluaiz_cep::OnDenied::Error,
                owner: false,
            },
            Caller::Invited(invite) => cluaiz_cep::Principal {
                groups: Some(vec!["invites".into()]),
                id: format!("invite:{invite}"),
                user: self.user(),
                scopes: vec![cluaiz_cep::Scope::Read, cluaiz_cep::Scope::Write],
                roots: None,
                on_denied: cluaiz_cep::OnDenied::Error,
                owner: false,
            },
            Caller::Oidc(user) => cluaiz_cep::Principal {
                groups: None,
                id: format!("oidc:{}", user.trim_start_matches("u_oidc_")),
                user: self.user(),
                scopes: cluaiz_cep::Scope::ALL.to_vec(),
                roots: None,
                on_denied: cluaiz_cep::OnDenied::Error,
                owner: false,
            },
        }
    }

    /// The memory user of the request; its principal has the same one
    pub fn user(&self) -> String {
        match self {
            Caller::Owner => cluaiz_agents::memory::directory::LOCAL_USER.to_string(),
            Caller::Token(key) => key.user.clone(),
            Caller::Oidc(user) => user.clone(),
            // Not a valid user id, so nothing can be made or found for it
            Caller::Invited(_) => String::new(),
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

/// The client of a request, for the key checks and the access log
fn client_of(req: &Request) -> crate::auth_guard::Client {
    let peer = req.extensions().get::<axum::extract::ConnectInfo<std::net::SocketAddr>>().map(|c| c.0.ip());
    let user_agent = req.headers().get(axum::http::header::USER_AGENT).and_then(|v| v.to_str().ok()).unwrap_or("").chars().take(200).collect();
    crate::auth_guard::Client {
        ip: peer.map_or_else(|| "local".to_string(), |ip| ip.to_canonical().to_string()),
        loopback: peer.is_none_or(|ip| ip.to_canonical().is_loopback()),
        user_agent,
        route: req.uri().path().chars().take(200).collect(),
    }
}

/// Bearer authentication. The session token is the owner; a key from `permission.json` is checked for
/// expiry, source and limits (`auth_guard`); an OpenID Connect JWT is a signed-in user. Auth on/off and
/// which tokens are valid are the owner's settings and are not changed here.
pub async fn auth_middleware(
    State(state): State<Arc<AppState>>,
    mut req: Request,
    next: Next,
) -> Result<Response, Response> {
    use crate::auth_guard as guard;
    // Preflight OPTIONS requests always pass to the CORS layer
    if req.method() == axum::http::Method::OPTIONS {
        return Ok(next.run(req).await);
    }
    let settings = cluaiz_core::Settings::current().auth;
    let client = client_of(&req);
    if !settings.app_access && guard::is_app_origin(req.headers()) {
        client.log(&settings, "app", "app_denied");
        return Err(guard::refuse(StatusCode::FORBIDDEN, "app_access_off", "The Engine setting auth.app_access is off: the App may not connect"));
    }
    let bearer_token = extract_bearer_token(&req);
    // An address over its wrong-key limit is refused before any key is checked, so a guess in that
    // time cannot succeed. The owner's session token still passes: it is a local secret, and an
    // attacker on the same address must not lock the owner out.
    let is_session = bearer_token.as_deref().is_some_and(|t| constant_time_compare(t, &state.session_token));
    if !is_session {
        if let Some(refused) = guard::failed_blocked(&settings, &client) {
            return Err(refused);
        }
    }

    let mut window = None;
    let (mut is_authenticated, auth_enforced, mut caller) = {
        let schema = state.permission_schema.read().await;
        let (is_authed, caller) = match bearer_token.as_deref() {
            Some(token) if constant_time_compare(token, &state.session_token) => (true, Caller::Owner),
            Some(token) => match schema.api_auth.find(token) {
                Some(key) => {
                    window = guard::check_key(&settings, &client, key)?;
                    (true, Caller::Token(KeyCaller::of(key)))
                }
                None => match schema.api_auth.open_invite(token, chrono::Utc::now()) {
                    // The OpenAI style routes know no method groups, so the code is good at CEP only
                    Some(_) if !matches!(req.uri().path(), "/v1/cep" | "/health") => {
                        client.log(&settings, "invite", "invite_denied");
                        return Err(guard::refuse(StatusCode::FORBIDDEN, "invitation", "This is an invitation code. Accept it with invites.accept to get a key"));
                    }
                    Some(invite) => {
                        client.log(&settings, "invite", "ok");
                        (true, Caller::Invited(invite.id.clone()))
                    }
                    None => (false, Caller::Owner),
                },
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
    // A key that was sent but matches nothing (wrong, revoked, unknown) is refused even while API
    // authentication is off; otherwise a revoked key would keep working as the owner. Requests
    // without a key are unchanged.
    if !is_authenticated && bearer_token.is_some() {
        guard::wrong_key(&settings, &client);
        if req.uri().path() != "/health" {
            return Err(unauthorized_response("The Bearer token is not a valid key. Send a valid key or no Authorization header."));
        }
    }
    let key_name = match &caller {
        Caller::Token(key) => Some(key.name.clone()),
        _ => None,
    };
    req.extensions_mut().insert(caller);

    // While API authentication is off every route is open; with it on, a valid token or the public
    // /health probe passes
    if !auth_enforced || is_authenticated || req.uri().path() == "/health" {
        let mut response = match key_name {
            Some(name) => crate::cep::http::CLIENT.scope((name, client.ip.clone()), next.run(req)).await,
            None => next.run(req).await,
        };
        if let Some(window) = window {
            guard::limit_headers(response.headers_mut(), &window);
        }
        return Ok(response);
    }
    Err(unauthorized_response(
        "API Authentication is required. Provide a valid Bearer token in the Authorization header.",
    ))
}

fn unauthorized_response(msg: &str) -> Response {
    crate::auth_guard::refuse(StatusCode::UNAUTHORIZED, "unauthorized", msg)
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
        let saved = |name: &str, user: Option<&str>| {
            let key: cluaiz_security::ApiToken = serde_json::from_value(serde_json::json!({ "name": name, "user": user })).unwrap();
            Caller::Token(KeyCaller::of(&key))
        };
        let key = saved("ci-bot", Some("u_0123456789abcdef"));
        let principal = key.principal();
        assert_eq!((principal.id.as_str(), principal.owner), ("token:ci-bot", false));
        assert!(principal.allow(cluaiz_cep::Scope::Admin, true).is_err(), "owner-only methods are refused");
        assert!(principal.allow(cluaiz_cep::Scope::Write, false).is_ok());
        assert_eq!((key.user().as_str(), principal.user.as_str()), ("u_0123456789abcdef", "u_0123456789abcdef"));
        // A key saved without its user
        assert_eq!(saved("ci-bot", None).user(), "u_token_ci_bot");
        // A key limited to read and the models group
        let limited = Caller::Token(KeyCaller { name: "r".into(), user: "u_r".into(), scopes: vec![cluaiz_cep::Scope::Read], groups: vec!["models".into()] }).principal();
        assert!(limited.allow(cluaiz_cep::Scope::Write, false).is_err());
        assert!(limited.allows_method("models.list") && !limited.allows_method("fs.read"));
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
