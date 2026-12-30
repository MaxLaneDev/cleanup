use std::collections::HashSet;
use std::ffi::{CStr, c_char, c_void};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use objc2_foundation::{NSArray, NSString};

// CoreServices/FSEvents.h. Without UseCFTypes the callback receives a char **.
type Stream = *mut c_void;
type Callback =
    unsafe extern "C" fn(Stream, *mut c_void, usize, *const *const c_char, *const u32, *const u64);

#[repr(C)]
struct Context {
    version: isize,
    info: *mut c_void,
    retain: unsafe extern "C" fn(*const c_void) -> *const c_void,
    release: unsafe extern "C" fn(*const c_void),
    description: Option<unsafe extern "C" fn(*const c_void) -> *const c_void>,
}

#[link(name = "CoreServices", kind = "framework")]
unsafe extern "C" {
    fn FSEventsGetCurrentEventId() -> u64;
    fn FSEventStreamCreate(
        allocator: *const c_void,
        callback: Callback,
        context: *mut Context,
        paths: *const NSArray<NSString>,
        since: u64,
        latency: f64,
        flags: u32,
    ) -> Stream;
    fn FSEventStreamSetDispatchQueue(stream: Stream, queue: *mut c_void);
    fn FSEventStreamStart(stream: Stream) -> u8;
    fn FSEventStreamStop(stream: Stream);
    fn FSEventStreamInvalidate(stream: Stream);
    fn FSEventStreamRelease(stream: Stream);
    fn dispatch_queue_create(label: *const c_char, attr: *const c_void) -> *mut c_void;
    fn dispatch_release(queue: *mut c_void);
}

#[derive(Default)]
pub(super) struct Changes {
    pub directories: HashSet<PathBuf>,
    pub removed: HashSet<PathBuf>,
    pub lost: bool,
    marker: Option<PathBuf>,
    coarse: bool,
}

impl Changes {
    fn record(&mut self, relative: &Path, flags: u32) {
        const LIMIT: usize = 8192;
        const IS_DIR: u32 = 0x20000;
        const CREATED_REMOVED_RENAMED: u32 = 0x100 | 0x200 | 0x800;
        let directory = if flags & IS_DIR != 0 {
            relative
        } else {
            relative.parent().unwrap_or(relative)
        };
        // A large recursive removal can report every leaf. Coalesce to the
        // affected top-level branches instead of discarding unrelated results.
        if !self.coarse && self.directories.len() >= LIMIT {
            self.coarse = true;
            self.removed.clear();
            for path in self.directories.drain() {
                if let Some(first) = path.iter().next() {
                    self.removed.insert(first.into());
                }
            }
        }
        if self.coarse {
            if let Some(first) = directory.iter().next() {
                self.removed.insert(first.into());
                self.lost = self.removed.len() > LIMIT;
            }
        } else {
            if flags & IS_DIR != 0 && flags & CREATED_REMOVED_RENAMED != 0 {
                self.removed.insert(relative.to_owned());
            }
            self.directories.insert(directory.to_owned());
        }
    }
}

struct Inbox {
    root: PathBuf,
    markers: PathBuf,
    changes: Mutex<Changes>,
    delivered: Condvar,
}

unsafe extern "C" fn retain(info: *const c_void) -> *const c_void {
    // SAFETY: the creating Arc and the stream's retain/release pair own the inbox.
    unsafe { Arc::increment_strong_count(info.cast::<Inbox>()) };
    info
}

unsafe extern "C" fn release(info: *const c_void) {
    // SAFETY: balances the stream's retain, after outstanding callbacks have finished.
    unsafe { Arc::decrement_strong_count(info.cast::<Inbox>()) };
}

unsafe extern "C" fn receive(
    _: Stream,
    info: *mut c_void,
    count: usize,
    paths: *const *const c_char,
    flags: *const u32,
    _: *const u64,
) {
    // SAFETY: FSEvents retains the context and supplies count path/flag pairs until return.
    let inbox = unsafe { &*info.cast::<Inbox>() };
    let mut changes = inbox.changes.lock().unwrap_or_else(|e| e.into_inner());
    for i in 0..count {
        let flags = unsafe { *flags.add(i) };
        // MustScanSubDirs, dropped events, wrapped IDs, root, or mount changes.
        if flags & 0xef != 0 || changes.lost {
            changes.lost = true;
            break;
        }
        if flags & 0x10 != 0 {
            continue; // HistoryDone is a stream marker, not a path change.
        }
        let bytes = unsafe { CStr::from_ptr(*paths.add(i)) }.to_bytes();
        let path = Path::new(std::ffi::OsStr::from_bytes(bytes));
        if path.starts_with(&inbox.markers) {
            if changes.marker.as_deref() == Some(path) {
                changes.marker = None;
            }
            continue;
        }
        let Some(relative) = path.strip_prefix(&inbox.root).ok() else {
            changes.lost = true;
            break;
        };
        changes.record(relative, flags);
    }
    if changes.marker.is_none() || changes.lost {
        inbox.delivered.notify_one();
    }
}

pub(super) struct Watch {
    stream: Stream,
    inbox: Arc<Inbox>,
    _markers: tempfile::TempDir,
}

// SAFETY: the stream is owned exclusively, never accessed by its dispatch callback.
unsafe impl Send for Watch {}

impl Watch {
    pub fn start(root: &Path) -> Option<Self> {
        let root = root.canonicalize().ok()?;
        let temp = tempfile::tempdir().ok()?;
        let markers = temp.path().canonicalize().ok()?;
        let name = NSString::from_str(root.to_str()?);
        let barrier = NSString::from_str(markers.to_str()?);
        let paths = NSArray::from_slice(&[&*name, &*barrier]);
        let inbox = Arc::new(Inbox {
            root,
            markers,
            changes: Mutex::default(),
            delivered: Condvar::new(),
        });
        let mut context = Context {
            version: 0,
            info: Arc::as_ptr(&inbox).cast_mut().cast(),
            retain,
            release,
            description: None,
        };
        // SAFETY: Create copies the context and retains its info. The stream retains
        // the private serial queue. Only the background worker waits for events.
        unsafe {
            let stream = FSEventStreamCreate(
                ptr::null(),
                receive,
                &mut context,
                &*paths,
                // Cover changes during registration without waiting for a marker before scanning.
                FSEventsGetCurrentEventId(),
                0.001,
                0x02 | 0x04 | 0x10,
            ); // NoDefer | WatchRoot | FileEvents
            if stream.is_null() {
                return None;
            }
            let queue = dispatch_queue_create(c"cleanup.disk-events".as_ptr(), ptr::null());
            if queue.is_null() {
                FSEventStreamRelease(stream);
                return None;
            }
            FSEventStreamSetDispatchQueue(stream, queue);
            dispatch_release(queue);
            if FSEventStreamStart(stream) == 0 {
                FSEventStreamInvalidate(stream);
                FSEventStreamRelease(stream);
                return None;
            }
            Some(Self {
                stream,
                inbox,
                _markers: temp,
            })
        }
    }

    pub fn drain(&mut self) -> Changes {
        // FlushSync can return before the kernel has passed a recent write to fseventsd.
        // Wait for our own later event on the same stream, never for a fixed delay.
        let mut changes = self.inbox.changes.lock().unwrap();
        let Ok(marker) = tempfile::NamedTempFile::new_in(&self.inbox.markers) else {
            changes.lost = true;
            return std::mem::take(&mut *changes);
        };
        changes.marker = Some(marker.path().to_owned());
        let (mut changes, _) = self
            .inbox
            .delivered
            .wait_timeout_while(changes, Duration::from_millis(500), |pending| {
                pending.marker.is_some() && !pending.lost
            })
            .unwrap();
        changes.lost |= changes.marker.is_some();
        std::mem::take(&mut *changes)
    }
}

#[test]
fn large_deletion_invalidates_only_the_affected_subtrees() {
    let mut changes = Changes::default();
    for i in 0..10_000 {
        changes.record(&PathBuf::from(format!("removed/{i}/file")), 0x200);
    }
    changes.record(Path::new("edited/nested/file"), 0x1000);
    assert!(!changes.lost);
    assert_eq!(
        changes.removed,
        HashSet::from(["removed".into(), "edited".into()])
    );
}

impl Drop for Watch {
    fn drop(&mut self) {
        // SAFETY: sole owner of a started stream, stopped and released exactly once.
        unsafe {
            FSEventStreamStop(self.stream);
            FSEventStreamInvalidate(self.stream);
            FSEventStreamRelease(self.stream);
        }
    }
}
