//! The rights the program begins with, and how it loses them.

use crate::failure::Failure;
use rustix::io::Errno;
use rustix::process::{DumpableBehavior, Gid, Resource, Rlimit, Uid, geteuid, set_dumpable_behavior, setrlimit};
use rustix::thread::{
    CapabilitySet, CapabilitySets, capabilities, capability_is_in_bounding_set, remove_capability_from_bounding_set, set_capabilities,
    set_no_new_privs, set_thread_groups, set_thread_res_gid, set_thread_res_uid,
};
use seccompiler::{BpfProgram, SeccompAction, SeccompCmpArgLen, SeccompCmpOp, SeccompCondition, SeccompFilter, SeccompRule};
use std::io;
use sw_os_traffic::Refused;

/// What `pkexec` says in the environment: the user who called it.
const CALLER: &str = "PKEXEC_UID";
/// The group of nobody, for a program that needs none.
const NOBODY: u32 = 65_534;

/// The system calls that stay: to wait for packets and read them, to tell the time, to have memory, to end. Writing stays
/// too, on the output and the standard error alone. Nothing here opens, sends, connects or starts anything.
const KEPT: &[libc::c_long] = &[
    #[cfg(target_arch = "x86_64")]
    libc::SYS_poll,
    libc::SYS_ppoll,
    libc::SYS_restart_syscall,
    libc::SYS_recvmmsg,
    libc::SYS_read,
    libc::SYS_getsockname,
    libc::SYS_getsockopt,
    libc::SYS_clock_gettime,
    libc::SYS_brk,
    libc::SYS_mmap,
    libc::SYS_mremap,
    libc::SYS_munmap,
    libc::SYS_madvise,
    libc::SYS_close,
    libc::SYS_sigaltstack,
    libc::SYS_rt_sigreturn,
    libc::SYS_exit,
    libc::SYS_exit_group,
];

/// Keeps other programs of the user from looking into this one, and what it reads out of a core dump.
pub(crate) fn hide() -> Result<(), Failure> {
    let failed = |error| Failure::of_system("the process can't be closed to others", error);
    setrlimit(Resource::Core, Rlimit { current: Some(0), maximum: Some(0) }).map_err(failed)?;
    set_dumpable_behavior(DumpableBehavior::NotDumpable).map_err(failed)
}

/// The user this program goes on as; `None` where it runs as whoever called it.
///
/// As root it goes on only behind `pkexec`, which asked the system whether the caller may.
pub(crate) fn caller() -> Result<Option<Uid>, Failure> {
    if !geteuid().is_root() {
        return Ok(None);
    }
    let caller = std::env::var(CALLER).ok().and_then(|uid| uid.parse().ok());
    let caller = caller.ok_or_else(|| Failure::new(Refused::Rights, "as root it runs behind pkexec only"))?;
    // root itself has nothing to go back to
    Ok((caller != 0).then(|| Uid::from_raw(caller)))
}

/// Gives up every right, for good, and goes on as `caller`. The program has one thread, so all of it does.
pub(crate) fn give_up(caller: Option<Uid>) -> Result<(), Failure> {
    leave(caller).map_err(|error| Failure::of_system("the rights can't be given up", error))?;
    close_calls().map_err(|error| Failure::of_system("the system calls can't be given up", error))
}

/// Gives up the user, the groups and the capabilities.
fn leave(caller: Option<Uid>) -> rustix::io::Result<()> {
    set_no_new_privs(true)?;
    if capabilities(None)?.effective.contains(CapabilitySet::SETPCAP) {
        empty_bounding_set()?;
    }
    if let Some(caller) = caller {
        let nobody = Gid::from_raw(NOBODY);
        set_thread_groups(&[])?;
        set_thread_res_gid(nobody, nobody, nobody)?;
        set_thread_res_uid(caller, caller, caller)?;
    }
    // the ambient set goes with these
    let none = CapabilitySet::empty();
    set_capabilities(None, CapabilitySets { effective: none, permitted: none, inheritable: none })?;
    // with a new user the kernel forgets what `hide` said
    set_dumpable_behavior(DumpableBehavior::NotDumpable)
}

/// Empties the set of what this process and what it starts could ever have.
fn empty_bounding_set() -> rustix::io::Result<()> {
    for number in 0..u64::BITS {
        let capability = CapabilitySet::from_bits_retain(1 << number);
        match capability_is_in_bounding_set(capability) {
            Ok(true) => remove_capability_from_bounding_set(capability)?,
            Ok(false) => {}
            // past the last one this kernel has
            Err(Errno::INVAL) => break,
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// Gives up every system call but [`KEPT`], writing, and the look at a descriptor before it is closed, which debug builds of the
/// standard library take; any other ends the process.
fn close_calls() -> io::Result<()> {
    let only = |argument: u8, value: u64| {
        let is_it = SeccompCondition::new(argument, SeccompCmpArgLen::Dword, SeccompCmpOp::Eq, value)?;
        SeccompRule::new(vec![is_it])
    };
    let rules_of = |argument, values: &[u64]| values.iter().map(|value| only(argument, *value)).collect::<Result<Vec<_>, _>>();
    let write = rules_of(0, &[1, 2]).map_err(io::Error::other)?;
    let look = rules_of(1, &[libc::F_GETFD.unsigned_abs().into()]).map_err(io::Error::other)?;
    let mut rules: std::collections::BTreeMap<_, _> = KEPT.iter().map(|call| (*call, Vec::new())).collect();
    rules.insert(libc::SYS_write, write);
    rules.insert(libc::SYS_fcntl, look);
    let arch = std::env::consts::ARCH.try_into().map_err(io::Error::other)?;
    let filter = SeccompFilter::new(rules, SeccompAction::KillProcess, SeccompAction::Allow, arch).map_err(io::Error::other)?;
    let filter: BpfProgram = filter.try_into().map_err(io::Error::other)?;
    seccompiler::apply_filter(&filter).map_err(io::Error::other)
}
