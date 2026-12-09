//! Rebuilds a macOS or Windows AMD64 minidump from an allowlist. The input can contain arbitrary
//! process memory and paths, including in records a stream directory never points to.

use minidump_common::errors::{
    ExceptionCodeMac, ExceptionCodeMacBadAccessKernType, ExceptionCodeMacSoftwareType,
    ExceptionCodeWindows, NtStatusWindows,
};
use minidump_common::format::{
    CONTEXT_AMD64, CONTEXT_ARM64_OLD, CONTEXT_CPU_MASK, CPU_INFORMATION, CV_INFO_PDB20,
    CV_INFO_PDB70, ContextFlagsAmd64, ContextFlagsArm64Old, ContextFlagsCpu, CvSignature,
    MINIDUMP_DIRECTORY, MINIDUMP_EXCEPTION, MINIDUMP_EXCEPTION_STREAM, MINIDUMP_HEADER,
    MINIDUMP_LOCATION_DESCRIPTOR, MINIDUMP_MEMORY_DESCRIPTOR, MINIDUMP_MODULE, MINIDUMP_SIGNATURE,
    MINIDUMP_STREAM_TYPE, MINIDUMP_SYSTEM_INFO, MINIDUMP_THREAD, MINIDUMP_VERSION, PlatformId,
    ProcessorArchitecture,
};
use num_traits::FromPrimitive;
use scroll::ctx::{SizeWith, TryIntoCtx};
use scroll::{Endian, LE, Pread, Pwrite};

// Win32 defines VER_PLATFORM_WIN32_NT as 2. The similarly named minidump-common variant is 3.
const WINDOWS_NT: u32 = 2;

type ExecutablePdb = fn(&MINIDUMP_MODULE) -> Option<CV_INFO_PDB70>;

/// Keeps the CPU architecture, OS version, exception kind, and the faulting instruction
/// and its module mapping. Sentry uses the Mach-O UUID on macOS and the PE and PDB identifiers on
/// Windows. Stack memory, general registers, and exception parameters can contain player data.
pub(super) fn sanitized(raw: &[u8]) -> Option<Vec<u8>> {
    rebuild(raw, None)
}

#[cfg(all(windows, target_arch = "x86_64"))]
pub(super) fn captured(raw: &[u8]) -> Option<Vec<u8>> {
    rebuild(raw, Some(main_executable_pdb))
}

fn rebuild(raw: &[u8], executable_pdb: Option<ExecutablePdb>) -> Option<Vec<u8>> {
    let header: MINIDUMP_HEADER = raw.pread_with(0, LE).ok()?;
    if header.signature != MINIDUMP_SIGNATURE || header.version & 0xffff != MINIDUMP_VERSION {
        return None;
    }
    let directory = bytes(
        raw,
        header.stream_directory_rva,
        (header.stream_count as usize).checked_mul(MINIDUMP_DIRECTORY::size_with(&LE))?,
    )?;
    let system: MINIDUMP_SYSTEM_INFO =
        stream(raw, directory, MINIDUMP_STREAM_TYPE::SystemInfoStream)?
            .pread_with(0, LE)
            .ok()?;
    let windows = match (
        system.platform_id,
        ProcessorArchitecture::from_u16(system.processor_architecture)?,
    ) {
        (
            platform,
            ProcessorArchitecture::PROCESSOR_ARCHITECTURE_AMD64
            | ProcessorArchitecture::PROCESSOR_ARCHITECTURE_ARM64_OLD,
        ) if platform == PlatformId::MacOs as u32 => false,
        (WINDOWS_NT, ProcessorArchitecture::PROCESSOR_ARCHITECTURE_AMD64) => true,
        _ => return None,
    };
    let exception: MINIDUMP_EXCEPTION_STREAM =
        stream(raw, directory, MINIDUMP_STREAM_TYPE::ExceptionStream)?
            .pread_with(0, LE)
            .ok()?;
    let header_size = MINIDUMP_HEADER::size_with(&LE);
    let mut dump = vec![0; header_size];
    let system_info = location(
        &mut dump,
        MINIDUMP_SYSTEM_INFO {
            processor_architecture: system.processor_architecture,
            processor_level: 0,
            processor_revision: 0,
            number_of_processors: 0,
            product_type: 0,
            major_version: system.major_version,
            minor_version: system.minor_version,
            build_number: system.build_number,
            platform_id: system.platform_id,
            csd_version_rva: 0,
            suite_mask: 0,
            reserved2: 0,
            cpu: CPU_INFORMATION { data: [0; 24] },
        },
    )?;
    let modules = modules(raw, directory, windows, executable_pdb, &mut dump)?;
    let module_start = dump.len();
    append(&mut dump, u32::try_from(modules.len()).ok()?)?;
    for module in &modules {
        append(&mut dump, module.clone())?;
    }
    let module_list = span(&dump, module_start)?;

    let (context, pc) = crash_context(
        data(raw, exception.thread_context)?,
        system.processor_architecture,
        &modules,
        &mut dump,
    )?;
    // The processor takes the crashing frame from the exception context and associates
    // it with a thread in this list. Use a synthetic ID and an empty stack descriptor.
    let thread_start = dump.len();
    append(&mut dump, 1u32)?;
    append(
        &mut dump,
        MINIDUMP_THREAD {
            thread_id: 1,
            suspend_count: 0,
            priority_class: 0,
            priority: 0,
            teb: 0,
            stack: MINIDUMP_MEMORY_DESCRIPTOR::default(),
            thread_context: context,
        },
    )?;
    let threads = span(&dump, thread_start)?;
    let exception = location(
        &mut dump,
        MINIDUMP_EXCEPTION_STREAM {
            thread_id: 1,
            __align: 0,
            exception_record: if windows {
                windows_exception(exception.exception_record.exception_code, pc)
            } else {
                macos_exception(&exception.exception_record, pc)
            },
            thread_context: context,
        },
    )?;
    finish(
        dump,
        &[
            (MINIDUMP_STREAM_TYPE::SystemInfoStream, system_info),
            (MINIDUMP_STREAM_TYPE::ModuleListStream, module_list),
            (MINIDUMP_STREAM_TYPE::ThreadListStream, threads),
            (MINIDUMP_STREAM_TYPE::ExceptionStream, exception),
        ],
    )
}

fn finish(
    mut dump: Vec<u8>,
    streams: &[(MINIDUMP_STREAM_TYPE, MINIDUMP_LOCATION_DESCRIPTOR)],
) -> Option<Vec<u8>> {
    let directory_start = u32::try_from(dump.len()).ok()?;
    for &(kind, location) in streams {
        append(
            &mut dump,
            MINIDUMP_DIRECTORY {
                stream_type: kind.into(),
                location,
            },
        )?;
    }
    dump.pwrite_with(
        MINIDUMP_HEADER {
            signature: MINIDUMP_SIGNATURE,
            version: MINIDUMP_VERSION,
            stream_count: u32::try_from(streams.len()).ok()?,
            stream_directory_rva: directory_start,
            checksum: 0,
            time_date_stamp: 0,
            flags: 0,
        },
        0,
        LE,
    )
    .ok()?;
    Some(dump)
}

fn windows_exception(code: u32, pc: u64) -> MINIDUMP_EXCEPTION {
    // Windows applications can supply their own exception codes. Keep only known kinds.
    let known = ExceptionCodeWindows::from_u32(code).is_some()
        || [
            NtStatusWindows::STATUS_FATAL_APP_EXIT,
            NtStatusWindows::STATUS_HEAP_CORRUPTION,
            NtStatusWindows::STATUS_INVALID_PARAMETER,
            NtStatusWindows::STATUS_STACK_BUFFER_OVERRUN,
        ]
        .iter()
        .any(|status| *status as u32 == code);
    MINIDUMP_EXCEPTION {
        exception_code: if known { code } else { 0 },
        exception_address: pc,
        ..MINIDUMP_EXCEPTION::default()
    }
}

fn macos_exception(raw: &MINIDUMP_EXCEPTION, pc: u64) -> MINIDUMP_EXCEPTION {
    let code = raw.exception_code;
    let flags = raw.exception_flags;
    let bad_access = code == ExceptionCodeMac::EXC_BAD_ACCESS as u32;
    let kernel_access_error = (ExceptionCodeMacBadAccessKernType::KERN_INVALID_ADDRESS as u32
        ..=ExceptionCodeMacBadAccessKernType::KERN_PROTECTION_FAILURE as u32)
        .contains(&flags);
    let abort = code == ExceptionCodeMac::EXC_SOFTWARE as u32
        && flags == ExceptionCodeMacSoftwareType::SIGABRT as u32;

    MINIDUMP_EXCEPTION {
        // The kernel assigns Mach exception kinds 1 through 13.
        exception_code: if code <= 13 { code } else { 0 },
        // Other subcodes may contain data such as a guard target or an exception argument.
        exception_flags: if abort || (bad_access && kernel_access_error) {
            flags
        } else {
            0
        },
        // A Mac bad-access exception stores the dereferenced address here.
        exception_address: if bad_access { 0 } else { pc },
        ..MINIDUMP_EXCEPTION::default()
    }
}

fn modules(
    raw: &[u8],
    directory: &[u8],
    windows: bool,
    executable_pdb: Option<ExecutablePdb>,
    dump: &mut Vec<u8>,
) -> Option<Vec<MINIDUMP_MODULE>> {
    let list = stream(raw, directory, MINIDUMP_STREAM_TYPE::ModuleListStream)?;
    let count: u32 = list.pread_with(0, LE).ok()?;
    let records = list.get(size_of::<u32>()..)?;
    let size = MINIDUMP_MODULE::size_with(&LE);
    if count == 0 || records.len() != (count as usize).checked_mul(size)? {
        return None;
    }
    let mut modules = Vec::with_capacity(count as usize);
    for (index, bytes) in records.chunks_exact(size).enumerate() {
        let module: MINIDUMP_MODULE = bytes.pread_with(0, LE).ok()?;
        let main = index == 0;
        let codeview = data(raw, module.cv_record)?;
        let recovered_pdb = if windows && main && codeview.is_empty() {
            executable_pdb.and_then(|read| read(&module))
        } else {
            None
        };
        let (name, cv_record) = match recovered_pdb {
            Some(cv) => write_pdb70(&cv, main, windows, dump)?,
            None => module_symbols(codeview, main, windows, dump)?,
        };
        let module_name_rva = u32::try_from(dump.len()).ok()?;
        append(dump, (name.len() * size_of::<u16>()) as u32)?;
        for word in name.encode_utf16().chain([0]) {
            append(dump, word)?;
        }
        modules.push(MINIDUMP_MODULE {
            base_of_image: module.base_of_image,
            size_of_image: module.size_of_image,
            checksum: if windows { module.checksum } else { 0 },
            time_date_stamp: if windows { module.time_date_stamp } else { 0 },
            module_name_rva,
            cv_record,
            ..MINIDUMP_MODULE::default()
        });
    }
    Some(modules)
}

fn module_symbols(
    raw: &[u8],
    main: bool,
    windows: bool,
    dump: &mut Vec<u8>,
) -> Option<(&'static str, MINIDUMP_LOCATION_DESCRIPTOR)> {
    if windows && raw.is_empty() {
        // A PE image can have no CodeView record. The PE fields still identify the image.
        return Some((
            windows_names(main, b"").0,
            MINIDUMP_LOCATION_DESCRIPTOR::default(),
        ));
    }
    let signature = CvSignature::from_u32(raw.pread_with(0, LE).ok()?)?;
    match signature {
        CvSignature::Pdb70 => write_pdb70(&raw.pread_with(0, LE).ok()?, main, windows, dump),
        CvSignature::Pdb20 if windows => {
            let cv: CV_INFO_PDB20 = raw.pread_with(0, LE).ok()?;
            let (module_name, debug_name) = windows_names(main, nul_terminated(&cv.pdb_file_name)?);
            let start = dump.len();
            append(dump, signature as u32)?;
            append(dump, 0u32)?;
            append(dump, cv.signature)?;
            append(dump, cv.age)?;
            dump.extend_from_slice(debug_name.as_bytes());
            dump.push(0);
            Some((module_name, span(dump, start)?))
        }
        _ => None,
    }
}

fn write_pdb70(
    cv: &CV_INFO_PDB70,
    main: bool,
    windows: bool,
    dump: &mut Vec<u8>,
) -> Option<(&'static str, MINIDUMP_LOCATION_DESCRIPTOR)> {
    // The macOS writer encodes the Mach-O UUID in a CodeView RSDS record with age 0.
    if !windows && cv.age != 0 {
        return None;
    }
    let filename = nul_terminated(&cv.pdb_file_name)?;
    let (module_name, debug_name) = if windows {
        windows_names(main, filename)
    } else {
        let name = match filename {
            b"Vellum" | b"vellum_desktop" if main => "vellum_desktop",
            _ if main => "vellum",
            b"libvellum_game.dylib" => "libvellum_game.dylib",
            _ => "module",
        };
        (name, name)
    };
    let cv_start = dump.len();
    append(dump, CvSignature::Pdb70 as u32)?;
    append(dump, cv.signature)?;
    append(dump, cv.age)?;
    dump.extend_from_slice(debug_name.as_bytes());
    dump.push(0);
    Some((module_name, span(dump, cv_start)?))
}

#[cfg(all(windows, target_arch = "x86_64"))]
fn main_executable_pdb(module: &MINIDUMP_MODULE) -> Option<CV_INFO_PDB70> {
    use object::{LittleEndian, Object, read::ReadCache, read::pe::PeFile64};

    // Some writers, including Wine's, omit CodeView records. The crash monitor is a second
    // instance of the crashed executable. Read its own PE header after matching the image
    // identifiers, so a path from the dump can never cause a file to be opened.
    let executable = ReadCache::new(std::fs::File::open(std::env::current_exe().ok()?).ok()?);
    let pe = PeFile64::parse(&executable).ok()?;
    let headers = pe.nt_headers();
    if module.size_of_image != headers.optional_header.size_of_image.get(LittleEndian)
        || module.checksum != headers.optional_header.check_sum.get(LittleEndian)
        || module.time_date_stamp != headers.file_header.time_date_stamp.get(LittleEndian)
    {
        return None;
    }
    let pdb = pe.pdb_info().ok()??;
    Some(CV_INFO_PDB70 {
        cv_signature: CvSignature::Pdb70 as u32,
        signature: pdb.guid().pread_with(0, LE).ok()?,
        age: pdb.age(),
        pdb_file_name: pdb.path().iter().copied().chain([0]).collect(),
    })
}

fn nul_terminated(bytes: &[u8]) -> Option<&[u8]> {
    bytes.get(..bytes.iter().position(|&byte| byte == 0)?)
}

fn windows_names(main: bool, pdb_path: &[u8]) -> (&'static str, &'static str) {
    // The executable and PDB paths can both contain player data. Use fixed names even when
    // the module has been installed under a different filename.
    let basename = pdb_path.rsplit(|&byte| matches!(byte, b'\\' | b'/')).next();
    match (main, basename) {
        (true, Some(b"vellum_desktop.pdb")) => ("vellum_desktop.exe", "vellum_desktop.pdb"),
        (true, _) => ("vellum.exe", "vellum.pdb"),
        (false, Some(b"vellum_game.pdb" | b"vellum_client.pdb")) => {
            ("vellum_game.dll", "vellum_game.pdb")
        }
        (false, _) => ("module.dll", "module.pdb"),
    }
}

fn crash_context(
    raw: &[u8],
    architecture: u16,
    modules: &[MINIDUMP_MODULE],
    dump: &mut Vec<u8>,
) -> Option<(MINIDUMP_LOCATION_DESCRIPTOR, u64)> {
    let mapped_pc = |pc: u64| {
        if modules.iter().any(|module| {
            pc.checked_sub(module.base_of_image)
                .is_some_and(|offset| offset < u64::from(module.size_of_image))
        }) {
            pc
        } else {
            0
        }
    };
    match architecture {
        arch if arch == ProcessorArchitecture::PROCESSOR_ARCHITECTURE_ARM64_OLD as u16 => {
            let context: CONTEXT_ARM64_OLD = raw.pread_with(0, LE).ok()?;
            if context.context_flags as u32 & CONTEXT_CPU_MASK
                != ContextFlagsCpu::CONTEXT_ARM64_OLD.bits()
            {
                return None;
            }
            let pc = mapped_pc(context.pc);
            let clean = CONTEXT_ARM64_OLD {
                context_flags: u64::from(ContextFlagsArm64Old::CONTEXT_ARM64_OLD_INTEGER.bits()),
                pc,
                ..CONTEXT_ARM64_OLD::default()
            };
            Some((location(dump, clean)?, pc))
        }
        arch if arch == ProcessorArchitecture::PROCESSOR_ARCHITECTURE_AMD64 as u16 => {
            let context: CONTEXT_AMD64 = raw.pread_with(0, LE).ok()?;
            if context.context_flags & CONTEXT_CPU_MASK != ContextFlagsCpu::CONTEXT_AMD64.bits() {
                return None;
            }
            let pc = mapped_pc(context.rip);
            let clean = CONTEXT_AMD64 {
                context_flags: ContextFlagsAmd64::CONTEXT_AMD64_CONTROL.bits(),
                rip: pc,
                ..CONTEXT_AMD64::default()
            };
            Some((location(dump, clean)?, pc))
        }
        _ => None,
    }
}

fn stream<'a>(raw: &'a [u8], directory: &[u8], kind: MINIDUMP_STREAM_TYPE) -> Option<&'a [u8]> {
    let mut found = None;
    for entry in directory.chunks_exact(MINIDUMP_DIRECTORY::size_with(&LE)) {
        let entry: MINIDUMP_DIRECTORY = entry.pread_with(0, LE).ok()?;
        if entry.stream_type == kind as u32 {
            if found.is_some() {
                return None;
            }
            found = Some(data(raw, entry.location)?);
        }
    }
    found
}

fn data(raw: &[u8], location: MINIDUMP_LOCATION_DESCRIPTOR) -> Option<&[u8]> {
    bytes(raw, location.rva, location.data_size as usize)
}

fn bytes(raw: &[u8], rva: u32, size: usize) -> Option<&[u8]> {
    let start = rva as usize;
    raw.get(start..start.checked_add(size)?)
}

fn append<T>(dump: &mut Vec<u8>, value: T) -> Option<()>
where
    T: SizeWith<Endian> + TryIntoCtx<Endian, Error = scroll::Error>,
{
    let start = dump.len();
    dump.resize(start.checked_add(T::size_with(&LE))?, 0);
    dump.pwrite_with(value, start, LE).ok()?;
    Some(())
}

fn location<T>(dump: &mut Vec<u8>, value: T) -> Option<MINIDUMP_LOCATION_DESCRIPTOR>
where
    T: SizeWith<Endian> + TryIntoCtx<Endian, Error = scroll::Error>,
{
    let start = dump.len();
    append(dump, value)?;
    span(dump, start)
}

fn span(dump: &[u8], start: usize) -> Option<MINIDUMP_LOCATION_DESCRIPTOR> {
    Some(MINIDUMP_LOCATION_DESCRIPTOR {
        rva: u32::try_from(start).ok()?,
        data_size: u32::try_from(dump.len() - start).ok()?,
    })
}
