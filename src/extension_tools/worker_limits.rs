//! Apply before the first byte of potentially untrusted Wasm is read.
//! This entry point runs in the dedicated single-threaded helper only.
use std::io;

pub(super) fn apply() -> io::Result<()> {
    std::env::set_current_dir("/")?;
    // SAFETY: all limits are by value or point to initialized stack storage.
    // These irreversible changes apply to the current single-use process.
    unsafe {
        libc::alarm(3);
        for (resource, cap) in [
            (libc::RLIMIT_CPU, 1),
            (libc::RLIMIT_CORE, 0),
            (libc::RLIMIT_FSIZE, 0),
            #[cfg(target_os = "linux")]
            (libc::RLIMIT_AS, 256 * 1024 * 1024),
        ] {
            let limit = libc::rlimit {
                rlim_cur: cap,
                rlim_max: cap,
            };
            if libc::setrlimit(resource, &limit) != 0 {
                return Err(io::Error::last_os_error());
            }
        }
    }
    restrict()
}

// Require a clean launcher. Reject any inherited descriptor that could
// survive exec beyond the helper's three private pipes. Reading the inventory
// avoids closing descriptors that may belong to a library in this process.
#[cfg(target_os = "macos")]
fn restrict() -> io::Result<()> {
    // SAFETY: proc_fdinfo contains only integers. The kernel receives our
    // own PID and the exact byte capacity of writable initialized storage.
    unsafe {
        let mut fds: [libc::proc_fdinfo; 4] = std::mem::zeroed();
        let size = libc::proc_pidinfo(
            libc::getpid(),
            libc::PROC_PIDLISTFDS,
            0,
            fds.as_mut_ptr().cast(),
            std::mem::size_of_val(&fds) as libc::c_int,
        );
        if size != 3 * libc::PROC_PIDLISTFD_SIZE
            || fds[..3]
                .iter()
                .any(|entry| !(0..=2).contains(&entry.proc_fd))
        {
            return Err(io::Error::other("unexpected worker descriptors"));
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn restrict() -> io::Result<()> {
    // Refuse leaked credentials, sockets or other inherited handles.
    // The sole extra descriptor is the directory iterator itself.
    let mut count = 0;
    for entry in std::fs::read_dir("/proc/self/fd")? {
        entry?;
        count += 1;
        if count > 4 {
            return Err(io::Error::other("unexpected worker descriptors"));
        }
    }
    if count != 4 {
        return Err(io::Error::other("missing worker descriptor"));
    }
    // SAFETY: no third-party native code is loaded. Filter the current
    // single thread before starting the interpreter or parsing guest bytes.
    unsafe {
        if libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0
            || libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL, 0, 0, 0) != 0
        {
            return Err(io::Error::last_os_error());
        }
    }
    syscall_filter()
}

#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
fn syscall_filter() -> io::Result<()> {
    use libc::*;
    #[cfg(target_arch = "x86_64")]
    const ARCH: u32 = 0xc000003e; // AUDIT_ARCH_X86_64
    #[cfg(target_arch = "aarch64")]
    const ARCH: u32 = 0xc00000b7; // AUDIT_ARCH_AARCH64
    let op = |code: u32, jt, jf, k| sock_filter {
        code: code as u16,
        jt,
        jf,
        k,
    };
    let load = |offset: usize| op(BPF_LD | BPF_W | BPF_ABS, 0, 0, offset as u32);
    let eq = BPF_JMP | BPF_JEQ | BPF_K;
    let ret = |action| op(BPF_RET | BPF_K, 0, 0, action);
    let mut rules = vec![
        load(std::mem::offset_of!(seccomp_data, arch)),
        op(eq, 1, 0, ARCH),
        ret(SECCOMP_RET_KILL_PROCESS),
        load(std::mem::offset_of!(seccomp_data, nr)),
    ];
    // Only the worker pipes, runtime allocation and signal/exit housekeeping.
    // The interpreter may seed its internal hash maps, never a guest callback.
    for syscall in [
        SYS_read,
        SYS_write,
        SYS_writev,
        SYS_close,
        SYS_brk,
        SYS_mmap,
        SYS_mprotect,
        SYS_munmap,
        SYS_mremap,
        SYS_madvise,
        SYS_futex,
        SYS_getrandom,
        SYS_rt_sigaction,
        SYS_rt_sigprocmask,
        SYS_rt_sigreturn,
        SYS_sigaltstack,
        SYS_exit_group,
        SYS_exit,
    ] {
        rules.push(op(eq, 0, 1, syscall as u32));
        rules.push(ret(SECCOMP_RET_ALLOW));
    }
    rules.push(ret(SECCOMP_RET_KILL_PROCESS));
    let filter = sock_fprog {
        len: rules.len() as u16,
        filter: rules.as_mut_ptr(),
    };
    // SAFETY: the kernel copies the fully initialized classic BPF array during
    // this call. The filter cannot be relaxed once installed.
    if unsafe { prctl(PR_SET_SECCOMP, SECCOMP_MODE_FILTER, &filter, 0, 0) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(all(
    target_os = "linux",
    not(any(target_arch = "x86_64", target_arch = "aarch64"))
))]
fn syscall_filter() -> io::Result<()> {
    Err(io::Error::other("unsupported architecture"))
}
