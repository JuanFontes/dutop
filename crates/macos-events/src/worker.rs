//! A child bounds native calls which macOS itself does not make cancellable.
use super::*;
use std::{
    io::{Read, Write},
    os::fd::AsRawFd,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    thread,
};
const MAX_FRAME: usize = 16 * 1024 * 1024;
pub const WORKER_ARG: &str = "--internal-dutop-events-v1";
fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid native event response")
}
fn field(out: &mut Vec<u8>, value: &[u8]) {
    out.extend_from_slice(&(value.len() as u32).to_be_bytes());
    out.extend_from_slice(value)
}
fn take<'a>(data: &mut &'a [u8], n: usize) -> io::Result<&'a [u8]> {
    if data.len() < n {
        return Err(invalid());
    }
    let (a, b) = data.split_at(n);
    *data = b;
    Ok(a)
}
fn get<'a>(data: &mut &'a [u8]) -> io::Result<&'a [u8]> {
    let n = u32::from_be_bytes(take(data, 4)?.try_into().map_err(|_| invalid())?) as usize;
    take(data, n)
}
fn u64_field(data: &mut &[u8]) -> io::Result<u64> {
    Ok(u64::from_be_bytes(
        take(data, 8)?.try_into().map_err(|_| invalid())?,
    ))
}
fn frame(out: &mut impl Write, bytes: &[u8]) -> io::Result<()> {
    if bytes.len() > MAX_FRAME {
        return Err(invalid());
    }
    out.write_all(&(bytes.len() as u32).to_be_bytes())?;
    out.write_all(bytes)?;
    out.flush()
}
fn blocking_frame(input: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut size = [0; 4];
    input.read_exact(&mut size)?;
    let n = u32::from_be_bytes(size) as usize;
    if n > MAX_FRAME {
        return Err(invalid());
    }
    let mut data = vec![0; n];
    input.read_exact(&mut data)?;
    Ok(data)
}
fn encode(batch: Batch) -> Vec<u8> {
    let mut out = vec![
        0,
        u8::from(batch.lost),
        u8::from(batch.outside_hardlink),
        u8::from(batch.mount_changed),
    ];
    field(&mut out, &batch.cursor.volume_identity);
    out.extend_from_slice(&batch.cursor.event_id.to_be_bytes());
    out.extend_from_slice(&(batch.events.len() as u32).to_be_bytes());
    for e in batch.events {
        field(&mut out, e.relative.as_os_str().as_bytes());
        out.extend_from_slice(&e.flags.to_be_bytes())
    }
    out
}
fn decode(bytes: &[u8]) -> io::Result<Batch> {
    let mut data = bytes;
    if take(&mut data, 1)? != [0] {
        return Err(io::Error::other(String::from_utf8_lossy(data).into_owned()));
    }
    let flags = take(&mut data, 3)?;
    let lost = flags[0] != 0;
    let outside_hardlink = flags[1] != 0;
    let mount_changed = flags[2] != 0;
    let identity = get(&mut data)?.to_vec();
    let event_id = u64_field(&mut data)?;
    let n = u32::from_be_bytes(take(&mut data, 4)?.try_into().map_err(|_| invalid())?) as usize;
    if n > MAX_EVENTS {
        return Err(invalid());
    }
    let mut events = Vec::with_capacity(n);
    for _ in 0..n {
        let relative = PathBuf::from(OsString::from_vec(get(&mut data)?.to_vec()));
        let flags = u32::from_be_bytes(take(&mut data, 4)?.try_into().map_err(|_| invalid())?);
        events.push(Event { relative, flags });
    }
    if !data.is_empty() {
        return Err(invalid());
    }
    Ok(Batch {
        cursor: Cursor {
            volume_identity: identity,
            event_id,
        },
        events,
        lost,
        outside_hardlink,
        mount_changed,
    })
}

pub struct Client {
    child: Option<Child>,
    input: ChildStdin,
    output: ChildStdout,
}
impl Client {
    pub fn start(executable: &Path, root: &Path, previous: Option<&Cursor>) -> io::Result<Self> {
        let mut request = vec![];
        field(&mut request, root.as_os_str().as_bytes());
        field(
            &mut request,
            previous.map_or(&[], |c| c.volume_identity.as_slice()),
        );
        request.extend_from_slice(&previous.map_or(0, |c| c.event_id).to_be_bytes());
        // Keep the initial write smaller than a pipe's capacity, even for a bad caller.
        if request.len() > 2048 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let mut child = Command::new(executable)
            .arg(WORKER_ARG)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let input = child.stdin.take().ok_or_else(invalid)?;
        let output = child.stdout.take().ok_or_else(invalid)?;
        let mut client = Self {
            child: Some(child),
            input,
            output,
        };
        // SAFETY: this owned pipe is private to Client; no shared descriptor flags.
        let flags = unsafe { libc::fcntl(client.output.as_raw_fd(), libc::F_GETFL) };
        if flags < 0
            // SAFETY: same valid private descriptor, modifying only its status flags.
            || unsafe {
                libc::fcntl(
                    client.output.as_raw_fd(),
                    libc::F_SETFL,
                    flags | libc::O_NONBLOCK,
                )
            } < 0
        {
            return Err(io::Error::last_os_error());
        }
        frame(&mut client.input, &request)?;
        let response = client.receive(&AtomicBool::new(false), Duration::from_secs(3))?;
        if !response.is_empty() {
            return Err(io::Error::other(
                String::from_utf8_lossy(&response).into_owned(),
            ));
        }
        Ok(client)
    }
    fn receive(&mut self, cancel: &AtomicBool, timeout: Duration) -> io::Result<Vec<u8>> {
        let deadline = Instant::now() + timeout;
        let mut bytes = vec![];
        let mut length = None;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            if Instant::now() >= deadline {
                return Err(io::ErrorKind::TimedOut.into());
            }
            let mut buffer = [0; 8192];
            match self.output.read(&mut buffer) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(n) => bytes.extend_from_slice(&buffer[..n]),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(2))
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => (),
                Err(e) => return Err(e),
            }
            if length.is_none() && bytes.len() >= 4 {
                let n = u32::from_be_bytes(bytes[..4].try_into().map_err(|_| invalid())?) as usize;
                if n > MAX_FRAME {
                    return Err(invalid());
                }
                length = Some(n + 4)
            }
            if let Some(n) = length {
                if bytes.len() == n {
                    return Ok(bytes.split_off(4));
                }
                if bytes.len() > n {
                    return Err(invalid());
                }
            }
        }
    }
    pub fn checkpoint(&mut self, cancel: &AtomicBool, timeout: Duration) -> io::Result<Batch> {
        let result = (|| {
            if self.child.is_none() {
                return Err(io::Error::other("event worker stopped"));
            }
            if cancel.load(Ordering::Relaxed) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            self.input.write_all(&[1])?;
            decode(&self.receive(cancel, timeout)?)
        })();
        if result.is_err() {
            self.stop()
        }
        result
    }
    pub fn is_stopped(&self) -> bool {
        self.child.is_none()
    }
    pub fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        self.stop()
    }
}

/// Internal entry point of the same executable, before normal CLI parsing.
/// All output is a bounded private pipe protocol, never terminal text.
pub fn worker_main() -> io::Result<()> {
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let request = blocking_frame(&mut input)?;
    let mut request = request.as_slice();
    let root = PathBuf::from(OsString::from_vec(get(&mut request)?.to_vec()));
    let identity = get(&mut request)?.to_vec();
    let event_id = u64_field(&mut request)?;
    let previous = (!identity.is_empty()).then_some(Cursor {
        volume_identity: identity,
        event_id,
    });
    let mut stream = match Stream::start(&root, previous.as_ref()) {
        Ok(s) => s,
        Err(e) => {
            frame(&mut output, e.to_string().as_bytes())?;
            return Err(e);
        }
    };
    frame(&mut output, &[])?;
    let cancel = AtomicBool::new(false);
    loop {
        let mut command = [0];
        if input.read_exact(&mut command).is_err() {
            return Ok(());
        }
        if command[0] != 1 {
            return Ok(());
        }
        match stream.checkpoint(&cancel, Duration::from_secs(2)) {
            Ok(batch) => frame(&mut output, &encode(batch))?,
            Err(e) => {
                let mut out = vec![1];
                out.extend_from_slice(e.to_string().as_bytes());
                frame(&mut output, &out)?;
                return Err(e);
            }
        }
    }
}
