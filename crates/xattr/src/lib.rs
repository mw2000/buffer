#![doc = include_str!("../README.md")]

use std::ffi::OsStr;
use std::io;
use std::path::Path;

/// Sets extended attribute `name` on `path`, without following a symlink.
///
/// # Errors
///
/// Fails as `lsetxattr(2)` does; always fails off Unix.
pub fn set(path: impl AsRef<Path>, name: impl AsRef<OsStr>, value: &[u8]) -> io::Result<()> {
    #[cfg(unix)]
    {
        use rustix::fs::{XattrFlags, lsetxattr};
        Ok(lsetxattr(path.as_ref(), name.as_ref(), value, XattrFlags::empty())?)
    }
    #[cfg(not(unix))]
    {
        let _ = (path, name, value);
        Err(io::Error::from(io::ErrorKind::Unsupported))
    }
}
