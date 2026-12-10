//! The frozen thread's stack on macOS, as return addresses, and the binaries they fall in.
//!
//! The watchdog suspends the thread, reads its program counter, link register and frame pointer,
//! and follows the chain of frame records that every macOS binary keeps (the ABI requires frame
//! pointers on both arm64 and x86-64), then resumes it. Between the suspend and the resume it
//! allocates nothing and takes no lock, since the suspended thread may hold the allocator's lock.
//! Each frame record is read with `mach_vm_read_overwrite`, which fails on a bad address instead
//! of faulting.

use std::borrow::Cow;
use std::cell::Cell;
use std::ffi::CStr;

use mach2::dyld::{_dyld_get_image_header, _dyld_get_image_name, _dyld_image_count};
use mach2::kern_return::KERN_SUCCESS;
use mach2::mach_types::thread_act_t;
use mach2::thread_act::{thread_get_state, thread_resume, thread_suspend};
use mach2::traps::mach_task_self;
use mach2::vm::mach_vm_read_overwrite;
use sentry::protocol::{
    Addr, DebugImage, DebugMeta, Frame, Stacktrace, SymbolicDebugImage, Thread, ThreadId,
};
use sentry::types::{DebugId, Uuid};

/// The most frames a stack keeps. A deeper stack keeps its innermost frames.
const MAX_FRAMES: usize = 128;

/// The bits of a return address that hold the address: arm64e signs return addresses in the
/// bits above the 47 that user space uses.
const ADDRESS_MASK: u64 = (1 << 47) - 1;

/// `LC_SEGMENT_64` and `LC_UUID`, the load commands that give a binary's extent and identifier.
const LC_SEGMENT_64: u32 = 0x19;
const LC_UUID: u32 = 0x1b;
/// The magic number of a 64-bit Mach-O header.
const MH_MAGIC_64: u32 = 0xfeed_facf;

thread_local! {
    /// This thread's Mach port. `mach_thread_self` adds a reference each time it is called, so
    /// each thread asks once.
    static THIS_THREAD: Cell<u32> = const { Cell::new(0) };
}

/// The calling thread's Mach port.
pub(super) fn this_thread() -> u32 {
    THIS_THREAD.with(|port| {
        if port.get() == 0 {
            // SAFETY: takes no arguments and returns the calling thread's port.
            #[expect(unsafe_code, reason = "asks the kernel for this thread's port")]
            port.set(unsafe { mach2::mach_init::mach_thread_self() });
        }
        port.get()
    })
}

/// A sampled stack: its return addresses, innermost first, and the binaries they fall in.
pub(super) struct Stack {
    thread: u32,
    frames: Vec<u64>,
    images: Vec<Image>,
}

/// One loaded binary that a frame falls in.
struct Image {
    name: String,
    address: u64,
    size: u64,
    vmaddr: u64,
    uuid: [u8; 16],
}

/// The stack of `thread`, or `None` when it cannot be suspended or read.
pub(super) fn stack(thread: u32) -> Option<Stack> {
    if thread == 0 || thread == this_thread() {
        return None;
    }
    let mut frames = [0u64; MAX_FRAMES];
    let count = sample(thread, &mut frames)?;
    let frames = frames[..count].to_vec();
    let images = images(&frames);
    Some(Stack {
        thread,
        frames,
        images,
    })
}

impl Stack {
    /// The thread with its stack, as Sentry wants it (outermost frame first), and the images
    /// that symbolicate it.
    pub(super) fn into_sentry(self) -> (Thread, DebugMeta) {
        let frames = self
            .frames
            .iter()
            .rev()
            .map(|&address| Frame {
                instruction_addr: Some(Addr(address)),
                ..Frame::default()
            })
            .collect();
        let thread = Thread {
            id: Some(ThreadId::Int(u64::from(self.thread))),
            crashed: true,
            stacktrace: Some(Stacktrace {
                frames,
                ..Stacktrace::default()
            }),
            ..Thread::default()
        };
        let arch = if cfg!(target_arch = "aarch64") {
            "arm64"
        } else {
            "x86_64"
        };
        let images = self
            .images
            .into_iter()
            .map(|image| {
                DebugImage::Symbolic(SymbolicDebugImage {
                    name: image.name,
                    arch: Some(arch.to_owned()),
                    image_addr: Addr(image.address),
                    image_size: image.size,
                    image_vmaddr: Addr(image.vmaddr),
                    id: DebugId::from_uuid(Uuid::from_bytes(image.uuid)),
                    code_id: None,
                    debug_file: None,
                })
            })
            .collect();
        let meta = DebugMeta {
            images,
            ..DebugMeta::default()
        };
        (thread, meta)
    }
}

/// Suspends `thread`, writes its return addresses into `frames` and resumes it. Says how many it
/// wrote, or `None` when the thread could not be suspended or its registers read.
#[expect(
    unsafe_code,
    reason = "suspends a thread and reads its registers and stack"
)]
fn sample(thread: thread_act_t, frames: &mut [u64; MAX_FRAMES]) -> Option<usize> {
    // SAFETY: `thread` is a thread port of this task. It is resumed before this returns.
    if unsafe { thread_suspend(thread) } != KERN_SUCCESS {
        return None;
    }
    let registers = registers(thread);
    let mut count = 0;
    if let Some((pc, lr, mut fp)) = registers {
        frames[0] = pc & ADDRESS_MASK;
        count = 1;
        let mut first_record = true;
        while count < MAX_FRAMES && fp != 0 {
            let mut record = [0u64; 2];
            let mut read = 0;
            // SAFETY: the kernel copies 16 bytes into `record`, or fails on a bad address.
            let status = unsafe {
                mach_vm_read_overwrite(
                    mach_task_self(),
                    fp,
                    16,
                    record.as_mut_ptr() as u64,
                    &raw mut read,
                )
            };
            if status != KERN_SUCCESS || read != 16 {
                break;
            }
            let [next, returned] = record;
            let returned = returned & ADDRESS_MASK;
            if returned == 0 {
                break;
            }
            // A leaf function that has not pushed its frame record yet keeps its caller only in
            // the link register; otherwise the first record already holds that address.
            if first_record && lr != 0 && lr != returned && count < MAX_FRAMES - 1 {
                frames[count] = lr;
                count += 1;
            }
            first_record = false;
            frames[count] = returned;
            count += 1;
            // The stack grows down, so each outer frame record is at a higher address.
            if next <= fp {
                break;
            }
            fp = next;
        }
    }
    // SAFETY: the thread was suspended above.
    unsafe { thread_resume(thread) };
    registers.map(|_| count)
}

/// The program counter, the link register (zero on x86-64) and the frame pointer of a suspended
/// thread.
#[expect(unsafe_code, reason = "reads a suspended thread's registers")]
fn registers(thread: thread_act_t) -> Option<(u64, u64, u64)> {
    #[cfg(target_arch = "aarch64")]
    {
        let mut state = mach2::structs::arm_thread_state64_t::new();
        let mut count = mach2::structs::arm_thread_state64_t::count();
        // SAFETY: `state` has room for `count` words of this flavor.
        let status = unsafe {
            thread_get_state(
                thread,
                mach2::thread_status::ARM_THREAD_STATE64,
                (&raw mut state).cast(),
                &raw mut count,
            )
        };
        (status == KERN_SUCCESS).then_some((state.__pc, state.__lr & ADDRESS_MASK, state.__fp))
    }
    #[cfg(target_arch = "x86_64")]
    {
        let mut state = mach2::structs::x86_thread_state64_t::new();
        let mut count = mach2::structs::x86_thread_state64_t::count();
        // SAFETY: `state` has room for `count` words of this flavor.
        let status = unsafe {
            thread_get_state(
                thread,
                mach2::thread_status::x86_THREAD_STATE64,
                (&raw mut state).cast(),
                &raw mut count,
            )
        };
        (status == KERN_SUCCESS).then_some((state.__rip, 0, state.__rbp))
    }
}

/// The loaded binaries that hold at least one of `frames`.
fn images(frames: &[u64]) -> Vec<Image> {
    // SAFETY: dyld's image list is read through its own accessors, and each header it returns
    // is a mapped Mach-O header whose load commands follow it.
    #[expect(unsafe_code, reason = "reads the Mach-O headers of loaded binaries")]
    let count = unsafe { _dyld_image_count() };
    (0..count)
        .filter_map(image)
        .filter(|image| {
            frames
                .iter()
                .any(|&frame| frame >= image.address && frame < image.address + image.size)
        })
        .collect()
}

#[expect(unsafe_code, reason = "reads the Mach-O header of a loaded binary")]
fn image(index: u32) -> Option<Image> {
    // SAFETY: as in `images`.
    let header = unsafe { _dyld_get_image_header(index) }.cast::<u8>();
    if header.is_null() {
        return None;
    }
    let word = |offset: usize| -> u32 {
        // SAFETY: `offset` stays within the header and its load commands.
        unsafe { header.add(offset).cast::<u32>().read_unaligned() }
    };
    let long = |offset: usize| -> u64 {
        // SAFETY: as above.
        unsafe { header.add(offset).cast::<u64>().read_unaligned() }
    };
    if word(0) != MH_MAGIC_64 {
        return None;
    }
    let commands = word(16) as usize;
    // The 64-bit header is 32 bytes long; the load commands follow it.
    let mut offset = 32;
    let mut uuid = None;
    // Return addresses fall in the code segment, `__TEXT`, which starts at the header. The
    // other segments of a system library lie far away in the shared cache, so they say nothing
    // about which addresses are its own.
    let mut text = None;
    for _ in 0..commands {
        let (command, size) = (word(offset), word(offset + 4) as usize);
        if command == LC_SEGMENT_64 {
            // SAFETY: a segment command's name is 16 bytes at offset 8.
            let name = unsafe { std::slice::from_raw_parts(header.add(offset + 8), 16) };
            if name.starts_with(b"__TEXT\0") {
                text = Some((long(offset + 24), long(offset + 32)));
            }
        } else if command == LC_UUID {
            let mut bytes = [0u8; 16];
            // SAFETY: a UUID command's 16 bytes are at offset 8.
            unsafe {
                std::ptr::copy_nonoverlapping(header.add(offset + 8), bytes.as_mut_ptr(), 16);
            }
            uuid = Some(bytes);
        }
        if size == 0 {
            break;
        }
        offset += size;
    }
    let (vmaddr, size) = text?;
    // SAFETY: as in `images`; the name is a NUL-terminated path, or null.
    let name = unsafe { _dyld_get_image_name(index) };
    let name = if name.is_null() {
        Cow::Borrowed("")
    } else {
        // SAFETY: as above.
        unsafe { CStr::from_ptr(name) }.to_string_lossy()
    };
    Some(Image {
        name: name.into_owned(),
        address: header as u64,
        size,
        vmaddr,
        uuid: uuid?,
    })
}
