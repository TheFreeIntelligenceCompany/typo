#![cfg(windows)]
#![deny(unsafe_op_in_unsafe_fn)]

use std::{
    io,
    mem::size_of,
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    process::{Child, Command},
    ptr::null,
};
use windows_sys::Win32::{
    Foundation::INVALID_HANDLE_VALUE,
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
        },
        JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_BREAKAWAY_OK,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject, TerminateJobObject,
        },
        Threading::{
            CREATE_SUSPENDED, GetProcessIdOfThread, OpenThread, ResumeThread,
            THREAD_QUERY_LIMITED_INFORMATION, THREAD_SUSPEND_RESUME,
        },
    },
};

/// A job retains the shell tree for cancellation even after the root exits.
/// Closing this handle on ordinary completion leaves background jobs running.
pub struct Job(OwnedHandle);

impl Job {
    pub fn terminate(&self) -> io::Result<()> {
        // SAFETY: The owned job handle is valid for the duration of the call.
        if unsafe { TerminateJobObject(self.0.as_raw_handle(), 1) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

/// Start a shell with no custom creation flags. Attach the suspended process
/// before it can spawn descendants. Restricted jobs may deny nesting.
pub fn spawn(mut command: Command) -> io::Result<(Child, Option<Job>)> {
    // SAFETY: Null parameters request an unnamed job with default security.
    let job = unsafe { CreateJobObjectW(null(), null()) };
    if job.is_null() {
        return command.spawn().map(|child| (child, None));
    }
    // SAFETY: CreateJobObjectW returned a new owned handle.
    let job = Job(unsafe { OwnedHandle::from_raw_handle(job) });
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_BREAKAWAY_OK;
    // SAFETY: The open job handle and pointer to the matching limits structure
    // are valid for the duration of this call.
    if unsafe {
        SetInformationJobObject(
            job.0.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    } == 0
    {
        return command.spawn().map(|child| (child, None));
    }
    let mut child = command.creation_flags(CREATE_SUSPENDED).spawn()?;
    // SAFETY: Both handles are owned and stay open throughout the call.
    let assigned =
        unsafe { AssignProcessToJobObject(job.0.as_raw_handle(), child.as_raw_handle()) };
    if let Err(error) = resume_initial_thread(&child) {
        if child.kill().is_err() && child.try_wait()?.is_none() {
            return Err(error);
        }
        child.wait()?;
        return command.creation_flags(0).spawn().map(|child| (child, None));
    }
    Ok((child, (assigned != 0).then_some(job)))
}

fn resume_initial_thread(child: &Child) -> io::Result<()> {
    // SAFETY: TH32CS_SNAPTHREAD takes a system-wide snapshot and ignores the process ID.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: The API returned a new snapshot handle with ownership transferred to us.
    let snapshot = unsafe { OwnedHandle::from_raw_handle(snapshot) };
    let mut entry = THREADENTRY32 {
        dwSize: size_of::<THREADENTRY32>() as u32,
        ..Default::default()
    };
    // SAFETY: The snapshot is open and entry is writable with the advertised size.
    let mut found = unsafe { Thread32First(snapshot.as_raw_handle(), &mut entry) };
    while found != 0 {
        if entry.th32OwnerProcessID == child.id() {
            // SAFETY: Opening by ID yields either a new handle or a null pointer.
            let thread = unsafe {
                OpenThread(
                    THREAD_QUERY_LIMITED_INFORMATION | THREAD_SUSPEND_RESUME,
                    0,
                    entry.th32ThreadID,
                )
            };
            if thread.is_null() {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: OpenThread returned a handle owned by the caller.
            let thread = unsafe { OwnedHandle::from_raw_handle(thread) };
            // SAFETY: The thread handle remains open. Recheck ownership before
            // resuming it in case the original thread exited after the snapshot.
            if unsafe { GetProcessIdOfThread(thread.as_raw_handle()) } != child.id() {
                return Err(io::Error::other("Suspended shell thread exited"));
            }
            // SAFETY: This is the thread of the suspended child created above.
            if unsafe { ResumeThread(thread.as_raw_handle()) } == u32::MAX {
                return Err(io::Error::last_os_error());
            }
            return Ok(());
        }
        entry.dwSize = size_of::<THREADENTRY32>() as u32;
        // SAFETY: The snapshot and writable entry remain valid between iterations.
        found = unsafe { Thread32Next(snapshot.as_raw_handle(), &mut entry) };
    }
    Err(io::Error::last_os_error())
}
