//! Rebuilds an Apple minidump from an allowlist. The input can contain arbitrary process
//! memory, paths and other strings, including in records a stream directory never points to.

use minidump_common::errors::{
    ExceptionCodeMac, ExceptionCodeMacBadAccessKernType, ExceptionCodeMacSoftwareType,
};
use minidump_common::format::{
    CONTEXT_AMD64, CONTEXT_ARM64_OLD, CONTEXT_CPU_MASK, CPU_INFORMATION, CV_INFO_PDB70,
    ContextFlagsAmd64, ContextFlagsArm64Old, ContextFlagsCpu, CvSignature, MINIDUMP_DIRECTORY,
    MINIDUMP_EXCEPTION, MINIDUMP_EXCEPTION_STREAM, MINIDUMP_HEADER, MINIDUMP_LOCATION_DESCRIPTOR,
    MINIDUMP_MEMORY_DESCRIPTOR, MINIDUMP_MODULE, MINIDUMP_SIGNATURE, MINIDUMP_STREAM_TYPE,
    MINIDUMP_SYSTEM_INFO, MINIDUMP_THREAD, MINIDUMP_VERSION, PlatformId, ProcessorArchitecture,
};
use scroll::ctx::{SizeWith, TryIntoCtx};
use scroll::{Endian, LE, Pread, Pwrite};

/// Keeps the CPU architecture, OS version, exception kind, and the faulting instruction
/// and its module mapping. Sentry looks up Mach-O debug symbols by UUID. Stack memory,
/// general registers, and exception parameters can all contain player data.
pub(super) fn macos(raw: &[u8]) -> Option<Vec<u8>> {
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
    if system.platform_id != PlatformId::MacOs as u32 {
        return None;
    }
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
            platform_id: PlatformId::MacOs as u32,
            csd_version_rva: 0,
            suite_mask: 0,
            reserved2: 0,
            cpu: CPU_INFORMATION { data: [0; 24] },
        },
    )?;
    let modules = modules(raw, directory, &mut dump)?;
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
            exception_record: exception_record(&exception.exception_record, pc),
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

fn exception_record(raw: &MINIDUMP_EXCEPTION, pc: u64) -> MINIDUMP_EXCEPTION {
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

fn modules(raw: &[u8], directory: &[u8], dump: &mut Vec<u8>) -> Option<Vec<MINIDUMP_MODULE>> {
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
        // The macOS writer encodes its Mach-O UUID in a CodeView RSDS record with age 0.
        let cv: CV_INFO_PDB70 = data(raw, module.cv_record)?.pread_with(0, LE).ok()?;
        if cv.cv_signature != CvSignature::Pdb70 as u32 || cv.age != 0 {
            return None;
        }
        // A user can rename or install modules under any name. Write only fixed names,
        // even for the CodeView filename, which the writer stores separately.
        let name = match cv.pdb_file_name.strip_suffix(&[0])? {
            b"Beryl" | b"beryl_desktop" if index == 0 => "beryl_desktop",
            _ if index == 0 => "beryl",
            b"libberyl_game.dylib" => "libberyl_game.dylib",
            _ => "module",
        };
        let module_name_rva = u32::try_from(dump.len()).ok()?;
        append(dump, (name.len() * size_of::<u16>()) as u32)?;
        for word in name.encode_utf16().chain([0]) {
            append(dump, word)?;
        }
        let cv_start = dump.len();
        append(dump, CvSignature::Pdb70 as u32)?;
        append(dump, cv.signature)?;
        append(dump, 0u32)?;
        dump.extend_from_slice(name.as_bytes());
        dump.push(0);
        modules.push(MINIDUMP_MODULE {
            base_of_image: module.base_of_image,
            size_of_image: module.size_of_image,
            module_name_rva,
            cv_record: span(dump, cv_start)?,
            ..MINIDUMP_MODULE::default()
        });
    }
    Some(modules)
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
