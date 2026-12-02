//! OS job-object guard ensuring the inference sidecar dies if the host process exits or crashes.

use std::process::Child;

/// RAII wrapper around a Win32 Job Object configured with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`.
#[derive(Debug)]
pub struct JobObject {
    #[cfg(windows)]
    handle: windows::Win32::Foundation::HANDLE,
}

#[cfg(windows)]
unsafe impl Send for JobObject {}

#[cfg(windows)]
unsafe impl Sync for JobObject {}

impl JobObject {
    /// Creates a new Job Object that kills all assigned processes when its last handle closes.
    #[cfg(windows)]
    pub fn new_kill_on_close() -> std::io::Result<Self> {
        use std::ffi::c_void;
        use std::mem::size_of;
        use windows::core::PCWSTR;
        use windows::Win32::System::JobObjects::{
            CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        };

        // SAFETY: Creating an unnamed Job Object and configuring its extended limit info with a stack-allocated struct.
        unsafe {
            let handle = CreateJobObjectW(None, PCWSTR::null()).map_err(std::io::Error::from)?;
            let job = Self { handle };

            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;

            SetInformationJobObject(
                job.handle,
                JobObjectExtendedLimitInformation,
                (&raw const info).cast::<c_void>(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
            .map_err(std::io::Error::from)?;

            Ok(job)
        }
    }

    /// Creates a no-op Job Object placeholder on non-Windows platforms.
    #[cfg(not(windows))]
    pub fn new_kill_on_close() -> std::io::Result<Self> {
        Ok(Self {})
    }

    /// Assigns `child` to this Job Object so it is terminated when the job handle closes.
    #[cfg(windows)]
    pub fn assign_child(&self, child: &Child) -> std::io::Result<()> {
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::JobObjects::AssignProcessToJobObject;

        let proc_handle = HANDLE(child.as_raw_handle());
        // SAFETY: `self.handle` is a valid Job Object and `proc_handle` is borrowed from a live `Child`.
        unsafe { AssignProcessToJobObject(self.handle, proc_handle).map_err(std::io::Error::from) }
    }

    /// No-op on non-Windows platforms.
    #[cfg(not(windows))]
    pub fn assign_child(&self, _child: &Child) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(windows)]
impl Drop for JobObject {
    fn drop(&mut self) {
        if !self.handle.is_invalid() {
            // SAFETY: `self.handle` is an owned Win32 Job Object handle created by `CreateJobObjectW`.
            unsafe {
                let _ = windows::Win32::Foundation::CloseHandle(self.handle);
            }
        }
    }
}
