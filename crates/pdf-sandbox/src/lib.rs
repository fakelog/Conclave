//! Linux worker-only syscall boundary. Never call this in the main application.
#![deny(unsafe_op_in_unsafe_fn)]
#![cfg(all(target_os = "linux", target_arch = "x86_64"))]
use seccompiler::{
    BpfProgram, SeccompAction, SeccompCmpArgLen, SeccompCmpOp, SeccompCondition, SeccompFilter,
    SeccompRule, TargetArch,
};
use std::{collections::BTreeMap, io};

fn failure() -> io::Error {
    io::Error::other("PDF worker sandbox unavailable")
}
fn check(rc: libc::c_int) -> io::Result<()> {
    if rc == 0 { Ok(()) } else { Err(failure()) }
}
fn limit(resource: libc::__rlimit_resource_t, soft: u64, hard: u64) -> io::Result<()> {
    let lim = libc::rlimit {
        rlim_cur: soft,
        rlim_max: hard,
    };
    // SAFETY: valid resource and initialized, immutable kernel input.
    check(unsafe { libc::setrlimit(resource, &lim) })
}
fn pipe(fd: libc::c_int) -> io::Result<()> {
    let mut stat = std::mem::MaybeUninit::<libc::stat>::uninit();
    // SAFETY: kernel writes to the allocated stat; only inspect on success.
    check(unsafe { libc::fstat(fd, stat.as_mut_ptr()) })?;
    // SAFETY: fstat returned success and initialized the complete struct.
    let stat = unsafe { stat.assume_init() };
    if stat.st_mode & libc::S_IFMT != libc::S_IFIFO {
        return Err(failure());
    }
    Ok(())
}
fn condition(arg: u8, action: SeccompCmpOp, value: u64) -> io::Result<SeccompCondition> {
    SeccompCondition::new(arg, SeccompCmpArgLen::Qword, action, value).map_err(|_| failure())
}
fn one(conditions: Vec<SeccompCondition>) -> io::Result<SeccompRule> {
    SeccompRule::new(conditions).map_err(|_| failure())
}
fn filter() -> io::Result<BpfProgram> {
    let mut rules = BTreeMap::new();
    for syscall in [
        libc::SYS_brk,
        libc::SYS_munmap,
        libc::SYS_mremap,
        libc::SYS_madvise,
        libc::SYS_futex,
        libc::SYS_clock_gettime,
        libc::SYS_getrandom,
        libc::SYS_sched_yield,
        libc::SYS_rt_sigaction,
        libc::SYS_rt_sigprocmask,
        libc::SYS_rt_sigreturn,
        libc::SYS_sigaltstack,
        libc::SYS_getpid,
        libc::SYS_gettid,
        libc::SYS_restart_syscall,
        libc::SYS_exit,
        libc::SYS_exit_group,
    ] {
        rules.insert(syscall, vec![]);
    }
    let fd = |n| one(vec![condition(0, SeccompCmpOp::Eq, n)?]);
    rules.insert(libc::SYS_read, vec![fd(0)?]);
    rules.insert(libc::SYS_write, vec![fd(1)?]);
    rules.insert(libc::SYS_close, vec![fd(0)?, fd(1)?, fd(2)?]);
    // Only non-executable anonymous allocation. No inherited or new file maps.
    rules.insert(
        libc::SYS_mmap,
        vec![one(vec![
            condition(2, SeccompCmpOp::MaskedEq(libc::PROT_EXEC as u64), 0)?,
            condition(
                3,
                SeccompCmpOp::MaskedEq(libc::MAP_ANONYMOUS as u64),
                libc::MAP_ANONYMOUS as u64,
            )?,
        ])?],
    );
    rules.insert(
        libc::SYS_mprotect,
        vec![one(vec![condition(
            2,
            SeccompCmpOp::MaskedEq(libc::PROT_EXEC as u64),
            0,
        )?])?],
    );
    SeccompFilter::new(
        rules,
        SeccompAction::KillProcess,
        SeccompAction::Allow,
        TargetArch::x86_64,
    )
    .map_err(|_| failure())?
    .try_into()
    .map_err(|_| failure())
}

/// Irreversibly restrict a freshly exec'd, single-purpose worker. Input and
/// output must be pipes. Failure is terminal: never render outside this gate.
pub fn enter() -> io::Result<()> {
    pipe(0)?;
    pipe(1)?;
    let program = filter()?;
    // SAFETY: these prctl calls take scalar arguments only. Bind child lifetime
    // to its parent and disable ptrace/core inspection before reading input.
    let parent = unsafe { libc::getppid() };
    check(unsafe { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL, 0, 0, 0) })?;
    if parent <= 1 || unsafe { libc::getppid() } != parent {
        return Err(failure());
    }
    check(unsafe { libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0) })?;
    check(unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) })?;
    // SAFETY: only the disposable worker calls this after exec. It owns no
    // fd >=3; close every inherited capability in one kernel operation.
    if unsafe { libc::syscall(libc::SYS_close_range, 3u32, u32::MAX, 0u32) } != 0 {
        return Err(failure());
    }
    // Exact close_range succeeded. Verify the first non-stdio fd is absent;
    // no new descriptor operations are permitted after the filter.
    if unsafe { libc::fcntl(3, libc::F_GETFD) } != -1
        || io::Error::last_os_error().raw_os_error() != Some(libc::EBADF)
    {
        return Err(failure());
    }
    limit(libc::RLIMIT_AS, 768 * 1024 * 1024, 768 * 1024 * 1024)?;
    limit(libc::RLIMIT_CPU, 3, 4)?;
    limit(libc::RLIMIT_CORE, 0, 0)?;
    limit(libc::RLIMIT_FSIZE, 0, 0)?;
    limit(libc::RLIMIT_NOFILE, 3, 3)?;
    // TSYNC applies to all threads. The allowlist contains no clone/fork,
    // socket/connect, open/openat, exec, ptrace or arbitrary fd operations.
    seccompiler::apply_filter_all_threads(&program).map_err(|_| failure())
}
