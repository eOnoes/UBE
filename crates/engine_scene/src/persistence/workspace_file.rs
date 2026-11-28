use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::Path;

/// Publish a single authored workspace file through a synced, exclusive sibling.
/// Preserve the destination permissions when replacing an existing regular file.
pub fn publish(path: &Path, write: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<()> {
    let previous = match fs::symlink_metadata(path) {
        Ok(meta) => {
            if !meta.is_file() || meta.permissions().readonly() {
                return Err(io::Error::other(
                    "expected a writable regular workspace scene",
                ));
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                use windows_sys::Win32::Storage::FileSystem::{
                    FILE_ATTRIBUTE_ENCRYPTED, FILE_ATTRIBUTE_REPARSE_POINT,
                };
                if meta.file_attributes()
                    & (FILE_ATTRIBUTE_ENCRYPTED | FILE_ATTRIBUTE_REPARSE_POINT)
                    != 0
                {
                    return Err(io::Error::other("expected a plain workspace scene"));
                }
            }
            Some(OpenOptions::new().read(true).write(true).open(path)?)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    let id = engine_core::AssetId::random().map_err(|error| io::Error::other(error.to_string()))?;
    let staging = path.with_file_name(format!(".ube-scene-{id}.tmp"));
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::{Foundation::GENERIC_WRITE, Storage::FileSystem::WRITE_DAC};
        options.access_mode(GENERIC_WRITE | WRITE_DAC).share_mode(0);
    }
    let mut file = options.open(&staging)?;
    let result = (|| {
        if let Some(original) = &previous {
            #[cfg(windows)]
            copy_access_rules(original, &file)?;
            #[cfg(unix)]
            file.set_permissions(original.metadata()?.permissions())?;
        }
        write(&mut file)?;
        file.sync_all()
    })();
    drop(file);
    let result = result.and_then(|()| fs::rename(&staging, path));
    if result.is_err() {
        let _ = fs::remove_file(staging);
    }
    result
}

#[cfg(windows)]
fn copy_access_rules(original: &File, staging: &File) -> io::Result<()> {
    use std::os::windows::io::AsRawHandle;
    use std::ptr::null_mut;
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::{
        Authorization::{GetSecurityInfo, SE_FILE_OBJECT, SetSecurityInfo},
        DACL_SECURITY_INFORMATION, GetSecurityDescriptorControl,
        PROTECTED_DACL_SECURITY_INFORMATION, SE_DACL_PROTECTED,
        UNPROTECTED_DACL_SECURITY_INFORMATION,
    };
    let mut descriptor = null_mut();
    let mut acl = null_mut();
    // Both handles remain open throughout. GetSecurityInfo allocates one
    // descriptor, which owns its ACL and is freed after the last use below.
    let error = unsafe {
        GetSecurityInfo(
            original.as_raw_handle(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            &mut acl,
            null_mut(),
            &mut descriptor,
        )
    };
    if error != 0 {
        return Err(io::Error::from_raw_os_error(error as i32));
    }
    let result = (|| {
        let mut control = 0;
        let mut revision = 0;
        if unsafe { GetSecurityDescriptorControl(descriptor, &mut control, &mut revision) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let inheritance = if control & SE_DACL_PROTECTED != 0 {
            PROTECTED_DACL_SECURITY_INFORMATION
        } else {
            UNPROTECTED_DACL_SECURITY_INFORMATION
        };
        let error = unsafe {
            SetSecurityInfo(
                staging.as_raw_handle(),
                SE_FILE_OBJECT,
                DACL_SECURITY_INFORMATION | inheritance,
                null_mut(),
                null_mut(),
                acl,
                null_mut(),
            )
        };
        if error != 0 {
            return Err(io::Error::from_raw_os_error(error as i32));
        }
        Ok(())
    })();
    unsafe { LocalFree(descriptor) };
    result
}

#[cfg(test)]
mod tests;
