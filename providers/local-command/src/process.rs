use std::{io, process::ExitStatus};

use tokio::process::{Child, Command};

pub(super) struct LocalProcess(Child);

impl LocalProcess {
    pub(super) fn spawn(command: &mut Command) -> io::Result<Self> {
        #[cfg(unix)]
        command.process_group(0);
        command.kill_on_drop(true).spawn().map(Self)
    }

    pub(super) async fn wait(&mut self) -> io::Result<ExitStatus> {
        self.0.wait().await
    }
}

#[cfg(unix)]
impl Drop for LocalProcess {
    fn drop(&mut self) {
        use rustix::process::{Pid, Signal, kill_process_group};

        // A completed child has no ID. An active group also contains its speech tools.
        if let Some(group) = self.0.id().and_then(|id| Pid::from_raw(id as i32)) {
            let _ = kill_process_group(group, Signal::KILL);
        }
    }
}
