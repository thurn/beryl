//! The desktop app starts its monitor, faults, and spools a minidump restricted to symbolication
//! fields. The uploader applies that restriction even to a dump left by an earlier build.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use app_client::settings::Settings;
#[cfg(windows)]
use minidump_common::errors::{ExceptionCodeWindows, NtStatusWindows};
use minidump_common::format::{
    CONTEXT_AMD64, CONTEXT_ARM64_OLD, CV_INFO_PDB70, CvSignature, MINIDUMP_DIRECTORY,
    MINIDUMP_EXCEPTION_STREAM, MINIDUMP_HEADER, MINIDUMP_LOCATION_DESCRIPTOR, MINIDUMP_MODULE,
    MINIDUMP_SIGNATURE, MINIDUMP_STREAM_TYPE, MINIDUMP_SYSTEM_INFO, MINIDUMP_THREAD, PlatformId,
    ProcessorArchitecture,
};
#[cfg(windows)]
use scroll::Pwrite;
use scroll::ctx::SizeWith;
use scroll::{LE, Pread};
use vellum_telemetry::constants::platform;
use vellum_telemetry::{Caps, Consent, Item, Kind, Spool, Telemetry, Urls};

/// How long a test waits for the uploader.
const PATIENCE: Duration = Duration::from_secs(20);
const HOME_NAME: &str = "synthetic-home-account";
const EXECUTABLE_NAME: &str = "synthetic-real-name";
const STACK_TEXT: &str = "synthetic-hostname-held-on-stack";
const BUILT: &str = env!("CARGO_BIN_EXE_vellum");

/// One request the stub received: its path, its headers in lowercase and its body.
struct Request {
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

/// A server that answers one request with 200 and reports it.
fn stub() -> (String, mpsc::Receiver<Request>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let Ok((mut stream, _)) = listener.accept() else {
            return;
        };
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let path = line
            .split_whitespace()
            .nth(1)
            .unwrap_or_default()
            .to_owned();
        let mut headers = Vec::new();
        loop {
            let mut header = String::new();
            reader.read_line(&mut header).unwrap();
            let Some((name, value)) = header.trim().split_once(':') else {
                break;
            };
            headers.push((name.trim().to_ascii_lowercase(), value.trim().to_owned()));
        }
        let length = headers
            .iter()
            .find(|(name, _)| name == "content-length")
            .map_or(0, |(_, value)| value.parse().unwrap());
        let mut body = vec![0; length];
        reader.read_exact(&mut body).unwrap();
        let _ = stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}");
        let _ = tx.send(Request {
            path,
            headers,
            body,
        });
    });
    (origin, rx)
}

/// The data folder of an app whose home folder is `home`.
fn data_of(home: &Path) -> PathBuf {
    if cfg!(windows) {
        home.join("com.playvellum")
    } else {
        home.join("Library")
            .join("Application Support")
            .join("com.playvellum")
    }
}

/// Runs the app with `--crash-test fault` over a fresh home folder with crash reports enabled,
/// waits for it to end, and reads the report from its spool.
fn crash(home: &Path, fault: &str, dsn: &str) -> Item {
    let data = data_of(home);
    let settings = Settings {
        analytics_answered: true,
        collect_crash_reports: true,
        ..Settings::default()
    };
    vellum_client::settings::save(&data, settings, &vellum_client::settings::Unknown::new())
        .unwrap();
    let executable = home.join(EXECUTABLE_NAME);
    #[cfg(windows)]
    let executable = executable.with_extension("exe");
    if std::fs::hard_link(BUILT, &executable).is_err() {
        std::fs::copy(BUILT, &executable).unwrap();
    }
    let mut command = Command::new(executable);
    #[cfg(windows)]
    let sockets = tempfile::Builder::new().prefix("sock ").tempdir().unwrap();
    #[cfg(windows)]
    {
        // Exercise spaces in the socket path within the AF_UNIX path length limit.
        command
            .env("APPDATA", home)
            .env("LOCALAPPDATA", home)
            .env("TMP", sockets.path())
            .env("TEMP", sockets.path());
    }
    let output = command
        .args(["--crash-test", fault])
        .env("HOME", home)
        .env("VELLUM_CRASH_TEST_STACK", STACK_TEXT)
        .env("VELLUM_SENTRY_DSN", dsn)
        .env_remove("VELLUM_PROFILE")
        .env("VELLUM_BUGS", home.join("bugs"))
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !output.status.success() && !stderr.contains("the monitor of native crashes did not start"),
        "{fault}: the app did not crash with the monitor attached: {stderr}"
    );
    let spool = Spool::new(&data, Caps::default());
    let entries = spool.entries();
    assert_eq!(entries.len(), 1, "{fault}: one item in the spool: {stderr}");
    assert_eq!(entries[0].kind, Kind::Minidump, "{fault}");
    spool.read(&entries[0]).unwrap()
}

#[test]
fn a_null_fault_spools_and_uploads_a_minidump_with_only_symbolication_fields() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join(format!("{HOME_NAME} with spaces"));
    let (origin, requests) = stub();
    let dsn = format!("{}/1", origin.replacen("http://", "http://key@", 1));
    let item = crash(&home, "null", &dsn);
    assert_private_dump(&item.body, "null");
    assert_eq!(item.headers["commit"], env!("VELLUM_COMMIT"));
    assert_eq!(item.headers["platform"], platform());
    let install = &item.headers["install"];
    assert_eq!(install.len(), 32, "an install id: {install}");

    let urls = Urls {
        sentry_dsn: dsn,
        ..Urls::none()
    };
    // Simulate an older dump with private data in process bytes and in its module records.
    let spool = Spool::new(&data_of(&home), Caps::default());
    let mut legacy = item.body.clone();
    legacy.extend_from_slice(STACK_TEXT.as_bytes());
    #[cfg(windows)]
    plant_module_paths(&mut legacy);
    spool.remove(&item.path);
    spool
        .write(Kind::Minidump, item.unix_ms, &item.headers, &legacy)
        .unwrap();
    let telemetry = Telemetry::start(data_of(&home), Consent::NO, urls.clone());
    telemetry.flush(PATIENCE);
    assert!(matches!(
        requests.try_recv(),
        Err(mpsc::TryRecvError::Empty)
    ));
    assert!(
        spool.entries().is_empty(),
        "consent off discards the report"
    );
    drop(telemetry);

    spool
        .write(Kind::Minidump, item.unix_ms, &item.headers, &legacy)
        .unwrap();
    let telemetry = Telemetry::start(data_of(&home), Consent::YES, urls);
    let request = requests.recv_timeout(PATIENCE).unwrap();
    assert_eq!(request.path, "/api/1/minidump/?sentry_key=key");
    let content_type = request
        .headers
        .iter()
        .find(|(name, _)| name == "content-type")
        .map(|(_, value)| value.as_str())
        .unwrap_or_default();
    let boundary = content_type
        .strip_prefix("multipart/form-data; boundary=")
        .unwrap();
    let body = String::from_utf8_lossy(&request.body);
    let file_header = b"name=\"upload_file_minidump\"; filename=\"minidump.dmp\"\r\n\
        Content-Type: application/octet-stream\r\n\r\n";
    let start = request
        .body
        .windows(file_header.len())
        .position(|part| part == file_header)
        .unwrap()
        + file_header.len();
    let end = format!("\r\n--{boundary}--\r\n");
    let transmitted = request.body[start..].strip_suffix(end.as_bytes()).unwrap();
    // Byte equality also checks that upload preserved the verified PE and CodeView identifiers.
    assert_eq!(transmitted, item.body);
    assert_no_identifiers(&request.body);
    assert!(
        body.contains(&format!(
            "name=\"sentry[tags][commit]\"\r\n\r\n{}\r\n",
            env!("VELLUM_COMMIT")
        )),
        "{body}"
    );
    assert!(
        body.contains(&format!(
            "name=\"sentry[tags][install]\"\r\n\r\n{install}\r\n"
        )),
        "{body}"
    );
    let started = Instant::now();
    while !telemetry.spool_folder().entries().is_empty() {
        assert!(started.elapsed() < PATIENCE, "the sent minidump is deleted");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn an_abort_leaves_a_minidump() {
    assert_minidump("abort");
}

#[test]
fn a_stack_overflow_leaves_a_minidump() {
    #[cfg(windows)]
    if vellum_net::under_wine() {
        println!(
            "skipping a_stack_overflow_leaves_a_minidump: Wine does not reserve \
             SetThreadStackGuarantee space for a STATUS_STACK_OVERFLOW vectored exception handler"
        );
        return;
    }
    assert_minidump("stack-overflow");
}

fn assert_minidump(fault: &str) {
    let temp = tempfile::tempdir().unwrap();
    // Nothing listens, so the item stays in the spool.
    let item = crash(
        &temp.path().join(format!("{HOME_NAME} with spaces")),
        fault,
        "http://key@127.0.0.1:9/1",
    );
    assert_private_dump(&item.body, fault);
}

fn assert_no_identifiers(bytes: &[u8]) {
    for marker in [HOME_NAME, EXECUTABLE_NAME, STACK_TEXT] {
        let wide: Vec<_> = marker.encode_utf16().flat_map(u16::to_le_bytes).collect();
        for encoded in [marker.as_bytes(), &wide] {
            assert!(
                !bytes.windows(encoded.len()).any(|part| part == encoded),
                "report contains {marker}"
            );
        }
    }
}

fn stream_location(bytes: &[u8], kind: MINIDUMP_STREAM_TYPE) -> MINIDUMP_LOCATION_DESCRIPTOR {
    let header: MINIDUMP_HEADER = bytes.pread_with(0, LE).unwrap();
    assert_eq!(header.signature, MINIDUMP_SIGNATURE);
    assert_eq!(header.stream_count, 4, "only the symbolication streams");
    let mut offset = header.stream_directory_rva as usize;
    (0..header.stream_count)
        .map(|_| {
            bytes
                .gread_with::<MINIDUMP_DIRECTORY>(&mut offset, LE)
                .unwrap()
        })
        .find(|entry| entry.stream_type == kind as u32)
        .unwrap()
        .location
}

/// Checks the exception, module records, and symbols in the captured report.
fn assert_private_dump(bytes: &[u8], fault: &str) {
    assert_no_identifiers(bytes);
    let stream = |kind| located(bytes, stream_location(bytes, kind));
    let system: MINIDUMP_SYSTEM_INFO = stream(MINIDUMP_STREAM_TYPE::SystemInfoStream)
        .pread_with(0, LE)
        .unwrap();
    let platform = if cfg!(windows) {
        2 // Win32 VER_PLATFORM_WIN32_NT.
    } else {
        PlatformId::MacOs as u32
    };
    assert_eq!(system.platform_id, platform);
    assert_eq!(system.csd_version_rva, 0);
    assert_eq!(system.cpu.data, [0; 24]);

    let threads = stream(MINIDUMP_STREAM_TYPE::ThreadListStream);
    assert_eq!(threads.pread_with::<u32>(0, LE).unwrap(), 1);
    let thread: MINIDUMP_THREAD = threads.pread_with(size_of::<u32>(), LE).unwrap();
    assert_eq!(thread.stack.memory.data_size, 0);
    assert_eq!(thread.stack.start_of_memory_range, 0);
    let exception: MINIDUMP_EXCEPTION_STREAM = stream(MINIDUMP_STREAM_TYPE::ExceptionStream)
        .pread_with(0, LE)
        .unwrap();
    assert_eq!(exception.thread_id, thread.thread_id);
    assert_eq!(exception.thread_context.rva, thread.thread_context.rva);
    assert_eq!(exception.exception_record.number_parameters, 0);
    assert_eq!(exception.exception_record.exception_information, [0; 15]);
    #[cfg(windows)]
    {
        let expected = match fault {
            "null" => ExceptionCodeWindows::EXCEPTION_ACCESS_VIOLATION as u32,
            "abort" => NtStatusWindows::STATUS_FATAL_APP_EXIT as u32,
            "stack-overflow" => ExceptionCodeWindows::EXCEPTION_STACK_OVERFLOW as u32,
            _ => unreachable!(),
        };
        assert_eq!(exception.exception_record.exception_code, expected);
    }
    let context = located(bytes, exception.thread_context);
    let pc = if system.processor_architecture
        == ProcessorArchitecture::PROCESSOR_ARCHITECTURE_ARM64_OLD as u16
    {
        let context: CONTEXT_ARM64_OLD = context.pread_with(0, LE).unwrap();
        assert_eq!(context.iregs, [0; 31]);
        assert_eq!(context.sp, 0);
        context.pc
    } else {
        assert_eq!(
            system.processor_architecture,
            ProcessorArchitecture::PROCESSOR_ARCHITECTURE_AMD64 as u16
        );
        let context: CONTEXT_AMD64 = context.pread_with(0, LE).unwrap();
        assert_eq!(context.rax, 0);
        assert_eq!(context.rsp, 0);
        assert_eq!(context.rbx, 0);
        #[cfg(windows)]
        assert_eq!(exception.exception_record.exception_address, context.rip);
        context.rip
    };
    let list = stream(MINIDUMP_STREAM_TYPE::ModuleListStream);
    let count: u32 = list.pread_with(0, LE).unwrap();
    let mut modules = list[size_of::<u32>()..]
        .chunks_exact(MINIDUMP_MODULE::size_with(&LE))
        .map(|record| record.pread_with::<MINIDUMP_MODULE>(0, LE).unwrap());
    let main = modules.next().unwrap();
    assert_eq!(modules.len() + 1, count as usize);
    let contains_pc = |m: &MINIDUMP_MODULE| {
        (m.base_of_image..m.base_of_image + u64::from(m.size_of_image)).contains(&pc)
    };
    assert_ne!(pc, 0, "{fault}: the dump keeps the faulting instruction");
    assert!(contains_pc(&main) || modules.any(|m| contains_pc(&m)));
    #[cfg(windows)]
    if fault == "null" {
        assert!(contains_pc(&main), "the null write is in the executable");
    }
    assert_main_symbols(bytes, &main);
}

fn located(bytes: &[u8], location: MINIDUMP_LOCATION_DESCRIPTOR) -> &[u8] {
    &bytes[location.rva as usize..][..location.data_size as usize]
}

#[cfg(target_os = "macos")]
fn assert_main_symbols(bytes: &[u8], main: &MINIDUMP_MODULE) {
    let cv: CV_INFO_PDB70 = located(bytes, main.cv_record).pread_with(0, LE).unwrap();
    assert_eq!(cv.cv_signature, CvSignature::Pdb70 as u32);
    assert_eq!(cv.age, 0);
    assert_eq!(cv.pdb_file_name, b"vellum\0");
    let dump_uuid = format!("{:#}", cv.signature);
    let output = Command::new("dwarfdump")
        .args(["--uuid", BUILT])
        .output()
        .unwrap();
    assert!(output.status.success());
    let uuids = String::from_utf8(output.stdout).unwrap();
    assert!(
        uuids
            .lines()
            .filter_map(|line| line.split_whitespace().nth(1))
            .any(|uuid| uuid.replace('-', "").eq_ignore_ascii_case(&dump_uuid)),
        "the dump's UUID {dump_uuid} must match a Mach-O UUID in {uuids}"
    );
}

#[cfg(windows)]
fn assert_main_symbols(bytes: &[u8], main: &MINIDUMP_MODULE) {
    use object::{LittleEndian, Object, read::ReadCache, read::pe::PeFile64};

    let executable = ReadCache::new(std::fs::File::open(BUILT).unwrap());
    let pe = PeFile64::parse(&executable).unwrap();
    let headers = pe.nt_headers();
    assert_eq!(
        main.size_of_image,
        headers.optional_header.size_of_image.get(LittleEndian)
    );
    assert_eq!(
        main.checksum,
        headers.optional_header.check_sum.get(LittleEndian)
    );
    assert_eq!(
        main.time_date_stamp,
        headers.file_header.time_date_stamp.get(LittleEndian)
    );

    let pdb = pe
        .pdb_info()
        .unwrap()
        .expect("the developer executable has a PDB");
    let codeview = located(bytes, main.cv_record);
    let cv: CV_INFO_PDB70 = codeview.pread_with(0, LE).unwrap();
    assert_eq!(cv.cv_signature, CvSignature::Pdb70 as u32);
    assert_eq!(codeview[size_of::<u32>()..][..pdb.guid().len()], pdb.guid());
    assert_eq!(cv.age, pdb.age());
    assert_eq!(cv.pdb_file_name, b"vellum.pdb\0");
    let name = &bytes[main.module_name_rva as usize..];
    let utf16: Vec<_> = "vellum.exe"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    assert_eq!(name.pread_with::<u32>(0, LE).unwrap() as usize, utf16.len());
    assert_eq!(&name[size_of::<u32>()..][..utf16.len()], utf16);
}

/// Raw Windows dumps have paths in two referenced records, including the PDB's own path.
#[cfg(windows)]
fn plant_module_paths(dump: &mut Vec<u8>) {
    let location = stream_location(dump, MINIDUMP_STREAM_TYPE::ModuleListStream);
    let offset = location.rva as usize + size_of::<u32>();
    let mut main: MINIDUMP_MODULE = dump.pread_with(offset, LE).unwrap();
    main.module_name_rva = u32::try_from(dump.len()).unwrap();
    let path = format!(r"C:\{HOME_NAME}\{EXECUTABLE_NAME}.exe");
    let wide: Vec<_> = path.encode_utf16().flat_map(u16::to_le_bytes).collect();
    dump.extend_from_slice(&u32::try_from(wide.len()).unwrap().to_le_bytes());
    dump.extend_from_slice(&wide);
    dump.extend_from_slice(&[0, 0]);

    let codeview = located(dump, main.cv_record);
    let mut record = codeview.strip_suffix(b"vellum.pdb\0").unwrap().to_vec();
    record.extend_from_slice(format!("C:\\{HOME_NAME}\\vellum.pdb\0").as_bytes());
    main.cv_record = MINIDUMP_LOCATION_DESCRIPTOR {
        rva: u32::try_from(dump.len()).unwrap(),
        data_size: u32::try_from(record.len()).unwrap(),
    };
    dump.extend_from_slice(&record);
    dump.pwrite_with(main, offset, LE).unwrap();
}
