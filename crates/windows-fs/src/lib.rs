//! Read-only Windows metadata bridge. No file content is read.
#![cfg(windows)]
use std::{
    ffi::OsString,
    fs::{File, OpenOptions},
    io,
    mem::size_of,
    os::windows::{ffi::OsStringExt, fs::OpenOptionsExt, io::AsRawHandle},
    path::{Path, PathBuf},
};
use windows_sys::Win32::Storage::FileSystem::*;

pub struct Info {
    pub identity: (u64, u128),
    pub allocated: u64,
    pub links: u64,
    pub directory: bool,
    pub reparse: bool,
    pub modified_ns: i128,
    pub changed_ns: i128,
}

/// Open the entry itself, including directory/reparse metadata, with no recall.
pub fn open(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL,
        )
        .open(path)
}

pub fn info(file: &File) -> io::Result<Info> {
    let handle = file.as_raw_handle();
    // SAFETY: live borrowed handle, initialized SDK structs, exact buffer sizes.
    let (basic, standard, identity) = unsafe {
        let mut basic: FILE_BASIC_INFO = std::mem::zeroed();
        let mut standard: FILE_STANDARD_INFO = std::mem::zeroed();
        let mut identity: FILE_ID_INFO = std::mem::zeroed();
        if GetFileInformationByHandleEx(
            handle,
            FileBasicInfo,
            (&mut basic as *mut FILE_BASIC_INFO).cast(),
            size_of::<FILE_BASIC_INFO>() as u32,
        ) == 0
            || GetFileInformationByHandleEx(
                handle,
                FileStandardInfo,
                (&mut standard as *mut FILE_STANDARD_INFO).cast(),
                size_of::<FILE_STANDARD_INFO>() as u32,
            ) == 0
            || GetFileInformationByHandleEx(
                handle,
                FileIdInfo,
                (&mut identity as *mut FILE_ID_INFO).cast(),
                size_of::<FILE_ID_INFO>() as u32,
            ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        (basic, standard, identity)
    };
    let reparse = basic.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0;
    let directory = standard.Directory != 0 && !reparse;
    let mut allocated = standard.AllocationSize;
    if !directory
        && !reparse
        && basic.FileAttributes & (FILE_ATTRIBUTE_COMPRESSED | FILE_ATTRIBUTE_SPARSE_FILE) != 0
    {
        // SAFETY: same borrowed handle and initialized SDK struct with exact size.
        let compressed = unsafe {
            let mut result: FILE_COMPRESSION_INFO = std::mem::zeroed();
            if GetFileInformationByHandleEx(
                handle,
                FileCompressionInfo,
                (&mut result as *mut FILE_COMPRESSION_INFO).cast(),
                size_of::<FILE_COMPRESSION_INFO>() as u32,
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            result
        };
        allocated = compressed.CompressedFileSize;
    }
    Ok(Info {
        identity: (
            identity.VolumeSerialNumber,
            u128::from_le_bytes(identity.FileId.Identifier),
        ),
        allocated: u64::try_from(allocated).map_err(|_| io::Error::other("Negative allocation"))?,
        links: u64::from(standard.NumberOfLinks),
        directory,
        reparse,
        modified_ns: i128::from(basic.LastWriteTime) * 100,
        changed_ns: i128::from(basic.ChangeTime) * 100,
    })
}

/// Obtain the current final path of an open handle, including after a rename.
pub fn path(file: &File) -> io::Result<PathBuf> {
    let mut buffer = vec![0_u16; 512];
    loop {
        // SAFETY: live handle and writable UTF-16 buffer of the supplied length.
        let size = unsafe {
            GetFinalPathNameByHandleW(
                file.as_raw_handle(),
                buffer.as_mut_ptr(),
                buffer.len() as u32,
                FILE_NAME_NORMALIZED | VOLUME_NAME_DOS,
            )
        } as usize;
        if size == 0 {
            return Err(io::Error::last_os_error());
        }
        if size < buffer.len() {
            return Ok(PathBuf::from(OsString::from_wide(&buffer[..size])));
        }
        if size > 32768 {
            return Err(io::Error::other("Unsupported path length"));
        }
        buffer.resize(size + 1, 0);
    }
}
