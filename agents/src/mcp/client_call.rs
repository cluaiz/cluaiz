//! Result checks and ownership for a single approved SQL subprocess.
use super::{Arc,Command,Duration,McpSession,Result,Stdio,START_TIMEOUT};
use std::{collections::HashMap,path::{Path,PathBuf}};
use serde_json::{json,Value};
use anyhow::anyhow;

pub(crate) struct Frozen {
    pub(crate) manifest: crate::mcp::manifest::McpManifest,
    pub(crate) env: HashMap<String,String>,
    pub(crate) workspace: PathBuf,
}


pub(super) struct Owned { pub session: Arc<McpSession>, pub armed: bool }
impl Drop for Owned {
    fn drop(&mut self) {
        if !self.armed { return; }
        // Closing the pipe gives the pinned launcher and server a normal EOF.
        if let Ok(mut stdin) = self.session.stdin.lock() { stdin.take(); }
        #[cfg(unix)]
        if let Ok(child) = self.session.child.lock() {
            let _ = Command::new("/bin/kill").args(["-TERM", "--", &format!("-{}",child.id())])
                .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
        }
        // Do not immediately SIGKILL the launcher before it stops descendants.
        let session = self.session.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(6));
            #[cfg(unix)]
            if let Ok(child) = session.child.lock() {
                let _ = Command::new("/bin/kill").args(["-KILL","--",&format!("-{}",child.id())])
                    .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
            }
            session.stop();
        });
    }
}

pub(super) fn checked(result: Value, name: &str) -> Result<Value> {
    if result.get("isError").and_then(Value::as_bool) == Some(true) {
        let texts: Vec<_> = result.get("content").and_then(Value::as_array).into_iter().flatten()
            .filter_map(|item|item.get("text").and_then(Value::as_str)).collect();
        return Err(anyhow!("MCP tool '{}' failed: {}",name,if texts.is_empty(){result.to_string()}else{texts.join("\n")}));
    }
    Ok(result)
}

pub(crate) async fn database(dir: &Path, frozen: Frozen, function: String, arguments: Value,
    recheck: impl FnOnce() -> Result<()> + Send) -> Result<Value> {
    let mut secrets = Vec::new();
    for value in frozen.env.values() {
        secrets.push(value.clone());
        if let Ok(url) = url::Url::parse(value) {
            if let Some(password) = url.password() {
                secrets.push(password.to_string());
                let encoded = format!("value={}",password.replace('+',"%2B"));
                if let Some((_,decoded)) = url::form_urlencoded::parse(encoded.as_bytes()).next() { secrets.push(decoded.into_owned()); }
            }
        }
    }
    let session = McpSession::start_bound(dir,Some(frozen)).await?;
    let _owned = Owned { session:session.clone(),armed:true };
    recheck()?;
    let result = session.request("tools/call",json!({"name":function,"arguments":arguments}),START_TIMEOUT).await?;
    // Do not return upstream diagnostics or a direct echo of a configured credential.
    anyhow::ensure!(result["isError"] != true,"Database query failed");
    let encoded = serde_json::to_string(&result)?;
    anyhow::ensure!(encoded.len() <= 65536 && !super::super::database_guard::echoes(&result,&secrets),"Database result withheld");
    Ok(result)
}
