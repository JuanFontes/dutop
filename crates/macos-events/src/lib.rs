//! Safe, thread-confined access to macOS persistent change history.
#![cfg(target_os = "macos")]
mod worker;
pub use worker::{Client, WORKER_ARG, worker_main};

use fsevent_sys::{self as fs, core_foundation as cf};
use std::{
    ffi::{CStr, CString, OsString, c_void},
    fs as stdfs, io,
    marker::PhantomData,
    mem::MaybeUninit,
    os::unix::{
        ffi::{OsStrExt, OsStringExt},
        fs::MetadataExt,
    },
    path::{Component, Path, PathBuf},
    ptr,
    rc::Rc,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[link(name = "CoreServices", kind = "framework")]
unsafe extern "C" {
    fn FSEventsCopyUUIDForDevice(device: libc::dev_t) -> cf::CFRef;
}
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFUUIDCreateString(allocator: cf::CFAllocatorRef, uuid: cf::CFRef) -> cf::CFStringRef;
    fn CFRunLoopRunInMode(
        mode: cf::CFStringRef,
        seconds: f64,
        return_after_source: cf::Boolean,
    ) -> i32;
}

const MAX_EVENTS: usize = 65536;
const MAX_PATH_BYTES: usize = 8 * 1024 * 1024;
const KNOWN_FLAGS: u32 = 0x007f_ffff;
const LOST_FLAGS: u32 = fs::kFSEventStreamEventFlagUserDropped
    | fs::kFSEventStreamEventFlagKernelDropped
    | fs::kFSEventStreamEventFlagEventIdsWrapped;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cursor {
    pub volume_identity: Vec<u8>,
    pub event_id: u64,
}
#[derive(Debug, Clone)]
pub struct Event {
    pub relative: PathBuf,
    pub flags: u32,
}
#[derive(Debug)]
pub struct Batch {
    pub cursor: Cursor,
    pub events: Vec<Event>,
    pub lost: bool,
    pub outside_hardlink: bool,
    pub mount_changed: bool,
}

struct OwnedCf(cf::CFRef);
impl OwnedCf {
    fn checked(raw: cf::CFRef) -> io::Result<Self> {
        if raw.is_null() {
            Err(io::Error::other(
                "native allocation or event-store access failed",
            ))
        } else {
            Ok(Self(raw))
        }
    }
}
impl Drop for OwnedCf {
    fn drop(&mut self) {
        // SAFETY: every OwnedCf owns one non-null Create/Copy reference.
        unsafe {
            cf::CFRelease(self.0);
        }
    }
}

fn volume_identity(device: libc::dev_t) -> io::Result<Vec<u8>> {
    // SAFETY: no borrowed pointers; both Copy/Create results are owned and released.
    let uuid = OwnedCf::checked(unsafe { FSEventsCopyUUIDForDevice(device) })?;
    // SAFETY: uuid is a live UUID reference returned by FSEvents.
    let text = OwnedCf::checked(unsafe { CFUUIDCreateString(cf::NULL, uuid.0) })?;
    let mut bytes = [0_i8; 64];
    // SAFETY: valid CFString and writable buffer of the declared size.
    let ok = unsafe {
        cf::CFStringGetCString(
            text.0,
            bytes.as_mut_ptr(),
            bytes.len() as _,
            cf::kCFStringEncodingUTF8,
        )
    };
    if !ok {
        return Err(io::Error::other("invalid event-store UUID"));
    }
    // SAFETY: successful CFStringGetCString guarantees NUL termination.
    Ok(unsafe { CStr::from_ptr(bytes.as_ptr()) }
        .to_bytes()
        .to_vec())
}

fn relative_to_volume(root: &Path) -> io::Result<(libc::dev_t, PathBuf)> {
    let metadata = stdfs::metadata(root)?;
    let device = libc::dev_t::try_from(metadata.dev()).map_err(|_| io::ErrorKind::Unsupported)?;
    let path = CString::new(root.as_os_str().as_bytes())?;
    let mut stat = MaybeUninit::<libc::statfs>::zeroed();
    // SAFETY: a valid NUL-terminated path and correctly sized writable statfs.
    if unsafe { libc::statfs(path.as_ptr(), stat.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: successful statfs initializes the structure, including mount name.
    let stat = unsafe { stat.assume_init() };
    // SAFETY: f_mntonname is NUL-terminated by statfs.
    let mount = PathBuf::from(OsString::from_vec(
        unsafe { CStr::from_ptr(stat.f_mntonname.as_ptr()) }
            .to_bytes()
            .to_vec(),
    ));
    // APFS firmlinks expose /Users and /private through the Data volume. Verify
    // the physical candidate's identity rather than assuming such an alias.
    let relative = root
        .strip_prefix(&mount)
        .or_else(|_| root.strip_prefix("/"))
        .map_err(|_| io::ErrorKind::Unsupported)?
        .to_owned();
    let physical = stdfs::metadata(mount.join(&relative))?;
    if (metadata.dev(), metadata.ino()) != (physical.dev(), physical.ino()) {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "unresolved volume-relative root",
        ));
    }
    Ok((device, relative))
}

struct State {
    root: PathBuf,
    events: Vec<Event>,
    bytes: usize,
    latest: u64,
    history_done: bool,
    lost: bool,
    outside_hardlink: bool,
    mount_changed: bool,
}

/// Raw ownership, rather than a retained Box-derived borrow, permits moving the
/// stream while C retains its callback pointer. Rebuild the Box only after the
/// native stream has stopped and can no longer call back.
struct CallbackState<T>(ptr::NonNull<T>);
impl<T> CallbackState<T> {
    fn new(value: T) -> Self {
        Self(ptr::NonNull::new(Box::into_raw(Box::new(value))).expect("Box is non-null"))
    }
    fn as_ptr(&self) -> *mut T {
        self.0.as_ptr()
    }
    fn get(&self) -> &T {
        // SAFETY: this owner holds the allocation; callers read only between
        // native run-loop/flush calls, with no callback active.
        unsafe { self.0.as_ref() }
    }
    fn get_mut(&mut self) -> &mut T {
        // SAFETY: same lifetime, and exclusive access between native calls.
        unsafe { self.0.as_mut() }
    }
}
impl<T> Drop for CallbackState<T> {
    fn drop(&mut self) {
        // SAFETY: exactly one owner of this Box::into_raw allocation. Stream's
        // Drop stops/releases the native stream before this field is dropped.
        unsafe {
            drop(Box::from_raw(self.0.as_ptr()));
        }
    }
}
impl State {
    fn event(&mut self, path: &[u8], flags: u32, id: u64) {
        self.latest = self.latest.max(id);
        if flags & fs::kFSEventStreamEventFlagHistoryDone != 0 {
            self.history_done = true;
        }
        if flags & LOST_FLAGS != 0 || flags & !KNOWN_FLAGS != 0 {
            self.lost = true;
        }
        if flags & (fs::kFSEventStreamEventFlagMount | fs::kFSEventStreamEventFlagUnmount) != 0 {
            self.mount_changed = true;
        }
        if flags & !fs::kFSEventStreamEventFlagHistoryDone == 0 {
            return;
        }
        let path = PathBuf::from(OsString::from_vec(path.to_vec()));
        let mut normalized = PathBuf::new();
        for part in path.components() {
            match part {
                Component::Normal(name) => normalized.push(name),
                Component::RootDir | Component::CurDir => (),
                _ => {
                    self.lost = true;
                    return;
                }
            }
        }
        let relative = match normalized.strip_prefix(&self.root) {
            Ok(path) => path,
            Err(_) => {
                if self.root.starts_with(&normalized) && flags & (0x21 | 0xa00) != 0 {
                    self.lost = true;
                }
                if flags
                    & (fs::kFSEventStreamEventFlagItemIsHardlink
                        | fs::kFSEventStreamEventFlagItemIsLastHardlink)
                    != 0
                {
                    self.outside_hardlink = true;
                }
                return;
            }
        };
        if self.events.len() >= MAX_EVENTS
            || self.bytes.saturating_add(relative.as_os_str().len()) > MAX_PATH_BYTES
        {
            self.lost = true;
            return;
        }
        self.bytes += relative.as_os_str().len();
        self.events.push(Event {
            relative: relative.to_owned(),
            flags,
        });
    }
}

extern "C" fn callback(
    _: fs::FSEventStreamRef,
    info: *mut c_void,
    count: usize,
    paths: *mut c_void,
    flags: *const u32,
    ids: *const u64,
) {
    if info.is_null() {
        return;
    }
    // SAFETY: Stream owns this boxed state until native stop/invalidate/release;
    // callbacks only execute on its thread's run loop, never concurrently.
    let state = unsafe { &mut *info.cast::<State>() };
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if paths.is_null() || flags.is_null() || ids.is_null() {
            state.lost = true;
            return;
        }
        for index in 0..count {
            // SAFETY: FSEvents supplies count valid entries for these three arrays.
            let (path, flag, id) = unsafe {
                (
                    *paths.cast::<*const libc::c_char>().add(index),
                    *flags.add(index),
                    *ids.add(index),
                )
            };
            if path.is_null() {
                state.lost = true;
                continue;
            }
            // SAFETY: without UseCFTypes, each path is a NUL-terminated C string.
            state.event(unsafe { CStr::from_ptr(path) }.to_bytes(), flag, id);
        }
    }));
    if result.is_err() {
        state.lost = true;
    }
}

struct Stream {
    native: Option<fs::FSEventStreamRef>,
    runloop: cf::CFRunLoopRef,
    state: CallbackState<State>,
    device: libc::dev_t,
    identity: Vec<u8>,
    _paths: OwnedCf,
    _thread: PhantomData<Rc<()>>,
}
impl Stream {
    pub fn start(root: &Path, previous: Option<&Cursor>) -> io::Result<Self> {
        let (device, relative) = relative_to_volume(root)?;
        let identity = volume_identity(device)?;
        if previous.is_some_and(|c| c.volume_identity != identity) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "event-store volume identity changed",
            ));
        }
        let since = previous.map_or_else(
            || {
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs_f64();
                // SAFETY: scalar device ID and POSIX epoch seconds as required
                // by FSEvents.h for this API, despite its CFAbsoluteTime typedef.
                unsafe { fs::FSEventsGetLastEventIdForDeviceBeforeTime(device, now) }
            },
            |cursor| cursor.event_id,
        );
        let state = CallbackState::new(State {
            root: relative,
            events: vec![],
            bytes: 0,
            latest: since,
            history_done: false,
            lost: false,
            outside_hardlink: false,
            mount_changed: false,
        });
        let context = fs::FSEventStreamContext {
            version: 0,
            info: state.as_ptr().cast(),
            retain: None,
            release: None,
            copy_description: None,
        };
        // FSEvents.h requires the empty string (not ".") for a device root.
        let dot = CString::new("").unwrap();
        // SAFETY: static valid UTF-8 string and default allocator.
        let path = OwnedCf::checked(unsafe {
            cf::CFStringCreateWithCString(cf::NULL, dot.as_ptr(), cf::kCFStringEncodingUTF8)
        })?;
        // SAFETY: CF's standard retaining callbacks are used for array elements.
        let paths = OwnedCf::checked(unsafe {
            cf::CFArrayCreateMutable(cf::NULL, 1, &cf::kCFTypeArrayCallBacks)
        })?;
        // SAFETY: both references are live; array retains the string.
        unsafe {
            cf::CFArrayAppendValue(paths.0, path.0);
        }
        // SAFETY: context.info stays alive in Stream; paths stay owned. No CFTypes
        // means callback paths use the documented char** representation.
        let native = unsafe {
            fs::FSEventStreamCreateRelativeToDevice(
                cf::NULL,
                callback,
                &context,
                device,
                paths.0,
                since,
                0.01,
                fs::kFSEventStreamCreateFlagFileEvents
                    | fs::kFSEventStreamCreateFlagNoDefer
                    | fs::kFSEventStreamCreateFlagFullHistory
                    | fs::kFSEventStreamCreateFlagWatchRoot,
            )
        };
        if native.is_null() {
            return Err(io::Error::other("could not create native event stream"));
        }
        // SAFETY: current thread's run loop remains valid for this !Send stream.
        let runloop = unsafe { cf::CFRunLoopGetCurrent() };
        let mut stream = Self {
            native: Some(native),
            runloop,
            state,
            device,
            identity,
            _paths: paths,
            _thread: PhantomData,
        };
        // SAFETY: newly created native stream, current live run loop and mode.
        unsafe {
            fs::FSEventStreamScheduleWithRunLoop(native, runloop, cf::kCFRunLoopDefaultMode);
        }
        // SAFETY: scheduled stream, start return is explicitly checked.
        if unsafe { fs::FSEventStreamStart(native) } == 0 {
            stream.stop();
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "native event stream could not start",
            ));
        }
        Ok(stream)
    }

    pub fn checkpoint(&mut self, cancelled: &AtomicBool, timeout: Duration) -> io::Result<Batch> {
        let native = self
            .native
            .ok_or_else(|| io::Error::other("event stream stopped"))?;
        if cancelled.load(Ordering::Relaxed) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let deadline = Instant::now() + timeout;
        loop {
            if cancelled.load(Ordering::Relaxed) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            // SAFETY: only runs callbacks for a short slice on their owning thread.
            let loop_result = unsafe { CFRunLoopRunInMode(cf::kCFRunLoopDefaultMode, 0.01, 1) };
            // SAFETY: the stream remains live throughout this method.
            let latest = unsafe { fs::FSEventStreamGetLatestEventId(native) };
            if self.state.get().history_done {
                // SAFETY: live stream on its scheduling thread, state outlives
                // every callback. This blocking call runs only in the child;
                // Client enforces cancellation/deadline by terminating it.
                unsafe {
                    fs::FSEventStreamFlushSync(native);
                }
                break;
            }
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    format!(
                        "event history checkpoint timed out (history_done={}, observed={}, native={}, runloop={}, device={})",
                        self.state.get().history_done,
                        self.state.get().latest,
                        latest,
                        loop_result,
                        self.device
                    ),
                ));
            }
        }
        if volume_identity(self.device)? != self.identity {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "event-store identity changed during checkpoint",
            ));
        }
        self.state.get_mut().bytes = 0;
        Ok(Batch {
            cursor: Cursor {
                volume_identity: self.identity.clone(),
                event_id: self.state.get().latest,
            },
            events: std::mem::take(&mut self.state.get_mut().events),
            lost: self.state.get().lost,
            outside_hardlink: self.state.get().outside_hardlink,
            mount_changed: self.state.get().mount_changed,
        })
    }

    pub fn stop(&mut self) {
        if let Some(native) = self.native.take() {
            // SAFETY: single-threaded ownership, no callback active while this
            // method runs. State remains alive until after release completes.
            unsafe {
                fs::FSEventStreamStop(native);
                fs::FSEventStreamUnscheduleFromRunLoop(
                    native,
                    self.runloop,
                    cf::kCFRunLoopDefaultMode,
                );
                fs::FSEventStreamInvalidate(native);
                fs::FSEventStreamRelease(native);
            }
        }
    }
}
impl Drop for Stream {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn state() -> State {
        State {
            root: "parent/root".into(),
            events: vec![],
            bytes: 0,
            latest: 1,
            history_done: false,
            lost: false,
            outside_hardlink: false,
            mount_changed: false,
        }
    }
    #[test]
    fn historical_ancestor_creation_is_not_a_move_of_an_existing_root() {
        let mut s = state();
        s.event(
            b"parent",
            fs::kFSEventStreamEventFlagItemCreated | fs::kFSEventStreamEventFlagItemIsDir,
            1,
        );
        assert!(!s.lost);
    }
    #[test]
    fn ancestor_rename_removal_and_coalescing_lose_coverage() {
        for flags in [
            fs::kFSEventStreamEventFlagItemRenamed,
            fs::kFSEventStreamEventFlagItemRemoved,
            fs::kFSEventStreamEventFlagMustScanSubDirs,
        ] {
            let mut s = state();
            s.event(b"parent", flags, 2);
            assert!(s.lost);
        }
    }
}

#[cfg(test)]
mod callback_ownership_tests {
    use super::*;
    #[test]
    fn callback_allocation_survives_owner_moves_and_is_released_once() {
        struct Value {
            number: u32,
            drops: Rc<std::cell::Cell<u32>>,
        }
        impl Drop for Value {
            fn drop(&mut self) {
                self.drops.set(self.drops.get() + 1)
            }
        }
        let drops = Rc::new(std::cell::Cell::new(0));
        let owned = CallbackState::new(Value {
            number: 0,
            drops: drops.clone(),
        });
        let callback = owned.as_ptr();
        let mut holder = Some(owned);
        let mut moved = holder.take().unwrap();
        assert!(holder.is_none());
        // SAFETY: the raw-owned allocation outlives this callback, with no active reference.
        unsafe {
            (*callback).number = 42;
        }
        assert_eq!(moved.get().number, 42);
        moved.get_mut().number = 7;
        // SAFETY: prior temporary borrows ended; allocation still belongs to moved.
        assert_eq!(unsafe { (*callback).number }, 7);
        assert_eq!(drops.get(), 0);
        drop(moved);
        assert_eq!(drops.get(), 1);
    }
}
