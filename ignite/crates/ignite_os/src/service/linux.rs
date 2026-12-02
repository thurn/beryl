//! The Linux half of `service`: none. A Linux machine that runs Ignite is an ephemeral one that
//! someone else starts, such as a cloud container, so there is no login service to register.
//! Installing and uninstalling do nothing, and nothing is ever installed.

use std::io;
use std::path::Path;

use super::Service;
use crate::Native;

impl Service for Native {
    fn install(&self, _executable: &Path, _args: &[String]) -> io::Result<()> {
        Ok(())
    }

    fn uninstall(&self) -> io::Result<()> {
        Ok(())
    }

    fn is_installed(&self) -> io::Result<bool> {
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_no_login_service_before_and_after_installing() {
        let executable = Path::new("/usr/local/bin/ignite");
        assert!(!Native.is_installed().unwrap());
        Native.install(executable, &[]).unwrap();
        assert!(!Native.is_installed().unwrap());
        assert!(!Native.hub_installed().unwrap());
        assert!(!Native.daemon_running().is_ok_and(|running| running));
        Native.uninstall().unwrap();
    }
}
