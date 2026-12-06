//! Pseudo-terminals for the processes people watch and type into: background
//! commands and the user's own shells.
//!
//! On a terminal, programs behave as they would in one: colors and progress
//! bars stay on, prompts wait for an answer, and the line discipline turns
//! ^C into SIGINT for whatever runs in the foreground and ^D into end of
//! input. stdout and stderr share the one terminal, as they do anywhere.
//!
//! The child becomes a session leader with the terminal as its controlling
//! terminal, so its session id is also its process group, which is how
//! stopping it reaches everything it started.

use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::process::Stdio;

use tokio::io::unix::AsyncFd;
use tokio::process::Command;

/// The size a terminal starts at, before any view has said how big it is:
/// wide enough that most output isn't wrapped for an agent reading it.
pub const INITIAL_SIZE: Size = Size {
    cols: 120,
    rows: 32,
};

/// The signals a terminal sends, which its programs start out handling as usual.
const TERMINAL_SIGNALS: [libc::c_int; 6] = [
    libc::SIGINT,
    libc::SIGQUIT,
    libc::SIGTSTP,
    libc::SIGTTIN,
    libc::SIGTTOU,
    libc::SIGHUP,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    pub cols: u16,
    pub rows: u16,
}

/// The controlling side of a terminal: what the program prints comes out of
/// it, and what's written to it is what the program reads, as if typed.
pub struct Pty {
    master: AsyncFd<OwnedFd>,
    /// Writes go out whole and in order, even when they come from several callers.
    writing: tokio::sync::Mutex<()>,
}

/// The terminal's other end, which the program gets as stdin, stdout and stderr.
pub struct Terminal {
    slave: OwnedFd,
}

/// Open a terminal of `size`. Must be called inside a Tokio runtime.
pub fn open(size: Size) -> io::Result<(Pty, Terminal)> {
    let (mut master, mut slave) = (-1, -1);
    let mut winsize = winsize(size);
    // SAFETY: openpty writes two fds into the given ints; the name and termios
    // pointers may be null, and winsize points to a live value.
    let opened = unsafe {
        libc::openpty(
            &mut master,
            &mut slave,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut winsize,
        )
    };
    if opened != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: openpty succeeded, so both fds are open and nothing else owns them.
    let (master, slave) = unsafe { (OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave)) };
    // openpty can't open them close-on-exec; without it, other children
    // started meanwhile would keep the terminal open after this one is done.
    set_cloexec(&master)?;
    set_cloexec(&slave)?;
    set_nonblocking(&master)?;
    // SAFETY: the OwnedFd is open and stays the same fd until the AsyncFd drops it.
    let master = unsafe { AsyncFd::register(master) }?;
    let pty = Pty {
        master,
        writing: tokio::sync::Mutex::new(()),
    };
    Ok((pty, Terminal { slave }))
}

impl Terminal {
    /// Run `command` on the terminal, as the leader of a new session it
    /// controls. When the leader exits, the session ends: whatever it left
    /// running is hung up and (on macOS) loses the terminal.
    pub fn attach(&self, command: &mut Command) -> io::Result<()> {
        command
            .stdin(Stdio::from(self.slave.try_clone()?))
            .stdout(Stdio::from(self.slave.try_clone()?))
            .stderr(Stdio::from(self.slave.try_clone()?));
        // SAFETY: the closure only makes async-signal-safe calls (setsid,
        // ioctl, signal) between fork and exec.
        unsafe {
            command.pre_exec(move || {
                if libc::setsid() == -1 {
                    return Err(io::Error::last_os_error());
                }
                // stdin is the terminal by now; make it this session's.
                if libc::ioctl(0, libc::TIOCSCTTY as _, 0) == -1 {
                    return Err(io::Error::last_os_error());
                }
                // Ignored signals are inherited, and a shell can't trap one
                // ignored at its start: when Muon was started with ^C ignored,
                // ^C would do nothing here either.
                for signal in TERMINAL_SIGNALS {
                    libc::signal(signal, libc::SIG_DFL);
                }
                Ok(())
            });
        }
        Ok(())
    }
}

impl Pty {
    /// Read what the program printed. 0 once every process has closed the
    /// terminal (some systems report that as EIO, which counts the same).
    pub async fn read(&self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            let mut ready = self.master.readable().await?;
            let read = ready.try_io(|fd| {
                // SAFETY: reads at most buf.len() bytes into buf from an open fd.
                let n = unsafe { libc::read(fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
                if n < 0 {
                    Err(io::Error::last_os_error())
                } else {
                    Ok(n as usize)
                }
            });
            match read {
                Ok(Err(e)) if e.raw_os_error() == Some(libc::EIO) => return Ok(0),
                Ok(result) => return result,
                Err(_would_block) => continue,
            }
        }
    }

    /// Send `bytes` to the program as if typed.
    pub async fn write_all(&self, mut bytes: &[u8]) -> io::Result<()> {
        let _turn = self.writing.lock().await;
        while !bytes.is_empty() {
            let mut ready = self.master.writable().await?;
            let written = ready.try_io(|fd| {
                // SAFETY: writes at most bytes.len() bytes from bytes to an open fd.
                let n = unsafe { libc::write(fd.as_raw_fd(), bytes.as_ptr().cast(), bytes.len()) };
                if n < 0 {
                    Err(io::Error::last_os_error())
                } else {
                    Ok(n as usize)
                }
            });
            match written {
                Ok(Ok(n)) => bytes = &bytes[n..],
                Ok(Err(e)) => return Err(e),
                Err(_would_block) => continue,
            }
        }
        Ok(())
    }

    /// The process group in the terminal's foreground: the one keys go to.
    /// The shell's own while it waits at its prompt; a command's while it runs.
    pub fn foreground_group(&self) -> Option<libc::pid_t> {
        // SAFETY: tcgetpgrp only reads the terminal's foreground group.
        let group = unsafe { libc::tcgetpgrp(self.master.as_raw_fd()) };
        (group > 0).then_some(group)
    }

    /// Change the terminal's size; the program hears about it (SIGWINCH).
    pub fn resize(&self, size: Size) -> io::Result<()> {
        let winsize = winsize(size);
        // SAFETY: TIOCSWINSZ reads a winsize from the given pointer.
        let set = unsafe { libc::ioctl(self.master.as_raw_fd(), libc::TIOCSWINSZ as _, &winsize) };
        if set == -1 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

fn winsize(size: Size) -> libc::winsize {
    libc::winsize {
        ws_row: size.rows.max(1),
        ws_col: size.cols.max(1),
        ws_xpixel: 0,
        ws_ypixel: 0,
    }
}

fn set_cloexec(fd: &OwnedFd) -> io::Result<()> {
    // SAFETY: fcntl on an open fd with integer arguments.
    let set = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) };
    if set == -1 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn set_nonblocking(fd: &OwnedFd) -> io::Result<()> {
    // SAFETY: fcntl on an open fd with integer arguments.
    let set = unsafe {
        let flags = libc::fcntl(fd.as_raw_fd(), libc::F_GETFL);
        libc::fcntl(fd.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK)
    };
    if set == -1 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    async fn output_of(pty: &Pty) -> String {
        let mut all = Vec::new();
        let mut buf = [0u8; 1024];
        loop {
            match tokio::time::timeout(Duration::from_secs(5), pty.read(&mut buf)).await {
                Ok(Ok(0)) => break,
                Ok(Ok(n)) => all.extend_from_slice(&buf[..n]),
                Ok(Err(e)) => panic!("read failed: {e}"),
                Err(_) => panic!("no end of output: {}", String::from_utf8_lossy(&all)),
            }
        }
        String::from_utf8_lossy(&all).into_owned()
    }

    async fn run(script: &str, input: Option<&[u8]>, size: Size) -> String {
        let (pty, terminal) = open(size).unwrap();
        let mut command = Command::new("/bin/sh");
        command.args(["-c", script]);
        terminal.attach(&mut command).unwrap();
        let mut process = command.spawn().unwrap();
        drop((command, terminal));
        if let Some(input) = input {
            pty.write_all(input).await.unwrap();
        }
        let output = output_of(&pty).await;
        process.wait().await.unwrap();
        output
    }

    #[tokio::test]
    async fn programs_see_a_terminal_of_its_size() {
        let size = Size { cols: 97, rows: 13 };
        let output = run("test -t 1 && echo tty; stty size", None, size).await;
        assert_eq!(output, "tty\r\n13 97\r\n");
    }

    #[tokio::test]
    async fn typed_input_is_read_and_eof_ends_it() {
        let output = run("cat; echo done", Some(b"hello\n\x04"), INITIAL_SIZE).await;
        // The terminal echoes the line, then cat prints it.
        assert_eq!(output.matches("hello\r\n").count(), 2, "{output:?}");
        assert!(output.ends_with("done\r\n"), "{output:?}");
    }

    #[tokio::test]
    async fn ctrl_c_interrupts_the_foreground_program() {
        use std::os::unix::process::ExitStatusExt;
        let (pty, terminal) = open(INITIAL_SIZE).unwrap();
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "echo ready; exec sleep 30"]);
        terminal.attach(&mut command).unwrap();
        let mut process = command.spawn().unwrap();
        drop((command, terminal));
        let mut buf = [0u8; 256];
        let n = pty.read(&mut buf).await.unwrap();
        assert_eq!(&buf[..n], b"ready\r\n");
        pty.write_all(b"\x03").await.unwrap();
        assert_eq!(output_of(&pty).await, "^C");
        let status = process.wait().await.unwrap();
        assert_eq!(status.signal(), Some(libc::SIGINT));
    }

    #[tokio::test]
    async fn resizing_tells_the_program() {
        let (pty, terminal) = open(INITIAL_SIZE).unwrap();
        let mut command = Command::new("/bin/sh");
        command.args([
            "-c",
            "trap 'stty size; exit' WINCH; echo ready; while :; do sleep 0.05; done",
        ]);
        terminal.attach(&mut command).unwrap();
        let mut process = command.spawn().unwrap();
        drop((command, terminal));
        let mut buf = [0u8; 256];
        let n = pty.read(&mut buf).await.unwrap();
        assert_eq!(&buf[..n], b"ready\r\n");
        pty.resize(Size { cols: 50, rows: 7 }).unwrap();
        assert_eq!(output_of(&pty).await, "7 50\r\n");
        process.wait().await.unwrap();
    }
}
