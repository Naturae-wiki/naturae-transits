//! What differs from one system to the other: the priority of the threads
//! that search a star (plan, "Resource use and trust"), and, in
//! [`background`], what reaches an app that lives in the menu bar, and, in
//! [`machine`], what the rules of when to work read of the computer.
//!
//! [`lower_priority`] is run at the start of each analysis thread, and
//! puts that thread, and only it, in the system's lowest class: on macOS
//! the background quality of service (on Apple silicon, the efficiency
//! cores), on Linux the nice value 19, on Windows the idle priority. The
//! window's thread and the loop's are left as they are.

pub mod background;
pub mod machine;

/// The priority of the calling thread, as the system tells it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Priority {
    /// The lowest class: what [`lower_priority`] asks for.
    Background,
    /// Anything else; the system's own number.
    Other(i64),
}

#[cfg(target_os = "macos")]
mod imp {
    use super::Priority;

    /// `QOS_CLASS_BACKGROUND` of `<sys/qos.h>`.
    const QOS_CLASS_BACKGROUND: u32 = 0x09;

    unsafe extern "C" {
        fn pthread_set_qos_class_self_np(class: u32, relative_priority: i32) -> i32;
        fn qos_class_self() -> u32;
    }

    pub fn lower() -> bool {
        // SAFETY: both arguments are plain numbers, and the call changes
        // the calling thread only.
        unsafe { pthread_set_qos_class_self_np(QOS_CLASS_BACKGROUND, 0) == 0 }
    }

    pub fn read() -> Option<Priority> {
        // SAFETY: no argument; reads the calling thread's class.
        Some(match unsafe { qos_class_self() } {
            QOS_CLASS_BACKGROUND => Priority::Background,
            other => Priority::Other(i64::from(other)),
        })
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::Priority;

    /// The highest nice value: the least of the processor.
    const NICE: libc::c_int = 19;

    /// On Linux a nice value belongs to a thread, named by its own id.
    fn thread() -> libc::id_t {
        // SAFETY: no argument; the id of the calling thread.
        (unsafe { libc::syscall(libc::SYS_gettid) }) as libc::id_t
    }

    pub fn lower() -> bool {
        // SAFETY: plain numbers; changes the calling thread only.
        unsafe { libc::setpriority(libc::PRIO_PROCESS as _, thread(), NICE) == 0 }
    }

    pub fn read() -> Option<Priority> {
        // SAFETY: plain numbers; reads the calling thread's nice value
        // (never an error for the caller's own thread).
        let nice = unsafe { libc::getpriority(libc::PRIO_PROCESS as _, thread()) };
        Some(match nice {
            NICE => Priority::Background,
            other => Priority::Other(i64::from(other)),
        })
    }
}

#[cfg(windows)]
mod imp {
    use super::Priority;

    /// `THREAD_PRIORITY_IDLE` of `<processthreadsapi.h>`.
    const THREAD_PRIORITY_IDLE: i32 = -15;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThread() -> isize;
        fn SetThreadPriority(thread: isize, priority: i32) -> i32;
        fn GetThreadPriority(thread: isize) -> i32;
    }

    pub fn lower() -> bool {
        // SAFETY: the handle is the calling thread's own pseudo-handle.
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_IDLE) != 0 }
    }

    pub fn read() -> Option<Priority> {
        // SAFETY: as above.
        Some(match unsafe { GetThreadPriority(GetCurrentThread()) } {
            THREAD_PRIORITY_IDLE => Priority::Background,
            other => Priority::Other(i64::from(other)),
        })
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
mod imp {
    pub fn lower() -> bool {
        false
    }

    pub fn read() -> Option<super::Priority> {
        None
    }
}

/// Puts the calling thread in the system's lowest class. A system that
/// refuses leaves the thread as it was: the search still runs.
pub fn lower_priority() {
    let _ = imp::lower();
}

/// The calling thread's priority; `None` where it cannot be read.
pub fn priority() -> Option<Priority> {
    imp::read()
}

/// The cores of this computer, as the system counts them.
pub fn cores() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get())
}
