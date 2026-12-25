//! A Windows job object: a process and all it starts, also when one between them has ended. Ending only the first
//! leaves the others running, with handles they inherited from the Engine, such as its listening port.

#[cfg(windows)]
mod windows {
    use std::os::windows::io::{AsRawHandle, RawHandle};
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject, TerminateJobObject,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_BREAKAWAY_OK, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };

    pub struct Job(HANDLE);
    // SAFETY: a job handle may be used and closed from any thread
    unsafe impl Send for Job {}
    unsafe impl Sync for Job {}

    impl Job {
        /// For a server (`npx.cmd`, `uvx` only launch it): the job also ends when the Engine exits in any way,
        /// since its handle to the job then closes. `None` if Windows refuses (the server then runs as before)
        pub fn of(child: &std::process::Child) -> Option<Self> {
            Self::with(child.as_raw_handle(), JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE)
        }

        /// For a command: only [`Job::end`] ends it. What a finished command left running goes on
        pub fn of_command(process: RawHandle) -> Option<Self> {
            Self::with(process, 0)
        }

        fn with(process: RawHandle, limits: u32) -> Option<Self> {
            // SAFETY: plain Win32 calls on a handle this function owns and on the child's live handle
            unsafe {
                let job = Job(CreateJobObjectW(std::ptr::null(), std::ptr::null()));
                if job.0.is_null() {
                    return None;
                }
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                // A process that asks to leave the job may: it chose to outlive its parent
                info.BasicLimitInformation.LimitFlags = limits | JOB_OBJECT_LIMIT_BREAKAWAY_OK;
                let size = std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32;
                if SetInformationJobObject(job.0, JobObjectExtendedLimitInformation, &info as *const _ as *const _, size) == 0 {
                    return None;
                }
                if AssignProcessToJobObject(job.0, process as HANDLE) == 0 {
                    return None;
                }
                Some(job)
            }
        }

        /// Ends every process in the job
        pub fn end(&self) -> bool {
            // SAFETY: the handle is open until drop
            unsafe { TerminateJobObject(self.0, 1) != 0 }
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            // SAFETY: closed once, here; with KILL_ON_JOB_CLOSE this also ends what is left in it
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}
#[cfg(windows)]
pub use windows::Job;

#[cfg(not(windows))]
pub struct Job;
#[cfg(not(windows))]
impl Job {
    pub fn of(_child: &std::process::Child) -> Option<Self> {
        None
    }
    pub fn end(&self) -> bool {
        false
    }
}
