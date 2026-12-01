//! Reopen the terminal with its own nonblocking file description. Never change
//! O_NONBLOCK on inherited descriptors shared with the invoking shell.
use rustix::fs::{Mode, OFlags, fstat, open};
use std::{
    fs::File,
    io::{self, Write},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

pub struct TerminalWriter {
    file: File,
    cancelled: Arc<AtomicBool>,
}
impl TerminalWriter {
    pub fn open(cancelled: Arc<AtomicBool>) -> io::Result<Self> {
        let stderr = io::stderr();
        let name = rustix::termios::ttyname(&stderr, Vec::new())?;
        let file: File = open(
            &name,
            OFlags::WRONLY | OFlags::NONBLOCK | OFlags::NOCTTY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )?
        .into();
        let before = fstat(&stderr)?;
        let after = fstat(&file)?;
        if (before.st_dev, before.st_ino, before.st_rdev)
            != (after.st_dev, after.st_ino, after.st_rdev)
        {
            return Err(io::Error::other(
                "terminal changed while opening preview output",
            ));
        }
        Ok(Self { file, cancelled })
    }
}
impl Write for TerminalWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let deadline = Instant::now() + Duration::from_millis(200);
        loop {
            if self.cancelled.load(Ordering::Relaxed) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            match self.file.write(bytes) {
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    if Instant::now() >= deadline {
                        return Err(io::ErrorKind::TimedOut.into());
                    }
                    thread::sleep(Duration::from_millis(5));
                }
                result => return result,
            }
        }
    }
    fn write_all(&mut self, mut bytes: &[u8]) -> io::Result<()> {
        // std::write_all retries Interrupted; here cancellation must propagate.
        while !bytes.is_empty() {
            let written = self.write(bytes)?;
            if written == 0 {
                return Err(io::ErrorKind::WriteZero.into());
            }
            bytes = &bytes[written..];
        }
        Ok(())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub fn cancellation_message() {
    if let Ok(mut terminal) = TerminalWriter::open(Arc::new(AtomicBool::new(false))) {
        let reset = if std::env::var_os("NO_COLOR").is_none()
            && std::env::var_os("TERM").is_none_or(|t| t != "dumb")
        {
            "\x1b[0m"
        } else {
            ""
        };
        let _ = writeln!(terminal, "{reset}\r\nScan cancelled.");
    } else {
        eprintln!("Scan cancelled.");
    }
}
