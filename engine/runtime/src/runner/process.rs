//! Starting a model process, and what makes it end with the server: on Windows a job object, on Linux a
//! signal at the death of the parent, and everywhere the end of the pipe it reads (`child::run`).

use std::fs::File;
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Process id of the server, for the check in `end_with_parent`
const PARENT: &str = "CLUAIZ_RUNNER_PARENT";

pub(crate) struct Process {
    child: Mutex<Child>,
    #[cfg(windows)]
    _job: Option<job::Job>,
}

impl Process {
    /// Starts `program runner` with a pipe to and from it. On Linux the process also ends when the thread
    /// that started it ends, so the caller must be a thread that lives as long as the process.
    pub(crate) fn start(program: &Path) -> std::io::Result<(Self, ChildStdout, ChildStdin)> {
        let mut command = Command::new(program);
        command.arg("runner").env(PARENT, std::process::id().to_string()).stdin(Stdio::piped()).stdout(Stdio::piped());
        // Its own group: Ctrl+C in the terminal reaches the server, which ends the process after the
        // running answers
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000); // CREATE_NO_WINDOW
        let mut child = command.spawn()?;
        let pipes = child.stdout.take().zip(child.stdin.take());
        let process = Self {
            #[cfg(windows)]
            _job: job::Job::of(&child),
            child: Mutex::new(child),
        };
        let (output, input) = pipes.ok_or_else(|| std::io::Error::other("no pipe to the model process"))?;
        Ok((process, output, input))
    }

    pub(crate) fn kill(&self) {
        let _ = self.child.lock().unwrap_or_else(|e| e.into_inner()).kill();
    }

    /// How it ended; killed when it has not ended after `patience`
    pub(crate) fn wait(&self, patience: Duration) -> Option<ExitStatus> {
        let started = Instant::now();
        loop {
            let mut child = self.child.lock().unwrap_or_else(|e| e.into_inner());
            match child.try_wait() {
                Ok(Some(status)) => return Some(status),
                Ok(None) if started.elapsed() < patience => {}
                Ok(None) => {
                    let _ = child.kill();
                    return child.wait().ok();
                }
                Err(_) => return None,
            }
            drop(child);
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

/// In the model process: asks the system to end it with the server
pub(super) fn end_with_parent() {
    #[cfg(target_os = "linux")]
    {
        // SAFETY: plain system calls
        let parent = unsafe {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL as libc::c_ulong, 0, 0, 0);
            libc::getppid()
        };
        // The server ended before the line above
        if std::env::var(PARENT).is_ok_and(|pid| pid != parent.to_string()) {
            end_now(1);
        }
    }
}

/// Ends this process at once. Exit handlers do not run: native libraries free their devices there, which
/// can hang while another thread still computes.
pub(super) fn end_now(code: i32) -> ! {
    // SAFETY: neither call returns
    #[cfg(unix)]
    unsafe {
        libc::_exit(code)
    }
    #[cfg(not(unix))]
    {
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
            TerminateProcess(GetCurrentProcess(), code as u32);
        }
        std::process::exit(code)
    }
}

/// The pipes of this process, for the messages only. Everything printed from now on (llama.cpp, CUDA, a stray
/// `printf`) goes to the standard error output, so a print can never break a message, and nobody else finds the
/// input: on Windows a library that looks at it while a read waits there hangs until the next message.
pub(super) fn take_pipes() -> std::io::Result<(File, File)> {
    #[cfg(unix)]
    {
        use std::os::fd::{AsRawFd, FromRawFd};
        let nothing = File::open("/dev/null")?;
        // SAFETY: each new descriptor is owned by one returned file; they are not passed on to programs
        // started later
        unsafe {
            let (input, output) = (libc::fcntl(0, libc::F_DUPFD_CLOEXEC, 3), libc::fcntl(1, libc::F_DUPFD_CLOEXEC, 3));
            if input < 0 || output < 0 || libc::dup2(nothing.as_raw_fd(), 0) < 0 || libc::dup2(2, 1) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok((File::from_raw_fd(input), File::from_raw_fd(output)))
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::FromRawHandle;
        use windows_sys::Win32::Foundation::{DuplicateHandle, DUPLICATE_SAME_ACCESS, HANDLE};
        use windows_sys::Win32::System::Console::{GetStdHandle, SetStdHandle, STD_ERROR_HANDLE, STD_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE};
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        let own = |which: STD_HANDLE| {
            let mut handle = std::ptr::null_mut();
            // SAFETY: the duplicate is owned by the returned file only and not inherited
            unsafe {
                let this = GetCurrentProcess();
                match DuplicateHandle(this, GetStdHandle(which), this, &mut handle, 0, 0, DUPLICATE_SAME_ACCESS) {
                    0 => Err(std::io::Error::last_os_error()),
                    _ => Ok(File::from_raw_handle(handle)),
                }
            }
        };
        let (input, output) = (own(STD_INPUT_HANDLE)?, own(STD_OUTPUT_HANDLE)?);
        // SAFETY: `dup2` redirects the C runtime (the native libraries) and closes its copy of the pipe,
        // `SetStdHandle` redirects Rust and Win32. The descriptor of NUL stays open.
        unsafe {
            let nothing = libc::open(c"NUL".as_ptr(), libc::O_RDWR);
            let no_errors = libc::get_osfhandle(2) < 0;
            let redirected = nothing >= 0
                && libc::dup2(nothing, 0) >= 0
                && (!no_errors || libc::dup2(nothing, 2) >= 0)
                && libc::dup2(2, 1) >= 0
                && [(0, STD_INPUT_HANDLE), (1, STD_OUTPUT_HANDLE), (2, STD_ERROR_HANDLE)]
                    .into_iter()
                    .all(|(descriptor, which)| SetStdHandle(which, libc::get_osfhandle(descriptor) as HANDLE) != 0);
            if !redirected {
                return Err(std::io::Error::last_os_error());
            }
        }
        Ok((input, output))
    }
}

/// A crash ends this process at once: Windows shows no dialog and collects no report, which would hold the
/// dead process, its memory and its client for that time. The server says what happened.
pub(super) fn crash_quietly() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Diagnostics::Debug::{SetErrorMode, SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX};
        extern "C" {
            fn _set_abort_behavior(flags: u32, mask: u32) -> u32;
        }
        const WRITE_ABORT_MSG: u32 = 1;
        const CALL_REPORTFAULT: u32 = 2;
        // SAFETY: plain calls that change flags of this process
        unsafe {
            SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
            _set_abort_behavior(0, WRITE_ABORT_MSG | CALL_REPORTFAULT);
        }
    }
}

/// A job object ends the process when the server's handle to it closes, however the server ends
#[cfg(windows)]
mod job {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };

    pub(super) struct Job(HANDLE);
    // SAFETY: a job handle may be used and closed from any thread
    unsafe impl Send for Job {}
    unsafe impl Sync for Job {}

    impl Job {
        /// `None` when Windows refuses; the end of the pipe then still ends the process
        pub(super) fn of(child: &std::process::Child) -> Option<Self> {
            use std::os::windows::io::AsRawHandle;
            // SAFETY: Win32 calls on a handle this function owns and on the child's live handle
            unsafe {
                let job = Job(CreateJobObjectW(std::ptr::null(), std::ptr::null()));
                if job.0.is_null() {
                    return None;
                }
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let size = std::mem::size_of_val(&info) as u32;
                let ok = SetInformationJobObject(job.0, JobObjectExtendedLimitInformation, &info as *const _ as *const _, size) != 0
                    && AssignProcessToJobObject(job.0, child.as_raw_handle() as HANDLE) != 0;
                ok.then_some(job)
            }
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: closed once, here
                unsafe { CloseHandle(self.0) };
            }
        }
    }
}
