//! The same approved command as system.exec, observed through the caller's CEP task.
use cluaiz_cep::{CepError, TaskHandle};
use serde_json::{json, Value};
use std::{io::Read, process::{Command, Stdio}, sync::mpsc, thread, time::{Duration, Instant}};

fn failed(e: std::io::Error) -> CepError {
    CepError::unavailable("process_failed", e.to_string())
}

type Output = (bool, Vec<u8>);
fn drain(mut pipe: impl Read + Send + 'static, stderr: bool, tx: mpsc::SyncSender<Output>) {
    thread::spawn(move || {
        let mut buf = [0; 4096];
        loop {
            match pipe.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => if tx.send((stderr, buf[..n].to_vec())).is_err() { break },
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
    });
}

pub(super) fn run(mut command: Command, task: TaskHandle) -> Result<Value, CepError> {
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x08000000);
    if task.is_cancelled() { return Err(CepError::cancelled()); }
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped())
        .spawn().map_err(failed)?;
    #[cfg(windows)]
    let job = cluaiz_agents::job::Job::of_command(std::os::windows::io::AsRawHandle::as_raw_handle(&child));
    let (tx, rx) = mpsc::sync_channel(64);
    if let Some(pipe) = child.stdout.take() { drain(pipe, false, tx.clone()); }
    if let Some(pipe) = child.stderr.take() { drain(pipe, true, tx.clone()); }
    drop(tx);
    let start = Instant::now();
    let mut exited = None;
    let mut closed = false;
    let mut tails = [Vec::new(), Vec::new()];
    loop {
        if exited.is_none() {
            if let Some(status) = child.try_wait().map_err(failed)? {
                exited = Some((status, Instant::now()));
            } else if task.is_cancelled() || start.elapsed() >= Duration::from_millis(super::super::super::TASK_TTL_MS - 10_000) {
                #[cfg(windows)]
                if let Some(group) = job.as_ref() { group.end(); }
                #[cfg(unix)]
                unsafe { libc::kill(-(child.id() as i32), libc::SIGKILL); }
                let _ = child.kill();
                child.wait().map_err(failed)?;
                return Err(if task.is_cancelled() { CepError::cancelled() } else { CepError::timeout("Terminal task lifetime reached") });
            }
        }
        if let Some((status, at)) = exited {
            if closed || at.elapsed() > Duration::from_secs(2) {
                for bytes in &tails {
                    if !bytes.is_empty() { task.event(json!({"output":String::from_utf8_lossy(bytes)})); }
                }
                return Ok(json!({"exit_code":status.code(),"stdout":"","stderr":""}));
            }
        }
        if closed { thread::sleep(Duration::from_millis(50)); continue; }
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok((err, chunk)) => {
                let bytes = &mut tails[err as usize];
                bytes.extend(chunk);
                let n = match std::str::from_utf8(bytes) {
                    Err(e) if e.error_len().is_none() => e.valid_up_to(),
                    _ => bytes.len(),
                };
                if n > 0 {
                    task.event(json!({"output":String::from_utf8_lossy(&bytes[..n]),"stderr":err}));
                    bytes.drain(..n);
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => closed = true,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
}
