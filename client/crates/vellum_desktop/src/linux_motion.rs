//! The Linux reduce-motion preference: GNOME's `org.gnome.desktop.interface enable-animations`,
//! read with `gsettings`. The read runs on a thread, because starting a process must not make a
//! frame wait, and its answer reaches the event loop as `UserEvent::ReduceMotion`.

use std::ffi::OsStr;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

use winit::event_loop::EventLoopProxy;

use crate::window::UserEvent;

/// What a reading is still in flight, so a burst of focus changes starts one process, not many.
static READING: AtomicBool = AtomicBool::new(false);

/// Whether the player turned animations off, from the text `gsettings get` prints: `true` or
/// `false` for `enable-animations`. `None` for anything else.
pub(crate) fn parse(output: &str) -> Option<bool> {
    match output.trim() {
        "true" => Some(false),
        "false" => Some(true),
        _ => None,
    }
}

/// Runs `program` as `gsettings` and returns whether it says to reduce motion, or `None` when the
/// program is missing, fails, or prints something else.
pub(crate) fn read_with(program: &OsStr) -> Option<bool> {
    let output = Command::new(program)
        .args(["get", "org.gnome.desktop.interface", "enable-animations"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    parse(std::str::from_utf8(&output.stdout).ok()?)
}

/// Reads the preference on a new thread and sends the answer to the event loop. Does nothing
/// while an earlier reading has not finished, and nothing is sent when `gsettings` is absent.
pub(crate) fn refresh(proxy: &EventLoopProxy<UserEvent>) {
    if READING.swap(true, Ordering::AcqRel) {
        return;
    }
    let proxy = proxy.clone();
    let spawned = std::thread::Builder::new()
        .name("motion".into())
        .spawn(move || {
            let reduced = read_with(OsStr::new("gsettings"));
            READING.store(false, Ordering::Release);
            if let Some(reduced) = reduced {
                let _ = proxy.send_event(UserEvent::ReduceMotion(reduced));
            }
        });
    if spawned.is_err() {
        READING.store(false, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[test]
    fn enabled_animations_do_not_reduce_motion_and_disabled_ones_do() {
        assert_eq!(parse("true\n"), Some(false));
        assert_eq!(parse("false\n"), Some(true));
        assert_eq!(parse("'unexpected'\n"), None);
        assert_eq!(parse(""), None);
    }

    #[test]
    fn a_fake_gsettings_is_asked_for_the_setting_and_a_missing_one_gives_none() {
        let dir = std::env::temp_dir().join(format!("vellum-gsettings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let fake = dir.join("gsettings");
        std::fs::write(
            &fake,
            "#!/bin/sh\n[ \"$*\" = \"get org.gnome.desktop.interface enable-animations\" ] || exit 1\necho false\n",
        )
        .unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(read_with(fake.as_os_str()), Some(true));
        assert_eq!(read_with(OsStr::new("/nonexistent/gsettings")), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
