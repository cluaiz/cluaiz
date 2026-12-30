//! On Windows: a stop ends every process of a command and none of another one. The processes are PowerShell
//! scripts that write their id to a file and run until the file `go` is there.

use super::{CancelHandle, SandboxTerminalRunner, SecurityMode};
use std::{
    path::Path,
    time::{Duration, Instant},
};

const PROCESS: &str = r#"param($Name, $Starts, [switch]$Leaves)
$here = $PSScriptRoot
[IO.File]::WriteAllText("$here\$Name.new", "$PID"); Move-Item "$here\$Name.new" "$here\$Name.pid"
if ($Starts) {
    $info = [Diagnostics.ProcessStartInfo]::new('powershell.exe', "-NoProfile -ExecutionPolicy Bypass -File `"$PSCommandPath`" -Name $Starts")
    $info.UseShellExecute = $false; $info.CreateNoWindow = $true
    [void][Diagnostics.Process]::Start($info)
    while (-not (Test-Path "$here\$Starts.pid")) { Start-Sleep -Milliseconds 50 }
}
if (-not $Leaves) { while (-not (Test-Path "$here\go")) { Start-Sleep -Milliseconds 100 } }
"#;

fn call(dir: &Path, arguments: &str) -> String {
    format!("powershell -NoProfile -ExecutionPolicy Bypass -File {} {arguments}", dir.join("process.ps1").display())
}

fn alive(id: &str) -> bool {
    let list = std::process::Command::new("tasklist.exe").args(["/FI", &format!("PID eq {id}"), "/FO", "CSV", "/NH"]).output().unwrap();
    String::from_utf8_lossy(&list.stdout).contains(&format!("\"{id}\""))
}

/// The process ids behind these names, when all have started
async fn started(dir: &Path, names: &[&str]) -> Vec<String> {
    let began = Instant::now();
    loop {
        let ids: Vec<String> = names.iter().filter_map(|name| std::fs::read_to_string(dir.join(format!("{name}.pid"))).ok()).collect();
        if ids.len() == names.len() {
            return ids;
        }
        assert!(began.elapsed() < Duration::from_secs(60), "{names:?} did not start");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// The names of those that do not end by themselves in time. They are ended here: they hold the output pipe of
/// their command, and the test could not return before they are gone
async fn ended_by_force(names: &[&'static str], ids: &[String]) -> Vec<&'static str> {
    let began = Instant::now();
    while ids.iter().any(|id| alive(id)) && began.elapsed() < Duration::from_secs(30) {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let late: Vec<_> = names.iter().zip(ids).filter(|(_, id)| alive(id)).collect();
    for (_, id) in &late {
        let only = [format!("PID eq {id}"), "IMAGENAME eq powershell.exe".to_owned()];
        let _ = std::process::Command::new("taskkill.exe").args(["/F", "/FI", &only[0], "/FI", &only[1]]).output();
    }
    late.into_iter().map(|(name, _)| *name).collect()
}

/// Lets every process end, also when a check fails. They hold the output pipes of their commands: the test would
/// wait for them for ever and never say which check failed
struct Go<'a>(&'a Path);

impl Drop for Go<'_> {
    fn drop(&mut self) {
        let _ = std::fs::write(self.0.join("go"), "");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stop_ends_every_process_of_its_command_and_no_other() {
    let dir = std::env::temp_dir().join(format!("cluaiz-stop-tree-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("process.ps1"), PROCESS).unwrap();
    let go = Go(&dir);
    let run = |command: String, stop| {
        let dir = dir.clone();
        tokio::spawn(async move { SandboxTerminalRunner::execute(&command, &dir, SecurityMode::AlwaysAllow, stop).await.unwrap() })
    };
    // Two that nobody stops: a program that a finished command left running, and a command that still runs
    let left = run(call(&dir, "-Name leaver -Starts left -Leaves"), None).await.unwrap();
    assert_eq!(left.exit_code, 0, "{left:?}");
    let goes_on = run(format!("{}; 'the end'", call(&dir, "-Name other -Starts other-child")), None);
    let other_names = ["left", "other", "other-child"];
    let others = started(&dir, &other_names).await;

    let mut survived = Vec::new();
    for (what, command, names) in [
        ("cmd", format!("cmd /c {}", call(&dir, "-Name c1 -Starts c2")), ["c1", "c2"]),
        ("PowerShell", call(&dir, "-Name p1 -Starts p2"), ["p1", "p2"]),
        // The middle process is gone, so no parent leads from the command to the last one
        ("a parent that ended", format!("{}; Start-Sleep 60", call(&dir, "-Name o1 -Starts o2 -Leaves")), ["o2", "o2"]),
    ] {
        let (handle, stop) = CancelHandle::new();
        let running = run(command, Some(stop));
        let ids = started(&dir, &names).await;
        // Without a window it does not obey a polite close
        let polite = std::process::Command::new("taskkill.exe").args(["/PID", &ids[1]]).output().unwrap();
        assert!(!polite.status.success() && alive(&ids[1]), "{what}: {polite:?}");
        let began = Instant::now();
        handle.cancel();
        let result = running.await.unwrap();
        let took = began.elapsed();
        tokio::time::sleep(Duration::from_millis(500)).await;
        let left: Vec<_> = names.iter().zip(&ids).filter(|(_, id)| alive(id)).map(|(name, _)| *name).collect();
        println!("{what}: stopped {} after {took:?}, still there: {left:?}", result.cancelled);
        if !result.cancelled || took > Duration::from_secs(3) || !left.is_empty() {
            survived.push((what, took, left));
        }
    }
    let untouched = others.iter().all(|id| alive(id));
    drop(go);
    let ended = goes_on.await.unwrap();
    // Each looks for `go` from time to time, so the folder stays until all have seen it
    let late = ended_by_force(&other_names, &others).await;
    let _ = std::fs::remove_dir_all(&dir);
    assert!(survived.is_empty(), "{survived:?}");
    assert!(untouched, "a stop reached another command");
    assert!(ended.exit_code == 0 && !ended.cancelled && ended.stdout.contains("the end"), "{ended:?}");
    assert!(late.is_empty(), "{late:?} went on after `go`");
}
