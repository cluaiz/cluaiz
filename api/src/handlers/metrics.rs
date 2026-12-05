//! `GET /metrics`: counters and gauges in the Prometheus text format (version 0.0.4), when the setting
//! `ops.metrics_enabled` is on (else 404). Behind the same API auth as every route except `/health`.
//! Format: https://prometheus.io/docs/instrumenting/exposition_formats/ (read 2026-12-05).

use crate::handlers::chat::admission;
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use std::fmt::Write;
use std::sync::atomic::Ordering;

/// The metrics as Prometheus text
pub fn render() -> String {
    let queue = crate::handlers::embedding_index::queue_status();
    let mut out = String::new();
    let mut metric = |name: &str, kind: &str, help: &str, value: f64| {
        let _ = writeln!(out, "# HELP {name} {help}\n# TYPE {name} {kind}\n{name} {value}");
    };
    metric("cluaiz_chat_turns_admitted_total", "counter", "Chat turns that got the loaded model", admission::ADMITTED.load(Ordering::Relaxed) as f64);
    metric("cluaiz_chat_turns_busy_total", "counter", "Chat turns answered HTTP 429 busy", admission::BUSY.load(Ordering::Relaxed) as f64);
    metric("cluaiz_chat_queued", "gauge", "Chat turns waiting for the loaded model", admission::CHAT.queued() as f64);
    metric("cluaiz_embedding_texts_total", "counter", "Texts the background queue embedded", queue.texts_embedded as f64);
    metric("cluaiz_embedding_errors_total", "counter", "Failed embedding batches", queue.errors as f64);
    metric("cluaiz_embedding_sessions_waiting", "gauge", "Sessions the embedding queue has still to read", queue.sessions_waiting as f64);
    out
}

pub async fn metrics() -> Response {
    if !cluaiz_core::Settings::current().ops.metrics_enabled {
        return (StatusCode::NOT_FOUND, "metrics are off (setting ops.metrics_enabled)").into_response();
    }
    ([(header::CONTENT_TYPE, "text/plain; version=0.0.4")], render()).into_response()
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_metric_has_help_type_and_a_value() {
        let text = super::render();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len() % 3, 0);
        for chunk in lines.chunks(3) {
            let name = chunk[2].split(' ').next().unwrap();
            assert!(chunk[0].starts_with(&format!("# HELP {name} ")) && chunk[1].starts_with(&format!("# TYPE {name} ")), "{chunk:?}");
            assert!(chunk[2].split(' ').nth(1).unwrap().parse::<f64>().is_ok());
        }
    }
}
