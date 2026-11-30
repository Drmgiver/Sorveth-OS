//! M2-J.5: QEMU-only, capability-checked INT80 memory-transfer gateway.
//!
//! A ring-3 caller executes under a specific process CR3 root. The kernel
//! verifies that root and uses its own saved TaskId/Process binding; NO
//! user-supplied process/task ID or page-table root is accepted. Tokens
//! are opaque, generation-bound memory capabilities.
//!
//! This QEMU gateway exercises bounded 8-byte, 256-byte and full-span
//! transfers to a four-page dynamic buffer. Not a production
//! ABI: no preemption, SMP, page reclaim, arbitrary pageable buffers, or fault
//! recovery exists.

use core::{
    arch::asm,
    ptr,
    sync::atomic::{AtomicBool, Ordering},
};

use sorveth_broker::{memory_authority::MemoryAuthority, REPLY_DENIED};
use sorveth_cap::{ObjectId, Rights};
use sorveth_paging::PAGE_BYTES;
use sorveth_task::TaskId;

use crate::process_roots::{self, Process};

const CR3_MASK: u64 = 0x000f_ffff_ffff_f000;
const OBJECT_A: ObjectId = ObjectId(0x5a01);
const OBJECT_B: ObjectId = ObjectId(0x5a02);
const PATTERN: [u8; 8] = [0xd5, 0x31, 0x28, 0x7b, 0x9a, 0xee, 0x40, 0x16];
pub const BOUNDARY_COPY_BYTES: usize = 256;
pub const BOUNDARY_COPY_OFFSET: u64 = PAGE_BYTES - (BOUNDARY_COPY_BYTES as u64 / 2);
pub const FULL_SPAN_COPY_BYTES: usize = (4 * PAGE_BYTES) as usize;

pub const SYS_COPY_IN: u64 = 0x70;
pub const SYS_COPY_OUT: u64 = 0x71;
pub const SYS_COMPLETE: u64 = 0x72;
pub const COPY_IN_OK: u64 = 0x5356_4a52;
pub const COPY_OUT_OK: u64 = 0x5356_4a57;
pub const COPY_DENIED: u64 = REPLY_DENIED;
const WRITE_PHASE: u8 = 16;
const BOUNDARY_WRITE_PHASE: u8 = 21;
const BOUNDARY_READ_PHASE: u8 = 22;
const FULL_WRITE_PHASE: u8 = 23;
const FULL_READ_PHASE: u8 = 24;
const COMPLETE_PHASE: u8 = 25;
const UNKNOWN_SYSCALL: u64 = 0x7f;

struct State {
    authority: MemoryAuthority<2, 4>,
    task: TaskId,
    process: Process,
    root: u64,
    buffer: process_roots::Mapping,
    read_handle: u64,
    write_handle: u64,
    foreign_handle: u64,
    original: u64,
    foreign_original: u64,
    original_checksum: u64,
    written_checksum: u64,
    boundary_written_checksum: u64,
    full_written_checksum: u64,
    foreign_checksum: u64,
    completed: u8,
}

static mut STATE: Option<State> = None;
static READY: AtomicBool = AtomicBool::new(false);
// The 8 KiB QEMU copy scratch areas live in BSS to keep them off the
// relatively small bootstrap and interrupt stacks. The test gateway is
// single-CPU, non-reentrant and runs with maskable interrupts disabled.
static mut ORIGINAL_SPAN: [u8; FULL_SPAN_COPY_BYTES] = [0; FULL_SPAN_COPY_BYTES];
static mut FULL_SPAN_PATTERN: [u8; FULL_SPAN_COPY_BYTES] = [0; FULL_SPAN_COPY_BYTES];
static mut FULL_SPAN_READBACK: [u8; FULL_SPAN_COPY_BYTES] = [0; FULL_SPAN_COPY_BYTES];

pub const fn owner() -> Process {
    #[cfg(feature = "qemu-transfer-a")]
    {
        Process::First
    }
    #[cfg(all(feature = "qemu-transfer-b", not(feature = "qemu-transfer-a")))]
    {
        Process::Second
    }
}

pub const fn other() -> Process {
    #[cfg(feature = "qemu-transfer-a")]
    {
        Process::Second
    }
    #[cfg(all(feature = "qemu-transfer-b", not(feature = "qemu-transfer-a")))]
    {
        Process::First
    }
}

fn object(process: Process) -> ObjectId {
    match process {
        Process::First => OBJECT_A,
        Process::Second => OBJECT_B,
        Process::Dynamic(_) => unreachable!("transfer fixture only supports bootstrap processes"),
    }
}

/// Hash both pages of a process data span through scoped high-half windows,
/// not via firmware's physical identity mapping. The optional byte range
/// computes a predicted image without modifying RAM.
/// This is only a QEMU test integrity oracle, not cryptographic protection.
///
/// # Safety
/// Kernel CR3 active, CPL0 on the only CPU, maskable IRQs off, and the
/// ledger-owned frame is never unmapped or reclaimed during this operation.
unsafe fn span_checksum(
    physical: u64,
    replacements: &[(usize, &[u8])],
    page_count: usize,
) -> Option<u64> {
    let mut checksum = 0xcbf2_9ce4_8422_2325u64;
    for page_index in 0..page_count {
        let page = physical + page_index as u64 * PAGE_BYTES;
        crate::root::with_physical_window(page, |window| {
            for page_offset in 0..PAGE_BYTES as usize {
                let span_offset = page_index * PAGE_BYTES as usize + page_offset;
                let value = replacements
                    .iter()
                    .find_map(|(start, bytes)| {
                        span_offset
                            .checked_sub(*start)
                            .filter(|offset| *offset < bytes.len())
                            .map(|offset| bytes[offset])
                    })
                    .unwrap_or_else(|| ptr::read_volatile(window.add(page_offset) as *const u8));
                checksum = (checksum ^ value as u64).wrapping_mul(0x100_0000_01b3);
            }
        })
        .ok()?;
    }
    Some(checksum)
}

unsafe fn frame_checksum(
    physical: u64,
    override_word: Option<[u8; 8]>,
    page_count: usize,
) -> Option<u64> {
    match override_word.as_ref() {
        Some(word) => span_checksum(physical, &[(0, &word[..])], page_count),
        None => span_checksum(physical, &[], page_count),
    }
}

fn boundary_pattern() -> [u8; BOUNDARY_COPY_BYTES] {
    let mut bytes = [0u8; BOUNDARY_COPY_BYTES];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = (index as u8).wrapping_mul(37).wrapping_add(0x5b);
    }
    bytes
}

fn initialize_full_span_pattern() {
    unsafe {
        let pattern = &mut *ptr::addr_of_mut!(FULL_SPAN_PATTERN);
        for (index, byte) in pattern.iter_mut().enumerate() {
            *byte = (index as u8).wrapping_mul(29).wrapping_add(0x73);
        }
        pattern[..PATTERN.len()].copy_from_slice(&PATTERN);
    }
}

/// Return the first 64-bit word of a permanently owned process frame through
/// the transient supervisor-only physical window.
///
/// # Safety
/// The same single-core QEMU preconditions as frame_checksum apply.
unsafe fn process_word(physical: u64) -> Option<u64> {
    crate::root::with_physical_window(physical, |window| ptr::read_volatile(window as *const u64))
        .ok()
}

/// Verify all 8192 bytes of both physical process data pages and
/// revalidate the live capability grants and page-table ownership. This
/// is run before AND after every real CPL3 syscall, including failures.
///
/// # Safety
/// Single core, IF=0, active Sorveth kernel root, stable page tables.
unsafe fn integrity_holds(state: &State, expected_owner: u64) -> bool {
    let own = state.buffer;
    let foreign = match process_roots::mapped_page(other()) {
        Some(page) => page,
        None => return false,
    };
    frame_checksum(own.physical_address, None, own.page_count as usize) == Some(expected_owner)
        && frame_checksum(foreign.physical_address, None, 2) == Some(state.foreign_checksum)
        && process_roots::checked_process_root(state.process) == Some(state.root)
        && process_roots::checked_process_root(other()).is_some()
        && state
            .authority
            .authorize(
                state.task,
                state.read_handle,
                object(state.process),
                Rights::READ,
            )
            .is_ok()
        && state
            .authority
            .authorize(
                state.task,
                state.write_handle,
                object(state.process),
                Rights::WRITE,
            )
            .is_ok()
        && state
            .authority
            .authorize(
                state.task,
                state.foreign_handle,
                object(state.process),
                Rights::WRITE,
            )
            .is_err()
}

fn fatal() -> ! {
    unsafe {
        if let Some(state) = (*ptr::addr_of_mut!(STATE)).as_ref() {
            crate::serial::write("FATAL: transfer phase ");
            crate::serial::write_u64(state.completed as u64);
            crate::serial::write_line("");
        }
    }
    crate::serial::write_line("FATAL: ring-3 memory syscall test invalid");
    crate::halt_forever()
}

/// Privileged boot-time authority setup on the sole QEMU CPU.
/// No capability grants are ever initiated by user code.
pub fn initialize() -> Option<(u64, u64)> {
    if READY.load(Ordering::Acquire) {
        return None;
    }
    let process = owner();
    let root = unsafe { process_roots::checked_process_root(process) }?;
    let own =
        unsafe { process_roots::map_dynamic_user_buffer(process, 4, &crate::FRAME_POOL).ok()? };
    let foreign = process_roots::mapped_page(other())?;
    if own.physical_address == foreign.physical_address {
        return None;
    }
    let mut authority = MemoryAuthority::<2, 4>::new();
    let task = authority.spawn(ObjectId(0x5b01)).ok()?;
    let foreign_task = authority.spawn(ObjectId(0x5b02)).ok()?;
    let read_handle = authority
        .grant(task, object(process), Rights::READ)
        .ok()?
        .raw();
    let write_handle = authority
        .grant(task, object(process), Rights::WRITE)
        .ok()?
        .raw();
    let foreign_handle = authority
        .grant(foreign_task, object(other()), Rights::WRITE)
        .ok()?
        .raw();
    let original = unsafe { process_word(own.physical_address) }?;
    let foreign_original = unsafe { process_word(foreign.physical_address) }?;
    let original_checksum =
        unsafe { frame_checksum(own.physical_address, None, own.page_count as usize) }?;
    let written_checksum =
        unsafe { frame_checksum(own.physical_address, Some(PATTERN), own.page_count as usize) }?;
    unsafe {
        crate::user_copy::copy_from_process(
            process,
            own.virtual_address,
            &mut *ptr::addr_of_mut!(ORIGINAL_SPAN),
        )
        .ok()?;
    }
    initialize_full_span_pattern();
    let boundary_pattern = boundary_pattern();
    let boundary_written_checksum = unsafe {
        span_checksum(
            own.physical_address,
            &[
                (0, &PATTERN),
                (BOUNDARY_COPY_OFFSET as usize, &boundary_pattern),
            ],
            own.page_count as usize,
        )
    }?;
    let full_written_checksum = unsafe {
        span_checksum(
            own.physical_address,
            &[(0, &*ptr::addr_of!(FULL_SPAN_PATTERN))],
            own.page_count as usize,
        )
    }?;
    let foreign_checksum = unsafe { frame_checksum(foreign.physical_address, None, 2) }?;
    unsafe {
        ptr::write(
            ptr::addr_of_mut!(STATE),
            Some(State {
                authority,
                task,
                process,
                root,
                buffer: own,
                read_handle,
                write_handle,
                foreign_handle,
                original,
                foreign_original,
                original_checksum,
                written_checksum,
                boundary_written_checksum,
                full_written_checksum,
                foreign_checksum,
                completed: 0,
            }),
        );
    }
    READY.store(true, Ordering::Release);
    Some((read_handle, foreign_handle))
}

/// Address of the dynamically mapped buffer used by the transfer probe.
pub fn buffer_mapping() -> Option<process_roots::Mapping> {
    if !READY.load(Ordering::Acquire) {
        return None;
    }
    unsafe { (*ptr::addr_of!(STATE)).as_ref().map(|state| state.buffer) }
}

/// Only test-machine-code generation uses this kernel-initialized token.
pub fn write_handle() -> Option<u64> {
    if !READY.load(Ordering::Acquire) {
        return None;
    }
    unsafe { (*ptr::addr_of!(STATE)).as_ref().map(|s| s.write_handle) }
}

pub const fn pattern() -> [u8; 8] {
    PATTERN
}

/// RAII restoration of the original caller's CR3 after the kernel runs its
/// existing copy-in/out primitives. The interrupt frame is deliberately
/// not switched or rewritten; IRETQ resumes under this same process root.
struct CallerRoot {
    caller: u64,
}

impl CallerRoot {
    unsafe fn enter(caller: u64) -> Option<Self> {
        let kernel = crate::root::kernel_root_physical()?;
        if caller == kernel || caller == 0 || kernel == 0 {
            return None;
        }
        asm!("mov cr3, {}", in(reg) kernel, options(nostack, preserves_flags));
        Some(Self { caller })
    }
}

impl Drop for CallerRoot {
    fn drop(&mut self) {
        unsafe {
            asm!("mov cr3, {}", in(reg) self.caller, options(nostack, preserves_flags));
        }
    }
}

/// Real INT80 dispatch. Arguments originate in user registers, but the
/// identity of the current process is derived exclusively from the
/// verified active CR3 and a saved, generation-safe kernel task binding.
/// The existing copy functions require kernel CR3, so we temporarily
/// select it and restore the process root before returning to ring 3.
///
/// # Safety
/// Called only from the installed ring-3 INT80 gate on the bootstrap CPU
/// with IF=0, static kernel mappings available under both roots, and
/// permanently retained paging/data frames. Not reentrant or SMP safe.
pub unsafe fn dispatch(
    number: u64,
    caller_cs: u64,
    raw_handle: u64,
    user_address: u64,
    length: u64,
) -> u64 {
    if caller_cs & 3 != 3 || !READY.load(Ordering::Acquire) {
        fatal();
    }
    let active: u64;
    asm!("mov {}, cr3", out(reg) active, options(nomem, nostack, preserves_flags));
    let state = match (*ptr::addr_of_mut!(STATE)).as_mut() {
        Some(s) => s,
        None => fatal(),
    };
    // No TaskId, Process or root is accepted from any user argument.
    if active & CR3_MASK != state.root || state.process != owner() {
        fatal();
    }
    let guard = match CallerRoot::enter(state.root) {
        Some(guard) => guard,
        None => fatal(),
    };
    let mapped = state.buffer;
    let foreign = match process_roots::mapped_page(other()) {
        Some(m) => m,
        None => fatal(),
    };
    // In all denied phases, the physical pages and trusted authority
    // must be *identical* before and after entering the syscall.
    let pre_expected = if state.completed > FULL_WRITE_PHASE {
        state.full_written_checksum
    } else if state.completed > BOUNDARY_WRITE_PHASE {
        state.boundary_written_checksum
    } else if state.completed > WRITE_PHASE {
        state.written_checksum
    } else {
        state.original_checksum
    };
    if !integrity_holds(state, pre_expected) {
        crate::serial::write_line("FATAL: transfer pre-integrity check");
        fatal();
    }
    let expected = match state.completed {
        0 => (
            SYS_COPY_IN,
            state.read_handle,
            mapped.virtual_address,
            8,
            COPY_IN_OK,
        ),
        1 => (
            SYS_COPY_IN,
            state.read_handle,
            foreign.virtual_address,
            8,
            COPY_DENIED,
        ),
        2 => (
            SYS_COPY_OUT,
            state.read_handle,
            mapped.virtual_address,
            8,
            COPY_DENIED,
        ),
        3 => (
            SYS_COPY_OUT,
            state.foreign_handle,
            mapped.virtual_address,
            8,
            COPY_DENIED,
        ),
        4 => (SYS_COPY_IN, 0, mapped.virtual_address, 8, COPY_DENIED),
        5 => (
            SYS_COPY_IN,
            state.read_handle,
            mapped.virtual_address,
            0,
            COPY_DENIED,
        ),
        6 => (
            SYS_COPY_OUT,
            state.write_handle,
            mapped.virtual_address + 2 * PAGE_BYTES - 1,
            2,
            COPY_DENIED,
        ),
        7 => (
            SYS_COPY_OUT,
            state.write_handle,
            foreign.virtual_address,
            8,
            COPY_DENIED,
        ),
        8 => (
            SYS_COPY_IN,
            state.write_handle,
            mapped.virtual_address,
            8,
            COPY_DENIED,
        ),
        9 => (
            SYS_COPY_IN,
            u64::MAX,
            mapped.virtual_address,
            8,
            COPY_DENIED,
        ),
        10 => (SYS_COPY_IN, state.read_handle, 0, 8, COPY_DENIED),
        11 => (SYS_COPY_IN, state.read_handle, u64::MAX, 8, COPY_DENIED),
        12 => (
            SYS_COPY_OUT,
            state.write_handle,
            0xffff_8000_0000_0000,
            8,
            COPY_DENIED,
        ),
        13 => (
            SYS_COPY_IN,
            state.read_handle,
            0x0000_7fff_ffff_fffc,
            8,
            COPY_DENIED,
        ),
        14 => (
            SYS_COPY_IN,
            state.read_handle,
            mapped.virtual_address,
            FULL_SPAN_COPY_BYTES as u64 + 1,
            COPY_DENIED,
        ),
        15 => (
            SYS_COPY_OUT,
            state.write_handle,
            mapped.virtual_address,
            0,
            COPY_DENIED,
        ),
        WRITE_PHASE => (
            SYS_COPY_OUT,
            state.write_handle,
            mapped.virtual_address,
            8,
            COPY_OUT_OK,
        ),
        17 => (
            SYS_COPY_OUT,
            state.read_handle,
            mapped.virtual_address,
            8,
            COPY_DENIED,
        ),
        18 => (
            SYS_COPY_OUT,
            state.foreign_handle,
            mapped.virtual_address,
            8,
            COPY_DENIED,
        ),
        19 => (
            SYS_COPY_OUT,
            state.write_handle,
            foreign.virtual_address,
            8,
            COPY_DENIED,
        ),
        20 => (
            UNKNOWN_SYSCALL,
            state.write_handle,
            mapped.virtual_address,
            8,
            COPY_DENIED,
        ),
        BOUNDARY_WRITE_PHASE => (
            SYS_COPY_OUT,
            state.write_handle,
            mapped.virtual_address + BOUNDARY_COPY_OFFSET,
            BOUNDARY_COPY_BYTES as u64,
            COPY_OUT_OK,
        ),
        BOUNDARY_READ_PHASE => (
            SYS_COPY_IN,
            state.read_handle,
            mapped.virtual_address + BOUNDARY_COPY_OFFSET,
            BOUNDARY_COPY_BYTES as u64,
            COPY_IN_OK,
        ),
        FULL_WRITE_PHASE => (
            SYS_COPY_OUT,
            state.write_handle,
            mapped.virtual_address,
            FULL_SPAN_COPY_BYTES as u64,
            COPY_OUT_OK,
        ),
        FULL_READ_PHASE => (
            SYS_COPY_IN,
            state.read_handle,
            mapped.virtual_address,
            FULL_SPAN_COPY_BYTES as u64,
            COPY_IN_OK,
        ),
        COMPLETE_PHASE => (SYS_COMPLETE, 0, mapped.virtual_address, 8, 0),
        _ => fatal(),
    };
    if (number, raw_handle, user_address, length)
        != (expected.0, expected.1, expected.2, expected.3)
    {
        crate::serial::write_line("FATAL: transfer arguments differ from phase table");
        fatal();
    }

    let result = match number {
        SYS_COPY_IN | SYS_COPY_OUT => {
            let needed = if number == SYS_COPY_IN {
                Rights::READ
            } else {
                Rights::WRITE
            };
            if state
                .authority
                .authorize(state.task, raw_handle, object(state.process), needed)
                .is_err()
            {
                COPY_DENIED
            } else if length == 0 || length > FULL_SPAN_COPY_BYTES as u64 {
                COPY_DENIED
            } else if number == SYS_COPY_IN {
                let mut output = [0u8; BOUNDARY_COPY_BYTES];
                let content_matches = if state.completed == FULL_READ_PHASE {
                    let readback = unsafe { &mut *ptr::addr_of_mut!(FULL_SPAN_READBACK) };
                    readback.fill(0);
                    crate::user_copy::copy_from_process(state.process, user_address, readback)
                        .is_ok()
                        && readback == unsafe { &*ptr::addr_of!(FULL_SPAN_PATTERN) }
                } else {
                    let copied = crate::user_copy::copy_from_process(
                        state.process,
                        user_address,
                        &mut output[..length as usize],
                    )
                    .is_ok();
                    match state.completed {
                        0 => {
                            copied
                                && length == 8
                                && u64::from_le_bytes(output[..8].try_into().unwrap())
                                    == state.original
                        }
                        BOUNDARY_READ_PHASE => copied && output == boundary_pattern(),
                        _ => false,
                    }
                };
                if content_matches {
                    COPY_IN_OK
                } else {
                    COPY_DENIED
                }
            } else {
                match state.completed {
                    WRITE_PHASE if length == PATTERN.len() as u64 => {
                        if crate::user_copy::copy_to_process(state.process, user_address, &PATTERN)
                            .is_ok()
                        {
                            COPY_OUT_OK
                        } else {
                            COPY_DENIED
                        }
                    }
                    BOUNDARY_WRITE_PHASE if length == BOUNDARY_COPY_BYTES as u64 => {
                        let pattern = boundary_pattern();
                        if crate::user_copy::copy_to_process(state.process, user_address, &pattern)
                            .is_ok()
                        {
                            COPY_OUT_OK
                        } else {
                            COPY_DENIED
                        }
                    }
                    FULL_WRITE_PHASE if length == FULL_SPAN_COPY_BYTES as u64 => {
                        let pattern = unsafe { &*ptr::addr_of!(FULL_SPAN_PATTERN) };
                        if crate::user_copy::copy_to_process(state.process, user_address, pattern)
                            .is_ok()
                        {
                            COPY_OUT_OK
                        } else {
                            COPY_DENIED
                        }
                    }
                    _ => COPY_DENIED,
                }
            }
        }
        SYS_COMPLETE => {
            if state.completed != COMPLETE_PHASE {
                fatal();
            }
            let readback = unsafe { &mut *ptr::addr_of_mut!(FULL_SPAN_READBACK) };
            readback.fill(0);
            if crate::user_copy::copy_from_process(state.process, mapped.virtual_address, readback)
                .is_err()
                || readback != unsafe { &*ptr::addr_of!(FULL_SPAN_PATTERN) }
                || process_word(foreign.physical_address) != Some(state.foreign_original)
            {
                fatal();
            }
            // Restore every byte captured before the ring-3 test sequence.
            let original_span = unsafe { &*ptr::addr_of!(ORIGINAL_SPAN) };
            if crate::user_copy::copy_to_process(
                state.process,
                mapped.virtual_address,
                original_span,
            )
            .is_err()
                || process_word(mapped.physical_address) != Some(state.original)
                || frame_checksum(mapped.physical_address, None, mapped.page_count as usize)
                    != Some(state.original_checksum)
            {
                fatal();
            }
            0
        }
        _ => COPY_DENIED,
    };
    if result != expected.4 {
        crate::serial::write_line("FATAL: transfer reply differs from phase table");
        fatal();
    }
    let post_expected = if number == SYS_COMPLETE {
        state.original_checksum
    } else if state.completed >= FULL_WRITE_PHASE && state.completed < COMPLETE_PHASE {
        state.full_written_checksum
    } else if state.completed >= BOUNDARY_WRITE_PHASE && state.completed < FULL_WRITE_PHASE {
        state.boundary_written_checksum
    } else if state.completed >= WRITE_PHASE && state.completed < COMPLETE_PHASE {
        state.written_checksum
    } else {
        state.original_checksum
    };
    if !integrity_holds(state, post_expected) {
        crate::serial::write_line("FATAL: transfer post-integrity check");
        fatal();
    }
    if number == SYS_COMPLETE {
        if let Err(error) = unsafe {
            process_roots::unmap_dynamic_user_buffer(state.process, mapped, &crate::FRAME_POOL)
        } {
            match error {
                process_roots::Error::KernelUnavailable => {
                    crate::serial::write_line("FATAL: dynamic unmap CPU/root context rejected");
                }
                process_roots::Error::NotMapped => {
                    crate::serial::write_line("FATAL: dynamic unmap claim missing");
                }
                process_roots::Error::VerificationFailed => {
                    crate::serial::write_line("FATAL: dynamic unmap descriptor or ledger mismatch");
                }
                process_roots::Error::FrameUnavailable => {
                    crate::serial::write_line("FATAL: dynamic unmap frame ledger failure");
                }
                process_roots::Error::PageTableStorageUnavailable => {
                    crate::serial::write_line("FATAL: dynamic unmap page-table access failed");
                }
                _ => crate::serial::write_line("FATAL: dynamic unmap failed"),
            }
            fatal();
        }
    }
    state.completed += 1;
    if number == SYS_COMPLETE {
        if state.completed != COMPLETE_PHASE + 1 {
            fatal();
        }
        crate::serial::write_line(
            "SORVETH M2-K.4h: ring-3 copy gateway verified on a dynamic four-page buffer span",
        );
        crate::serial::write_line("SORVETH M2-J.5: ring-3 memory syscalls authorized and denied");
        crate::serial::write_line(
            "SORVETH M2-J.6: full-span and capability integrity verified after every syscall",
        );
        crate::serial::write_line("SORVETH M2-K.1b: owned-window integrity validation verified");
        crate::serial::write_line(
            "SORVETH M2-K.4c: ring-3 256-byte copy-in/out crossed the user-page boundary",
        );
        crate::serial::write_line(
            "SORVETH M2-K.4d: ring-3 copied the complete bounded two-page span",
        );
        // Only after all copy operations, denial paths, and complete original
        // span restoration are verified does QEMU exit successfully.
        asm!(
            "out dx, al",
            in("dx") 0xf4u16,
            in("al") 0x10u8,
            options(nomem, nostack, preserves_flags),
        );
        fatal();
    }
    drop(guard); // caller CR3 restored before entry stub performs IRETQ
    result
}
