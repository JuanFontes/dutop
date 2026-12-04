//! Safe, thread-confined access to macOS persistent change history.
#![cfg(target_os = "macos")]
mod worker;
pub use worker::{Client, WORKER_ARG, worker_main};

use objc2_core_foundation::{self as cf, CFArray, CFRetained, CFRunLoop, CFString, CFUUID};
use objc2_core_services as fs;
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

fn volume_identity(device: libc::dev_t) -> io::Result<Vec<u8>> {
    // SAFETY: a scalar native device ID; the Copy result is owned by CFRetained.
    let uuid = unsafe { fs::FSEventsCopyUUIDForDevice(device) }
        .ok_or_else(|| io::Error::other("event-store volume identity unavailable"))?;
    let text = CFUUID::new_string(None, Some(&uuid))
        .ok_or_else(|| io::Error::other("invalid event-store UUID"))?;
    // Preserve the existing uppercase, hyphenated UTF-8 cursor representation.
    Ok(text.to_string().into_bytes())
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

unsafe extern "C-unwind" fn callback(
    _: fs::ConstFSEventStreamRef,
    info: *mut c_void,
    count: usize,
    paths: ptr::NonNull<c_void>,
    flags: ptr::NonNull<fs::FSEventStreamEventFlags>,
    ids: ptr::NonNull<fs::FSEventStreamEventId>,
) {
    if info.is_null() {
        return;
    }
    // SAFETY: Stream owns this boxed state until native stop/invalidate/release;
    // callbacks only execute on its thread's run loop, never concurrently.
    let state = unsafe { &mut *info.cast::<State>() };
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        for index in 0..count {
            // SAFETY: FSEvents supplies count valid entries for these three arrays.
            let (path, flag, id) = unsafe {
                (
                    *paths.as_ptr().cast::<*const libc::c_char>().add(index),
                    *flags.as_ptr().add(index),
                    *ids.as_ptr().add(index),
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
    runloop: CFRetained<CFRunLoop>,
    runloop_mode: &'static CFString,
    state: CallbackState<State>,
    device: libc::dev_t,
    identity: Vec<u8>,
    _paths: CFRetained<CFArray<CFString>>,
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
        let mut context = fs::FSEventStreamContext {
            version: 0,
            info: state.as_ptr().cast(),
            retain: None,
            release: None,
            copyDescription: None,
        };
        // FSEvents.h requires the empty string (not ".") for a device root.
        let paths = CFArray::from_retained_objects(&[CFString::from_str("")]);
        let runloop = CFRunLoop::current()
            .ok_or_else(|| io::Error::other("current native run loop unavailable"))?;
        // SAFETY: CoreFoundation exports an immutable, process-lifetime mode.
        let runloop_mode = unsafe { cf::kCFRunLoopDefaultMode }
            .ok_or_else(|| io::Error::other("default native run-loop mode unavailable"))?;
        // SAFETY: context.info stays alive in Stream; paths stay owned. No CFTypes
        // means callback paths use the documented char** representation.
        let native = unsafe {
            fs::FSEventStreamCreateRelativeToDevice(
                None,
                Some(callback),
                &mut context,
                device,
                paths.as_opaque(),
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
        let mut stream = Self {
            native: Some(native),
            runloop,
            runloop_mode,
            state,
            device,
            identity,
            _paths: paths,
            _thread: PhantomData,
        };
        // Keep callbacks confined to the owning thread. Dispatch queues require
        // a separate concurrency migration; this legacy API is still supported.
        #[allow(deprecated)]
        // SAFETY: newly created native stream, current retained run loop and mode.
        unsafe {
            fs::FSEventStreamScheduleWithRunLoop(native, &stream.runloop, stream.runloop_mode);
        }
        // SAFETY: scheduled stream, start return is explicitly checked.
        if !unsafe { fs::FSEventStreamStart(native) } {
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
            // Only runs callbacks for a short slice on their owning thread.
            let loop_result = CFRunLoop::run_in_mode(Some(self.runloop_mode), 0.01, true);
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
                        loop_result.0,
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
                // Match the thread-confined scheduling above before release.
                #[allow(deprecated)]
                fs::FSEventStreamUnscheduleFromRunLoop(native, &self.runloop, self.runloop_mode);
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

    fn deliver(s: &mut State, path: Option<&CStr>, flags: u32, id: u64) {
        let mut paths = [path.map_or(ptr::null(), CStr::as_ptr)];
        let mut flags = [flags];
        let mut ids = [id];
        // SAFETY: State and all three one-element arrays stay live during the
        // callback. A present path is NUL-terminated; null exercises rejection.
        unsafe {
            callback(
                ptr::null(),
                ptr::from_mut(s).cast(),
                1,
                ptr::NonNull::new(paths.as_mut_ptr()).unwrap().cast(),
                ptr::NonNull::new(flags.as_mut_ptr()).unwrap(),
                ptr::NonNull::new(ids.as_mut_ptr()).unwrap(),
            );
        }
    }

    #[test]
    fn native_callback_preserves_path_bytes_and_history_control() {
        let mut s = state();
        let path = CString::new(b"parent/root/non-utf8-\xff".as_slice()).unwrap();
        deliver(
            &mut s,
            Some(&path),
            fs::kFSEventStreamEventFlagItemCreated,
            2,
        );
        deliver(&mut s, Some(c""), fs::kFSEventStreamEventFlagHistoryDone, 3);
        assert!(s.history_done);
        assert!(!s.lost);
        assert_eq!(s.latest, 3);
        assert_eq!(s.events.len(), 1);
        assert_eq!(
            s.events[0].relative.as_os_str().as_bytes(),
            b"non-utf8-\xff"
        );
    }

    #[test]
    fn native_callback_rejects_dropped_unknown_and_null_path_events() {
        for flags in [
            fs::kFSEventStreamEventFlagUserDropped,
            fs::kFSEventStreamEventFlagKernelDropped,
            fs::kFSEventStreamEventFlagEventIdsWrapped,
            0x8000_0000,
        ] {
            let mut s = state();
            deliver(&mut s, Some(c"parent/root"), flags, 2);
            assert!(s.lost, "flags={flags:#x}");
        }
        let mut s = state();
        deliver(&mut s, None, fs::kFSEventStreamEventFlagItemCreated, 2);
        assert!(s.lost);
        assert!(s.events.is_empty());
    }

    #[test]
    fn native_callback_marks_mount_changes_and_outside_hardlinks() {
        let mut s = state();
        deliver(
            &mut s,
            Some(c"elsewhere"),
            fs::kFSEventStreamEventFlagUnmount,
            2,
        );
        assert!(s.mount_changed);
        deliver(
            &mut s,
            Some(c"elsewhere/file"),
            fs::kFSEventStreamEventFlagItemIsHardlink,
            3,
        );
        assert!(s.outside_hardlink);
        assert!(s.events.is_empty());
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
