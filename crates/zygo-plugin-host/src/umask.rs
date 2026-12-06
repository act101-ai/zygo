//! The file mode of what a plugin makes (PH-22): WASI cannot set a file mode, so the host sets the process umask to
//! `077` while a plugin runs. A file that a plugin makes through WASI is then `0600` and a folder `0700` (the modes of
//! the mail store and the mail sync files before the move). A program that a plugin starts gets the umask that zygo
//! had before ([`outer`]): the files of tmux, of a user's shell and of git in a repository keep their modes.
//!
//! The umask is one value for the process: a count of the calls that run keeps it at `077` until the last one ends,
//! then the value of before comes back.

#[cfg(unix)]
use std::sync::Mutex;

/// The umask while a plugin runs: no bit for the group or others.
#[cfg(unix)]
const PRIVATE: libc::mode_t = 0o077;

/// The calls that run, and the umask of before the first one.
#[cfg(unix)]
static STATE: Mutex<(usize, libc::mode_t)> = Mutex::new((0, 0));

/// While it lives, the process umask is `077` (unix; no effect elsewhere).
pub(crate) struct Private(());

impl Private {
    pub(crate) fn enter() -> Private {
        #[cfg(unix)]
        {
            let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
            if s.0 == 0 {
                // SAFETY: `umask` only sets the mask of this process and gives the old one.
                s.1 = unsafe { libc::umask(PRIVATE) };
            }
            s.0 += 1;
        }
        Private(())
    }
}

impl Drop for Private {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
            s.0 = s.0.saturating_sub(1);
            if s.0 == 0 {
                // SAFETY: as in `enter`.
                unsafe { libc::umask(s.1) };
            }
        }
    }
}

/// The umask of zygo outside the plugin calls: the value of before when a call runs, else the umask now.
#[cfg(unix)]
pub(crate) fn outer() -> libc::mode_t {
    let s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if s.0 > 0 {
        return s.1;
    }
    // SAFETY: read the mask by setting it and setting it back; the lock keeps `enter` out meanwhile.
    unsafe {
        let m = libc::umask(PRIVATE);
        libc::umask(m);
        m
    }
}

/// Give the program of `cmd` the umask of zygo outside the plugin calls ([`outer`]), not the `077` of the call.
pub(crate) fn restore_in_child(cmd: &mut std::process::Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let m = outer();
        // SAFETY: the closure runs in the child between fork and exec and calls only `umask`, which is
        // async-signal-safe; it allocates nothing.
        unsafe {
            cmd.pre_exec(move || {
                libc::umask(m);
                Ok(())
            });
        }
    }
    #[cfg(not(unix))]
    let _ = cmd;
}
