//! Waiting that ends when the chat is stopped (`chat.cancel`, a call that is interrupted, `work.cancel`): for
//! the user's answer to an approval, and for a tool.

use cluaiz_agents::{execution::until_stopped, CancelHandle, ToolsEngine};
use std::{
    future::Future,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

const LOOK: Duration = Duration::from_millis(50);

/// Returns when the chat is stopped
pub async fn stopped(flag: &AtomicBool) {
    while !flag.load(Ordering::Acquire) {
        tokio::time::sleep(LOOK).await;
    }
}

/// Ends the programs of a call when nobody waits for it any more
struct EndsPrograms(CancelHandle);
impl Drop for EndsPrograms {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

/// The result of `call`, None when the chat is stopped first. `call` has a task of its own: at a stop a program
/// that it started (a command, a skill's script) is ended with all its children. Anything else, such as a
/// request to an MCP server, a plugin or a write to a database, cannot be broken off without leaving half of it
/// behind. It goes on, and its result goes nowhere.
pub async fn run<T: Send + 'static>(flag: &AtomicBool, call: impl Future<Output = T> + Send + 'static) -> Option<T> {
    let (handle, stop) = CancelHandle::new();
    let _programs = EndsPrograms(handle);
    let task = tokio::spawn(ToolsEngine::in_project(ToolsEngine::current_project(), until_stopped(stop, call)));
    tokio::select! {
        ended = task => match ended {
            Ok(result) => Some(result),
            Err(error) => std::panic::resume_unwind(error.into_panic()),
        },
        _ = stopped(flag) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cluaiz_agents::{SandboxTerminalRunner, SecurityMode};
    use std::{sync::Arc, time::Instant};

    async fn stop_after(ms: u64) -> Arc<AtomicBool> {
        let flag = Arc::new(AtomicBool::new(false));
        let later = flag.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(ms)).await;
            later.store(true, Ordering::Release);
        });
        flag
    }

    #[tokio::test]
    async fn a_stop_ends_the_program_of_a_call_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let (cwd, late) = (dir.path().to_path_buf(), dir.path().join("late.txt"));
        // The shell starts a second one, which would write the file
        #[cfg(windows)]
        let command = "powershell -NoProfile -Command \"Start-Sleep 4; Set-Content late.txt x\"; Get-Date";
        #[cfg(not(windows))]
        let command = "sh -c 'sleep 4; echo x > late.txt'; date";
        let flag = stop_after(1000).await;
        let began = Instant::now();
        let ended = run(&flag, async move { SandboxTerminalRunner::execute(command, &cwd, SecurityMode::AlwaysAllow, None).await }).await;
        assert!(ended.is_none() && began.elapsed() < Duration::from_secs(3), "{:?}", began.elapsed());
        tokio::time::sleep(Duration::from_secs(5)).await;
        assert!(!late.exists(), "what the command started went on");
    }

    #[tokio::test]
    async fn other_work_goes_on_and_a_call_nobody_stops_gives_its_result() {
        let done = Arc::new(AtomicBool::new(false));
        let at_end = done.clone();
        let work = async move {
            tokio::time::sleep(Duration::from_millis(600)).await;
            at_end.store(true, Ordering::Release);
        };
        assert!(run(&*stop_after(100).await, work).await.is_none());
        assert!(!done.load(Ordering::Acquire), "the wait ended before the work");
        tokio::time::sleep(Duration::from_millis(900)).await;
        assert!(done.load(Ordering::Acquire), "the work was broken off");
        assert_eq!(run(&AtomicBool::new(false), async { 7 }).await, Some(7));
    }
}
