//! The Linux menu entry. The release tarball holds no `.desktop` file, so on a Linux desktop
//! start the library writes `$XDG_DATA_HOME/applications/com.playvellum.desktop` and its icon.
//! The library does this, not the host, because a library update reaches players and an
//! installed host does not.

use std::path::{Path, PathBuf};

/// The desktop entry's file name, which is also the application id and the icon's name.
pub const ENTRY_NAME: &str = "com.playvellum.desktop";
/// The icon's file name in the version folder, a 256x256 PNG.
pub const VERSION_ICON: &str = "icon.png";

/// `$XDG_DATA_HOME`, or `~/.local/share` when it is unset, empty or not absolute (the XDG Base
/// Directory specification says to ignore a relative path).
#[must_use]
pub fn data_home(xdg: Option<&str>, home: Option<&str>) -> Option<PathBuf> {
    match xdg {
        Some(dir) if Path::new(dir).is_absolute() => Some(PathBuf::from(dir)),
        _ => home
            .filter(|home| !home.is_empty())
            .map(|home| Path::new(home).join(".local/share")),
    }
}

/// The text of the desktop entry that starts `host`. A path with a space is quoted as the
/// Desktop Entry specification's `Exec` rules say.
fn entry_text(host: &Path) -> String {
    let mut quoted = String::from("\"");
    for ch in host.to_string_lossy().chars() {
        // Inside a quoted argument these characters need a backslash, and a backslash itself
        // needs two because the file is unescaped once before `Exec` is parsed.
        match ch {
            '\\' => quoted.push_str("\\\\\\\\"),
            '"' | '`' | '$' => {
                quoted.push_str("\\\\");
                quoted.push(ch);
            }
            '%' => quoted.push_str("%%"),
            _ => quoted.push(ch),
        }
    }
    quoted.push('"');
    format!(
        "[Desktop Entry]\nType=Application\nName=Vellum\nComment=Magic: The Gathering\n\
         Exec={quoted}\nIcon=com.playvellum\nTerminal=false\nCategories=Game;CardGame;\n"
    )
}

/// Writes the entry and the icon under `data_home` when the entry is missing or names another
/// host, or the icon is missing, and leaves up-to-date files untouched. `icon` is the version's
/// `icon.png`; without it only the entry is written. Returns whether anything was written.
///
/// # Errors
/// A file that could not be read or written.
pub fn install(data_home: &Path, host: &Path, icon: Option<&Path>) -> std::io::Result<bool> {
    let entry = data_home.join("applications").join(ENTRY_NAME);
    let icon_target = data_home.join("icons/hicolor/256x256/apps/com.playvellum.png");
    let text = entry_text(host);
    let mut wrote = false;
    if std::fs::read_to_string(&entry).ok().as_deref() != Some(text.as_str()) {
        write_file(&entry, text.as_bytes())?;
        wrote = true;
    }
    if let Some(icon) = icon
        && !icon_target.is_file()
        && let Ok(bytes) = std::fs::read(icon)
    {
        write_file(&icon_target, &bytes)?;
        wrote = true;
    }
    Ok(wrote)
}

/// Writes through a temporary file so a reader never sees half a file.
fn write_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temp = path.with_extension("tmp");
    std::fs::write(&temp, bytes)?;
    std::fs::rename(&temp, path)
}

/// On a Linux desktop start, installs the entry for the running host. A failure is not an error
/// for the player: there is just no menu entry.
pub fn install_for_host(version_dir: Option<&Path>) {
    #[cfg(target_os = "linux")]
    {
        let Some(data) = data_home(
            std::env::var("XDG_DATA_HOME").ok().as_deref(),
            std::env::var("HOME").ok().as_deref(),
        ) else {
            return;
        };
        let Ok(host) = std::env::current_exe() else {
            return;
        };
        let icon = version_dir.map(|dir| dir.join(VERSION_ICON));
        if let Err(error) = install(&data, &host, icon.as_deref()) {
            vellum_session::journal::warn(
                "launcher",
                "the menu entry could not be written",
                serde_json::json!({ "error": error.to_string() }),
            );
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = version_dir;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_the_entry_with_the_host_path_and_leaves_an_up_to_date_one_alone() {
        let root = std::env::temp_dir().join(format!("vellum-launcher-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let data = root.join("share");
        let icon = root.join("icon.png");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(&icon, b"png").unwrap();
        let host = Path::new("/opt/my games/vellum_desktop");

        assert!(install(&data, host, Some(&icon)).unwrap());
        let entry = data.join("applications").join(ENTRY_NAME);
        let text = std::fs::read_to_string(&entry).unwrap();
        assert!(text.contains("Exec=\"/opt/my games/vellum_desktop\"\n"));
        assert!(text.contains("Icon=com.playvellum\n"));
        let png = data.join("icons/hicolor/256x256/apps/com.playvellum.png");
        assert_eq!(std::fs::read(&png).unwrap(), b"png");

        // Up to date: nothing is written, even when the files carry a marker we can detect.
        std::fs::write(&png, b"kept").unwrap();
        assert!(!install(&data, host, Some(&icon)).unwrap());
        assert_eq!(std::fs::read(&png).unwrap(), b"kept");

        // A moved host rewrites the entry.
        let moved = Path::new("/home/p/vellum/vellum_desktop");
        assert!(install(&data, moved, Some(&icon)).unwrap());
        assert!(
            std::fs::read_to_string(&entry)
                .unwrap()
                .contains("/home/p/vellum/")
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_data_home_ignores_a_relative_xdg_path() {
        assert_eq!(data_home(Some("/x"), Some("/h")), Some(PathBuf::from("/x")));
        assert_eq!(
            data_home(Some("x"), Some("/h")),
            Some(PathBuf::from("/h/.local/share"))
        );
        assert_eq!(data_home(None, None), None);
    }
}
