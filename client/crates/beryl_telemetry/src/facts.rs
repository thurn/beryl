//! The common properties of every analytics event: what the machine is and what the app
//! reports about its display and graphics.
//!
//! [`Facts::machine`] fills what this crate can read itself (the platform, the operating
//! system version, the processor's brand string, the core count and the memory). The app
//! supplies the rest through the setters. A fact that is not known is omitted from
//! [`Facts::properties`]. Nothing here reads a serial number, a MAC address or a host name.

use serde_json::{Map, Value, json};

use crate::constants::platform;

/// The names [`Facts::properties`] gives its keys, in order. Every event carries these that
/// are known.
pub const KEYS: [&str; 16] = [
    "commit",
    "channel",
    "platform",
    "os_version",
    "cpu_brand",
    "cores",
    "memory_gb",
    "adapter_name",
    "adapter_backend",
    "display_width",
    "display_height",
    "display_scale",
    "display_hz",
    "tier",
    "locale",
    "input_kind",
];

/// The display's size in physical pixels, its scale and its refresh rate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Display {
    pub width: u32,
    pub height: u32,
    pub scale: f32,
    pub hz: f32,
}

/// What is known about the machine and the running app.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    pub commit: Option<String>,
    pub channel: Option<String>,
    pub platform: String,
    pub os_version: Option<String>,
    pub cpu_brand: Option<String>,
    pub cores: Option<u32>,
    pub memory_gb: Option<u64>,
    pub adapter_name: Option<String>,
    pub adapter_backend: Option<String>,
    pub display: Option<Display>,
    pub tier: Option<String>,
    pub locale: Option<String>,
    pub input_kind: Option<String>,
}

impl Facts {
    /// The facts this crate reads from the operating system.
    #[must_use]
    pub fn machine() -> Self {
        let hardware = read_hardware();
        Self {
            platform: platform().to_owned(),
            os_version: read_os_version(),
            cpu_brand: hardware.cpu_brand.clone(),
            cores: std::thread::available_parallelism()
                .ok()
                .and_then(|n| u32::try_from(n.get()).ok()),
            memory_gb: hardware.memory_bytes.map(gigabytes),
            ..Self::default()
        }
    }

    /// The build's commit and its update channel.
    pub fn set_build(&mut self, commit: &str, channel: &str) {
        self.commit = Some(commit.to_owned());
        self.channel = Some(channel.to_owned());
    }

    /// The graphics adapter's name and backend.
    pub fn set_adapter(&mut self, name: &str, backend: &str) {
        self.adapter_name = Some(name.to_owned());
        self.adapter_backend = Some(backend.to_owned());
    }

    pub fn set_display(&mut self, width: u32, height: u32, scale: f32, hz: f32) {
        self.display = Some(Display {
            width,
            height,
            scale,
            hz,
        });
    }

    pub fn set_tier(&mut self, tier: &str) {
        self.tier = Some(tier.to_owned());
    }

    pub fn set_locale(&mut self, locale: &str) {
        self.locale = Some(locale.to_owned());
    }

    /// `mouse`, `touch`, `keyboard` or `controller`.
    pub fn set_input_kind(&mut self, kind: &str) {
        self.input_kind = Some(kind.to_owned());
    }

    /// The common properties of an event, keyed as [`KEYS`]. Unknown facts are left out.
    #[must_use]
    pub fn properties(&self) -> Map<String, Value> {
        let mut map = Map::new();
        let mut put = |key: &str, value: Option<Value>| {
            if let Some(value) = value {
                map.insert(key.to_owned(), value);
            }
        };
        put("commit", self.commit.as_ref().map(|v| json!(v)));
        put("channel", self.channel.as_ref().map(|v| json!(v)));
        put("platform", Some(json!(self.platform)));
        put("os_version", self.os_version.as_ref().map(|v| json!(v)));
        put("cpu_brand", self.cpu_brand.as_ref().map(|v| json!(v)));
        put("cores", self.cores.map(|v| json!(v)));
        put("memory_gb", self.memory_gb.map(|v| json!(v)));
        put("adapter_name", self.adapter_name.as_ref().map(|v| json!(v)));
        put(
            "adapter_backend",
            self.adapter_backend.as_ref().map(|v| json!(v)),
        );
        put("display_width", self.display.map(|d| json!(d.width)));
        put("display_height", self.display.map(|d| json!(d.height)));
        put("display_scale", self.display.map(|d| json!(d.scale)));
        put("display_hz", self.display.map(|d| json!(d.hz)));
        put("tier", self.tier.as_ref().map(|v| json!(v)));
        put("locale", self.locale.as_ref().map(|v| json!(v)));
        put("input_kind", self.input_kind.as_ref().map(|v| json!(v)));
        map
    }
}

/// Bytes rounded to the nearest whole gigabyte (2^30 bytes).
fn gigabytes(bytes: u64) -> u64 {
    const GB: u64 = 1 << 30;
    bytes.saturating_add(GB / 2) / GB
}

/// The processor and memory, where the platform lets this crate read them.
struct Hardware {
    cpu_brand: Option<String>,
    memory_bytes: Option<u64>,
}

#[cfg(target_os = "macos")]
fn sysctl_bytes(name: &str) -> Option<Vec<u8>> {
    let name = std::ffi::CString::new(name).ok()?;
    let mut size: libc::size_t = 0;
    #[expect(
        unsafe_code,
        reason = "sysctlbyname reads a kernel value into a buffer"
    )]
    let sized = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            std::ptr::null_mut(),
            &raw mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if sized != 0 || size == 0 {
        return None;
    }
    let mut buffer = vec![0u8; size];
    #[expect(
        unsafe_code,
        reason = "sysctlbyname reads a kernel value into a buffer"
    )]
    let read = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            buffer.as_mut_ptr().cast(),
            &raw mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if read != 0 {
        return None;
    }
    buffer.truncate(size);
    Some(buffer)
}

#[cfg(target_os = "macos")]
fn sysctl_string(name: &str) -> Option<String> {
    let bytes = sysctl_bytes(name)?;
    let text = String::from_utf8(bytes).ok()?;
    let text = text.trim_end_matches('\0').trim().to_owned();
    (!text.is_empty()).then_some(text)
}

#[cfg(target_os = "macos")]
fn read_hardware() -> Hardware {
    let memory_bytes = sysctl_bytes("hw.memsize")
        .and_then(|b| <[u8; 8]>::try_from(b.as_slice()).ok())
        .map(u64::from_ne_bytes);
    Hardware {
        cpu_brand: sysctl_string("machdep.cpu.brand_string"),
        memory_bytes,
    }
}

#[cfg(target_os = "macos")]
fn read_os_version() -> Option<String> {
    sysctl_string("kern.osproductversion")
}

#[cfg(windows)]
fn read_hardware() -> Hardware {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        dwMemoryLoad: 0,
        ullTotalPhys: 0,
        ullAvailPhys: 0,
        ullTotalPageFile: 0,
        ullAvailPageFile: 0,
        ullTotalVirtual: 0,
        ullAvailVirtual: 0,
        ullAvailExtendedVirtual: 0,
    };
    #[expect(unsafe_code, reason = "GlobalMemoryStatusEx fills a struct we own")]
    let ok = unsafe { GlobalMemoryStatusEx(&raw mut status) };
    Hardware {
        cpu_brand: registry_string(
            r"HARDWARE\DESCRIPTION\System\CentralProcessor\0",
            "ProcessorNameString",
        ),
        memory_bytes: (ok != 0).then_some(status.ullTotalPhys),
    }
}

/// A string value under `HKEY_LOCAL_MACHINE`, or `None` when it is missing.
#[cfg(windows)]
fn registry_string(subkey: &str, value: &str) -> Option<String> {
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
    let wide = |text: &str| -> Vec<u16> { text.encode_utf16().chain(Some(0)).collect() };
    let (subkey, value) = (wide(subkey), wide(value));
    let mut buffer = [0u16; 256];
    let mut bytes = std::mem::size_of_val(&buffer) as u32;
    #[expect(
        unsafe_code,
        reason = "RegGetValueW reads a registry string into a buffer"
    )]
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            subkey.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &raw mut bytes,
        )
    };
    if status != 0 {
        return None;
    }
    let units = (bytes as usize / 2).min(buffer.len());
    let text = String::from_utf16_lossy(&buffer[..units]);
    let text = text.trim_end_matches('\0').trim().to_owned();
    (!text.is_empty()).then_some(text)
}

/// Windows 10 and 11 both report major version 10, so the build number tells them apart.
#[cfg(windows)]
fn read_os_version() -> Option<String> {
    let build = registry_string(
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
        "CurrentBuildNumber",
    )?;
    Some(format!("10.0.{build}"))
}

/// Android and iOS: the processor and memory are not read yet. The hosts could supply them
/// later, and the properties omit them until then.
#[cfg(not(any(target_os = "macos", windows)))]
fn read_hardware() -> Hardware {
    Hardware {
        cpu_brand: None,
        memory_bytes: None,
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
fn read_os_version() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake() -> Facts {
        let mut facts = Facts {
            platform: "macos-arm64".to_owned(),
            os_version: Some("15.0".to_owned()),
            cpu_brand: Some("Fake CPU".to_owned()),
            cores: Some(8),
            memory_gb: Some(16),
            ..Facts::default()
        };
        facts.set_build("abc123", "stable");
        facts.set_adapter("Fake GPU", "metal");
        facts.set_display(2560, 1440, 2.0, 120.0);
        facts.set_tier("enhanced");
        facts.set_locale("en-US");
        facts.set_input_kind("mouse");
        facts
    }

    #[test]
    fn properties_are_exactly_the_documented_keys() {
        let keys: Vec<String> = fake().properties().keys().cloned().collect();
        let mut expected: Vec<String> = KEYS.iter().map(|k| (*k).to_owned()).collect();
        let mut keys = keys;
        keys.sort();
        expected.sort();
        assert_eq!(keys, expected);
    }

    #[test]
    fn unknown_facts_are_omitted() {
        let properties = Facts::default().properties();
        assert_eq!(properties.keys().collect::<Vec<_>>(), ["platform"]);
    }

    #[test]
    fn memory_rounds_to_the_whole_gigabyte() {
        assert_eq!(gigabytes(17_179_869_184), 16);
        assert_eq!(gigabytes(17_000_000_000), 16);
        assert_eq!(gigabytes(8_000_000_000), 7);
    }

    #[cfg(any(target_os = "macos", windows))]
    #[test]
    fn machine_reads_the_processor_cores_and_memory() {
        let facts = Facts::machine();
        assert!(facts.cpu_brand.is_some_and(|brand| !brand.is_empty()));
        assert!(facts.cores.is_some_and(|cores| cores >= 1));
        assert!(facts.memory_gb.is_some_and(|gb| gb >= 1));
        assert!(facts.os_version.is_some());
    }
}
