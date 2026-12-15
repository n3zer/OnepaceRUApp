use std::{
    io,
    mem::{size_of, zeroed},
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr,
};

use tokio::process::{Child, Command};
use windows_sys::Win32::{
    Foundation::{HANDLE, INVALID_HANDLE_VALUE},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
        },
        JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject, TerminateJobObject,
        },
        Threading::{
            CREATE_NO_WINDOW, CREATE_SUSPENDED, OpenThread, ResumeThread, THREAD_SUSPEND_RESUME,
        },
    },
};

pub(super) struct ProcessTree(OwnedHandle);

impl ProcessTree {
    pub fn prepare(command: &mut Command) -> io::Result<Self> {
        command.creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW);
        // SAFETY: null arguments create an unnamed, non-inheritable job handle.
        let job = owned(unsafe { CreateJobObjectW(ptr::null(), ptr::null()) })?;
        // SAFETY: this Windows C struct supports zero initialization.
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { zeroed() };
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: the handle and limits remain valid throughout the call.
        check(unsafe {
            SetInformationJobObject(
                job.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        })?;
        Ok(Self(job))
    }

    pub fn attach(&mut self, child: &Child) -> io::Result<()> {
        let handle = child
            .raw_handle()
            .ok_or_else(|| io::Error::other("child has no process handle"))?;
        let pid = child
            .id()
            .ok_or_else(|| io::Error::other("child has no process ID"))?;
        // SAFETY: the child is suspended and both handles remain open.
        check(unsafe { AssignProcessToJobObject(self.0.as_raw_handle(), handle) })?;
        resume_primary_thread(pid)
    }

    pub fn terminate(&mut self) -> io::Result<()> {
        // SAFETY: the handle owns the job assigned to this command only.
        check(unsafe { TerminateJobObject(self.0.as_raw_handle(), 1) })
    }

    pub fn exited(&mut self) {
        // Dropping the handle also stops any lingering descendants.
    }
}

fn resume_primary_thread(pid: u32) -> io::Result<()> {
    // SAFETY: these APIs fill a correctly sized THREADENTRY32. Before resuming
    // the suspended process, its primary thread is the only thread it owns.
    unsafe {
        let snapshot = owned(CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0))?;
        let mut entry: THREADENTRY32 = zeroed();
        entry.dwSize = size_of::<THREADENTRY32>() as u32;
        check(Thread32First(snapshot.as_raw_handle(), &mut entry))?;
        loop {
            if entry.th32OwnerProcessID == pid {
                let thread = owned(OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID))?;
                return match ResumeThread(thread.as_raw_handle()) {
                    1 => Ok(()),
                    u32::MAX => Err(io::Error::last_os_error()),
                    _ => Err(io::Error::other("unexpected child thread suspend count")),
                };
            }
            entry.dwSize = size_of::<THREADENTRY32>() as u32;
            check(Thread32Next(snapshot.as_raw_handle(), &mut entry))?;
        }
    }
}

fn owned(handle: HANDLE) -> io::Result<OwnedHandle> {
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a valid handle returned by Windows is transferred exactly once.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
}

fn check(ok: i32) -> io::Result<()> {
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}
