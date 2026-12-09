//! Owns a Windows child process tree until its owning session closes.
//!
//! The job is configured before assigning the process. Releasing the job
//! handle then handles descendants as well as the initial child.

use std::{
    io, mem,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle},
    ptr,
};

use portable_pty::Child;
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject,
};

pub(crate) struct Job {
    _handle: OwnedHandle,
}

impl Job {
    /// Attaches a pseudoterminal child to a kill-on-close job.
    ///
    /// # Errors
    ///
    /// Returns an error if the child has no process handle or the job cannot
    /// be configured or assigned.
    pub(super) fn attach(child: &dyn Child) -> io::Result<Self> {
        let process = child
            .as_raw_handle()
            .ok_or_else(|| io::Error::other("Missing pseudoterminal process handle"))?;
        Self::attach_handle(process)
    }

    /// Assigns a live process to a job that is killed when its handle closes.
    ///
    /// # Errors
    ///
    /// Returns the Windows error if the job cannot be created or assigned.
    pub(crate) fn attach_handle(process: RawHandle) -> io::Result<Self> {
        // SAFETY: Null attributes use the default security descriptor. A null
        // name creates a private job instead of opening an existing one.
        let raw = unsafe { CreateJobObjectW(ptr::null(), ptr::null()) };
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `raw` is a new, valid handle that has no other owner.
        let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: The buffer matches the requested information class and stays
        // alive for the call. Both handles remain owned throughout assignment.
        unsafe {
            if SetInformationJobObject(
                handle.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                mem::size_of_val(&limits) as u32,
            ) == 0
                || AssignProcessToJobObject(handle.as_raw_handle(), process) == 0
            {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(Self { _handle: handle })
    }
}
