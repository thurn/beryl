//! Checks a published release channel the way an installed copy's updater sees it, without a
//! window: it pretends to be an install running one version, lets the real updater poll the
//! compiled update host, and verifies the version it downloads as the host would before
//! loading it.
//!
//! ```text
//! cargo run -p vellum_update --example check_channel -- \
//!     --data-dir <empty folder> --channel canary --sha <commit> --serial <serial> \
//!     --interface-major <major>
//! ```
//!
//! `--sha` and `--serial` are the commit and manifest serial of the version the pretend install
//! runs, and `--interface-major` is that build's `VELLUM_INTERFACE_MAJOR`
//! (`vellum_client/src/ffi/types.rs`). The folder gets `update/current.json` naming that version
//! on `--channel`, as the host's `--channel` flag writes it.
//!
//! Exits 0 when a newer version became ready and passed `verify_installed_version`, 2 when the
//! channel names nothing newer than the running version (after one poll), and 1 for anything
//! else. It reaches the network, so nothing runs it automatically: it is a diagnostic for
//! checking a real release.

use std::io::Read;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use vellum_update::fetch::{Http, Request, Ureq};
use vellum_update::{
    CANARY_CHANNEL, Config, Current, Layout, PUBLIC_CHANNEL, Updater, manifest, platform,
    verify_installed_version,
};

/// How long to wait for the first poll to finish, downloads included.
const WAIT: Duration = Duration::from_mins(5);

struct Args {
    data_dir: PathBuf,
    channel: String,
    sha: String,
    serial: u64,
    interface_major: u32,
}

fn parse_args() -> Result<Args, String> {
    let mut data_dir = None;
    let mut channel = None;
    let mut sha = None;
    let mut serial = None;
    let mut interface_major = None;
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        let value = args.next().ok_or_else(|| format!("{flag} needs a value"))?;
        match flag.as_str() {
            "--data-dir" => data_dir = Some(PathBuf::from(value)),
            "--channel" => channel = Some(value),
            "--sha" => sha = Some(value),
            "--serial" => serial = Some(value.parse().map_err(|_| "--serial is a number")?),
            "--interface-major" => {
                interface_major = Some(value.parse().map_err(|_| "--interface-major is a number")?);
            }
            _ => return Err(format!("unknown argument {flag}")),
        }
    }
    let channel = channel.ok_or("--channel is required")?;
    if channel != CANARY_CHANNEL && channel != PUBLIC_CHANNEL {
        return Err(format!("--channel is {CANARY_CHANNEL} or {PUBLIC_CHANNEL}"));
    }
    Ok(Args {
        data_dir: data_dir.ok_or("--data-dir is required")?,
        channel,
        sha: sha.ok_or("--sha is required")?,
        serial: serial.ok_or("--serial is required")?,
        interface_major: interface_major.ok_or("--interface-major is required")?,
    })
}

/// The library file a version of `platform` must list, as the host requires it.
fn library(platform: &str) -> &'static str {
    match platform {
        "windows-x64" => "vellum_game.dll",
        "linux-x64" => "libvellum_game.so",
        _ => "libvellum_game.dylib",
    }
}

/// The channel's manifest as the updater would read it, checked against the compiled keys, for
/// saying what the channel names when nothing became ready.
fn channel_manifest(config: &Config, channel: &str) -> Result<manifest::Manifest, String> {
    let http = Ureq::new(&config.sha);
    let url = format!(
        "{}/channel/{channel}/{}.json",
        config.origin, config.platform
    );
    let get = |url: &str| -> Result<Vec<u8>, String> {
        let request = Request {
            url,
            etag: None,
            from: 0,
        };
        let mut response = http.get(&request).map_err(|e| format!("{url}: {e}"))?;
        if response.status != 200 {
            return Err(format!("{url}: status {}", response.status));
        }
        let mut body = Vec::new();
        response
            .body
            .read_to_end(&mut body)
            .map_err(|e| format!("{url}: {e}"))?;
        Ok(body)
    };
    let body = get(&url)?;
    let signature = get(&format!("{url}.sig"))?;
    manifest::verify(&body, &signature, &config.keys).map_err(|e| format!("{url}: {e}"))?;
    manifest::parse(&body).map_err(|e| format!("{url}: {e}"))
}

fn run(args: &Args) -> Result<bool, String> {
    let layout = Layout::new(&args.data_dir);
    Current::new(args.sha.clone(), args.serial, args.channel.clone())
        .write(&layout.current_file())
        .map_err(|e| format!("writing current.json: {e}"))?;
    let config = Config::compiled(layout.clone(), &args.sha, args.serial, args.interface_major)
        .ok_or("this build has no update host or manifest key, or no updates on this platform")?;
    let platform = platform().ok_or("this platform has no updates")?;
    println!(
        "polling {}/channel/{}/{platform}.json as {} serial {}",
        config.origin, args.channel, args.sha, args.serial
    );
    let updater = Updater::start(config.clone(), Box::new(Ureq::new(&args.sha)), || {});
    let started = Instant::now();
    let ready = loop {
        if let Some(ready) = updater.ready() {
            break Some(ready);
        }
        // `ready` is set within the poll that built the version, so after one finished poll
        // with nothing ready, nothing newer is coming from this poll.
        if updater.signals().polls() > 0 {
            break None;
        }
        if started.elapsed() > WAIT {
            return Err(format!("no poll finished within {} s", WAIT.as_secs()));
        }
        std::thread::sleep(Duration::from_millis(500));
    };
    drop(updater);
    let Some(ready) = ready else {
        let named = channel_manifest(&config, &args.channel)?;
        println!(
            "nothing newer is ready: the channel names {} serial {} (running serial {})",
            named.sha, named.serial, args.serial
        );
        return Ok(false);
    };
    let verified = verify_installed_version(
        &layout,
        &ready,
        &config.keys,
        platform,
        args.interface_major,
        library(platform),
    )
    .map_err(|e| format!("version {ready} is ready but failed verification: {e}"))?;
    println!(
        "ready and verified after {} s: commit {} serial {} with {} files",
        started.elapsed().as_secs(),
        verified.manifest.sha,
        verified.manifest.serial,
        verified.manifest.files.len()
    );
    Ok(true)
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(args) => args,
        Err(why) => {
            eprintln!("check_channel: {why}");
            return ExitCode::FAILURE;
        }
    };
    match run(&args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(2),
        Err(why) => {
            eprintln!("check_channel: {why}");
            ExitCode::FAILURE
        }
    }
}
