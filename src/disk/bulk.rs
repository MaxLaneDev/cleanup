use super::Usage;
use std::ffi::{CStr, OsStr, c_int, c_void};
use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::{ffi::OsStrExt, fs::OpenOptionsExt};
use std::path::Path;

// Darwin <sys/attr.h>, <sys/vnode.h>, and <sys/fcntl.h>.
const ATTR_CMN_NAME: u32 = 0x0000_0001;
const ATTR_CMN_DEVID: u32 = 0x0000_0002;
const ATTR_CMN_OBJTYPE: u32 = 0x0000_0008;
const ATTR_CMN_FILEID: u32 = 0x0200_0000;
const ATTR_CMN_ERROR: u32 = 0x2000_0000;
const ATTR_CMN_RETURNED_ATTRS: u32 = 0x8000_0000;
const COMMON: u32 =
    ATTR_CMN_NAME | ATTR_CMN_DEVID | ATTR_CMN_OBJTYPE | ATTR_CMN_FILEID | ATTR_CMN_RETURNED_ATTRS;
const DIR: u32 = 0x0000_0004 | 0x0000_0008; // ATTR_DIR_MOUNTSTATUS | ATTR_DIR_ALLOCSIZE
const FILE: u32 = 0x0000_0001 | 0x0000_0004; // ATTR_FILE_LINKCOUNT | ATTR_FILE_ALLOCSIZE
const VREG: u32 = 1;
const VDIR: u32 = 2;
const O_DIRECTORY: i32 = 0x0010_0000;
const O_NOFOLLOW: i32 = 0x0000_0100;

#[repr(C)]
struct AttrList {
    bitmap_count: u16,
    reserved: u16,
    common: u32,
    volume: u32,
    directory: u32,
    file: u32,
    fork: u32,
}

unsafe extern "C" {
    fn getattrlistbulk(
        fd: c_int,
        attrs: *mut AttrList,
        buf: *mut c_void,
        len: usize,
        options: u64,
    ) -> c_int;
}

#[repr(align(8))]
struct Buffer([u8; 8192]);

pub(super) struct Bulk {
    dir: File,
    buffer: Box<Buffer>,
    offset: usize,
    remaining: usize,
    finished: bool,
}

impl Bulk {
    pub(super) fn open(path: &Path) -> io::Result<Option<Self>> {
        let dir = OpenOptions::new()
            .read(true)
            .custom_flags(O_DIRECTORY | O_NOFOLLOW)
            .open(path)?;
        let mut bulk = Self {
            dir,
            buffer: Box::new(Buffer([0; 8192])),
            offset: 0,
            remaining: 0,
            finished: false,
        };
        // Retry with read_dir only before producing any entries, e.g. on volumes
        // that don't support the call or where reading attributes needs more access.
        Ok(bulk.fill().is_ok().then_some(bulk))
    }

    fn fill(&mut self) -> io::Result<()> {
        let mut attrs = AttrList {
            bitmap_count: 5,
            reserved: 0,
            common: COMMON | ATTR_CMN_ERROR,
            volume: 0,
            directory: DIR,
            file: FILE,
            fork: 0,
        };
        let buffer = &mut self.buffer.0;
        // SAFETY: the directory fd is live, attrs has the Darwin ABI layout,
        // and buffer is writable, aligned and valid for the supplied length.
        let count = unsafe {
            getattrlistbulk(
                self.dir.as_raw_fd(),
                &mut attrs,
                buffer.as_mut_ptr().cast(),
                buffer.len(),
                0,
            )
        };
        self.finished = count <= 0;
        if count < 0 {
            return Err(io::Error::last_os_error());
        }
        self.remaining = count as usize;
        self.offset = 0;
        Ok(())
    }

    pub(super) fn next(&mut self) -> io::Result<Option<(&OsStr, Option<Usage>)>> {
        if self.remaining == 0 && !self.finished {
            self.fill()?;
        }
        if self.remaining == 0 {
            return Ok(None);
        }
        let tail = &self.buffer.0[self.offset..];
        let Some(record) = u32_at(tail, 0)
            .filter(|n| *n >= 24)
            .and_then(|n| tail.get(..n as usize))
        else {
            self.remaining = 0;
            self.finished = true;
            return Err(io::ErrorKind::InvalidData.into());
        };
        self.remaining -= 1;
        self.offset += record.len();
        decode(record)
            .map(Some)
            .ok_or_else(|| io::ErrorKind::InvalidData.into())
    }
}

fn u32_at(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_ne_bytes(
        bytes.get(offset..offset + 4)?.try_into().ok()?,
    ))
}

fn decode(record: &[u8]) -> Option<(&OsStr, Option<Usage>)> {
    // Record length, five returned-attribute bitmaps, optional errno, then name reference.
    let common = u32_at(record, 4)?;
    if common & ATTR_CMN_NAME == 0 {
        return None;
    }
    let has_error = common & ATTR_CMN_ERROR != 0;
    let name_ref = if has_error { 28 } else { 24 };
    let name_at = name_ref + u32_at(record, name_ref)? as usize;
    let name_end = name_at + u32_at(record, name_ref + 4)? as usize;
    let name = CStr::from_bytes_with_nul(record.get(name_at..name_end)?)
        .ok()?
        .to_bytes();
    if name.is_empty() || matches!(name, b"." | b"..") || name.contains(&b'/') {
        return None;
    }
    let name = OsStr::from_bytes(name);

    let usage = (|| {
        let fields = name_ref + 8;
        if common & !ATTR_CMN_ERROR != COMMON || (has_error && u32_at(record, 24)? != 0) {
            return None;
        }
        // Both layouts end with a 32-bit field and the allocation size. A mount
        // point may describe the underlying directory, so always lstat it.
        let flags_or_links = u32_at(record, fields + 16)?;
        let is_dir = match u32_at(record, fields + 4)? {
            VDIR if u32_at(record, 12)? == DIR && flags_or_links == 0 => true,
            VREG if u32_at(record, 16)? == FILE => false,
            _ => return None,
        };
        let device = u32_at(record, fields)? as i32 as u64;
        let inode = u64::from_ne_bytes(record.get(fields + 8..fields + 16)?.try_into().ok()?);
        let allocated = i64::from_ne_bytes(record.get(fields + 20..fields + 28)?.try_into().ok()?);
        // Darwin stat rounds the same va_total_alloc field to 512-byte blocks.
        let bytes = u64::try_from(allocated).ok()?.div_ceil(512) * 512;
        Some(Usage {
            device,
            hardlink: (flags_or_links > 1).then_some((inode, u64::from(flags_or_links))),
            bytes,
            is_dir,
            is_file: !is_dir,
        })
    })();
    Some((name, usage))
}

#[test]
fn bulk_directory_needs_both_size_and_clear_mount_status() {
    let mut record = [0u8; 64];
    record[4..8].copy_from_slice(&COMMON.to_ne_bytes());
    record[12..16].copy_from_slice(&DIR.to_ne_bytes());
    record[24..28].copy_from_slice(&36u32.to_ne_bytes());
    record[28..32].copy_from_slice(&4u32.to_ne_bytes());
    record[36..40].copy_from_slice(&VDIR.to_ne_bytes());
    record[52..60].copy_from_slice(&4096i64.to_ne_bytes());
    record[60..].copy_from_slice(b"dir\0");
    let usage = decode(&record).unwrap().1.unwrap();
    assert!(usage.is_dir && !usage.is_file);
    assert_eq!(usage.bytes, 4096);
    record[48] = 1;
    assert!(decode(&record).unwrap().1.is_none());
    record[48] = 0;
    record[12] = 8;
    assert!(decode(&record).unwrap().1.is_none());
}
