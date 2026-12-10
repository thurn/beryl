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
pub const KEYS: [&str; 18] = [
    "commit",
    "channel",
    "host_commit",
    "host_interface",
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
    /// The commit of the desktop host that loaded the library, when it gave one.
    pub host_commit: Option<String>,
    /// The host's C interface version as `major.minor`, when it gave one.
    pub host_interface: Option<String>,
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

    /// The host that loaded the library: its interface version (`major << 16 | minor`, where 0
    /// means a host that did not say) and its commit.
    pub fn set_host(&mut self, interface: u32, commit: Option<&str>) {
        self.host_interface =
            (interface != 0).then(|| format!("{}.{}", interface >> 16, interface & 0xffff));
        self.host_commit = commit.map(str::to_owned);
    }

    /// The graphics adapter's name and backend.
    pub fn set_adapter(&mut self, name: &str, backend: &str) {
        self.adapter_name = Some(name.to_owned());
        self.adapter_backend = Some(backend.to_owned());
    }

    /// The adapter as the renderer labels it, `name (Backend)`, such as `Apple M2 (Metal)`: its
    /// name, and its backend in lower case. A label with no backend sets only the name.
    pub fn set_adapter_label(&mut self, label: &str) {
        match label
            .strip_suffix(')')
            .and_then(|rest| rest.rsplit_once(" ("))
        {
            Some((name, backend)) => self.set_adapter(name, &backend.to_lowercase()),
            None => self.adapter_name = Some(label.to_owned()),
        }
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
        put("host_commit", self.host_commit.as_ref().map(|v| json!(v)));
        put(
            "host_interface",
            self.host_interface.as_ref().map(|v| json!(v)),
        );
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

#[cfg(target_os = "linux")]
fn read_hardware() -> Hardware {
    let cpu_brand = std::fs::read_to_string("/proc/cpuinfo")
        .ok()
        .and_then(|text| parse_cpuinfo_brand(&text));
    let memory_bytes = std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|text| parse_meminfo_bytes(&text));
    Hardware {
        cpu_brand,
        memory_bytes,
    }
}

#[cfg(target_os = "linux")]
fn read_os_version() -> Option<String> {
    let text = std::fs::read_to_string("/etc/os-release").ok()?;
    parse_os_release(&text)
}

/// Parses an `/etc/os-release` file for a human-readable OS name and version: `PRETTY_NAME`, or
/// `NAME` and `VERSION_ID` joined by a space when `PRETTY_NAME` is absent.
#[cfg(any(target_os = "linux", test))]
fn parse_os_release(text: &str) -> Option<String> {
    let mut pretty = None;
    let mut name = None;
    let mut version_id = None;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, raw)) = line.split_once('=') else {
            continue;
        };
        let value = unquote_os_release(raw);
        if value.is_empty() {
            continue;
        }
        match key.trim() {
            "PRETTY_NAME" => pretty = Some(value),
            "NAME" => name = Some(value),
            "VERSION_ID" => version_id = Some(value),
            _ => {}
        }
    }
    if pretty.is_some() {
        return pretty;
    }
    match (name, version_id) {
        (Some(name), Some(version_id)) => Some(format!("{name} {version_id}")),
        (Some(name), None) => Some(name),
        (None, _) => None,
    }
}

/// Strips optional matching single or double quotes from an `/etc/os-release` value, unescaping
/// backslash-escaped characters inside double quotes.
#[cfg(any(target_os = "linux", test))]
fn unquote_os_release(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(inner) = trimmed.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        let mut out = String::with_capacity(inner.len());
        let mut chars = inner.chars();
        while let Some(c) = chars.next() {
            if c == '\\' {
                if let Some(escaped) = chars.next() {
                    out.push(escaped);
                }
            } else {
                out.push(c);
            }
        }
        return out.trim().to_owned();
    }
    if let Some(inner) = trimmed
        .strip_prefix('\'')
        .and_then(|s| s.strip_suffix('\''))
    {
        return inner.trim().to_owned();
    }
    trimmed.to_owned()
}

/// Parses the first `model name` value from `/proc/cpuinfo`.
#[cfg(any(target_os = "linux", test))]
fn parse_cpuinfo_brand(text: &str) -> Option<String> {
    for line in text.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        if key.trim() == "model name" {
            let brand = value.trim();
            if !brand.is_empty() {
                return Some(brand.to_owned());
            }
        }
    }
    None
}

/// Parses `MemTotal` from `/proc/meminfo` and returns total physical memory in bytes.
#[cfg(any(target_os = "linux", test))]
fn parse_meminfo_bytes(text: &str) -> Option<u64> {
    for line in text.lines() {
        let Some(rest) = line.strip_prefix("MemTotal:") else {
            continue;
        };
        let mut parts = rest.split_whitespace();
        let amount: u64 = parts.next()?.parse().ok()?;
        let multiplier: u64 = match parts.next() {
            None | Some("B" | "b") => 1,
            Some("kB" | "KB" | "kb") => 1024,
            Some("mB" | "MB" | "mb") => 1024 * 1024,
            Some("gB" | "GB" | "gb") => 1024 * 1024 * 1024,
            Some(_) => return None,
        };
        return amount.checked_mul(multiplier);
    }
    None
}

/// Android and iOS: the processor and memory are not read yet. The hosts could supply them
/// later, and the properties omit them until then.
#[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
fn read_hardware() -> Hardware {
    Hardware {
        cpu_brand: None,
        memory_bytes: None,
    }
}

#[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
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
        facts.set_host(2 << 16 | 6, Some("def456"));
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

    #[test]
    fn linux_os_release_prefers_pretty_name_and_falls_back_to_name_and_version() {
        let ubuntu = "\
# comment
PRETTY_NAME=\"Ubuntu 24.04.5 LTS\"
NAME=\"Ubuntu\"
VERSION_ID=\"24.04\"
";
        assert_eq!(
            parse_os_release(ubuntu),
            Some("Ubuntu 24.04.5 LTS".to_owned())
        );

        let fallback = "NAME='Arch Linux'\nVERSION_ID=2026.01\n";
        assert_eq!(
            parse_os_release(fallback),
            Some("Arch Linux 2026.01".to_owned())
        );

        let name_only = "NAME=NixOS\n";
        assert_eq!(parse_os_release(name_only), Some("NixOS".to_owned()));

        let escaped = "PRETTY_NAME=\"Linux \\\"Custom\\\" 1.0\"\n";
        assert_eq!(
            parse_os_release(escaped),
            Some("Linux \"Custom\" 1.0".to_owned())
        );

        assert_eq!(parse_os_release(""), None);
    }

    #[test]
    fn linux_cpuinfo_reads_first_model_name() {
        let sample = "\
processor\t: 0
vendor_id\t: GenuineIntel
model name\t: 12th Gen Intel(R) Core(TM) i7-12700F
stepping\t: 2

processor\t: 1
model name\t: Other CPU
";
        assert_eq!(
            parse_cpuinfo_brand(sample),
            Some("12th Gen Intel(R) Core(TM) i7-12700F".to_owned())
        );
        assert_eq!(parse_cpuinfo_brand("processor\t: 0\n"), None);
    }

    #[test]
    fn linux_meminfo_reads_memtotal_in_bytes() {
        let sample = "\
MemTotal:       32690272 kB
MemFree:         1242328 kB
";
        assert_eq!(parse_meminfo_bytes(sample), Some(32_690_272 * 1024));
        assert_eq!(gigabytes(parse_meminfo_bytes(sample).unwrap()), 31);
        assert_eq!(parse_meminfo_bytes("MemFree: 1024 kB\n"), None);
        assert_eq!(parse_meminfo_bytes("MemTotal: notanumber kB\n"), None);
    }

    #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
    #[test]
    fn machine_reads_the_processor_cores_and_memory() {
        let facts = Facts::machine();
        assert!(facts.cpu_brand.is_some_and(|brand| !brand.is_empty()));
        assert!(facts.cores.is_some_and(|cores| cores >= 1));
        assert!(facts.memory_gb.is_some_and(|gb| gb >= 1));
        assert!(facts.os_version.is_some());
    }
}
