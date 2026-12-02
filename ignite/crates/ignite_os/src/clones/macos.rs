//! Clone a directory and its contents on APFS.

use std::ffi::CString;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use super::Clones;
use crate::Native;

/// `clonefile`'s flag that clones a symbolic link as a link instead of what it points at, from
/// `<sys/clonefile.h>`, which the `libc` crate does not define.
const CLONE_NOFOLLOW: u32 = 0x0001;

impl Clones for Native {
    /// The startup disk is APFS on every Mac Ignite runs on, and `std::fs::copy` clones there
    /// (it calls `fclonefileat` first).
    fn copies_are_clones(&self, _path: &Path) -> bool {
        true
    }

    /// `clonefile(2)` clones a directory hierarchy as if each entry were cloned on its own.
    fn clone_tree(&self, from: &Path, to: &Path) -> io::Result<()> {
        let c_path = |path: &Path| {
            CString::new(path.as_os_str().as_bytes())
                .map_err(|_| io::Error::other("a path holds a NUL byte"))
        };
        let (source, target) = (c_path(from)?, c_path(to)?);
        // SAFETY: both paths are NUL-terminated and outlive the call.
        let status = unsafe { libc::clonefile(source.as_ptr(), target.as_ptr(), CLONE_NOFOLLOW) };
        if status == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }
}
