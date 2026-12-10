//! One app at a time for one app folder (plan, "Background, menu bar,
//! tray"). The first app holds a lock on `instance.lock` in the folder and
//! listens on a local channel; a second launch finds the lock held, sends
//! the one word the channel knows, `show`, and exits, and the first opens
//! its window.
//!
//! The lock is the guard: the system drops it when the app ends, however
//! it ends, so a file left behind never keeps the app from starting. The
//! channel is a courtesy on top of it: where it cannot be made, a second
//! launch still exits, and only the window is not shown.
//!
//! On Unix the channel is the socket `instance.sock` in the app folder,
//! which is this user's alone (mode 0700), with mode 0600 itself. A socket
//! path is short (about a hundred bytes); in a deeper folder the socket is
//! still made there, reached through a link of a short name in `/tmp` that
//! lives for that one call. On Windows it is a named pipe whose name is
//! made from the folder's path; that half was written without a Windows
//! computer and has never been compiled or run.
//!
//! The channel accepts exactly `show`, with or without a line end, from a
//! caller that then closes. Anything else is read up to a few bytes and
//! dropped: there is nothing else it can be made to do.

use std::io;
use std::path::Path;

/// The one word of the channel.
pub const WORD: &[u8] = b"show";
/// The most bytes read from one caller: the word, a line end, and one
/// more to tell a longer message from the word.
const MOST: u64 = WORD.len() as u64 + 2;
/// How long one caller may take to say its word.
#[cfg(unix)]
const PATIENCE: std::time::Duration = std::time::Duration::from_millis(500);

const LOCK: &str = "instance.lock";

/// Whether what a caller sent is the word, whole and alone.
pub fn accepts(received: &[u8]) -> bool {
    received == WORD || received.strip_suffix(b"\n") == Some(WORD)
}

/// What a launch found in the app folder.
pub enum Claim {
    /// No other app works there: this one does, until `Instance` is
    /// dropped or the program ends.
    First(Instance),
    /// Another app works there. `shown` says whether it could be told to
    /// show its window.
    Second { shown: bool },
}

/// The hold of the first app on its folder.
pub struct Instance {
    _lock: std::fs::File,
    channel: Option<channel::Listening>,
}

impl Instance {
    /// Whether second launches can reach this app.
    pub fn listening(&self) -> bool {
        self.channel.is_some()
    }
}

/// Claims `dir` for this app, or tells the app that holds it to show its
/// window. `on_show` is called, on a thread of the channel, each time a
/// second launch says `show`.
pub fn claim(dir: &Path, on_show: impl Fn() + Send + 'static) -> io::Result<Claim> {
    crate::settings::make_private_dir(dir)?;
    let lock = lock_file(&dir.join(LOCK))?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => {
            return Ok(Claim::Second {
                shown: channel::send(dir).is_ok(),
            });
        }
        Err(std::fs::TryLockError::Error(e)) => return Err(e),
    }
    let channel = match channel::listen(dir, Box::new(on_show)) {
        Ok(listening) => Some(listening),
        Err(why) => {
            eprintln!("a second launch will not open this window: {why}");
            None
        }
    };
    Ok(Claim::First(Instance {
        _lock: lock,
        channel,
    }))
}

/// The lock's file, for this user only; never emptied (it holds nothing).
fn lock_file(path: &Path) -> io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(false);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

/// Reads what one caller says, a few bytes at most.
fn hear(from: impl io::Read) -> bool {
    use io::Read;
    let mut said = Vec::new();
    from.take(MOST).read_to_end(&mut said).is_ok() && accepts(&said)
}

#[cfg(unix)]
mod channel {
    use std::io::{self, Write};
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::{Path, PathBuf};

    use super::{PATIENCE, WORD, hear};

    pub const SOCKET: &str = "instance.sock";
    /// The longest socket path the system surely takes (macOS: 103 bytes).
    const LONGEST: usize = 100;

    pub struct Listening {
        socket: PathBuf,
    }

    impl Drop for Listening {
        fn drop(&mut self) {
            // The listener's thread ends with the program; a socket left
            // behind is removed by the next first launch.
            let _ = std::fs::remove_file(&self.socket);
        }
    }

    /// Calls `f` with a path of the socket short enough for the system:
    /// its own, or one through a link to the folder made in `/tmp` for
    /// this call. The link's name is new each time and making it fails if
    /// the name is taken, so nobody else's folder can stand in.
    fn reached<T>(dir: &Path, f: impl FnOnce(&Path) -> io::Result<T>) -> io::Result<T> {
        let socket = dir.join(SOCKET);
        if socket.as_os_str().len() <= LONGEST {
            return f(&socket);
        }
        use std::hash::{BuildHasher, Hasher, RandomState};
        let link = PathBuf::from(format!(
            "/tmp/naturae-{}-{:016x}",
            std::process::id(),
            RandomState::new().build_hasher().finish()
        ));
        std::os::unix::fs::symlink(std::fs::canonicalize(dir)?, &link)?;
        let result = f(&link.join(SOCKET));
        let _ = std::fs::remove_file(&link);
        result
    }

    pub fn listen(dir: &Path, on_show: Box<dyn Fn() + Send>) -> io::Result<Listening> {
        // Only the holder of the lock comes here: a socket in the folder
        // is a dead app's.
        let socket = dir.join(SOCKET);
        let _ = std::fs::remove_file(&socket);
        let listener = reached(dir, |path| UnixListener::bind(path))?;
        // The folder is this user's alone already; so is the socket.
        std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600))?;
        std::thread::Builder::new()
            .name("naturae-instance".into())
            .spawn(move || {
                for caller in listener.incoming() {
                    let Ok(caller) = caller else { continue };
                    // A caller that says nothing is not waited for long.
                    // (macOS refuses the option on a socket whose caller
                    // has already closed: then all it said is there, and
                    // no read waits.)
                    let _ = caller.set_read_timeout(Some(PATIENCE));
                    if hear(&caller) {
                        on_show();
                    }
                }
            })?;
        Ok(Listening { socket })
    }

    pub fn connect(dir: &Path) -> io::Result<UnixStream> {
        reached(dir, |path| UnixStream::connect(path))
    }

    pub fn send(dir: &Path) -> io::Result<()> {
        let mut stream = connect(dir)?;
        let _ = stream.set_write_timeout(Some(PATIENCE));
        stream.write_all(WORD)?;
        stream.write_all(b"\n")
    }
}

// Written without a Windows computer: never compiled, never run.
#[cfg(windows)]
mod channel {
    use std::io::{self, Read, Write};
    use std::path::Path;

    use super::{MOST, WORD, hear};

    const PIPE_ACCESS_INBOUND: u32 = 0x0000_0001;
    const FILE_FLAG_FIRST_PIPE_INSTANCE: u32 = 0x0008_0000;
    const PIPE_REJECT_REMOTE_CLIENTS: u32 = 0x0000_0008;
    const INVALID_HANDLE_VALUE: isize = -1;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateNamedPipeW(
            name: *const u16,
            open_mode: u32,
            pipe_mode: u32,
            max_instances: u32,
            out_buffer: u32,
            in_buffer: u32,
            default_timeout: u32,
            security: *const core::ffi::c_void,
        ) -> isize;
        fn ConnectNamedPipe(pipe: isize, overlapped: *mut core::ffi::c_void) -> i32;
        fn DisconnectNamedPipe(pipe: isize) -> i32;
        fn ReadFile(
            file: isize,
            buffer: *mut u8,
            to_read: u32,
            read: *mut u32,
            overlapped: *mut core::ffi::c_void,
        ) -> i32;
        fn CloseHandle(handle: isize) -> i32;
    }

    pub struct Listening;

    /// `\\.\pipe\naturae-<hash of the folder's path>`: the folder is under
    /// the user's own profile, so each user has another name.
    fn name(dir: &Path) -> String {
        // FNV-1a: the same name in every run and every build.
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        for byte in dir.to_string_lossy().to_lowercase().bytes() {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
        }
        format!(r"\\.\pipe\naturae-{hash:016x}")
    }

    struct Pipe(isize);
    // The handle is used by the listener's thread alone.
    unsafe impl Send for Pipe {}

    impl Read for &Pipe {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            let mut read = 0u32;
            // SAFETY: the buffer is valid for its length; no overlapped I/O.
            let ok = unsafe {
                ReadFile(
                    self.0,
                    buffer.as_mut_ptr(),
                    buffer.len().min(MOST as usize) as u32,
                    &mut read,
                    std::ptr::null_mut(),
                )
            };
            // A caller that closed is the end of what it said.
            Ok(if ok == 0 { 0 } else { read as usize })
        }
    }

    pub fn listen(dir: &Path, on_show: Box<dyn Fn() + Send>) -> io::Result<Listening> {
        let wide: Vec<u16> = name(dir).encode_utf16().chain([0]).collect();
        // Inbound only, one instance, the first of its name (a pipe
        // someone else made under this name is refused), no remote
        // callers. With no security attributes the pipe lets its maker,
        // the system and administrators write to it, and nobody else.
        // SAFETY: the name is NUL-terminated; the other arguments are
        // plain numbers and a null pointer.
        let pipe = unsafe {
            CreateNamedPipeW(
                wide.as_ptr(),
                PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_REJECT_REMOTE_CLIENTS,
                1,
                0,
                MOST as u32,
                0,
                std::ptr::null(),
            )
        };
        if pipe == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        let pipe = Pipe(pipe);
        std::thread::Builder::new()
            .name("naturae-instance".into())
            .spawn(move || {
                loop {
                    // SAFETY: the handle is this thread's pipe.
                    if unsafe { ConnectNamedPipe(pipe.0, std::ptr::null_mut()) } == 0
                        && io::Error::last_os_error().raw_os_error() != Some(535)
                    {
                        // Neither connected nor "already connected" (535).
                        break;
                    }
                    if hear(&pipe) {
                        on_show();
                    }
                    // SAFETY: as above.
                    unsafe { DisconnectNamedPipe(pipe.0) };
                }
                // SAFETY: as above; the handle is not used again.
                unsafe { CloseHandle(pipe.0) };
            })?;
        Ok(Listening)
    }

    pub fn send(dir: &Path) -> io::Result<()> {
        let mut pipe = std::fs::OpenOptions::new().write(true).open(name(dir))?;
        pipe.write_all(WORD)?;
        pipe.write_all(b"\n")
    }
}

#[cfg(not(any(unix, windows)))]
mod channel {
    use std::io;
    use std::path::Path;

    pub struct Listening;

    pub fn listen(_: &Path, _: Box<dyn Fn() + Send>) -> io::Result<Listening> {
        Err(io::ErrorKind::Unsupported.into())
    }

    pub fn send(_: &Path) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

/// The socket of the app folder `dir` (tests look at its mode).
#[cfg(unix)]
pub fn socket_path(dir: &Path) -> std::path::PathBuf {
    dir.join(channel::SOCKET)
}

/// A caller's end of the channel of the app that holds `dir`: what a
/// second launch writes its word to (tests write other things).
#[cfg(unix)]
pub fn connect(dir: &Path) -> io::Result<std::os::unix::net::UnixStream> {
    channel::connect(dir)
}
