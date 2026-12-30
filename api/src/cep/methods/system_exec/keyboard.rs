//! Only a running, approved terminal of the authenticated caller accepts input.
use super::*;
use std::{collections::HashMap, sync::{LazyLock, Mutex, mpsc::SyncSender}};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Packet {
    task_id: String,
    data: String,
}

static INPUTS: LazyLock<Mutex<HashMap<String, SyncSender<String>>>> = LazyLock::new(Mutex::default);

pub(super) struct Keyboard(String);

impl Keyboard {
    pub(super) fn attach(id: &str, tx: SyncSender<String>) -> Self {
        INPUTS.lock().unwrap_or_else(|e| e.into_inner()).insert(id.to_owned(), tx);
        Self(id.to_owned())
    }
}

impl Drop for Keyboard {
    fn drop(&mut self) {
        INPUTS.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.0);
    }
}

pub(super) fn register(registry: &mut Registry<CallCtx>) {
    registry.add(
        "system.terminal_input",
        Meta::new(Scope::Admin, "Sends keys to a command the caller started with `system.exec` and `interactive`")
            .destructive().no_mcp().idempotent(false).stream_packet()
            .error(-32002, "forbidden", "`exec.allow_shell` was switched off since the command started")
            .error(-32004, "task_not_found", "No such task of this caller")
            .error(-32602, "invalid_params", "Empty input or over 8192 bytes, or the command has ended or takes no keys")
            .error(-32010, "input_busy", "The program does not read its input; nothing was sent")
            .example(json!({"task_id":"task-example","data":"y\r"}), json!({"accepted":true})),
        |ctx: CallCtx, call: Call, p: Packet| async move {
            if p.data.is_empty() || p.data.len() > 8192 {
                return Err(invalid("data", "Expected 1 to 8192 bytes"));
            }
            if !ctx.state.permission_schema.read().await.exec.allow_shell {
                return Err(CepError::forbidden("shell"));
            }
            let task = call.shared.tasks.get(&call.principal.id, &p.task_id, Some(u64::MAX))?;
            if task["method"] != "system.exec" || task["status"] != "working" {
                return Err(invalid("task_id", "The command is no longer running"));
            }
            let inputs = INPUTS.lock().unwrap_or_else(|e| e.into_inner());
            let tx = inputs.get(&p.task_id).ok_or_else(|| invalid("task_id", "Terminal input unavailable"))?;
            tx.try_send(p.data).map_err(|_| CepError::unavailable("input_busy", "Keyboard input not accepted"))?;
            Ok(json!({"accepted":true}))
        },
    );
}
