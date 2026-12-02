# Sorveth OS development roadmap

Status as of 2026-11-18. Each milestone is accepted only on observable evidence.

| Phase | Deliverable | Acceptance gate | State |
|---|---|---|---|
| M0-A | Source bootstrap | UEFI loader, freestanding kernel, ABI, capability prototype, memory map validation, host tests | Verified in CI |
| M0-B | First boot | EFI cross-build, QEMU reaches kernel after ExitBootServices, debug-exit signal | Verified in QEMU CI |
| M0-C | Interactive monitor | COM1 input, bounded editor, five built-in commands, QEMU-driven replies | Verified in QEMU CI |
| M1 | Memory/CPU foundation | Persistent frame allocation, page tables, IDT, interrupts, dedicated stack | Frame ledger, owned PML4/private pages, IDT/TSS/IST and dedicated stack verified in QEMU; most firmware mappings remain shared |
| M2 | Real microkernel separation | User-mode process, kernel syscalls, message IPC, scheduler and capability-checked mediation | M2-A..J accepted as bounded host/QEMU proofs; actual generic process runtime and preemptive scheduling still pending |
| M2-K | Managed memory and process lifetime | Firmware-independent mapping, dynamic frames, process lifecycle and generalized transfers | K.1 partial; K.2 accepted; K.3 accepted through K.3k for two fixed bootstrap slots, with K.3m adding one audited private RW/NX user page to dynamic roots; K.3n adds bounded ELF64 image preflight and segment materialization; K.3o adds page-aligned ET_DYN relocation support; K.3p adds an audited private RX page and K.3q adds a separate writable NX stack page. Multi-segment ELF mapping and ring-3 entry remain pending. K.4 accepted through K.4j; K.5 bounded regression matrix accepted |
| M3 | User-space system services | Separate storage/input/display driver services and initial resource persistence | Pending |
| M4 | Sorveth Space desktop | Window manager, compositor, keyboard/mouse, native resource explorer, desktop runs without AI | Pending |
| M5 | Native app platform | Manifests, action contracts, editable resources, Forge, Atlas, Frame, Script | Pending |
| M6 | Sorveth Mind | Local model adapters, explicit broker, sandboxed builder, approval/verifier, full off switch | Pending |
| M7 | Daily-computing expansion | Networking, browser path, audio, USB, updates, expanded hardware coverage, security hardening | Pending |

## Next implementation sequence

1. Extend dynamic roots with private user mappings, process-image loading,
   and a ring-3 entry path; then generalize task creation beyond the bootstrap
   scheduler slots and add preemptive scheduling.
2. Move input, display, and storage drivers into isolated user-space services
   with capability-checked IPC.
3. Build Sorveth Space with a framebuffer compositor, window manager,
   keyboard/mouse input, and native resource explorer.
4. Keep the accepted QEMU boot matrix and interactive monitor passing
   throughout.

M0 evidence: [passing GitHub Actions run 39874178796](https://github.com/Drmgiver/Sorveth-OS/actions/runs/39874178796).
The framebuffer has not been visually validated, and there has been no
bare-metal hardware test.

## Gate rules

- Source authored != compiled.
- Compiled != successfully booted.
- Boots under UEFI != independent native kernel (post-ExitBootServices is required).
- Capability handles in a struct != enforced inter-process capability security.
- A splash screen != a window server or usable desktop.
- A model demo != safe OS-level AI integration.

Known hazards: raw UEFI ABI layouts require audits; identity framebuffer mappings are
only a bootstrap assumption; fixed map buffers can be too small on some machines;
no memory allocator or real CPU protection exists yet. Early code is emulator-only,
not suitable for bare-metal use or handling personal data.


## M1-A — Physical frame ledger boundaries

The first retained ledger accepts only UEFI ConventionalMemory, explicitly excludes
the boot descriptor buffer, BootInfo, and visible framebuffer ranges, and cannot
be reset after installation. All claims are one-way and are **not yet usable RAM**
without an owned mapping and zeroing. No firmware runtime, loader or device memory
is reclaimed. Native drivers, userspace memory, paging and page reclamation remain
blocked until later acceptance tests prove isolation and controlled ownership.

## M1-B, phase 1 — Paging policy and firmware CR3 audit

Sorveth's allocation-free `sorveth-paging` module plans 4 KiB kernel/user
mappings, rejects writable+executable pages, noncanonical addresses,
inappropriate privilege halves, overlaps, and unapproved physical aliases.
A privileged read-only CR0/CR3/CR4 audit verifies the inherited four-level
paging configuration on actual QEMU boots. It **does not** inspect or replace
firmware page tables, change CR3, allocate or zero page-table frames, enable
NXE or enforce new hardware protections. Sorveth-owned tables and tested
CR3 transitions remain the next phase of M1-B.

**M1-B phase 1 acceptance:** [GitHub Actions run 39881282684](https://github.com/Drmgiver/Sorveth-OS/actions/runs/39881282684)
passed host Rust unit tests, UEFI build, ABI checks, rustfmt, post-firmware
native boot, and the interactive monitor test with the inherited paging audit.
This does not establish owned page-table installation or physical hardware support.

## M1-B, phase 2 — Sorveth top-level PML4 and CR3 transition

Sorveth now builds a distinct, page-aligned PML4 root from the inherited UEFI
PML4 entries. The transition checks identity translation for the current
firmware root and Sorveth's page, copies all 512 entries, checks the clone,
changes CR3, reads it back and logs the result **after** the transition.
The monitor's `paging` command reports this state. Automated QEMU tests
must confirm the post-switch marker and interactive command responses.

**Scope restriction:** the initial PML4 switch preserves the inherited
firmware mappings. The next section documents one independently created
high-half mapping with Sorveth-owned lower-level tables. All *other*
lower-level mappings remain firmware-owned and shared. No ring-3 isolation,
page fault handler, general RAM mapping facility, or safe physical-hardware
boot is claimed. The QEMU bootstrap still uses the OVMF identity map to
access and initialize physical paging frames.

### M1-B2 private 4-KiB mapping acceptance

The kernel now claims a conventional-memory physical frame from its retained
ledger, verifies the firmware identity window, zeroes that frame, and creates
fresh 4-KiB-aligned page-table pages for a previously absent higher-half slot.
Sorveth installs a supervisor-only writable, NX scratch mapping using its own
PML4/PDPT/PD/PT entries; it checks CPU NX support and enables EFER.NXE.
After writing CR3, Sorveth writes through the *new high virtual address* and
verifies the result through the claimed physical page. The QEMU integration
test requires the post-switch proof and the interactive paging command.

**Still experimental:** this private mapping is a bootstrap proof, not a
general-purpose virtual-memory allocator. The rest of the inherited tables
are shared; hardware page faults and fully isolated processes are still
unimplemented. No physical hardware boot is authorized.


## M1-C — Owned x86-64 synchronous-exception table

Sorveth installs a 256-entry interrupt descriptor table (IDT), with a
tested reversible breakpoint (#BP) handler and fatal page-fault (#PF) and
general-protection (#GP) reporters. The breakpoint wrapper preserves the
volatile registers, meets the UEFI x64 ABI stack/shadow-space requirements,
and returns using IRETQ. The read-only kernel console survives the test.

A dedicated QEMU fault-test image can read the deliberately *unmapped*
second page of the private high-half page table. The #PF handler prints
the fault address and error code before issuing QEMU's test-only success
exit, without resuming a faulting instruction. This is never done in a
normal boot.

Only synchronous faults are supported: hardware IRQs stay masked (CLI),
IST/TSS dedicated exception stacks, robust double-fault handling, timers,
SMP, unprivileged ring-3 tasks and recoverable page faults remain pending.

## M1-D — Restricted private kernel page allocation

A monotonic bootstrap mapper now claims and zeroes two additional conventional
frames from the permanent frame ledger. It installs supervisor-only NX PTEs in
Sorveth's private page table, invalidates TLB translations with INVLPG,
and verifies access through the high virtual addresses against their physical
frames. The first page is the original bootstrap proof, index 1 stays
unmapped for controlled fault testing, and the monitor reports three mapped
private pages. Both normal and fault-test QEMU boots verify the marker.

This is **not** a production heap or general virtual-memory manager: it still
requires the inherited OVMF identity mapping to initialize physical pages.
There is no reclamation, sharing, SMP serialization or user-mode access yet.

## M1-E — Dedicated kernel execution stack

The bootstrap kernel now switches irrevocably from the UEFI-provided stack to
a statically retained, 128 KiB, 4 KiB-aligned Sorveth-owned stack. The handoff
sets x64 calling-convention alignment and shadow space, then invokes a
non-returning kernel continuation. It reads RSP to verify the new stack bounds.
Normal QEMU boot, the interactive monitor, and the page-fault test all require
proof after the transition; deliberate faults run on the new stack.

Limitations: this is one global bootstrap stack inside the EFI image, without
guard pages, per-thread stacks, privilege switching, or IST/double-fault
protection. It is not a general-purpose scheduler stack.

## M1-F — Emergency exception stacks with TSS/IST

Sorveth now copies the inherited GDT descriptors into permanent kernel-owned
memory, appends a 64-bit TSS descriptor, loads GDTR and TR, then routes page
faults to a separate IST1 stack and double faults to IST2. This reserves two
32 KiB emergency stacks outside the ordinary 128 KiB kernel execution stack.
The QEMU page-fault image verifies that the page-fault callback's RSP is
inside IST1, before printing CR2/error-code diagnostics and the test marker.

This is early QEMU-only exception isolation: GDT code/data descriptors remain
inherited, both emergency stacks are statically allocated and unguarded,
and interrupt masking continues. No scheduler, IRQ dispatch, TSS RSP0 for
ring-3 privilege transitions, or recoverable page-fault process exists.

## M2-A — Internal capability-gated IPC queue

A `sorveth-ipc` no_std crate implements fixed-size endpoints with bounded
message payloads, FIFO delivery, backpressure, optional irreversible close,
and separate SEND/READ/MANAGE authorization via the capability table.
Handles for another endpoint or object kind cannot access the queue.
Derived handles respect attenuated rights; revoked and stale handles fail
before mutating queue state. Rust regression tests cover overflow, wraparound,
authorization, payload limits, revocation and endpoint closure.

The trusted kernel boot now creates an endpoint, derives SEND/READ handles,
roundtrips an owned message, revokes its root authority and verifies that
the now-stale handles are rejected; QEMU smoke tests require the marker.

**Important limit:** no userspace address space, syscall dispatcher, blocking
wait queues or scheduler exists yet, so this is not enforceable cross-process
IPC. It is the narrow transport and authorization primitive to build upon.

## M2-B — Generation-safe task registry and runnable selection

A `sorveth-task` no_std crate now tracks bounded task identities, runnable
and blocked states, fair circular selection, explicit wake/block transitions,
and generation changes on task exit. Host tests require fairness, stale ID
rejection, no scheduling of blocked slots, duplicate-object prevention,
and exhaustion behavior. The trusted kernel bootstrap exercises the registry
with two simulated tasks and publishes a serial marker in QEMU.

**Not yet multitasking:** no task has registers, a private stack, a page
table, CPU execution, timers or syscalls. The scheduler chooses *identities*,
not an actual process to run. This is groundwork for a future switcher.

## M2-C — Capability-gated IPC receiver parking and wakeup

The kernel-owned `sorveth-exchange` component composes an endpoint mailbox
with the generation-safe task registry. A receiver with READ authority can
park when the queue is empty; it becomes non-runnable. A *successful*
capability-authorized SEND wakes that task and preserves a dequeue reservation
so another task cannot steal its message. Unauthorized sends/receives and
queue overflow cannot create spurious wakeups. Revoked receive authority
releases the reservation without consuming queued data; cancellation and
task exit clear parked state. Tests exercise these races deterministically.

This is a **task-state and delivery handshake**, not actual CPU multitasking.
It still executes only in the privileged bootstrap and has neither ring-3
tasks, saved CPU contexts, hardware scheduling nor user-visible system calls.

## M2-D — Native cooperative x86 kernel context switching

Sorveth's x86-64 bootstrap contains a restricted assembly context switcher
that saves/restores the EFI/Windows-x64 ABI's nonvolatile general registers,
XMM6-XMM15, and RSP. A statically allocated 64 KiB worker stack is initialized
with an ABI-aligned synthetic return frame. A separate worker runs, yields to
the kernel stack, resumes from its saved continuation, and yields a second
time. Normal QEMU boot, fault-test boot and interactive monitor acceptance
all require the post-switch serial proof.

**Restricted scope:** this is one controlled ring-0 cooperative experiment.
The CPU still uses one address space; no actual scheduler-driven tasks,
time slicing, extended x87/AVX context, FPU per-task ownership, user privilege
isolation or ring-3 entry are implemented. This switcher must not yet be used
to run arbitrary workloads.

## M2-E — Scheduler-directed cooperative kernel workers

Sorveth tests two independent 64-KiB kernel worker stacks and saved Win64
register contexts. Its existing generation-safe Scheduler selects worker A,
worker B, then A and B again. Each resumes at its own suspended instruction
rather than restarting. The bootstrap rejects any incorrect order or
unexpected continuation; both QEMU modes and interactive boot require
an `A B A B` serial acceptance marker.

These workers are still explicitly controlled, privileged test functions.
There is no timer IRQ, preemption, independent address space, userspace code,
blocking syscall entry or complete floating-point/AVX context handling.


## M2-F — Experimental ring-3 INT80 privilege boundary

A dedicated \`qemu-user\` EFI image (never a normal boot) installs ring-3
code/data GDT selectors, a TSS RSP0 trap stack, and a DPL3 INT80 IDT gate.
Sorveth allocates two fresh physical frames and maps a read-only executable
machine-code stub and a writable NX stack in an unused lower-canonical
user-address subtree (U/S=1 at every paging level). It enters CPL3 via
IRETQ. The stub issues INT80, checks the returned RAX token in user mode,
then issues INT80 again; only the second successful trap exits QEMU.

**This is a test-only user transition, not a process service:** the stub
cannot perform general syscalls; its frame mappings still rely on OVMF's
bootstrap identity window for setup. There is no ELF loader, capability
table in userspace, process lifecycle, pointer validation, process-specific
CR3 switching, IRQ preemption or recoverable error handling.

## Immediate engineering sequence after M2-F

1. Convert the ring-3 proof into a separately tracked task with private
   address-space ownership and guaranteed kernel-only mappings.
2. Implement a small syscall ABI with explicit capability-table ownership,
   untrusted-pointer checks, bounded copy-in/out and rejection of forged handles.
3. Preserve the demonstrated scheduler-controlled kernel context switches,
   adding user register/extended-state save and TSS RSP0 lifecycle semantics.
4. Add scheduler/interrupt integration and process exit/fault recovery without
   allowing one faulty task to bring down the kernel.
5. Continue native storage, input, display and resource services, then Sorveth
   Space, application tooling and eventually optional Sorveth Mind.

**M2-F acceptance:** [successful GitHub Actions run 40160414357](https://github.com/Drmgiver/Sorveth-OS/actions/runs/40160414357).
This verifies a controlled QEMU CPL3 entry and two trap transitions, **not**
a complete, secure, general-purpose userspace or bare-metal support.



## M2-G — User-mode supervisor-memory denial test

The qemu-user stub now returns from its second INT80 as well, then tries to
read the existing high-half Sorveth supervisor-only private scratch page.
The controlled acceptance test requires a real x86 #PF on IST1 with
CR2 equal to that page and error-code bits P=1, W=0, U=1 (0x5).
Only that exact fault sequence signals the emulator's success exit.
If user code can read the page, faults for another reason, or cannot return
from the kernel trap, the image must not report success.

This checks a concrete hardware-enforced user/supervisor boundary, but it
does not yet establish a complete hostile-code sandbox or a task-specific
kernel/user address-space strategy.

**M2-G acceptance:** [passing GitHub Actions run 40160674706](https://github.com/Drmgiver/Sorveth-OS/actions/runs/40160674706), including the test-only ring-3 supervisor-memory denial and all earlier emulator acceptance gates.

## M2-H — Task-bound capability checks across a ring-3 syscall trap

The `sorveth-broker` no-heap crate binds global capability handles to
generation-safe task identities selected by the **kernel**, not user registers.
Kernel-only grant/derive/revoke and task-exit operations enforce ownership.
Its bounded, pointer-free resource READ/WRITE ABI returns a scalar in RAX.
The same numeric handle cannot grant authority to a different task, and a
task with READ authority cannot WRITE.

The qemu-user image presents a READ-only handle in RDX. Its ring-3 stub
first reads a test resource successfully, then verifies that a WRITE
attempt, a zero forged token and another task's valid WRITE token are all
denied. Every expected result is compared **in ring 3**; a mismatch
cannot reach the final protected-kernel-page fault or debug-exit marker.
Only then does the previous hardware supervisor-memory-denial test run.

**Boundary:** one hardcoded identity in the privileged QEMU bootstrap,
not an independent process scheduler or generic system call ABI. No
user pointers are passed, so copy-in/out and invalid-address handling
remain unimplemented. Per-process CR3, task lifetimes, real services,
preemption and hardware support are also pending.

**M2-H acceptance:** [successful GitHub Actions run 40163063162](https://github.com/Drmgiver/Sorveth-OS/actions/runs/40163063162), including Rust host unit tests, UEFI compilation, code-format checks, native QEMU boot, deliberate page fault, serial monitor and real ring-3 authorization/denial checks. The implementation is not production userspace.


## M2-I.1 — Separate supervisor-only process root pages

Sorveth prepares two distinct, 4 KiB-aligned physical PML4 root pages from
its kernel root. Present inherited mappings have their top-level USER flag
cleared; absent entries remain zero. Two unused lower-canonical PML4 slots
are identified for future private user-space mappings but are deliberately
left nonpresent. Hardware QEMU acceptance temporarily loads each process
root through CR3, validates the physical root and shared supervisor scratch
mapping, then restores the original kernel root before resuming boot.

This is only the **root-page foundation**, not independent user execution.
Lower-level kernel/firmware page tables are still shared and the identity
mapping of loader storage still depends on OVMF. Process-private physical
frames, individual user mapping subtrees and memory isolation are the next
M2-I goals.


## M2-I.2 — Separate physical user data pages and subtrees

Sorveth's permanent physical frame ledger claims two **different** 4 KiB
conventional-memory frames. Each is zeroed before being exposed in its own
three-level PDPT/PD/PT subtree and previously reserved private PML4 slot.
Every page-table level is USER=1, the data leaf is writable but NX, and no
table or physical frame is shared between the two user mapping subtrees.

QEMU temporarily installs each process's CR3 and reads/writes a different
test value through the process's user virtual address. The kernel validates
both underlying physical values, restored CR3, absent cross-process PML4
slots and the absence of these mappings in the kernel root. Both page-table
sets are checked via the previously validated bootstrap identity map.
Normal monitor, controlled fault and ring-3 tests must still pass.

**Scope:** the CPU runs these probes at CPL0, not as simultaneously running
unprivileged processes. Both process PML4 roots still share inherited
supervisor-only kernel subtrees, which rely on OVMF identity mapping. Actual
ring-3 cross-process access denial and task execution are M2-I.3/I.4 tasks,
not claims of this milestone.


## M2-I.3 — Scheduler-directed process address-space switching

A trusted kernel-only address-space scheduler binds generation-safe task IDs
to the two separately owned PML4 roots. It refuses duplicate bindings,
honors blocked tasks, rejects stale task generations, and selects runnable
tasks through Sorveth's existing fair Scheduler rather than accepting raw
process root pointers from userspace.

The QEMU bootstrap executes four selections: process A, B, A, B. For each
selected task the kernel loads its corresponding physical root into CR3,
checks the selected private USER RW/NX virtual data page, updates the
memory through that address, and returns to Sorveth's kernel CR3 before
proceeding. It verifies the other process's physical frame was unchanged,
the foreign user's PML4 slot remains unmapped, the correct root was active
and the second visit resumes with the previous write intact. Scheduler
blocking, waking and exit are checked afterward. Normal QEMU, controlled
fault, ring-3 authorization, and interactive monitor tests require the
A-B-A-B marker.

**Scope:** CPU memory-root switching is real, but selected tasks do not
yet execute their own ring-3 instructions. The kernel runs this deterministic
single-core test with maskable interrupts disabled, and kernel/firmware
subtrees remain shared. M2-I.4 will test actual user-mode access denial
across process boundaries; full task context switching, separate user
stacks, user-pointer validation and preemption remain future work.


## M2-I.4 — Bidirectional CPL3 cross-process memory denial

Two QEMU-only EFI builds, qemu-isolate-a and qemu-isolate-b, execute under
independently owned process CR3 roots. Each executable reads its own private
RW/NX user page in ring 3, compares its expected value, signals successful
reading through a one-shot INT80 and then deliberately reads the foreign
process's private address. That address must fault because the other
process's PML4 user slot is absent.

Success requires a real x86 page fault on Sorveth's IST1, CR2 identifying
the foreign address, page-fault error low bits exactly 0x4 (nonpresent
user-mode read), the selected CR3 still active, and the foreign PML4 slot
nonpresent. Each direction has a separate emulator run and success marker.
No unexpected fault, successful foreign access, or failure to read the own
page may produce a passing debug exit.

This is a deterministic security acceptance test, NOT a production
process loader, general userspace fault recovery or independently running
ring-3 scheduler. The experimental kernel still shares inherited supervisor
mappings and depends on OVMF identity mapping for bootstrap table inspection.


## M2-I.5 — Task identity and process-address-space lifecycle hardening

Before a task-owned address space can activate, the kernel now requires a
**Ready**, generation-matched task identity bound to that process. It
rejects blocked, retired or stale identities and missing or misaligned
page-table roots. A trusted physical-root audit verifies distinct process
PML4 roots, Sorveth-owned PDPT/PD/PT ancestry, independent physical
frames, exact USER RW/NX leaf flags and absent foreign/kernel user slots.

CR3 switches are wrapped in a restricted guard that verifies the active
kernel root before entering and restores kernel CR3 on normal Rust
return. A deterministic QEMU acceptance check blocks a task, retires it,
reuses its slot with a new generation and confirms stale IDs cannot
activate memory. It then deliberately clears the USER bit of an
**inactive** process root's PML4 mapping, checks that the ownership audit
fails closed, restores the original entry, and verifies the replacement
task can safely activate the restored root. Post-exit activations must
also be denied.

This closes M2-I's sequence of QEMU bootstrap proofs (independent top
roots, private memory mappings, scheduler-directed CR3, bidirectional
CPL3 isolation and lifecycle validation). It does **not** implement
fully scheduled ring-3 processes, automatic frame reclamation,
firmware-independent supervisor paging, general fault recovery, or
production user-memory services. Those remain later milestones.


## M2-J.1 — Numeric validation of bounded user-buffer ranges

New standalone allocation-free policy module in sorveth-paging:
validate_user_range(start, length) returns an opaque UserRange with a
half-open byte interval and first/last 4 KiB user-page addresses, or an
explicit error. Each request must satisfy the following conditions:

- Nonzero byte length: zero length is always rejected, not an exception
  for an invalid or otherwise dangerous address.
- At most 64 KiB per operation (an eventual larger transfer must be
  divided into individually checked bounded requests).
- Checked 64-bit end computation that rejects wraparound.
- Every accessed byte lies from virtual 0x1000 inclusive to the 48-bit,
  four-level USER_LIMIT exclusive; the first page is deliberately excluded.
  End-exclusive equal to USER_LIMIT is valid.
- Unaligned buffers and two-page crossings are valid *numeric* requests.
  A misaligned maximal buffer covers at most 17 distinct 4-KiB pages.

Host unit tests check valid boundary bytes, unaligned crossings, maximum
length, null/zero-length, overflow, kernel/noncanonical pointers and
page-span invariants. Each QEMU mode and the interactive monitor also
require a boot-time policy self-check using both existing private process
numeric virtual addresses, with no memory access.

**Out of scope:** success does not imply the page exists, has USER/WRITE
permission, belongs to the calling task, or stays mapped. No untrusted
pointer is dereferenced. Process-specific page-table walking follows in
M2-J.2, while copy-in/copy-out safety comes in M2-J.3 and M2-J.4.


## M2-J.2 — Process-aware, fail-closed page-table validation

The new sorveth-paging user_walk module accepts a prevalidated UserRange,
a trusted process PML4 root, and a read-only callback returning individual
64-bit physical page-table entries. It walks four levels for *every* 4 KiB
page in the requested range and requires PRESENT and USER at every level,
plus WRITE at every level for write access. Missing mappings, supervisor
permissions, read-only paths on writes, invalid physical frames, unknown
table frames and 1-GiB/2-MiB huge pages fail closed.

Returned physical page addresses are a bounded snapshot of up to 17 pages;
not a pin, ownership grant, or permission to copy after mappings change.
The walker never dereferences arbitrary physical addresses or user data.
The kernel bridge chooses an existing kernel-owned Process identity and
runs M2-I.5 mapping audits before walking. Its callback reads only the four
whitelisted page-table frames owned by that process, all previously checked
for safe identity mappings. The bridge currently knows the M2-I.2 private
data subtrees, not arbitrary application mappings.

Host tests cover cross-page success and noncontiguous physical frames,
missing and unowned tables, non-user ancestors, read-only ancestors/leaves,
huge pages and hardware-maintained Accessed/Dirty bits. QEMU verifies both
process-owned pages for read/write permissions, rejects logical A-to-B and
B-to-A cross-process walks, and rejects buffers crossing each unmapped
second page. Normal boot, fault, ring-3 syscall/isolation and monitor tests
remain mandatory.

No copying, frame pinning, concurrent process execution or general-purpose
user-memory service is claimed. M2-J.3 will address safe copy-from-user.


## M2-J.3 — Bounded copy-in from process-owned user data

Sorveth now performs real reads from user process A/B private data into a
borrowed, kernel-owned byte slice. The kernel-only entry point accepts a
trusted Process enum, a user virtual start address and the destination,
with the destination length defining the entire bounded transfer.

First, M2-J.1 validates the full numeric user range, including 64-KiB
policy limit, user/kernel boundary and zero length. M2-J.2 then walks the
selected process root for *every* page, verifying supervisor/user rights.
Before any destination byte changes, the M2-J.3 policy checks every
resolved physical page against the selected process's permanent owned
data frame; the kernel confirms an existing physical identity mapping
across the frame, checks its own CR3 and masked interrupts, then reads
source bytes through that known physical mapping. It does NOT directly
dereference the user virtual pointer or accept a user-supplied CR3.
All rejection paths leave the destination unchanged.

The generic no-heap byte-span helper can copy across multiple distinct
physical 4-KiB frames after all have been admitted, and its host tests
check a misaligned two-page transfer with noncontiguous physical frames,
rejection of the second frame *before any data copy*, length mismatch,
and the final byte of a page. The live kernel QEMU implementation is
deliberately more restrictive: it only permits the one currently registered
private 4-KiB frame for each process. QEMU tests copy the existing
per-process sentinel, read an offset substring, access the page's final
byte, deny the foreign process's data, deny a buffer crossing into an
unmapped adjacent page, and reject null, overflow and empty requests
without changing kernel destination bytes or user data.

The source frames and paging tables are permanently retained and not
reclaimed; only one QEMU bootstrap CPU is running with interrupts masked.
This is the narrow lifetime guarantee that keeps a validated mapping
stable during a copy. The implementation is NOT yet safe for arbitrary
concurrently remappable user buffers, multiple CPUs, page reclaim,
general user syscalls, or recoverable user faults. Later milestones
must implement those conditions and user-facing authority binding.
Next: M2-J.4 bounded kernel-to-user copying.


## M2-J.4 — Bounded copy to writable user-process pages

The kernel now has an internal, no-heap copy-to-user path that accepts
a trusted Process identity, a destination user virtual address, and a
borrowed kernel-owned byte slice. It validates the entire destination
range through J.1 and walks every mapped page with J.2's explicit WRITE
permission requirement at PML4, PDPT, PD and PT levels. It checks the
kernel CR3 and masked interrupts and confirms identity access to the
entire permanent physical process data page before any write.

The shared paging policy preflights ALL resolved physical destination
frames against the selected process-owned allowlist before copying a
single byte. It supports misaligned spans and separately owned,
noncontiguous physical pages when the kernel's callback guarantees
those pages remain mapped and writable; its host tests cover these
spans, the page's final byte, length mismatch and rejection of an
unowned second frame with **zero writes**.

This milestone's QEMU implementation deliberately permits only the
single permanently claimed 4-KiB data page for each experimental process.
It writes test bytes to A and B, independently reads them back through
J.3 copy-from-user, restores their original sentinel values, and
checks that other-process memory remains unchanged. It also denies
foreign destination addresses, missing second pages, null/overflow/
kernel pointers, and zero-length requests. A controlled test removes
WRITE from the selected inactive private PTE and verifies that the
existing process-root ownership audit rejects the write attempt;
the PTE is restored before proceeding.

This is a kernel-internal, single-core QEMU bootstrap proof. No
general-purpose user syscall, multiple CPUs, preemption, dynamic
unmapping, frame reclamation, or recoverable copy faults are supported
yet; frame and page-table stability are guaranteed here only by their
permanent allocation and serialized execution. M2-J.5 will bind
copy operations to authorized caller identities in a syscall interface.


## M2-J.5 — Capability-gated user-memory syscalls (experimental)

Two QEMU-only EFI builds, qemu-transfer-a and qemu-transfer-b, enter
CPL3 with the respective process-owned CR3. Each program calls INT80
with a capability in RDX, user pointer in R8, and length in R9. The
interrupt entry passes length as the fifth x64 EFI ABI argument. The
kernel checks the active CR3, uses its OWN saved generation-safe TaskId
and process binding, validates a memory-specific READ/WRITE capability,
then temporarily switches to kernel CR3 for the existing J.3/J.4
bounded copy functions. The process root is restored before IRETQ.
Neither a process ID nor a TaskId nor a CR3 can be supplied by user code.

The memory authority registry binds a specific TaskId and memory object
to opaque capabilities, distinguishes READ and WRITE, rejects forged and
foreign-task tokens, and revokes grants when a task retires.
Both directions test successful eight-byte copy-in, valid write and
direct ring-3 readback, and denied wrong-rights, forged/foreign token,
foreign user addresses, zero lengths and unmapped page crossings.
The kernel verifies the foreign frame remains intact and restores the
original process data before allowing QEMU to exit successfully.
All previous kernel boot, fault, ring-3 isolation and monitor tests
remain mandatory.

**Scope:** This is a test-only fixed eight-byte syscall ABI under the
single-core, nonpreemptive QEMU bootstrap with permanently owned pages.
It is NOT yet production-capable for arbitrary user buffers, SMP,
dynamic mapping/reclamation or recoverable copy faults. M2-J.6
will harden the acceptance tests and document the constraints.


## M2-J.6 — Ring-3 negative tests, integrity and boundary audit

The final M2-J micro-milestone expands *each* QEMU process-A/process-B
ring-3 memory-syscall test to 22 sequential INT80 requests. These
include valid copy-from-user and copy-to-user, wrong READ/WRITE
capabilities, foreign-task and zero/MAX forged tokens, foreign-process
source and destination virtual addresses, a zero-length read/write,
an unmapped second-page crossing, the zero page, a noncanonical
high-half pointer, a kernel pointer, a low-half user-range boundary
crossing, an overflowing unsigned start address, an oversized request,
an unknown syscall number, and denied write attempts **after** a
successful write. Every result is checked inside ring 3 before the
next instruction executes.

The kernel verifies a checksum covering **all 4096 bytes** of *both*
permanently owned private process frames *before and after every
individual syscall*, while the test-only caller state also checks
the saved process root against the audited root mappings, both
capability grants and denial of the other process's handle. The
checksum has an independently predicted value after the one
authorized write and verifies the original image after final
restoration. Any unexpected memory change or authority check
halts/fails the QEMU acceptance test; a final success marker can
appear only after the entire sequence, actual ring-3 data readback,
and both frame checks succeed. This is a deterministic QEMU
regression assertion **not a security mechanism for applications
that legitimately write their own pages**. A noncryptographic checksum
also is not a proof of collision-resistant memory integrity.

### Current security envelope and excluded conditions

- The memory ABI currently copies **exactly 8 bytes**, despite the
  pure numeric policy's 64 KiB bound and the multi-page copy helper.
  This test-only restriction is deliberate until real process
  lifetime and arbitrary user buffers are supported.
- A single QEMU bootstrap CPU is assumed, maskable IRQs disabled;
  there is no preemption, concurrent PTE replacement, page reclaim,
  copy-fault recovery, or CPU-local scheduler context.
- Exactly two ledger-owned, permanent **4 KiB user data frames** are
  available in the current process-root demonstrations. Both roots
  still share inherited firmware supervisor paging lower levels.
- Caller ownership is fixed by the active CR3 and kernel-private
  generated TaskId for the demonstration. It is not yet a
  full process lifecycle or general syscall authority service.
- Physical identity-map access is allowed only for the kernel's
  known, registered process frames; no unchecked user pointer is
  dereferenced. Future production code must handle pinning/mapping
  stability, safe kernel physical mappings, copy faults, and
  untrusted callers who legitimately mutate their own data.
- The negative tests are *sequential scripted ring-3 probes*.
  They do not constitute fuzzing, race testing, exhaustive pointer
  coverage or validation on independent CPU/firmware combinations.

All prior normal boot, controlled page-fault, legacy ring-3
capability, A->B/B->A hardware-isolation and interactive monitor
acceptance checks remain required. M2-J is a complete **bounded
bootstrap proof** with those stated limitations, not finished
production-grade user memory infrastructure.


## M2-K.3r — Ring-3 entry through a dynamic process root

The baseline QEMU user probe now executes from a dynamic process root. The
kernel creates the root before preparing the probe's source image, copies the
bounded machine-code image into a private user RX page, and maps a separate
private RW/NX stack page. A generation-safe task binding and the existing
root audit authorize the CR3 transition before IRETQ enters CPL3. The INT80
roundtrip and existing capability checks still run, followed by the expected
user-mode protection fault when the probe reads a supervisor-only kernel
address. QEMU requires a marker emitted only after the first trap confirms
that CPL3 execution reached the kernel.

This is a boot-time acceptance probe, not an ELF loader, general process
launcher, or preemptive scheduler. It uses one fixed test image, a temporary
kernel task binding, a single CPU with interrupts disabled, and inherited
supervisor mappings. Dynamic process teardown after user execution and
production fault recovery remain future work.

## M2-K.3s — Return and reclaim the fixed dynamic user probe

The baseline probe is emitted directly into its process-owned executable
page, without permanent legacy user mappings. Only the expected CPL3
protection fault at the fixed instruction and address can resume the
one-shot trusted kernel continuation. The exception handler returns on
IST1 before assembly restores the saved supervisor stack and nonvolatile
integer registers. The scheduler guard then restores kernel CR3, the
broker revokes the test task, and the generation-bound scheduler binding
is removed. Stack, executable page, private page tables and root are
reclaimed in order through the existing zeroed quarantine path. QEMU
requires the allocator's page and claim counts to match their pre-launch
values. This remains a single-CPU fixed integer-only probe, not a general
fault recovery, arbitrary process context switch, or production loader.

## M2-K.3t — Explicit voluntary user exit

The fixed dynamic probe now has a second trusted entry stub after its
protection-fault test. The kernel first verifies the CPL3 fault return,
then enters the same task at that stub. A test-only INT80 exit request
with status zero is accepted only from CPL3 at the exact armed return
instruction, with the prior trap sequence complete. A kernel-owned
one-shot flag diverts the syscall epilogue to the saved supervisor
continuation rather than returning to the exiting user code. The same
K.3s cleanup path restores kernel CR3, revokes task authority, retires
the root and returns all owned frames. Both fault and voluntary exit
markers are required by the baseline QEMU regression. This is not yet
a general exit ABI, independent multi-process execution, or a scheduler.

## M2-K.3u — Repeatable dynamic process lifetimes

Two sequential fixed probe lifetimes share the same address scheduler and
broker instances. After the first lifetime exits and reclaims its frames,
the kernel resets only the completed trap protocol, not the identity or
capability registries. The replacement task and root must have distinct
generation-bound identities; the previous task/root cannot resolve. The
second user probe attempts to read with the retired task's capability and
must receive a denial. Both runs retain the capability checks, supervisor
fault and voluntary exit, and must restore the physical-frame ledger.
QEMU requires exactly two execution, exit and reclamation markers.
This remains a fixed, sequential, single-CPU acceptance proof.
