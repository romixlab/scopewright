//! A program and all it started, ended together.

#[cfg(windows)]
use eventfull_module_host::{Contained as Child, ContainedJob};
use std::io;
use std::process::ExitStatus;
#[cfg(unix)]
use std::process::{Child, Command};
use std::sync::{Mutex, PoisonError};

/// The process of a program with those it started. On Unix they are a process group, on Windows a job.
#[derive(Debug)]
pub(crate) struct Group {
    /// Its number, until the program was waited for: the system may give it to another one then.
    #[cfg(unix)]
    leader: Mutex<Option<rustix::process::Pid>>,
    /// The job that holds the memory limit; closing it ends all in it.
    #[cfg(windows)]
    job: Mutex<Option<ContainedJob>>,
}

/// Gives `command` a group of its own, which nothing that ends this process's own group reaches.
#[cfg(unix)]
pub(crate) fn apart(command: &mut Command) {
    use std::os::unix::process::CommandExt as _;
    command.process_group(0);
}

impl Group {
    #[cfg(unix)]
    pub(crate) fn of(child: &Child) -> Self {
        Self {
            leader: Mutex::new(Some(rustix::process::Pid::from_child(child))),
        }
    }

    #[cfg(windows)]
    pub(crate) fn of(job: ContainedJob) -> Self {
        Self { job: Mutex::new(Some(job)) }
    }

    /// Whether the program has ended. It is not waited for here, so its number stays its own.
    #[cfg(unix)]
    pub(crate) fn has_ended(&self, _child: &mut Child) -> bool {
        self.is_over()
    }

    /// [Self::has_ended], for whoever has no hold of the program.
    #[cfg(unix)]
    pub(crate) fn is_over(&self) -> bool {
        use rustix::process::{WaitId, WaitIdOptions, waitid};
        let leader = self.leader.lock().unwrap_or_else(PoisonError::into_inner);
        let look = WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
        leader.is_none_or(|leader| !matches!(waitid(WaitId::Pid(leader), look), Ok(None)))
    }

    /// Whether the program has ended.
    #[cfg(windows)]
    #[expect(clippy::unused_self, reason = "Unix alone needs it")]
    pub(crate) fn has_ended(&self, child: &mut Child) -> bool {
        !matches!(child.try_wait(), Ok(None))
    }

    /// Waits until the program has ended, and leaves its number its own. Only the one who holds the program may wait: nobody
    /// else gives the number back.
    #[cfg(unix)]
    pub(crate) fn wait(&self, _child: &mut Child) {
        use rustix::process::{WaitId, WaitIdOptions, waitid};
        // not held while it waits, or nobody could end the program
        let leader = *self.leader.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(leader) = leader {
            let look = WaitIdOptions::EXITED | WaitIdOptions::NOWAIT;
            // an error says that there is nothing to wait for
            rustix::io::retry_on_intr(|| waitid(WaitId::Pid(leader), look)).ok();
        }
    }

    /// Waits until the program has ended.
    #[cfg(windows)]
    #[expect(clippy::unused_self, reason = "Unix alone needs it")]
    pub(crate) fn wait(&self, child: &mut Child) {
        // an error says that there is nothing to wait for
        child.wait().ok();
    }

    /// Ends all of the group and waits for its program, `child`. One that had ended keeps its own status.
    pub(crate) fn end(&self, child: &mut Child) -> io::Result<ExitStatus> {
        #[cfg(unix)]
        {
            let mut leader = self.leader.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(leader) = leader.take() {
                // nobody is left in it, or all are ended
                rustix::process::kill_process_group(leader, rustix::process::Signal::KILL).ok();
            }
        }
        // one that has ended needs no kill
        child.kill().ok();
        #[cfg(windows)]
        drop(self.job.lock().unwrap_or_else(PoisonError::into_inner).take());
        child.wait()
    }

    /// The number of the program; `None` once it was waited for.
    #[cfg(target_os = "macos")]
    pub(crate) fn leader(&self) -> Option<rustix::process::Pid> {
        *self.leader.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Ends all of the group without waiting, unless its program was waited for.
    #[cfg(unix)]
    pub(crate) fn kill(&self) {
        // held meanwhile, so that the number stays that of this program
        let leader = self.leader.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(leader) = *leader {
            rustix::process::kill_process_group(leader, rustix::process::Signal::KILL).ok();
        }
    }

    /// Ends all of the group without waiting: they end with their job.
    #[cfg(windows)]
    pub(crate) fn kill(&self) {
        drop(self.job.lock().unwrap_or_else(PoisonError::into_inner).take());
    }
}
