//! Protects staged saves on Windows before document bytes reach the temporary file.
//!
//! A new file can inherit broader permissions than the document it replaces.
//! Copy the original discretionary ACL to the empty staging file and check
//! that its encryption state matches the original before any text is written.

use std::{
    fs::Metadata,
    io,
    os::windows::{ffi::OsStrExt, fs::MetadataExt},
    path::Path,
    ptr,
};

use tempfile::NamedTempFile;
use windows_sys::Win32::{
    Foundation::ERROR_INSUFFICIENT_BUFFER,
    Security::{
        DACL_SECURITY_INFORMATION, GetFileSecurityW, GetSecurityDescriptorControl,
        PROTECTED_DACL_SECURITY_INFORMATION, SE_DACL_PROTECTED, SetFileSecurityW,
    },
    Storage::FileSystem::FILE_ATTRIBUTE_ENCRYPTED,
};

/// Copies access rules to the empty replacement without weakening encryption.
///
/// # Errors
///
/// Returns an error if the files disagree on encryption or Windows cannot
/// read or apply the original discretionary ACL.
pub(super) fn protect_replacement(
    source: &Path,
    metadata: &Metadata,
    replacement: &NamedTempFile,
) -> io::Result<()> {
    let encrypted =
        |metadata: &Metadata| metadata.file_attributes() & FILE_ATTRIBUTE_ENCRYPTED != 0;
    if encrypted(metadata) != encrypted(&replacement.as_file().metadata()?) {
        return Err(io::Error::other(
            "The temporary file would change the document's encryption",
        ));
    }

    let source = wide_path(source);
    let destination = wide_path(replacement.path());
    let mut bytes = 0;
    // SAFETY: The source path is NUL-terminated and the output size pointer
    // is valid. A null descriptor and zero length query the required size.
    let queried = unsafe {
        GetFileSecurityW(
            source.as_ptr(),
            DACL_SECURITY_INFORMATION,
            ptr::null_mut(),
            0,
            &mut bytes,
        )
    };
    let error = io::Error::last_os_error();
    if queried != 0 || error.raw_os_error() != Some(ERROR_INSUFFICIENT_BUFFER as i32) || bytes == 0
    {
        return Err(error);
    }

    let mut storage = vec![0_usize; (bytes as usize).div_ceil(size_of::<usize>())];
    let descriptor = storage.as_mut_ptr().cast();
    let mut written = 0;
    // SAFETY: The descriptor storage is aligned, writable, and at least
    // `bytes` bytes long. All other pointers remain valid for the call.
    if unsafe {
        GetFileSecurityW(
            source.as_ptr(),
            DACL_SECURITY_INFORMATION,
            descriptor,
            bytes,
            &mut written,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }

    let mut control = 0;
    let mut revision = 0;
    // SAFETY: The preceding successful call populated a valid security
    // descriptor. Both output pointers refer to initialized local storage.
    if unsafe { GetSecurityDescriptorControl(descriptor, &mut control, &mut revision) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut information = DACL_SECURITY_INFORMATION;
    if control & SE_DACL_PROTECTED != 0 {
        information |= PROTECTED_DACL_SECURITY_INFORMATION;
    }
    // SAFETY: The descriptor remains alive and the destination is a
    // NUL-terminated path to the empty temporary file.
    if unsafe { SetFileSecurityW(destination.as_ptr(), information, descriptor) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn wide_path(path: &Path) -> Vec<u16> {
    path.as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}
