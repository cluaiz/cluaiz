//! The task owns a PTY. Disconnecting the display never starts the command again.
use super::keyboard::Keyboard;
use cluaiz_cep::{CepError, TaskHandle};
use portable_pty::{native_pty_system, CommandBuilder, PtySize};
use serde_json::{json, Value};
use std::{io::{Read, Write}, process::Command, sync::mpsc, thread, time::{Duration, Instant}};

fn failed(e: impl std::fmt::Display) -> CepError {
    CepError::unavailable("process_failed", e.to_string())
}

fn shell(process: Command) -> CommandBuilder {
    let mut builder = CommandBuilder::new(process.get_program());
    // Windows argv quoting escapes embedded quotes with backslashes, which cmd treats
    // literally. Expand the approved command once inside cmd instead. cmd expands a line only
    // once, so the variables the line itself names are put in before.
    #[cfg(windows)]
    {
        let line = process.get_args().last().unwrap_or_default().to_string_lossy();
        builder.env("CLUAIZ_PTY_LINE", expand(&line, |name| std::env::var(name).ok()));
        builder.args(["/d", "/s", "/c", "%CLUAIZ_PTY_LINE%"]);
    }
    #[cfg(not(windows))]
    builder.args(process.get_args());
    builder.env("TERM", "xterm-256color");
    builder
}

/// Puts variables in as cmd does on its command line: `%NAME%` becomes the value, an unknown name stays as it is.
/// Names that only cmd knows (`%CD%`, `%ERRORLEVEL%`) stay too; `call echo %CD%` reads them.
#[cfg(any(windows, test))]
fn expand(line: &str, value: impl Fn(&str) -> Option<String>) -> String {
    let (mut out, mut rest) = (String::with_capacity(line.len()), line);
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let known = rest[1..].find('%').filter(|len| *len > 0).and_then(|len| Some((len, value(&rest[1..=len])?)));
        match known {
            Some((len, text)) => {
                out.push_str(&text);
                rest = &rest[len + 2..];
            }
            None => {
                out.push('%');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

pub(super) fn run(process: Command, task: TaskHandle) -> Result<Value, CepError> {
    let pair = native_pty_system().openpty(PtySize {
        rows: 30, cols: 100, pixel_width: 0, pixel_height: 0,
    }).map_err(failed)?;
    let mut reader = pair.master.try_clone_reader().map_err(failed)?;
    let mut writer = pair.master.take_writer().map_err(failed)?;
    if task.is_cancelled() { return Err(CepError::cancelled()); }
    let mut child = pair.slave.spawn_command(shell(process)).map_err(failed)?;
    drop(pair.slave);
    #[cfg(windows)]
    let job = child.as_raw_handle().and_then(cluaiz_agents::job::Job::of_command);
    let (tx, rx) = mpsc::sync_channel::<String>(32);
    let mut keyboard = Some(Keyboard::attach(task.id(), tx.clone()));
    thread::spawn(move || {
        while let Ok(data) = rx.recv() {
            if writer.write_all(data.as_bytes()).and_then(|_| writer.flush()).is_err() { break; }
        }
    });
    let (out, chunks) = mpsc::sync_channel(64);
    thread::spawn(move || {
        let mut buf = [0; 4096];
        loop {
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => if out.send(buf[..n].to_vec()).is_err() { break },
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
    });
    task.event(json!({"interactive":true}));
    let start = Instant::now();
    let mut tail = Vec::new();
    let mut exited = None;
    let mut closed = false;
    loop {
        if exited.is_none() {
            if let Some(status) = child.try_wait().map_err(failed)? {
                drop(keyboard.take());
                exited = Some((status.exit_code(), Instant::now()));
            } else if task.is_cancelled() || start.elapsed() >= Duration::from_millis(super::super::super::TASK_TTL_MS - 10_000) {
                #[cfg(windows)]
                if let Some(group) = &job { group.end(); }
                #[cfg(unix)]
                if let Some(id) = child.process_id() {
                    unsafe { libc::kill(-(id as i32), libc::SIGKILL); }
                }
                let _ = child.kill();
                child.wait().map_err(failed)?;
                return Err(if task.is_cancelled() { CepError::cancelled() } else { CepError::timeout("Terminal task lifetime reached") });
            }
        }
        if let Some((code, at)) = exited {
            if closed || at.elapsed() > Duration::from_secs(2) {
                if !tail.is_empty() { task.event(json!({"interactive":keyboard.is_some(),"output":String::from_utf8_lossy(&tail)})); }
                return Ok(json!({"exit_code":code,"stdout":"","stderr":""}));
            }
        }
        if closed { thread::sleep(Duration::from_millis(30)); continue; }
        match chunks.recv_timeout(Duration::from_millis(30)) {
            Ok(chunk) => {
                tail.extend(chunk);
                // A detached ConPTY may ask for the cursor before printing its first prompt.
                while let Some(i) = tail.windows(4).position(|part| part == b"\x1b[6n") {
                    tail.drain(i..i+4);
                    let _ = tx.try_send("\x1b[1;1R".into());
                }
                let n = match std::str::from_utf8(&tail) {
                    Err(e) if e.error_len().is_none() => e.valid_up_to(),
                    _ => tail.len(),
                };
                if n > 0 {
                    task.event(json!({"interactive":keyboard.is_some(),"output":String::from_utf8_lossy(&tail[..n])}));
                    tail.drain(..n);
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => closed = true,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::expand;

    #[test]
    fn variables_go_in_as_on_the_command_line_of_cmd() {
        let value = |name: &str| (name == "WHO").then(|| "50% \"me\"".to_string());
        assert_eq!(expand("echo %WHO% && call echo %answer%", value), "echo 50% \"me\" && call echo %answer%");
        assert_eq!(expand("100% of %WHO%", value), "100% of 50% \"me\"");
        assert_eq!(expand("%% é %", value), "%% é %");
    }
}
