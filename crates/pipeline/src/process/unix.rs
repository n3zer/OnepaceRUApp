use std::io;
use tokio::process::{Child, Command};

pub(super) struct ProcessTree(Option<libc::pid_t>);

impl ProcessTree {
    pub fn prepare(command: &mut Command) -> io::Result<Self> {
        command.process_group(0);
        Ok(Self(None))
    }

    pub fn attach(&mut self, child: &Child) -> io::Result<()> {
        self.0 = child
            .id()
            .and_then(|id| libc::pid_t::try_from(id).ok())
            .filter(|id| *id > 0);
        self.0
            .map(|_| ())
            .ok_or_else(|| io::Error::other("child has no process group ID"))
    }

    pub fn terminate(&mut self) -> io::Result<()> {
        let Some(group) = self.0 else {
            return Ok(());
        };
        // SAFETY: a negative ID targets the isolated group created before exec.
        if unsafe { libc::kill(-group, libc::SIGKILL) } != 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(libc::ESRCH) {
                return Err(error);
            }
        }
        self.exited();
        Ok(())
    }

    pub fn exited(&mut self) {
        self.0 = None;
    }
}

impl Drop for ProcessTree {
    fn drop(&mut self) {
        let _ = self.terminate();
    }
}
