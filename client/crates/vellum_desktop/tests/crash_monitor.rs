//! Exercises monitor mode through a packaged host and its bundled stub library.

mod support;

use std::process::Command;

#[test]
fn the_packaged_host_serves_the_monitor_from_its_library() {
    let package = support::Scratch::new("crash-monitor");
    let root = package.path();
    let (bin, library, version) = if cfg!(target_os = "macos") {
        (
            root.join("Contents/MacOS"),
            root.join("Contents/Frameworks"),
            root.join("Contents/Resources/seed"),
        )
    } else {
        (root.to_owned(), root.join("seed"), root.join("seed"))
    };
    for dir in [&bin, &library, &version] {
        std::fs::create_dir_all(dir).unwrap();
    }
    let built = std::path::Path::new(env!("CARGO_BIN_EXE_vellum_desktop"));
    let executable = bin.join(built.file_name().unwrap());
    std::fs::copy(built, &executable).unwrap();
    std::fs::copy(support::stub_ok(), library.join(support::LIBRARY)).unwrap();

    let home = root.join("home");
    let socket = root.join("monitor.sock");
    let output = Command::new(executable)
        .arg("--crash-monitor")
        .arg(&socket)
        .arg(root.join("data"))
        .arg(version.canonicalize().unwrap())
        .env("HOME", &home)
        .env("APPDATA", &home)
        .env("XDG_DATA_HOME", &home)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        root.join("monitor.sock.served").exists(),
        "the library's monitor must run"
    );
    assert!(!home.exists(), "monitor mode must leave launch state alone");
}
