//! `POST /v1/cep`: a JSON-RPC 2.0 request or batch in, the reply out.
//! The route sits behind the auth middleware like every other route, so the user's
//! `api_auth.required` setting decides who gets here (decision D9). The middleware also names the
//! caller (`auth::Caller`): the session token, or anyone while authentication is off, is the owner; an
//! API key is its own user `u_token_<name>` (owner decision 2026-12-04).

use super::CallCtx;
use crate::state::AppState;
use axum::{
    body::Bytes,
    extract::{ConnectInfo, Extension, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use crate::auth::Caller;
use cluaiz_cep::{envelope, CepError};
use serde_json::Value;
use std::{net::SocketAddr, sync::Arc};

tokio::task_local! {
    /// The API key name and client address of the request being served (set by the auth middleware
    /// for key requests), so a refused CEP call can be written to the access log
    pub static CLIENT: (String, String);
}

fn is_json(headers: &HeaderMap) -> bool {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .is_some_and(|mime| mime.trim().eq_ignore_ascii_case("application/json"))
}

fn json_reply(status: StatusCode, body: Vec<u8>) -> Response {
    (status, [(header::CONTENT_TYPE, "application/json")], body).into_response()
}

pub async fn handle(State(state): State<Arc<AppState>>, caller: Option<Extension<Caller>>, peer: Option<Extension<ConnectInfo<SocketAddr>>>, headers: HeaderMap, body: Bytes) -> Response {
    if !is_json(&headers) {
        let error = CepError::invalid_request("Content-Type must be application/json");
        let body = serde_json::to_vec(&envelope::err(Value::Null, &error)).unwrap_or_default();
        return json_reply(StatusCode::UNSUPPORTED_MEDIA_TYPE, body);
    }
    let ctx = CallCtx { state: state.clone(), remote: peer.is_some_and(|Extension(peer)| !peer.0.ip().to_canonical().is_loopback()) };
    match state.cep.call(ctx, Arc::new(caller.map_or(Caller::Owner, |Extension(c)| c).principal()), &body).await {
        Some(reply) => json_reply(StatusCode::OK, reply),
        // Only notifications: nothing to answer
        None => StatusCode::ACCEPTED.into_response(),
    }
}
