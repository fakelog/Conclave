//! Narrow process/network boundary, not a general native-code sandbox.
use rustix::{
    fs::{FileType, fstat},
    process::{self, DumpableBehavior, Pid, Resource, Rlimit, Signal},
    thread,
};
use seccompiler::{
    BpfProgram, SeccompAction, SeccompCmpArgLen, SeccompCmpOp, SeccompCondition, SeccompFilter,
    SeccompRule, TargetArch, apply_filter_all_threads,
};
use std::{collections::BTreeMap, io};
fn err() -> io::Error {
    io::Error::other("Audio process boundary unavailable")
}
pub fn prepare(fixture: bool) -> io::Result<()> {
    // Parent-controlled stdio only, never an inherited network socket or
    // physical terminal/device. Fixture permits a private regular input/log.
    let input = FileType::from_raw_mode(fstat(std::io::stdin())?.st_mode);
    let output = FileType::from_raw_mode(fstat(std::io::stdout())?.st_mode);
    let errors = FileType::from_raw_mode(fstat(std::io::stderr())?.st_mode);
    let fixture = fixture && cfg!(feature = "fixture-null");
    let allowed = |kind| kind == FileType::Fifo || (fixture && kind == FileType::RegularFile);
    if !allowed(input) || output != FileType::Fifo || !allowed(errors) {
        return Err(err());
    }
    let parent = process::getppid()
        .filter(|p| *p != Pid::INIT)
        .ok_or_else(err)?;
    process::set_parent_process_death_signal(Some(Signal::KILL))?;
    if process::getppid() != Some(parent) {
        return Err(err());
    }
    process::set_dumpable_behavior(DumpableBehavior::NotDumpable)?;
    thread::set_no_new_privs(true)?;
    process::setrlimit(
        Resource::Core,
        Rlimit {
            current: Some(0),
            maximum: Some(0),
        },
    )?;
    let entries = std::fs::read_dir("/proc/self/fd")?
        .map(|e| {
            e.and_then(|e| {
                e.file_name()
                    .to_string_lossy()
                    .parse::<u32>()
                    .map_err(|_| err())
            })
        })
        .collect::<io::Result<Vec<_>>>()?;
    if entries.len() > 16
        || entries
            .iter()
            .any(|fd| *fd > 2 && std::fs::symlink_metadata(format!("/proc/self/fd/{fd}")).is_ok())
    {
        return Err(err());
    }
    Ok(())
}
/// All subsequent PipeWire operations use only the already-connected native
/// descriptor. Prevent new network/socket endpoints, program exec, and
/// io_uring's alternate syscall path; do not prohibit internal eventfd/memfd.
pub fn lock_connected() -> io::Result<()> {
    #[cfg(target_arch = "x86_64")]
    let arch = TargetArch::x86_64;
    #[cfg(target_arch = "aarch64")]
    let arch = TargetArch::aarch64;
    let syscalls = [
        libc::SYS_socket,
        libc::SYS_connect,
        libc::SYS_bind,
        libc::SYS_listen,
        libc::SYS_accept,
        libc::SYS_accept4,
        libc::SYS_execve,
        libc::SYS_execveat,
        libc::SYS_io_uring_setup,
        libc::SYS_io_uring_enter,
        libc::SYS_io_uring_register,
    ];
    let mut rules = syscalls
        .into_iter()
        .map(|id| (id, vec![]))
        .collect::<BTreeMap<_, _>>();
    // Internal PipeWire Unix socketpairs are local process capabilities only.
    // Deny every non-Unix domain explicitly rather than assuming kernel support.
    rules.insert(
        libc::SYS_socketpair,
        vec![
            SeccompRule::new(vec![
                SeccompCondition::new(
                    0,
                    SeccompCmpArgLen::Dword,
                    SeccompCmpOp::Ne,
                    libc::AF_UNIX as u64,
                )
                .map_err(|_| err())?,
            ])
            .map_err(|_| err())?,
        ],
    );
    let filter = SeccompFilter::new(
        rules,
        SeccompAction::Allow,
        SeccompAction::Errno(libc::EPERM as u32),
        arch,
    )
    .map_err(|_| err())?;
    let bpf: BpfProgram = filter.try_into().map_err(|_| err())?;
    apply_filter_all_threads(&bpf).map_err(|_| err())
}
