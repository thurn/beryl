/// Callgrind's client requests: `VG_USERREQ_TOOL_BASE('C', 'T')` and its offsets, from
/// Valgrind's `callgrind.h`.
const CALLGRIND_BASE: usize = (b'C' as usize) << 24 | (b'T' as usize) << 16;
/// The requests that take no arguments and are used by the benchmark harnesses.
#[repr(usize)]
pub enum Request {
    DumpStats = CALLGRIND_BASE,
    ToggleCollect = CALLGRIND_BASE + 2,
}

/// Makes the Valgrind client request `request` with no arguments. Under Valgrind the four
/// rotations of `x12`, which add up to a full turn, followed by `orr x10, x10, x10` are the
/// signal to read the request from the block `x4` points to (Valgrind's `valgrind.h`, arm64).
/// Natively they change no register.
#[cfg(target_arch = "aarch64")]
pub fn client_request(request: Request) {
    let block: [usize; 6] = [request as usize, 0, 0, 0, 0, 0];
    #[expect(
        unsafe_code,
        reason = "Valgrind's client requests are an inline instruction sequence"
    )]
    // SAFETY: the sequence leaves every register as it found it except `x3`, which is declared
    // as an output, and only reads the six words `x4` points to, which live until it ends.
    unsafe {
        std::arch::asm!(
            "ror x12, x12, #3",
            "ror x12, x12, #13",
            "ror x12, x12, #51",
            "ror x12, x12, #61",
            "orr x10, x10, x10",
            inout("x3") 0_usize => _,
            in("x4") block.as_ptr(),
            options(nostack, readonly),
        );
    }
}

/// Valgrind's amd64 request marker is four rotations of `rdi` and `xchg rbx, rbx`.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub fn client_request(request: Request) {
    let block: [usize; 6] = [request as usize, 0, 0, 0, 0, 0];
    #[expect(
        unsafe_code,
        reason = "Valgrind's client requests are an inline instruction sequence"
    )]
    // SAFETY: the rotations restore `rdi`. Valgrind reads the live request at `rax`
    // and returns its result in `rdx`, which is declared as an output.
    unsafe {
        std::arch::asm!(
            "rol rdi, 3",
            "rol rdi, 13",
            "rol rdi, 61",
            "rol rdi, 51",
            "xchg rbx, rbx",
            in("rax") block.as_ptr(),
            inout("rdx") 0_usize => _,
            options(nostack, readonly),
        );
    }
}

/// Other targets run the same workload without collecting Callgrind counts.
#[cfg(not(any(
    target_arch = "aarch64",
    all(target_os = "linux", target_arch = "x86_64")
)))]
pub fn client_request(_request: Request) {}
