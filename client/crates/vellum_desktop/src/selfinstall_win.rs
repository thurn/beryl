//! Windows-specific self-install operations: per-user install paths, Start-menu shortcut
//! (`IShellLinkW`), uninstall registry key under `HKCU`, and `--uninstall` cleanup.
#![expect(
    unsafe_code,
    reason = "Win32 registry and COM IShellLinkW calls for Windows self-install"
)]

use std::ffi::c_void;
use std::fs;
use std::io::{self, Read, Seek};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr;

use windows_sys::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, RPC_E_CHANGED_MODE, S_FALSE, S_OK,
};
use windows_sys::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize,
};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey,
    RegCreateKeyExW, RegDeleteTreeW, RegSetValueExW,
};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
use windows_sys::core::{GUID, HRESULT};

use super::{Trailer, extract_archive, is_in_install_dir};

/// Default per-user uninstall registry key under `HKCU`.
pub const UNINSTALL_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Vellum";

/// Paths and registry location controlled by install and `--uninstall`.
#[derive(Clone, Debug)]
pub struct InstallPaths {
    pub install_dir: PathBuf,
    pub shortcut: PathBuf,
    pub uninstall_subkey: String,
}

/// Resolves the per-user install folder, Start-menu shortcut path, and registry key.
///
/// In a test build or one with `test-hooks`, `VELLUM_TEST_INSTALL_DIR`, `VELLUM_TEST_START_MENU_DIR`, and
/// `VELLUM_TEST_UNINSTALL_KEY` override those destinations so tests never touch a real install.
pub fn install_paths() -> Result<InstallPaths, String> {
    let install_dir = test_env_path("VELLUM_TEST_INSTALL_DIR").map_or_else(
        || {
            let local = std::env::var_os("LOCALAPPDATA")
                .ok_or("LOCALAPPDATA environment variable is not set")?;
            Ok::<PathBuf, String>(PathBuf::from(local).join("Programs").join("Vellum"))
        },
        Ok,
    )?;
    let start_menu = test_env_path("VELLUM_TEST_START_MENU_DIR").map_or_else(
        || {
            let appdata =
                std::env::var_os("APPDATA").ok_or("APPDATA environment variable is not set")?;
            Ok::<PathBuf, String>(
                PathBuf::from(appdata)
                    .join("Microsoft")
                    .join("Windows")
                    .join("Start Menu")
                    .join("Programs"),
            )
        },
        Ok,
    )?;
    let uninstall_subkey =
        test_env_string("VELLUM_TEST_UNINSTALL_KEY").unwrap_or_else(|| UNINSTALL_SUBKEY.to_owned());
    Ok(InstallPaths {
        install_dir,
        shortcut: start_menu.join("Vellum.lnk"),
        uninstall_subkey,
    })
}

#[cfg(any(test, feature = "test-hooks"))]
fn test_env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

#[cfg(not(any(test, feature = "test-hooks")))]
fn test_env_path(_name: &str) -> Option<PathBuf> {
    None
}

#[cfg(any(test, feature = "test-hooks"))]
fn test_env_string(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

#[cfg(not(any(test, feature = "test-hooks")))]
fn test_env_string(_name: &str) -> Option<String> {
    None
}

/// Extracts the archive, creates `Vellum.lnk`, and writes the per-user uninstall registry key.
pub fn install_from_reader<R: Read + Seek>(
    reader: &mut R,
    trailer: Trailer,
    paths: &InstallPaths,
) -> Result<PathBuf, String> {
    let extracted = extract_archive(reader, trailer, &paths.install_dir)?;
    create_shortcut(&paths.shortcut, &extracted.host_exe, &paths.install_dir)?;
    write_uninstall_entry(
        &paths.uninstall_subkey,
        &extracted.host_exe,
        &paths.install_dir,
        &extracted.display_version,
    )?;
    Ok(extracted.host_exe)
}

/// Removes the shortcut, registry entry, and install folder while keeping player data intact.
///
/// When `current_exe` is inside `paths.install_dir`, schedules a hidden `cmd.exe` cleanup
/// after this process exits so Windows releases the lock on the running executable.
pub fn uninstall(paths: &InstallPaths, current_exe: Option<&Path>) -> Result<(), String> {
    match fs::remove_file(&paths.shortcut) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(format!(
                "could not remove shortcut {}: {error}",
                paths.shortcut.display()
            ));
        }
    }
    delete_uninstall_entry(&paths.uninstall_subkey)?;

    if !paths.install_dir.exists() {
        return Ok(());
    }
    let running_from_install =
        current_exe.is_some_and(|exe| is_in_install_dir(exe, &paths.install_dir));
    if running_from_install {
        let _ = fs::remove_dir_all(paths.install_dir.join("seed"));
        schedule_deferred_delete(&paths.install_dir)?;
    } else {
        fs::remove_dir_all(&paths.install_dir).map_err(|error| {
            format!(
                "could not remove install folder {}: {error}",
                paths.install_dir.display()
            )
        })?;
    }
    Ok(())
}

/// Spawns a hidden `cmd.exe` process that retries `rmdir /S /Q` after this process exits.
fn schedule_deferred_delete(install_dir: &Path) -> Result<(), String> {
    // Pass the folder through an environment variable so cmd.exe never interprets characters
    // like `&`, `^`, or spaces inside the user's profile path as shell syntax.
    Command::new("cmd.exe")
        .current_dir(std::env::temp_dir())
        .env("VELLUM_UNINSTALL_DIR", install_dir)
        .args([
            "/C",
            "for /L %i in (1,1,20) do (rmdir /S /Q \"%VELLUM_UNINSTALL_DIR%\" >nul 2>&1 & if not exist \"%VELLUM_UNINSTALL_DIR%\" exit /b 0 & ping -n 2 127.0.0.1 >nul)",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|error| format!("could not schedule install folder removal: {error}"))?;
    Ok(())
}

/// Writes `DisplayName`, `DisplayVersion`, `UninstallString`, and `InstallLocation` under
/// `HKCU\<subkey>`.
fn write_uninstall_entry(
    subkey: &str,
    host_exe: &Path,
    install_dir: &Path,
    display_version: &str,
) -> Result<(), String> {
    let subkey_w = wide_null(subkey);
    let mut hkey: HKEY = ptr::null_mut();
    // SAFETY: `subkey_w` is NUL-terminated UTF-16 and `hkey` is a valid out-pointer.
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey_w.as_ptr(),
            0,
            ptr::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            ptr::null(),
            &raw mut hkey,
            ptr::null_mut(),
        )
    };
    if status != ERROR_SUCCESS {
        return Err(format!("RegCreateKeyExW({subkey}) failed with {status}"));
    }
    let _guard = RegKeyGuard(hkey);

    let uninstall_cmd = format!("\"{}\" --uninstall", host_exe.display());
    let install_loc = install_dir.display().to_string();
    for (name, value) in [
        ("DisplayName", "Vellum"),
        ("DisplayVersion", display_version),
        ("UninstallString", uninstall_cmd.as_str()),
        ("InstallLocation", install_loc.as_str()),
    ] {
        set_reg_sz(hkey, name, value)?;
    }
    Ok(())
}

fn set_reg_sz(hkey: HKEY, name: &str, value: &str) -> Result<(), String> {
    let name_w = wide_null(name);
    let value_w = wide_null(value);
    let byte_len = u32::try_from(value_w.len() * size_of::<u16>())
        .map_err(|_| format!("registry value {name} is too long"))?;
    // SAFETY: both buffers are NUL-terminated UTF-16 and live for the duration of the call.
    let status = unsafe {
        RegSetValueExW(
            hkey,
            name_w.as_ptr(),
            0,
            REG_SZ,
            value_w.as_ptr().cast::<u8>(),
            byte_len,
        )
    };
    if status != ERROR_SUCCESS {
        return Err(format!("RegSetValueExW({name}) failed with {status}"));
    }
    Ok(())
}

fn delete_uninstall_entry(subkey: &str) -> Result<(), String> {
    let subkey_w = wide_null(subkey);
    // SAFETY: `subkey_w` is NUL-terminated UTF-16.
    let status = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, subkey_w.as_ptr()) };
    if status != ERROR_SUCCESS && status != ERROR_FILE_NOT_FOUND {
        return Err(format!("RegDeleteTreeW({subkey}) failed with {status}"));
    }
    Ok(())
}

struct RegKeyGuard(HKEY);

impl Drop for RegKeyGuard {
    fn drop(&mut self) {
        // SAFETY: `self.0` was opened by `RegCreateKeyExW` and is closed once here.
        unsafe {
            RegCloseKey(self.0);
        }
    }
}

// COM GUIDs for ShellLink (`IShellLinkW` and `IPersistFile`).
static CLSID_SHELL_LINK: GUID = GUID::from_u128(0x0002_1401_0000_0000_c000_0000_0000_0046);
static IID_ISHELL_LINK_W: GUID = GUID::from_u128(0x0002_14f9_0000_0000_c000_0000_0000_0046);
static IID_IPERSIST_FILE: GUID = GUID::from_u128(0x0000_010b_0000_0000_c000_0000_0000_0046);

#[repr(C)]
struct IUnknownVtbl {
    query_interface:
        unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

#[repr(C)]
struct IShellLinkWVtbl {
    base: IUnknownVtbl,
    _get_path: *const c_void,
    _get_id_list: *const c_void,
    _set_id_list: *const c_void,
    _get_description: *const c_void,
    set_description: unsafe extern "system" fn(*mut c_void, *const u16) -> HRESULT,
    _get_working_directory: *const c_void,
    set_working_directory: unsafe extern "system" fn(*mut c_void, *const u16) -> HRESULT,
    _get_arguments: *const c_void,
    _set_arguments: *const c_void,
    _get_hotkey: *const c_void,
    _set_hotkey: *const c_void,
    _get_show_cmd: *const c_void,
    _set_show_cmd: *const c_void,
    _get_icon_location: *const c_void,
    _set_icon_location: *const c_void,
    _set_relative_path: *const c_void,
    _resolve: *const c_void,
    set_path: unsafe extern "system" fn(*mut c_void, *const u16) -> HRESULT,
}

#[repr(C)]
struct IPersistFileVtbl {
    base: IUnknownVtbl,
    _get_class_id: *const c_void,
    _is_dirty: *const c_void,
    _load: *const c_void,
    save: unsafe extern "system" fn(*mut c_void, *const u16, i32) -> HRESULT,
    _save_completed: *const c_void,
    _get_cur_file: *const c_void,
}

struct ComObject(*mut c_void);

impl Drop for ComObject {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` is a live COM interface pointer whose first word is its vtable.
            unsafe {
                let vtbl = *self.0.cast::<*const IUnknownVtbl>();
                ((*vtbl).release)(self.0);
            }
        }
    }
}

struct ComInit(bool);

impl Drop for ComInit {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: `CoInitializeEx` succeeded on this thread with `S_OK` or `S_FALSE`.
            unsafe {
                CoUninitialize();
            }
        }
    }
}

/// Creates a Windows shell shortcut (`.lnk`) pointing to `target` using `IShellLinkW`.
fn create_shortcut(shortcut: &Path, target: &Path, working_dir: &Path) -> Result<(), String> {
    if let Some(parent) = shortcut.parent() {
        fs::create_dir_all(parent).map_err(|error| {
            format!(
                "could not create Start menu folder {}: {error}",
                parent.display()
            )
        })?;
    }

    // SAFETY: standard single-threaded COM initialization for ShellLink.
    let init_hr = unsafe { CoInitializeEx(ptr::null(), COINIT_APARTMENTTHREADED as u32) };
    let com_guard = if init_hr == S_OK || init_hr == S_FALSE {
        ComInit(true)
    } else if init_hr == RPC_E_CHANGED_MODE {
        ComInit(false)
    } else {
        return Err(format!("CoInitializeEx failed: 0x{init_hr:08x}"));
    };

    let mut shell_link_ptr: *mut c_void = ptr::null_mut();
    // SAFETY: `CLSID_SHELL_LINK` and `IID_ISHELL_LINK_W` are static GUIDs.
    let create_hr = unsafe {
        CoCreateInstance(
            &raw const CLSID_SHELL_LINK,
            ptr::null_mut(),
            CLSCTX_INPROC_SERVER,
            &raw const IID_ISHELL_LINK_W,
            &raw mut shell_link_ptr,
        )
    };
    if create_hr < 0 || shell_link_ptr.is_null() {
        return Err(format!(
            "CoCreateInstance(ShellLink) failed: 0x{create_hr:08x}"
        ));
    }
    let shell_link = ComObject(shell_link_ptr);

    let target_w = wide_null(&target.display().to_string());
    let work_w = wide_null(&working_dir.display().to_string());
    let desc_w = wide_null("Vellum");
    let shortcut_w = wide_null(&shortcut.display().to_string());

    // SAFETY: `shell_link.0` implements `IShellLinkW` and all string buffers are
    // NUL-terminated UTF-16 that remain valid for each call.
    unsafe {
        let vtbl = *shell_link.0.cast::<*const IShellLinkWVtbl>();
        check_hr(
            ((*vtbl).set_path)(shell_link.0, target_w.as_ptr()),
            "IShellLinkW::SetPath",
        )?;
        check_hr(
            ((*vtbl).set_working_directory)(shell_link.0, work_w.as_ptr()),
            "IShellLinkW::SetWorkingDirectory",
        )?;
        check_hr(
            ((*vtbl).set_description)(shell_link.0, desc_w.as_ptr()),
            "IShellLinkW::SetDescription",
        )?;

        let mut persist_ptr: *mut c_void = ptr::null_mut();
        check_hr(
            ((*vtbl).base.query_interface)(
                shell_link.0,
                &raw const IID_IPERSIST_FILE,
                &raw mut persist_ptr,
            ),
            "IShellLinkW::QueryInterface(IPersistFile)",
        )?;
        let persist = ComObject(persist_ptr);
        let persist_vtbl = *persist.0.cast::<*const IPersistFileVtbl>();
        check_hr(
            ((*persist_vtbl).save)(persist.0, shortcut_w.as_ptr(), 1),
            "IPersistFile::Save",
        )?;
        drop(persist);
    }
    drop(shell_link);
    drop(com_guard);
    Ok(())
}

fn check_hr(hr: HRESULT, op: &str) -> Result<(), String> {
    if hr < 0 {
        Err(format!("{op} failed: 0x{hr:08x}"))
    } else {
        Ok(())
    }
}

pub(crate) fn wide_null(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}
