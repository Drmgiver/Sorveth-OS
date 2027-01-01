//! Dedicated Sorveth bootstrap kernel stack (M1-E).
//!
//! This is a permanent, statically allocated stack in the loader image, not
//! a protected/guarded per-task stack. The firmware mapping of this memory
//! is still inherited. After leaving the EFI entry stack, this trampoline
//! must never return to it. Interrupts stay masked.

use sorveth_abi::BootInfo;
use sorveth_memory::{MapSummary, MemoryMap};

#[cfg(target_arch = "x86_64")]
use core::{arch::asm, ptr};

#[cfg(target_arch = "x86_64")]
const STACK_BYTES: usize = 128 * 1024;

#[cfg(target_arch = "x86_64")]
#[repr(C, align(4096))]
struct KernelStack([u8; STACK_BYTES]);

#[cfg(target_arch = "x86_64")]
static mut KERNEL_STACK: KernelStack = KernelStack([0; STACK_BYTES]);

#[cfg(target_arch = "x86_64")]
static mut SAVED_MEMORY: MapSummary = MapSummary {
    descriptors: 0,
    conventional_pages: 0,
    highest_physical_end: 0,
};

#[cfg(target_arch = "x86_64")]
static mut SAVED_BOOT: Option<BootInfo> = None;

/// Transfer to the Sorveth-owned stack, preserving the memory-map summary.
/// The EFI loader's stack is never reused by this kernel entry afterward.
pub fn enter(memory: MapSummary, boot: BootInfo) -> ! {
    #[cfg(target_arch = "x86_64")]
    unsafe {
        ptr::write_volatile(ptr::addr_of_mut!(SAVED_MEMORY), memory);
        // Retain an owned value copy: the original firmware entry stack
        // is abandoned permanently when the kernel changes RSP.
        ptr::write_volatile(ptr::addr_of_mut!(SAVED_BOOT), Some(boot));
        let base = ptr::addr_of_mut!(KERNEL_STACK).cast::<u8>() as u64;
        let top = base + STACK_BYTES as u64;
        // Win64/efiapi requires 16-byte stack alignment at the call site
        // and 32 bytes of shadow space. CALL then pushes the return address.
        // Continuation is diverging and cannot return to the EFI stack.
        asm!(
            "mov rsp, {stack_top}",
            "and rsp, -16",
            "sub rsp, 32",
            "call {entry}",
            "ud2",
            stack_top = in(reg) top,
            entry = sym continue_on_owned_stack,
            options(noreturn),
        );
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        let _ = (memory, boot);
        crate::halt_forever()
    }
}

#[cfg(target_arch = "x86_64")]
extern "efiapi" fn continue_on_owned_stack() -> ! {
    let base = ptr::addr_of!(KERNEL_STACK) as u64;
    let end = base + STACK_BYTES as u64;
    let rsp: u64;
    unsafe {
        asm!("mov {}, rsp", out(reg) rsp, options(nomem, nostack, preserves_flags));
    }
    if !(base < rsp && rsp < end) {
        crate::serial::write_line("FATAL: Sorveth kernel stack transfer failed");
        crate::halt_forever();
    }
    crate::serial::write_line("Sorveth dedicated kernel stack: active");
    // K.1d controlled QEMU proof: briefly run on the image-only root while
    // already on Sorveth's own PE-resident stack, and restore the prior
    // inherited lower-level root before any other kernel operation.
    let boot_info = unsafe { ptr::read_volatile(ptr::addr_of!(SAVED_BOOT)) };
    let root_test = match boot_info {
        Some(info) => unsafe {
            crate::image_page_tables::verify_temporary_image_root(
                info.image_base,
                info.image_size,
                base,
                end,
            )
        },
        None => Err(crate::image_page_tables::Error::InvalidImage),
    };
    if root_test.is_err() {
        crate::serial::write_line("FATAL: temporary PE-only CR3 transition failed");
        crate::halt_forever();
    }
    crate::serial::write_line(
        "SORVETH M2-K.1d: temporary PE-only CR3 transition and stack access verified",
    );

    // K.1d read-only survival inventory: no root is replaced here. Require
    // trusted, supervisor-only live mappings of code, CPU tables and every
    // page of the kernel, worker, fault and trap stacks before future work
    // removes OVMF lower-level page-table inheritance.
    let survived = unsafe { crate::supervisor_audit::verify_bootstrap_survival(base, end) };
    match survived {
        Ok(report) if report.inspected_pages >= 16 => {
            crate::serial::write_line(
                "SORVETH M2-K.1d: live supervisor code stack IDT TSS mappings audited",
            );
            crate::serial::write("Sorveth inherited supervisor samples: ");
            crate::serial::write_u64(report.inspected_pages);
            crate::serial::write(" (legacy writable+executable: ");
            crate::serial::write_u64(report.legacy_write_execute_pages);
            crate::serial::write_line(")");
        }
        _ => {
            crate::serial::write_line("FATAL: supervisor survival mapping audit failed");
            crate::halt_forever();
        }
    }
    // Build an immutable bounded physical-page inventory on the retained
    // kernel stack, not on the abandoned UEFI entry stack. The copied
    // BootInfo refers to the loader-owned, still-mapped descriptor buffer.
    let boot = match unsafe { ptr::read_volatile(ptr::addr_of!(SAVED_BOOT)) } {
        Some(info) => info,
        None => {
            crate::serial::write_line("FATAL: saved handoff data unavailable");
            crate::halt_forever();
        }
    };
    let map = match unsafe { MemoryMap::from_boot_info(&boot) } {
        Ok(value) => value,
        Err(_) => {
            crate::serial::write_line("FATAL: retained descriptor map unavailable");
            crate::halt_forever();
        }
    };
    let manifest = unsafe { crate::supervisor_manifest::capture::<192>(&map, &boot, (base, end)) };
    let mut verified_supervisor_plan: Option<crate::supervisor_root_plan::Plan<192>> = None;
    match manifest {
        Ok(found)
            if found.len() >= 48
                && found.count_kind(crate::supervisor_manifest::Kind::KernelPaging) == 4 =>
        {
            crate::serial::write_line(
                "SORVETH M2-K.1d: physical backing and UEFI provenance manifest audited",
            );
            crate::serial::write_line(
                "SORVETH M2-K.1d: four owned kernel paging frames provenance verified",
            );
            crate::serial::write("Sorveth manifest mapped pages: ");
            crate::serial::write_u64(found.len() as u64);
            crate::serial::write(" (legacy WX: ");
            crate::serial::write_u64(found.legacy_writable_executable() as u64);
            crate::serial::write(", unclassified device pages: ");
            crate::serial::write_u64(found.unknown_device_pages() as u64);
            crate::serial::write_line(")");

            let private_window =
                match unsafe { crate::root::audit_private_window(&crate::FRAME_POOL) } {
                    Ok(evidence) => evidence,
                    Err(reason) => {
                        crate::serial::write(
                            "FATAL: private high-half frame ownership audit failed, code ",
                        );
                        crate::serial::write_u64(reason.code());
                        crate::serial::write_line("");
                        crate::halt_forever();
                    }
                };
            crate::serial::write_line(
                "SORVETH M2-K.1f: private high-half scratch mappings are allocator-owned",
            );
            crate::serial::write("Sorveth private-window scratch pages: ");
            crate::serial::write_u64(private_window.mapped_pages);
            crate::serial::write(" (range ");
            crate::serial::write_u64(private_window.first_virtual_page);
            crate::serial::write("..");
            crate::serial::write_u64(private_window.last_virtual_page);
            crate::serial::write_line(")");

            // Compile the manifest into candidate mappings without installing
            // them. The PE image builder owns image mappings; this planner
            // contributes verified non-image supervisor pages and defers
            // framebuffer endpoints until cache policy is explicit.
            let image_header = unsafe {
                core::slice::from_raw_parts(
                    boot.image_base as *const u8,
                    crate::image_sections::HEADER_LIMIT,
                )
            };
            let mut plan = match unsafe {
                crate::supervisor_root_plan::compile(&found, &boot, image_header)
            } {
                Ok(plan) if plan.image_records() > 0 => plan,
                _ => {
                    crate::serial::write_line("FATAL: supervisor survival mapping plan failed");
                    crate::halt_forever();
                }
            };
            if crate::supervisor_root_plan::include_private_window(
                &mut plan,
                &private_window,
                &found,
                &boot,
                image_header,
            )
            .is_err()
            {
                crate::serial::write_line("FATAL: private-window mapping plan failed");
                crate::halt_forever();
            }
            crate::serial::write_line(
                "SORVETH M2-K.1g: audited high-half mappings added to candidate plan",
            );
            let candidate_evidence = match unsafe {
                crate::image_page_tables::extend_and_verify_survival_plan(
                    &boot, &map, &plan, &found,
                )
            } {
                Ok(evidence)
                    if evidence.planner_mappings == plan.mapping_count()
                        && evidence.survival_records_verified == found.len()
                        && evidence.framebuffer_pages
                            == plan
                                .framebuffer()
                                .map_or(0, |framebuffer| framebuffer.pages) =>
                {
                    evidence
                }
                _ => {
                    crate::serial::write_line(
                        "FATAL: inactive supervisor candidate hierarchy verification failed",
                    );
                    crate::halt_forever();
                }
            };
            let candidate_tables = match unsafe {
                crate::image_page_tables::audit_candidate_table_ancestry(&boot, &map)
            } {
                Ok(evidence) if evidence.unique_table_frames > 0 => evidence,
                _ => {
                    crate::serial::write_line("FATAL: candidate page-table ownership audit failed");
                    crate::halt_forever();
                }
            };
            crate::serial::write_line(
                "SORVETH M2-K.1r: all candidate page tables are PE-resident and supervisor-only",
            );
            crate::serial::write("Sorveth candidate owned table frames: ");
            crate::serial::write_u64(candidate_tables.unique_table_frames as u64);
            crate::serial::write_line("");
            crate::serial::write_line(
                "SORVETH M2-K.1j: inactive complete planned mappings verified",
            );
            crate::serial::write_line(
                "SORVETH M2-K.1k: every survival manifest record verified in candidate",
            );
            let alias = (0..plan.mapping_count())
                .filter_map(|index| plan.mapping(index))
                .find(|mapping| {
                    mapping.kind == crate::supervisor_manifest::Kind::KernelPaging
                        && ((mapping.virtual_page >> 12) & 511) == 510
                });
            let private_base =
                alias.and_then(|mapping| mapping.virtual_page.checked_sub(510 * 4096));
            let probe_frames = private_base.and_then(|window| {
                let mut frames = [0u64; 2];
                let mut count = 0;
                for mapping in (0..plan.mapping_count()).filter_map(|index| plan.mapping(index)) {
                    if mapping.virtual_page >= window
                        && mapping.virtual_page < window + 510 * 4096
                        && mapping.writable
                        && !mapping.executable
                        && (count == 0 || mapping.physical_page != frames[0])
                    {
                        frames[count] = mapping.physical_page;
                        count += 1;
                        if count == frames.len() {
                            break;
                        }
                    }
                }
                (count == frames.len()).then_some(frames)
            });
            if let (Some(window_base), Some(probe_frames)) = (private_base, probe_frames) {
                if unsafe {
                    crate::image_page_tables::verify_temporary_survival_root(
                        boot.image_base,
                        boot.image_size,
                        base,
                        end,
                        window_base,
                        probe_frames,
                    )
                }
                .is_err()
                {
                    crate::serial::write_line(
                        "FATAL: candidate physical-window lifecycle probe failed",
                    );
                    crate::halt_forever();
                }
            } else {
                crate::serial::write_line("FATAL: candidate physical-window probe targets missing");
                crate::halt_forever();
            }
            crate::serial::write_line(
                "SORVETH M2-K.1m: candidate frame window remapped across distinct frames and cleaned",
            );
            crate::serial::write_line(
                "SORVETH M2-K.1n: occupied candidate frame-window slot rejected safely",
            );
            crate::serial::write_line(
                "SORVETH M2-K.1k: expanded candidate CR3 and kernel stack restored safely",
            );
            #[cfg(feature = "qemu-independent-root")]
            {
                if unsafe { crate::image_page_tables::activate_verified_survival_root() }.is_err() {
                    crate::serial::write_line(
                        "FATAL: independent candidate root activation failed",
                    );
                    crate::halt_forever();
                }
                crate::serial::write_line(
                    "SORVETH M2-K.1d: independent candidate root active without firmware tables",
                );
            }
            crate::serial::write("Sorveth verified planner leaves: ");
            crate::serial::write_u64(candidate_evidence.planner_mappings as u64);
            crate::serial::write(" (framebuffer UC pages: ");
            crate::serial::write_u64(candidate_evidence.framebuffer_pages);
            crate::serial::write_line(")");

            crate::serial::write("Sorveth private-window plan records: ");
            crate::serial::write_u64(plan.private_window_records() as u64);
            crate::serial::write_line("");
            crate::serial::write_line(
                "SORVETH M2-K.1e: bounded supervisor survival mapping plan compiled",
            );
            crate::serial::write("Sorveth external supervisor mappings: ");
            crate::serial::write_u64(plan.mapping_count() as u64);
            crate::serial::write(" (image records checked: ");
            crate::serial::write_u64(plan.image_records() as u64);
            crate::serial::write(", framebuffer endpoint records checked: ");
            crate::serial::write_u64(plan.device_endpoint_records() as u64);
            crate::serial::write_line(")");
            verified_supervisor_plan = Some(plan);
        }
        _ => {
            crate::serial::write_line("FATAL: supervisor physical backing manifest failed");
            crate::halt_forever();
        }
    }
    if !crate::fibers::verify_roundtrip() {
        crate::serial::write_line("FATAL: native kernel context switch failed");
        crate::halt_forever();
    }
    crate::serial::write_line("Sorveth native context switch: two worker roundtrips verified");
    if !crate::fibers::verify_scheduled_workers() {
        crate::serial::write_line("FATAL: scheduled kernel workers did not complete");
        crate::halt_forever();
    }
    crate::serial::write_line("Sorveth scheduled kernel contexts: A B A B verified");
    if unsafe { crate::process_roots::prepare_and_verify(&crate::FRAME_POOL) }.is_err() {
        crate::serial::write_line("FATAL: private process PML4 roots did not pass validation");
        crate::halt_forever();
    }
    crate::serial::write_line("Sorveth process roots: two distinct supervisor PML4 roots verified");
    crate::serial::write_line("SORVETH M2-K.1d: owned PML4 root clone and verification complete");
    crate::serial::write_line("SORVETH M2-K.3d: process PML4 roots claimed from frame ledger");
    let plan = match verified_supervisor_plan.as_ref() {
        Some(plan) => plan,
        None => {
            crate::serial::write_line("FATAL: verified supervisor mapping plan was lost");
            crate::halt_forever();
        }
    };
    match unsafe { crate::process_roots::audit_supervisor_plan(plan) } {
        Ok(verified) if verified >= plan.mapping_count() * 2 => {
            crate::serial::write_line(
                "SORVETH M2-K.1o: both process roots preserve planned supervisor mappings",
            );
            crate::serial::write("Sorveth process-root supervisor checks: ");
            crate::serial::write_u64(verified as u64);
            crate::serial::write_line("");
        }
        _ => {
            crate::serial::write_line("FATAL: process-root supervisor mapping audit failed");
            crate::halt_forever();
        }
    }
    #[cfg(not(feature = "qemu-independent-root"))]
    match unsafe { crate::process_roots::audit_inherited_page_tables(&map) } {
        Ok(inventory) => {
            crate::serial::write_line(
                "SORVETH M2-K.1q: process roots retain supervisor-only clones and shared lower ancestry",
            );
            crate::serial::write_line(
                "SORVETH M2-K.1p: inherited page-table ancestry inventoried across both process roots",
            );
            crate::serial::write("Sorveth inherited table frames: ");
            crate::serial::write_u64(inventory.unique_table_frames as u64);
            crate::serial::write(" (shared by both roots: ");
            crate::serial::write_u64(inventory.shared_table_frames as u64);
            crate::serial::write_line(")");
            crate::serial::write("Sorveth inherited table UEFI types 0..15: ");
            for (index, count) in inventory.uefi_type_counts.iter().enumerate() {
                if index != 0 {
                    crate::serial::write(",");
                }
                crate::serial::write_u64(*count as u64);
            }
            crate::serial::write(" (other types: ");
            crate::serial::write_u64(inventory.other_uefi_types as u64);
            crate::serial::write_line(")");
        }
        Err(crate::process_roots::Error::InheritedTableInventoryFull) => {
            crate::serial::write_line("FATAL: inherited page-table inventory capacity exceeded");
            crate::halt_forever();
        }
        Err(_) => {
            crate::serial::write_line("FATAL: inherited page-table ancestry audit failed");
            crate::halt_forever();
        }
    }
    #[cfg(feature = "qemu-independent-root")]
    crate::serial::write_line(
        "SORVETH M2-K.1r: inherited firmware table ancestry absent from active process roots",
    );
    if unsafe { crate::process_roots::verify_setup_rollback(&crate::FRAME_POOL) }.is_err() {
        crate::serial::write_line("FATAL: process mapping setup rollback failed");
        crate::halt_forever();
    }
    crate::serial::write_line(
        "SORVETH M2-K.3b: failed mapping setup rolled claims back through zeroed quarantine",
    );
    if unsafe { crate::process_roots::map_private_pages(&crate::FRAME_POOL) }.is_err() {
        crate::serial::write_line("FATAL: process-private user mapping validation failed");
        crate::halt_forever();
    }
    crate::serial::write_line(
        "SORVETH M2-K.3c: private paging trees allocated from the frame ledger",
    );
    crate::serial::write_line(
        "Sorveth private process pages: distinct user RW/NX mappings verified",
    );
    crate::serial::write_line("SORVETH M2-K.1c: owned process paging-table construction verified");
    if unsafe { crate::address_scheduler::verify_scheduled_switches() }.is_err() {
        crate::serial::write_line("FATAL: scheduler address-space switching failed");
        crate::halt_forever();
    }
    crate::serial::write_line("Sorveth scheduler CR3: A B A B private address spaces verified");
    if unsafe { crate::address_scheduler::verify_dynamic_process_roots() }.is_err() {
        crate::serial::write_line("FATAL: dynamic process root lifecycle failed");
        crate::halt_forever();
    }
    crate::serial::write_line(
        "SORVETH M2-K.3m: dynamic roots map, audit, access and retire one private user page",
    );
    crate::serial::write_line(
        "SORVETH M2-K.3p: dynamic roots map and audit one private read-execute code page",
    );
    crate::serial::write_line(
        "SORVETH M2-K.3q: dynamic roots pair an RX code page with a writable NX stack page",
    );
    if unsafe { crate::address_scheduler::verify_lifecycle_hardening() }.is_err() {
        crate::serial::write_line("FATAL: task address-space lifecycle guards failed");
        crate::halt_forever();
    }
    crate::serial::write_line("SORVETH M2-I HARDENING: blocked, stale and damaged mappings denied");
    crate::serial::write_line(
        "SORVETH M2-K.3k: multiple tasks share a process root; teardown waits for all tasks",
    );
    crate::serial::write_line(
        "SORVETH M2-K.1d: scheduler owned-frame audit and restored root denial verified",
    );
    crate::serial::write_line(
        "SORVETH M2-K.1c: registered process-table audit through owned window verified",
    );
    if !verify_user_buffer_policy() {
        crate::serial::write_line("FATAL: numeric user-buffer range validation failed");
        crate::halt_forever();
    }
    crate::serial::write_line("SORVETH M2-J.1: bounded user address ranges validated");
    if !unsafe { crate::process_roots::verify_user_page_walk() } {
        crate::serial::write_line(
            "FATAL: process-specific user page translation validation failed",
        );
        crate::halt_forever();
    }
    crate::serial::write_line("SORVETH M2-J.2: process-owned read/write page walks verified");
    crate::serial::write_line(
        "SORVETH M2-K.1b: owned page-table reads and process frames verified",
    );
    if !unsafe { crate::user_copy::verify_copy_from_user() } {
        crate::serial::write_line("FATAL: bounded process-owned user copy-in failed");
        crate::halt_forever();
    }
    crate::serial::write_line("SORVETH M2-J.3: bounded copy-in and denied buffers verified");
    if !unsafe { crate::user_copy::verify_copy_to_user() } {
        crate::serial::write_line("FATAL: bounded writable user copy-out failed");
        crate::halt_forever();
    }
    crate::serial::write_line("SORVETH M2-J.4: bounded writable copy-out and denial verified");
    crate::serial::write_line(
        "SORVETH M2-K.4b: pinned two-page copy-in and copy-out verified across a page boundary",
    );
    crate::serial::write_line(
        "SORVETH M2-K.1d: user-copy integrity verified through owned frame aliases",
    );
    crate::serial::write_line("SORVETH M2-K.1d: owned read-only mapping denial verified");
    crate::serial::write_line("SORVETH M2-K.1b: user copy via owned frame window verified");
    if !unsafe { crate::process_roots::verify_dynamic_user_buffer_spans(&crate::FRAME_POOL) } {
        crate::serial::write_line("FATAL: dynamic user-buffer lifetime validation failed");
        crate::halt_forever();
    }
    crate::serial::write_line(
        "SORVETH M2-K.4f: dynamic buffer span rollback, copy, pin, unmap, and recycle verified",
    );
    if !unsafe { crate::process_roots::verify_copy_pin_blocks_teardown(&crate::FRAME_POOL) } {
        crate::serial::write_line("FATAL: user-copy frame pin did not block teardown");
        crate::halt_forever();
    }
    crate::serial::write_line("SORVETH M2-K.4a: copy frame pins block teardown until release");
    crate::serial::write_line(
        "SORVETH M2-K.4b: both pages remain pinned across a boundary-copy lifetime",
    );
    let old_first_identity =
        match crate::process_roots::process_identity(crate::process_roots::Process::First) {
            Some(identity) => identity,
            None => {
                crate::serial::write_line("FATAL: first process-root identity unavailable");
                crate::halt_forever();
            }
        };
    let old_second_identity =
        match crate::process_roots::process_identity(crate::process_roots::Process::Second) {
            Some(identity) => identity,
            None => {
                crate::serial::write_line("FATAL: second process-root identity unavailable");
                crate::halt_forever();
            }
        };
    if unsafe { crate::process_roots::teardown_address_spaces(&crate::FRAME_POOL) }.is_err() {
        crate::serial::write_line("FATAL: ordered process address-space teardown failed");
        crate::halt_forever();
    }
    crate::serial::write_line(
        "SORVETH M2-K.3g: scheduler references preflighted before mappings and roots were retired",
    );
    crate::serial::write_line(
        "SORVETH M2-K.3a: process mappings removed before frames entered quarantine",
    );
    if unsafe { crate::process_roots::prepare_and_verify(&crate::FRAME_POOL) }.is_err() {
        crate::serial::write_line("FATAL: process roots were not recreated with fresh generations");
        crate::halt_forever();
    }
    crate::serial::write_line(
        "SORVETH M2-K.3f: retired PML4 frames reused only with next-generation claims",
    );
    if crate::process_roots::process_root_for_identity(old_first_identity).is_some()
        || crate::process_roots::process_root_for_identity(old_second_identity).is_some()
    {
        crate::serial::write_line("FATAL: stale process-root identity resolved after reuse");
        crate::halt_forever();
    }
    crate::serial::write_line(
        "SORVETH M2-K.3h: stale process-root identities rejected after generation change",
    );
    if unsafe { crate::process_roots::map_private_pages(&crate::FRAME_POOL) }.is_err() {
        crate::serial::write_line("FATAL: process address-space recreation failed");
        crate::halt_forever();
    }
    crate::serial::write_line(
        "SORVETH M2-K.3a: process mappings recreated from zeroed next-generation frames",
    );
    #[cfg(all(
        feature = "qemu-catalog-note-client",
        not(feature = "qemu-catalog-space")
    ))]
    crate::note_disk::catalog_note_probe();

    #[cfg(all(
        feature = "qemu-space",
        any(
            not(feature = "qemu-catalog-note-client"),
            feature = "qemu-catalog-space"
        )
    ))]
    {
        // The experiment's dynamic-root audit still depends on the
        // bootstrap mappings being registered. Leave both roots idle;
        // only the Board's scheduler-selected root runs user code here.
        let Some(frame) = (unsafe { crate::process_roots::run_space_board(None) }) else {
            crate::serial::write_line("FATAL: Space Board did not return a valid client frame");
            crate::halt_forever();
        };
        crate::serial::write_line("SORVETH SPACE PROBE: linked Board client frame accepted");
        #[cfg(feature = "qemu-catalog-space")]
        crate::note_disk::catalog_space_run(&boot.framebuffer, frame);
        #[cfg(not(feature = "qemu-catalog-space"))]
        crate::space::run(&boot.framebuffer, frame);
    }

    #[cfg(all(
        feature = "qemu-user",
        not(feature = "qemu-space"),
        not(any(
            feature = "qemu-isolate-a",
            feature = "qemu-isolate-b",
            feature = "qemu-transfer-a",
            feature = "qemu-transfer-b"
        ))
    ))]
    {
        #[cfg(feature = "qemu-native-fixture")]
        {
            if !unsafe { crate::process_roots::verify_linked_elf_fixture() } {
                crate::serial::write_line("FATAL: linked ELF fixture execution or cleanup failed");
                crate::halt_forever();
            }
            crate::serial::write_line(
                "SORVETH M2-K.3x: linked ELF ran in CPL3; data, stack and reclamation verified",
            );
        }
        let mut scheduler = crate::address_scheduler::AddressScheduler::<1>::new();
        let (allowed, foreign) = match crate::user::initialize_broker() {
            Some(handles) => handles,
            None => crate::halt_forever(),
        };
        let retired = run_dynamic_probe(&mut scheduler, None, allowed, foreign, 0);
        if !crate::interrupts::reset_completed_user_probe() {
            crate::halt_forever();
        }
        let (allowed, foreign, stale) = match crate::user::restart_broker() {
            Some(handles) => handles,
            None => crate::halt_forever(),
        };
        run_dynamic_probe(&mut scheduler, Some(retired), allowed, foreign, stale);
        crate::serial::write_line("SORVETH M2-K.3u: two complete process lifetimes verified");
        unsafe {
            asm!(
                "out dx, al",
                in("dx") 0xf4u16,
                in("al") 0x10u8,
                options(nomem, nostack, preserves_flags),
            );
        }
        crate::halt_forever();
    }

    #[cfg(all(
        feature = "qemu-user",
        any(
            feature = "qemu-isolate-a",
            feature = "qemu-isolate-b",
            feature = "qemu-transfer-a",
            feature = "qemu-transfer-b"
        )
    ))]
    {
        #[cfg(any(feature = "qemu-transfer-a", feature = "qemu-transfer-b"))]
        let (allowed, foreign) = match crate::transfer::initialize() {
            Some(handles) => handles,
            None => {
                crate::serial::write_line("FATAL: memory syscall authority unavailable");
                crate::halt_forever();
            }
        };
        #[cfg(not(any(feature = "qemu-transfer-a", feature = "qemu-transfer-b")))]
        let (allowed, foreign) = match crate::user::initialize_broker() {
            Some(handles) => handles,
            None => {
                crate::serial::write_line("FATAL: task broker initialization failed");
                crate::halt_forever();
            }
        };
        let probe = match crate::root::prepare_user_probe(&crate::FRAME_POOL, allowed, foreign) {
            Ok(probe) => probe,
            Err(_) => {
                crate::serial::write_line("FATAL: ring-3 user mappings unavailable");
                crate::halt_forever();
            }
        };
        crate::serial::write_line("SORVETH M2-K.1d: owned ring-3 code stack and paging verified");
        let (cs, ss) = match crate::tss::user_selectors() {
            Some(selectors) => selectors,
            None => {
                crate::serial::write_line("FATAL: ring-3 selectors not loaded");
                crate::halt_forever();
            }
        };
        if !crate::interrupts::install_user_gateway() {
            crate::serial::write_line("FATAL: ring-3 trap gateway unavailable");
            crate::halt_forever();
        }
        #[cfg(any(feature = "qemu-isolate-a", feature = "qemu-isolate-b"))]
        {
            let target_root = match unsafe {
                crate::process_roots::attach_test_probe(crate::isolation::owner(), probe.entry)
            } {
                Ok(root) => root,
                Err(_) => {
                    crate::serial::write_line("FATAL: cannot attach selected process test code");
                    crate::halt_forever();
                }
            };
            crate::serial::write_line(
                "SORVETH M2-K.1d: owned ring-3 probe root attachment verified",
            );
            crate::serial::write_line("Sorveth ring-3 isolation: process-owned CR3 armed");
            unsafe {
                asm!("mov cr3, {}", in(reg) target_root, options(nostack, preserves_flags));
            }
        }
        #[cfg(any(feature = "qemu-transfer-a", feature = "qemu-transfer-b"))]
        {
            let root = match unsafe {
                crate::process_roots::attach_test_probe(crate::transfer::owner(), probe.entry)
            } {
                Ok(value) => value,
                Err(_) => {
                    crate::serial::write_line("FATAL: memory syscall probe mapping failed");
                    crate::halt_forever();
                }
            };
            crate::serial::write_line(
                "SORVETH M2-K.1d: owned ring-3 probe root attachment verified",
            );
            crate::serial::write_line("Sorveth ring-3 memory gateway: process CR3 armed");
            unsafe {
                asm!("mov cr3, {}", in(reg) root, options(nostack, preserves_flags));
            }
        }
        crate::serial::write_line("Sorveth ring-3 probe: user mappings and trap ready");
        unsafe { crate::user::enter(probe.entry, probe.stack, cs, ss) }
    }
    let summary = unsafe { ptr::read_volatile(ptr::addr_of!(SAVED_MEMORY)) };

    // Ordinary boot has no remaining process-root consumer after the QEMU
    // scheduler, copy and teardown proofs. Ring-3 feature images diverge above
    // and keep their roots alive for the duration of the user probe.
    #[cfg(not(feature = "qemu-user"))]
    {
        if unsafe { crate::process_roots::teardown_address_spaces(&crate::FRAME_POOL) }.is_err() {
            crate::serial::write_line("FATAL: final ordered process address-space teardown failed");
            crate::halt_forever();
        }
        crate::serial::write_line(
            "SORVETH M2-K.3g: final teardown preflighted task references before root reclamation",
        );
        crate::serial::write_line(
            "SORVETH M2-K.3e: scheduler references drained and process roots reclaimed",
        );
    }

    // The controlled #PF must now be serviced on Sorveth's own stack too.
    #[cfg(feature = "qemu-fault")]
    {
        let address = match crate::root::deliberate_fault_address() {
            Some(address) => address,
            None => {
                crate::serial::write_line("FATAL: missing unmapped test address");
                crate::halt_forever();
            }
        };
        if !unsafe { crate::interrupts::run_controlled_page_fault_probe(address) } {
            crate::serial::write_line("FATAL: controlled page fault did not recover");
            crate::halt_forever();
        }
        crate::serial::write_line("SORVETH CONTROLLED PAGE FAULT RECOVERY: resumed in kernel");
        unsafe {
            asm!(
                "out dx, al",
                in("dx") 0xf4u16,
                in("al") 0x10u8,
                options(nomem, nostack, preserves_flags),
            );
        }
        crate::halt_forever();
    }

    crate::serial::write_line("SORVETH CORE ONLINE / end of milestone 0");

    #[cfg(feature = "qemu-smoke")]
    {
        unsafe {
            asm!(
                "out dx, al",
                in("dx") 0xf4u16,
                in("al") 0x10u8,
                options(nomem, nostack, preserves_flags)
            );
        }
        crate::halt_forever();
    }

    #[cfg(not(any(feature = "qemu-smoke", feature = "qemu-fault", feature = "qemu-user")))]
    crate::monitor::run(summary, &crate::FRAME_POOL);

    #[cfg(any(feature = "qemu-fault", feature = "qemu-user"))]
    crate::halt_forever()
}

/// QEMU bootstrap self-test for M2-J.1's numeric-only user range policy.
/// Even a valid numeric range can still be unmapped or belong to a different
/// process. No pointer dereference or page-table walk occurs here.
#[cfg(target_arch = "x86_64")]
fn verify_user_buffer_policy() -> bool {
    use sorveth_paging::user_range::{
        validate_user_range, UserRangeError, MAX_USER_TRANSFER_BYTES,
    };
    use sorveth_paging::{PAGE_BYTES, USER_LIMIT};
    let a = match crate::process_roots::mapped_page(crate::process_roots::Process::First) {
        Some(value) => value,
        None => return false,
    };
    let b = match crate::process_roots::mapped_page(crate::process_roots::Process::Second) {
        Some(value) => value,
        None => return false,
    };
    let valid_a = validate_user_range(a.virtual_address, 8);
    let valid_b = validate_user_range(b.virtual_address, PAGE_BYTES);
    let cross_page = validate_user_range(a.virtual_address + PAGE_BYTES - 1, 2);
    matches!(valid_a, Ok(range) if range.start() == a.virtual_address && range.page_count() == 1)
        && matches!(valid_b, Ok(range) if range.start() == b.virtual_address && range.page_count() == 1)
        && matches!(cross_page, Ok(range) if range.page_count() == 2)
        && validate_user_range(0xfff, 1) == Err(UserRangeError::NullPage)
        && validate_user_range(USER_LIMIT - 1, 2) == Err(UserRangeError::OutsideUserSpace)
        && validate_user_range(u64::MAX, 1) == Err(UserRangeError::ArithmeticOverflow)
        && validate_user_range(a.virtual_address, 0) == Err(UserRangeError::ZeroLength)
        && validate_user_range(a.virtual_address, MAX_USER_TRANSFER_BYTES + 1)
            == Err(UserRangeError::TooLarge)
}

#[cfg(test)]
mod tests {
    #[test]
    fn stack_is_larger_than_initial_64k_and_page_aligned() {
        #[cfg(target_arch = "x86_64")]
        {
            assert!(super::STACK_BYTES >= 128 * 1024);
            assert_eq!(core::mem::align_of::<super::KernelStack>(), 4096);
        }
    }
}

/// Execute one fixed probe and check exact physical-frame balance.
#[cfg(all(
    target_arch = "x86_64",
    feature = "qemu-user",
    not(any(
        feature = "qemu-isolate-a",
        feature = "qemu-isolate-b",
        feature = "qemu-transfer-a",
        feature = "qemu-transfer-b"
    ))
))]
fn run_dynamic_probe(
    scheduler: &mut crate::address_scheduler::AddressScheduler<1>,
    previous: Option<(sorveth_task::TaskId, crate::process_roots::ProcessIdentity)>,
    allowed: u64,
    foreign: u64,
    denied_handle: u64,
) -> (sorveth_task::TaskId, crate::process_roots::ProcessIdentity) {
    // Snapshot the allocator before the process owns any frames.
    let pages_before = match crate::FRAME_POOL.status() {
        Ok(status) => status.available_pages,
        Err(_) => crate::halt_forever(),
    };
    let claims_before = match crate::FRAME_POOL.claim_count() {
        Ok(count) => count,
        Err(_) => crate::halt_forever(),
    };
    let process = match unsafe { crate::process_roots::create_process_root(&crate::FRAME_POOL) } {
        Ok(process) => process,
        Err(error) => {
            if error == crate::process_roots::Error::NoProcessSlots {
                crate::serial::write_line("FATAL: dynamic user process root table is full");
            } else if error == crate::process_roots::Error::FrameUnavailable {
                crate::serial::write_line("FATAL: dynamic user process root frame unavailable");
            } else if error == crate::process_roots::Error::VerificationFailed {
                crate::serial::write_line(
                    "FATAL: dynamic user process root generation check failed",
                );
            } else {
                crate::serial::write_line("FATAL: dynamic user process root creation failed");
            }
            crate::halt_forever();
        }
    };
    let protected = match crate::root::protected_kernel_address() {
        Some(address) => address,
        None => crate::halt_forever(),
    };
    let probe = match crate::root::build_probe(allowed, foreign, protected, denied_handle) {
        Ok(probe) => probe,
        Err(_) => {
            crate::serial::write_line("FATAL: ring-3 user probe image unavailable");
            crate::halt_forever();
        }
    };
    let offsets = match probe.exit_probe_offsets {
        Some(offsets) => offsets,
        None => crate::halt_forever(),
    };
    let code = &probe.bytes[..probe.len];
    let code_mapping = match unsafe {
        crate::process_roots::map_dynamic_process_code_page(process, code, &crate::FRAME_POOL)
    } {
        Ok(mapping) => mapping,
        Err(_) => {
            crate::serial::write_line("FATAL: dynamic RX user code mapping failed");
            crate::halt_forever();
        }
    };
    let stack_mapping = match unsafe {
        crate::process_roots::map_dynamic_process_stack_page(process, &crate::FRAME_POOL)
    } {
        Ok(mapping) => mapping,
        Err(_) => {
            crate::serial::write_line("FATAL: dynamic RW/NX user stack mapping failed");
            crate::halt_forever();
        }
    };
    let (cs, ss) = match crate::tss::user_selectors() {
        Some(selectors) => selectors,
        None => {
            crate::serial::write_line("FATAL: ring-3 selectors not loaded");
            crate::halt_forever();
        }
    };
    if !crate::interrupts::install_user_gateway() {
        crate::serial::write_line("FATAL: ring-3 trap gateway unavailable");
        crate::halt_forever();
    }
    crate::serial::write_line("SORVETH M2-K.3r: dynamic RX code and RW/NX stack mapped");
    let retired = match unsafe {
        crate::address_scheduler::run_dynamic_user_process(
            scheduler,
            previous,
            process,
            code_mapping,
            stack_mapping,
            probe.len,
            offsets,
            cs,
            ss,
        )
    } {
        Ok(retired) => retired,
        Err(_) => {
            crate::serial::write_line("FATAL: dynamic process exit failed");
            crate::halt_forever();
        }
    };
    if crate::FRAME_POOL
        .status()
        .map(|status| status.available_pages)
        != Ok(pages_before)
        || crate::FRAME_POOL.claim_count() != Ok(claims_before)
    {
        crate::serial::write_line("FATAL: dynamic process leaked physical frames");
        crate::halt_forever();
    }
    crate::serial::write_line("SORVETH M2-K.3s: process frame ledger restored");
    retired
}
