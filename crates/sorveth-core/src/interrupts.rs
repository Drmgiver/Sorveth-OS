//! Early x86-64 exception table. Interrupts remain disabled: no IRQs,
//! scheduling, TSS/IST or privilege transitions exist yet.
//!
//! The IDT vectors installed here are synchronous #BP, #GP and #PF. Every
//! unexpected fault emits serial diagnostics and halts. The #BP handler
//! preserves volatile registers and returns through iretq, so it can be
//! exercised by the automated QEMU boot test.

#[cfg(target_arch = "x86_64")]
use core::sync::atomic::{AtomicU64, Ordering};

#[cfg(target_arch = "x86_64")]
#[repr(C, packed)]
#[derive(Clone, Copy)]
struct Gate {
    offset_low: u16,
    selector: u16,
    ist: u8,
    attributes: u8,
    offset_middle: u16,
    offset_high: u32,
    reserved: u32,
}

#[cfg(target_arch = "x86_64")]
impl Gate {
    const EMPTY: Self = Self {
        offset_low: 0,
        selector: 0,
        ist: 0,
        attributes: 0,
        offset_middle: 0,
        offset_high: 0,
        reserved: 0,
    };

    fn new(handler: u64, selector: u16) -> Self {
        Self {
            offset_low: handler as u16,
            selector,
            ist: 0,
            attributes: 0x8e, // present 64-bit interrupt gate, DPL 0
            offset_middle: (handler >> 16) as u16,
            offset_high: (handler >> 32) as u32,
            reserved: 0,
        }
    }

    #[cfg(test)]
    fn address(self) -> u64 {
        (self.offset_low as u64)
            | ((self.offset_middle as u64) << 16)
            | ((self.offset_high as u64) << 32)
    }
}

#[cfg(target_arch = "x86_64")]
#[repr(C, packed)]
struct Descriptor {
    limit: u16,
    base: u64,
}

#[cfg(target_arch = "x86_64")]
static mut IDT: [Gate; 256] = [Gate::EMPTY; 256];
#[cfg(target_arch = "x86_64")]
static BREAKPOINT_HITS: AtomicU64 = AtomicU64::new(0);

// Single-CPU, IRQ-masked bootstrap continuation; never user writable.
#[cfg(target_arch = "x86_64")]
static RETURNABLE_RSP: AtomicU64 = AtomicU64::new(0);
#[cfg(all(target_arch = "x86_64", feature = "qemu-user"))]
static EXPECTED_USER_FAULT_RIP: AtomicU64 = AtomicU64::new(0);
#[cfg(feature = "qemu-user")]
pub(crate) const SYS_PROBE_EXIT: u64 = 0x1000;
#[cfg(all(
    target_arch = "x86_64",
    any(feature = "qemu-native-fixture", feature = "qemu-space")
))]
const SYS_LINKED_FIXTURE_DONE: u64 = 0x1001;
#[cfg(all(
    target_arch = "x86_64",
    any(feature = "qemu-native-fixture", feature = "qemu-space")
))]
static EXPECTED_FIXTURE_EXIT_RIP: AtomicU64 = AtomicU64::new(0);
#[cfg(all(target_arch = "x86_64", feature = "qemu-user"))]
static EXPECTED_USER_EXIT_RIP: AtomicU64 = AtomicU64::new(0);
#[cfg(all(target_arch = "x86_64", feature = "qemu-user"))]
static USER_EXIT_RETURN: AtomicU64 = AtomicU64::new(0);

#[cfg(target_arch = "x86_64")]
core::arch::global_asm!(
    r#"
.global sorveth_returnable_user_entry
sorveth_returnable_user_entry:
    pushfq
    push rbx
    push rbp
    push rdi
    push rsi
    push r12
    push r13
    push r14
    push r15
    xor eax, eax
    mov ax, ss
    push rax
    mov [rip + {returnable_rsp}], rsp
    push r9
    push rdx
    pushfq
    push r8
    push rcx
    iretq

.global sorveth_returnable_user_resume
sorveth_returnable_user_resume:
    mov rax, [rip + {returnable_rsp}]
    test rax, rax
    jz 4f
    mov qword ptr [rip + {returnable_rsp}], 0
    mov rsp, rax
    pop rax
    mov ss, ax
    pop r15
    pop r14
    pop r13
    pop r12
    pop rsi
    pop rdi
    pop rbp
    pop rbx
    popfq
    mov eax, 1
    ret
4:
    cli
    hlt
    jmp 4b

.global sorveth_exception_breakpoint_entry
sorveth_exception_breakpoint_entry:
    push rbx
    push rax
    push rcx
    push rdx
    push r8
    push r9
    push r10
    push r11
    mov rbx, rsp
    and rsp, -16
    sub rsp, 32
    call sorveth_exception_breakpoint_rust
    mov rsp, rbx
    pop r11
    pop r10
    pop r9
    pop r8
    pop rdx
    pop rcx
    pop rax
    pop rbx
    iretq

.global sorveth_exception_page_fault_entry
sorveth_exception_page_fault_entry:
    push rbx
    push rax
    push rcx
    push rdx
    push r8
    push r9
    push r10
    push r11
    mov rbx, rsp
    mov rcx, cr2
    mov rdx, [rbx + 64]
    mov r8, rbx
    and rsp, -16
    sub rsp, 32
    call sorveth_exception_page_fault_rust
    test al, al
    jnz sorveth_returnable_user_resume
    mov rsp, rbx
    pop r11
    pop r10
    pop r9
    pop r8
    pop rdx
    pop rcx
    pop rax
    pop rbx
    add rsp, 8
    iretq

.global sorveth_controlled_fault_probe
sorveth_controlled_fault_probe:
    mov rax, [rcx]
    xor eax, eax
    ret
.global sorveth_controlled_fault_resume
sorveth_controlled_fault_resume:
    mov eax, 1
    ret

.global sorveth_exception_general_protection_entry
sorveth_exception_general_protection_entry:
    push rbx
    push rax
    push rcx
    push rdx
    push r8
    push r9
    push r10
    push r11
    mov rbx, rsp
    mov rcx, [rbx + 64]
    and rsp, -16
    sub rsp, 32
    call sorveth_exception_general_protection_rust
    cli
2:
    hlt
    jmp 2b

.global sorveth_exception_double_fault_entry
sorveth_exception_double_fault_entry:
    push rbx
    push rax
    push rcx
    push rdx
    push r8
    push r9
    push r10
    push r11
    mov rbx, rsp
    mov rcx, [rbx + 64]
    and rsp, -16
    sub rsp, 32
    call sorveth_exception_double_fault_rust
    cli
3:
    hlt
    jmp 3b
"#,
    returnable_rsp = sym RETURNABLE_RSP,
);

#[cfg(target_arch = "x86_64")]
extern "C" {
    fn sorveth_exception_breakpoint_entry();
    fn sorveth_exception_page_fault_entry();
    fn sorveth_exception_general_protection_entry();
    fn sorveth_exception_double_fault_entry();
}

#[cfg(feature = "qemu-fault")]
extern "efiapi" {
    fn sorveth_controlled_fault_probe(address: u64) -> u64;
    fn sorveth_controlled_fault_resume();
}

#[cfg(target_arch = "x86_64")]
#[repr(C)]
struct PageFaultFrame {
    r11: u64,
    r10: u64,
    r9: u64,
    r8: u64,
    rdx: u64,
    rcx: u64,
    rax: u64,
    rbx: u64,
    error: u64,
    rip: u64,
    cs: u64,
    rflags: u64,
}

/// Current synchronous exception entry points that must survive any
/// future supervisor page-table switch.
#[cfg(target_arch = "x86_64")]
pub(crate) fn survival_handler_addresses() -> [u64; 4] {
    [
        sorveth_exception_breakpoint_entry as usize as u64,
        sorveth_exception_page_fault_entry as usize as u64,
        sorveth_exception_general_protection_entry as usize as u64,
        sorveth_exception_double_fault_entry as usize as u64,
    ]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    UnsupportedArchitecture,
}

pub fn install() -> Result<(), Error> {
    #[cfg(target_arch = "x86_64")]
    unsafe {
        // No external IRQs may arrive until an actual scheduler/IRQ system
        // is designed. This must run before the intentional int3 probe.
        core::arch::asm!("cli", options(nomem, nostack));
        let selector: u16;
        core::arch::asm!(
            "mov ax, cs",
            out("ax") selector,
            options(nomem, nostack, preserves_flags)
        );
        IDT[3] = Gate::new(sorveth_exception_breakpoint_entry as usize as u64, selector);
        IDT[13] = Gate::new(
            sorveth_exception_general_protection_entry as usize as u64,
            selector,
        );
        IDT[14] = Gate::new(sorveth_exception_page_fault_entry as usize as u64, selector);
        let descriptor = Descriptor {
            limit: (core::mem::size_of::<[Gate; 256]>() - 1) as u16,
            base: core::ptr::addr_of!(IDT) as u64,
        };
        core::arch::asm!("lidt [{}]", in(reg) &descriptor, options(readonly, nostack));
        Ok(())
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        Err(Error::UnsupportedArchitecture)
    }
}

/// Once TR holds Sorveth's own TSS, direct #PF to IST1 and #DF to IST2.
/// The current IDT lives in permanent statically allocated kernel memory.
/// IRQs are still disabled; no user/kernel transitions occur.
pub fn enable_fault_stacks() -> bool {
    #[cfg(target_arch = "x86_64")]
    unsafe {
        if !crate::tss::ready() {
            return false;
        }
        let selector = IDT[14].selector;
        IDT[14].ist = 1;
        let mut df = Gate::new(
            sorveth_exception_double_fault_entry as usize as u64,
            selector,
        );
        df.ist = 2;
        IDT[8] = df;
        true
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        false
    }
}

pub fn breakpoint_roundtrip() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        let before = BREAKPOINT_HITS.load(Ordering::SeqCst);
        unsafe {
            core::arch::asm!("int3", options(nomem, nostack));
        }
        BREAKPOINT_HITS.load(Ordering::SeqCst) == before + 1
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        false
    }
}

#[cfg(target_arch = "x86_64")]
#[no_mangle]
pub extern "efiapi" fn sorveth_exception_breakpoint_rust() {
    BREAKPOINT_HITS.fetch_add(1, Ordering::SeqCst);
}

#[cfg(target_arch = "x86_64")]
#[no_mangle]
pub extern "efiapi" fn sorveth_exception_page_fault_rust(
    address: u64,
    error: u64,
    frame: *mut PageFaultFrame,
) -> bool {
    crate::serial::write_line("SORVETH EXCEPTION: PAGE FAULT");
    if crate::tss::running_on_page_fault_ist() {
        crate::serial::write_line("Sorveth page fault IST1: active");
    } else {
        crate::serial::write_line("FATAL: page fault did not enter emergency IST1 stack");
        halt_fault();
    }
    crate::serial::write("Fault address (CR2): ");
    crate::serial::write_hex_u64(address);
    crate::serial::write_line("");
    crate::serial::write("Page fault error code: ");
    crate::serial::write_hex_u64(error);
    crate::serial::write_line("");
    #[cfg(feature = "qemu-fault")]
    {
        if crate::root::deliberate_fault_address() == Some(address)
            && error == 0
            && !frame.is_null()
        {
            let frame = unsafe { &mut *frame };
            let probe = sorveth_controlled_fault_probe as usize as u64;
            if frame.rip == probe && frame.cs & 3 == 0 {
                frame.rip = sorveth_controlled_fault_resume as usize as u64;
                crate::serial::write_line("SORVETH CONTROLLED PAGE FAULT: recovered");
                return false;
            }
        }
    }
    #[cfg(any(feature = "qemu-isolate-a", feature = "qemu-isolate-b"))]
    {
        if !frame.is_null() {
            let frame = unsafe { &mut *frame };
            if frame.cs & 3 == 3
                && crate::isolation::expected_foreign_fault(address, error, frame.rip)
            {
                if let Some(recovery_rip) = crate::isolation::recovery_rip() {
                    frame.rip = recovery_rip;
                    crate::serial::write_line(
                        "SORVETH USER PAGE FAULT: resumed at trusted recovery continuation",
                    );
                    return false;
                }
            }
        }
    }
    #[cfg(all(
        feature = "qemu-user",
        not(any(
            feature = "qemu-isolate-a",
            feature = "qemu-isolate-b",
            feature = "qemu-transfer-a",
            feature = "qemu-transfer-b"
        ))
    ))]
    {
        // P=1, W=0, U=1: privilege-protected supervisor mapping.
        // This must be a protection failure, not merely an absent page.
        if USER_TRAP_PHASE.load(Ordering::Acquire) == 2
            && crate::root::protected_kernel_address() == Some(address)
            && (error & 0x7) == 0x5
            && USER_BROKER_CALLS.load(Ordering::Acquire) == 4
            && RETURNABLE_RSP.load(Ordering::Acquire) != 0
            && !frame.is_null()
        {
            let frame = unsafe { &*frame };
            let expected = EXPECTED_USER_FAULT_RIP.load(Ordering::Acquire);
            if expected != 0 && frame.cs & 3 == 3 && frame.rip == expected {
                EXPECTED_USER_FAULT_RIP.store(0, Ordering::Release);
                crate::serial::write_line(
                    "SORVETH TASK-SCOPED SYSCALL: capability checks verified",
                );
                crate::serial::write_line("SORVETH USER KERNEL-MEMORY DENIAL: verified");
                return true;
            }
        }
    }
    halt_fault()
}

// This continuation supports only the fixed integer-only QEMU probe.
// The EFI ABI preserves the nonvolatile SIMD registers in the Rust handlers;
// the probe itself never touches SIMD or changes segment registers.
#[cfg(all(target_arch = "x86_64", feature = "qemu-user"))]
pub(crate) unsafe fn run_returnable_user_probe(
    entry: u64,
    stack: u64,
    cs: u16,
    ss: u16,
    fault_rip: u64,
) -> bool {
    extern "efiapi" {
        fn sorveth_returnable_user_entry(entry: u64, stack: u64, cs: u64, ss: u64) -> u64;
    }
    if fault_rip == 0
        || RETURNABLE_RSP.load(Ordering::Acquire) != 0
        || EXPECTED_USER_FAULT_RIP
            .compare_exchange(0, fault_rip, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
    {
        return false;
    }
    (unsafe { sorveth_returnable_user_entry(entry, stack, cs as u64, ss as u64) == 1 })
        && RETURNABLE_RSP.load(Ordering::Acquire) == 0
        && EXPECTED_USER_FAULT_RIP.load(Ordering::Acquire) == 0
}

/// Enter only the kernel-selected exit stub after the protection-fault proof.
#[cfg(all(target_arch = "x86_64", feature = "qemu-user"))]
pub(crate) unsafe fn run_returnable_user_exit(
    entry: u64,
    stack: u64,
    cs: u16,
    ss: u16,
    exit_rip: u64,
) -> bool {
    extern "efiapi" {
        fn sorveth_returnable_user_entry(entry: u64, stack: u64, cs: u64, ss: u64) -> u64;
    }
    if exit_rip == 0
        || RETURNABLE_RSP.load(Ordering::Acquire) != 0
        || EXPECTED_USER_FAULT_RIP.load(Ordering::Acquire) != 0
        || USER_EXIT_RETURN.load(Ordering::Acquire) != 0
        || USER_TRAP_PHASE.load(Ordering::Acquire) != 2
        || USER_BROKER_CALLS.load(Ordering::Acquire) != 4
        || EXPECTED_USER_EXIT_RIP
            .compare_exchange(0, exit_rip, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
    {
        return false;
    }
    (unsafe { sorveth_returnable_user_entry(entry, stack, cs as u64, ss as u64) == 1 })
        && RETURNABLE_RSP.load(Ordering::Acquire) == 0
        && EXPECTED_USER_EXIT_RIP.load(Ordering::Acquire) == 0
        && USER_EXIT_RETURN.load(Ordering::Acquire) == 0
}

/// Enter only the linked QEMU fixture, independently of the broker probe.
#[cfg(all(
    target_arch = "x86_64",
    any(feature = "qemu-native-fixture", feature = "qemu-space")
))]
pub(crate) unsafe fn run_returnable_linked_fixture(
    entry: u64,
    stack: u64,
    cs: u16,
    ss: u16,
    exit_rip: u64,
) -> bool {
    extern "efiapi" {
        fn sorveth_returnable_user_entry(entry: u64, stack: u64, cs: u64, ss: u64) -> u64;
    }
    if exit_rip == 0
        || RETURNABLE_RSP.load(Ordering::Acquire) != 0
        || EXPECTED_USER_FAULT_RIP.load(Ordering::Acquire) != 0
        || EXPECTED_USER_EXIT_RIP.load(Ordering::Acquire) != 0
        || USER_EXIT_RETURN.load(Ordering::Acquire) != 0
        || USER_TRAP_PHASE.load(Ordering::Acquire) != 0
        || USER_BROKER_CALLS.load(Ordering::Acquire) != 0
        || EXPECTED_FIXTURE_EXIT_RIP
            .compare_exchange(0, exit_rip, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
    {
        return false;
    }
    (unsafe { sorveth_returnable_user_entry(entry, stack, cs as u64, ss as u64) == 1 })
        && RETURNABLE_RSP.load(Ordering::Acquire) == 0
        && EXPECTED_FIXTURE_EXIT_RIP.load(Ordering::Acquire) == 0
        && USER_EXIT_RETURN.load(Ordering::Acquire) == 0
}

#[cfg(feature = "qemu-fault")]
pub unsafe fn run_controlled_page_fault_probe(address: u64) -> bool {
    unsafe { sorveth_controlled_fault_probe(address) == 1 }
}

#[cfg(target_arch = "x86_64")]
#[no_mangle]
pub extern "efiapi" fn sorveth_exception_general_protection_rust(error: u64) -> ! {
    crate::serial::write_line("SORVETH EXCEPTION: GENERAL PROTECTION");
    crate::serial::write("GP error code: ");
    crate::serial::write_hex_u64(error);
    crate::serial::write_line("");
    halt_fault()
}

#[cfg(target_arch = "x86_64")]
#[no_mangle]
pub extern "efiapi" fn sorveth_exception_double_fault_rust(error: u64) -> ! {
    crate::serial::write_line("SORVETH EXCEPTION: DOUBLE FAULT");
    crate::serial::write("Double-fault error code: ");
    crate::serial::write_hex_u64(error);
    crate::serial::write_line("");
    halt_fault()
}

#[cfg(target_arch = "x86_64")]
fn halt_fault() -> ! {
    loop {
        unsafe {
            core::arch::asm!("cli", options(nomem, nostack));
            core::arch::asm!("hlt", options(nomem, nostack));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gate_and_descriptor_match_x86_idt_binary_layout() {
        #[cfg(target_arch = "x86_64")]
        {
            assert_eq!(core::mem::size_of::<Gate>(), 16);
            assert_eq!(core::mem::size_of::<Descriptor>(), 10);
            let entry = Gate::new(0x1234_5678_90ab_cdef, 0x08);
            assert_eq!(entry.address(), 0x1234_5678_90ab_cdef);
            assert_eq!(entry.attributes, 0x8e);
        }
    }
}

#[cfg(all(target_arch = "x86_64", feature = "qemu-user"))]
static USER_TRAP_PHASE: AtomicU64 = AtomicU64::new(0);
#[cfg(all(target_arch = "x86_64", feature = "qemu-user"))]
static USER_BROKER_CALLS: AtomicU64 = AtomicU64::new(0);

#[cfg(all(target_arch = "x86_64", feature = "qemu-user"))]
core::arch::global_asm!(
    r#"
.global sorveth_user_int80_entry
sorveth_user_int80_entry:
    push rbx
    push rax
    push rcx
    push rdx
    push r8
    push r9
    push r10
    push r11
    mov rbx, rsp
    mov rcx, [rbx + 48]
    mov rdx, [rbx + 72]
    mov r8, [rbx + 32]
    mov r9, [rbx + 24]
    mov r10, [rbx + 16]
    mov r11, [rbx + 64]
    and rsp, -16
    sub rsp, 48
    mov [rsp + 32], r10
    mov [rsp + 40], r11
    call sorveth_user_int80_rust
    cmp qword ptr [rip + {user_exit_return}], 0
    je 5f
    mov qword ptr [rip + {user_exit_return}], 0
    jmp sorveth_returnable_user_resume
5:
    mov [rbx + 48], rax
    mov rsp, rbx
    pop r11
    pop r10
    pop r9
    pop r8
    pop rdx
    pop rcx
    pop rax
    pop rbx
    iretq
"#,
    user_exit_return = sym USER_EXIT_RETURN,
);

#[cfg(all(target_arch = "x86_64", feature = "qemu-user"))]
extern "C" {
    fn sorveth_user_int80_entry();
}

#[cfg(feature = "qemu-user")]
pub fn install_user_gateway() -> bool {
    #[cfg(target_arch = "x86_64")]
    unsafe {
        if !crate::tss::ready() {
            return false;
        }
        let kernel_code = IDT[3].selector;
        if kernel_code == 0 {
            return false;
        }
        let mut gate = Gate::new(sorveth_user_int80_entry as usize as u64, kernel_code);
        gate.attributes = 0xee; // present interrupt gate, DPL3
        IDT[0x80] = gate;
        true
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        false
    }
}

/// The ring-3 probe must execute two separate INT 0x80 instructions.
/// The first trap returns a known RAX value to user code. The second can
/// occur only if IRETQ returned to the unprivileged instruction stream.
#[cfg(all(target_arch = "x86_64", feature = "qemu-user"))]
#[no_mangle]
pub extern "efiapi" fn sorveth_user_int80_rust(
    number: u64,
    caller_cs: u64,
    handle: u64,
    value: u64,
    length: u64,
    caller_rip: u64,
) -> u64 {
    let _ = caller_rip;
    if caller_cs & 3 != 3 {
        crate::serial::write_line("FATAL: ring-3 trap came from wrong privilege");
        halt_fault();
    }
    #[cfg(any(feature = "qemu-native-fixture", feature = "qemu-space"))]
    {
        let expected = EXPECTED_FIXTURE_EXIT_RIP.load(Ordering::Acquire);
        if expected != 0 || number == SYS_LINKED_FIXTURE_DONE {
            if expected == 0
                || number != SYS_LINKED_FIXTURE_DONE
                || caller_rip != expected
                || (handle, value, length) != (0, 0, 0)
                || RETURNABLE_RSP.load(Ordering::Acquire) == 0
            {
                crate::serial::write_line("FATAL: invalid linked fixture completion");
                halt_fault();
            }
            EXPECTED_FIXTURE_EXIT_RIP.store(0, Ordering::Release);
            USER_EXIT_RETURN.store(1, Ordering::Release);
            return 0;
        }
    }
    #[cfg(any(feature = "qemu-transfer-a", feature = "qemu-transfer-b"))]
    {
        return unsafe { crate::transfer::dispatch(number, caller_cs, handle, value, length) };
    }
    #[cfg(not(any(feature = "qemu-transfer-a", feature = "qemu-transfer-b")))]
    let _ = length;
    #[cfg(any(feature = "qemu-isolate-a", feature = "qemu-isolate-b"))]
    {
        let _ = (handle, value);
        if let Some(reply) = crate::isolation::confirm_own_page(number, caller_cs) {
            return reply;
        }
        if let Some(reply) = crate::isolation::confirm_fault_recovery(number, caller_cs) {
            unsafe {
                core::arch::asm!(
                    "out dx, al",
                    in("dx") 0xf4u16,
                    in("al") 0x10u8,
                    options(nomem, nostack, preserves_flags),
                );
            }
            return reply;
        }
        crate::serial::write_line("FATAL: invalid ring-3 isolation test call");
        halt_fault();
    }
    #[cfg(not(any(
        feature = "qemu-isolate-a",
        feature = "qemu-isolate-b",
        feature = "qemu-transfer-a",
        feature = "qemu-transfer-b"
    )))]
    if number == SYS_PROBE_EXIT {
        let expected = EXPECTED_USER_EXIT_RIP.load(Ordering::Acquire);
        if expected == 0
            || caller_rip != expected
            || handle != 0
            || RETURNABLE_RSP.load(Ordering::Acquire) == 0
            || EXPECTED_USER_FAULT_RIP.load(Ordering::Acquire) != 0
            || USER_TRAP_PHASE.load(Ordering::Acquire) != 2
            || USER_BROKER_CALLS.load(Ordering::Acquire) != 4
        {
            crate::serial::write_line("FATAL: invalid voluntary exit request");
            halt_fault();
        }
        EXPECTED_USER_EXIT_RIP.store(0, Ordering::Release);
        USER_EXIT_RETURN.store(1, Ordering::Release);
        crate::serial::write_line("SORVETH M2-K.3t: CPL3 voluntary exit accepted");
        return 0;
    }
    if number == 7 && USER_TRAP_PHASE.load(Ordering::Acquire) == 0 {
        USER_TRAP_PHASE.store(1, Ordering::Release);
        crate::serial::write_line("Sorveth ring-3 syscall: entered kernel from user mode");
        #[cfg(not(any(
            feature = "qemu-isolate-a",
            feature = "qemu-isolate-b",
            feature = "qemu-transfer-a",
            feature = "qemu-transfer-b"
        )))]
        crate::serial::write_line("SORVETH M2-K.3r: dynamic process entered CPL3");
        return 0x5356_5246;
    }
    if number == 8 && USER_TRAP_PHASE.load(Ordering::Acquire) == 1 {
        USER_TRAP_PHASE.store(2, Ordering::Release);
        crate::serial::write_line("SORVETH RING3 ROUNDTRIP: verified");
        return 0;
    }
    if USER_TRAP_PHASE.load(Ordering::Acquire) == 2 {
        use sorveth_broker::{SYS_RESOURCE_READ, SYS_RESOURCE_WRITE};
        let index = USER_BROKER_CALLS.load(Ordering::Acquire);
        let expected = match index {
            0 | 2 | 3 => SYS_RESOURCE_READ,
            1 => SYS_RESOURCE_WRITE,
            _ => {
                crate::serial::write_line("FATAL: excess ring-3 broker syscalls");
                halt_fault();
            }
        };
        if number != expected {
            crate::serial::write_line("FATAL: incorrect ring-3 broker call order");
            halt_fault();
        }
        let reply = crate::user::dispatch(number, handle, value);
        USER_BROKER_CALLS.store(index + 1, Ordering::Release);
        return reply;
    }
    crate::serial::write_line("FATAL: invalid ring-3 syscall probe sequence");
    halt_fault()
}

/// Reset the fixed probe protocol only after both trusted returns completed.
#[cfg(all(target_arch = "x86_64", feature = "qemu-user"))]
pub(crate) fn reset_completed_user_probe() -> bool {
    if RETURNABLE_RSP.load(Ordering::Acquire) != 0
        || EXPECTED_USER_FAULT_RIP.load(Ordering::Acquire) != 0
        || EXPECTED_USER_EXIT_RIP.load(Ordering::Acquire) != 0
        || USER_EXIT_RETURN.load(Ordering::Acquire) != 0
        || USER_TRAP_PHASE.load(Ordering::Acquire) != 2
        || USER_BROKER_CALLS.load(Ordering::Acquire) != 4
    {
        return false;
    }
    USER_TRAP_PHASE.store(0, Ordering::Release);
    USER_BROKER_CALLS.store(0, Ordering::Release);
    true
}
