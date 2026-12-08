//! M2-I.3: task-selection decisions drive actual process CR3 changes.
//!
//! The selected generation-safe TaskId is resolved to a kernel-owned
//! Process binding. Neither a raw user-provided CR3 nor an arbitrary address
//! controls the CPU's page-table root. QEMU proves the A-B-A-B order using
//! real x86 CR3 writes and separate process-private data pages.
//!
//! This deliberately runs trusted kernel verification code on one CPU;
//! it is NOT yet a ring-3 process context switch or preemptive scheduling.

use core::{arch::asm, ptr};

use sorveth_cap::ObjectId;
use sorveth_task::{Error as TaskError, Scheduler, State, TaskId};

use crate::process_roots::{self, Process, ProcessIdentity};

const CR3_ADDRESS_MASK: u64 = 0x000f_ffff_ffff_f000;
const SENTINEL_SALT: u64 = 0x4949_4900_0000_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Task(TaskError),
    MissingBinding,
    MissingAddressSpace,
    IncorrectSelection,
    HardwareMismatch,
    BlockedTask,
    InvalidRoot,
    RootReferenceUnavailable,
}

impl From<TaskError> for Error {
    fn from(value: TaskError) -> Self {
        Self::Task(value)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct AuthorizedSpace {
    task: TaskId,
    identity: ProcessIdentity,
    root: u64,
}

/// Restrict CR3 switches to known kernel-owned roots. Restore kernel CR3
/// on every normal Rust return path, including early errors.
///
/// # Safety
/// The caller has already verified QEMU identity mappings and supervisor
/// kernel/stack mappings; one CPU, interrupts disabled, no user preemption.
struct KernelRootGuard {
    kernel: u64,
    identity: ProcessIdentity,
}

impl KernelRootGuard {
    unsafe fn enter(kernel: u64, target: u64, identity: ProcessIdentity) -> Result<Self, Error> {
        if kernel == 0
            || target == 0
            || target == kernel
            || kernel & 4095 != 0
            || target & 4095 != 0
        {
            return Err(Error::InvalidRoot);
        }
        let active: u64;
        asm!("mov {}, cr3", out(reg) active, options(nomem, nostack, preserves_flags));
        if active & CR3_ADDRESS_MASK != kernel {
            return Err(Error::HardwareMismatch);
        }
        if process_roots::process_root_for_identity(identity).map(|(root, _)| root) != Some(target)
        {
            return Err(Error::InvalidRoot);
        }
        process_roots::retain_root_identity(identity)
            .map_err(|_| Error::RootReferenceUnavailable)?;
        asm!("mov cr3, {}", in(reg) target, options(nostack, preserves_flags));
        Ok(Self { kernel, identity })
    }
}

impl Drop for KernelRootGuard {
    fn drop(&mut self) {
        // This guard only exists with a verified, continually mapped
        // supervisor kernel page and stack on the single bootstrap CPU.
        unsafe {
            asm!("mov cr3, {}", in(reg) self.kernel, options(nostack, preserves_flags));
        }
        let _ = process_roots::release_root_identity(self.identity);
    }
}

/// Kernel-only association of generation-safe tasks with process-owned roots.
/// The scheduler decides the next task; callers may not provide a CR3 value.
pub(crate) struct AddressScheduler<const N: usize> {
    tasks: Scheduler<N>,
    bindings: [Option<(TaskId, ProcessIdentity)>; N],
    owns_root_references: bool,
}

impl<const N: usize> AddressScheduler<N> {
    pub(crate) const fn new() -> Self {
        Self {
            tasks: Scheduler::new(),
            bindings: [None; N],
            owns_root_references: true,
        }
    }

    #[cfg(test)]
    const fn new_without_root_references() -> Self {
        Self {
            tasks: Scheduler::new(),
            bindings: [None; N],
            owns_root_references: false,
        }
    }

    fn spawn(&mut self, object: ObjectId, process: Process) -> Result<TaskId, Error> {
        let identity = if self.owns_root_references {
            let identity =
                process_roots::process_identity(process).ok_or(Error::RootReferenceUnavailable)?;
            process_roots::retain_root_identity(identity)
                .map_err(|_| Error::RootReferenceUnavailable)?;
            identity
        } else {
            process_roots::test_process_identity(process)
        };
        let id = match self.tasks.spawn(object) {
            Ok(id) => id,
            Err(error) => {
                if self.owns_root_references {
                    let _ = process_roots::release_root_identity(identity);
                }
                return Err(error.into());
            }
        };
        let slot = self
            .bindings
            .get_mut(id.slot() as usize)
            .ok_or(Error::MissingBinding);
        let slot = match slot {
            Ok(slot) => slot,
            Err(error) => {
                let _ = self.tasks.exit(id);
                if self.owns_root_references {
                    let _ = process_roots::release_root_identity(identity);
                }
                return Err(error);
            }
        };
        if slot.is_some() {
            let _ = self.tasks.exit(id);
            if self.owns_root_references {
                let _ = process_roots::release_root_identity(identity);
            }
            return Err(Error::MissingBinding);
        }
        *slot = Some((id, identity));
        Ok(id)
    }

    fn lookup(&self, id: TaskId) -> Result<ProcessIdentity, Error> {
        self.tasks.inspect(id)?;
        match self.bindings.get(id.slot() as usize).copied().flatten() {
            Some((owned, identity)) if owned == id => Ok(identity),
            _ => Err(Error::MissingBinding),
        }
    }

    /// The task and its address-space incarnation must still be current and
    /// Ready. The resolver audits a root for the captured generation-bound ID.
    fn authorize(
        &self,
        id: TaskId,
        resolve: impl FnOnce(ProcessIdentity) -> Option<u64>,
    ) -> Result<AuthorizedSpace, Error> {
        let identity = self.lookup(id)?;
        if self.tasks.inspect(id)?.state != State::Ready {
            return Err(Error::BlockedTask);
        }
        let root = resolve(identity).ok_or(Error::MissingAddressSpace)?;
        if root == 0 || root & 4095 != 0 {
            return Err(Error::InvalidRoot);
        }
        Ok(AuthorizedSpace {
            task: id,
            identity,
            root,
        })
    }

    fn select_next(&mut self) -> Result<Option<(TaskId, Process)>, Error> {
        match self.tasks.select_next() {
            Some(id) => Ok(Some((id, self.lookup(id)?.process()))),
            None => Ok(None),
        }
    }

    fn block(&mut self, id: TaskId) -> Result<(), Error> {
        self.lookup(id)?;
        self.tasks.block(id)?;
        Ok(())
    }

    fn wake(&mut self, id: TaskId) -> Result<(), Error> {
        self.lookup(id)?;
        self.tasks.wake(id)?;
        Ok(())
    }

    fn exit(&mut self, id: TaskId) -> Result<(), Error> {
        let identity = self.lookup(id)?;
        self.tasks.exit(id)?;
        self.bindings[id.slot() as usize] = None;
        if self.owns_root_references {
            process_roots::release_root_identity(identity)
                .map_err(|_| Error::RootReferenceUnavailable)?;
        }
        Ok(())
    }
}

/// Enter the baseline QEMU user probe through an audited dynamic process root.
/// The temporary scheduler derives the root from a generation-safe task binding;
/// the user code cannot choose a CR3 or process identity.
#[cfg(all(feature = "qemu-user", target_arch = "x86_64"))]
pub(crate) unsafe fn run_dynamic_user_process(
    scheduler: &mut AddressScheduler<1>,
    previous: Option<(TaskId, ProcessIdentity)>,
    process: Process,
    code: process_roots::Mapping,
    stack: process_roots::Mapping,
    code_len: usize,
    offsets: (usize, usize),
    cs: u16,
    ss: u16,
) -> Result<(TaskId, ProcessIdentity), Error> {
    let kernel = match crate::root::kernel_root_physical() {
        Some(root) => root,
        None => {
            crate::serial::write_line("FATAL: dynamic user process has no kernel root");
            crate::halt_forever();
        }
    };
    let task = match scheduler.spawn(ObjectId(0x1_3f0), process) {
        Ok(task) => task,
        Err(_) => {
            crate::serial::write_line("FATAL: dynamic user task could not be registered");
            crate::halt_forever();
        }
    };
    let selected = match scheduler.authorize(task, |identity| unsafe {
        process_roots::checked_process_root_identity(identity)
    }) {
        Ok(selected) => selected,
        Err(_) => {
            crate::serial::write_line("FATAL: dynamic user task root failed authorization");
            crate::halt_forever();
        }
    };
    if selected.task != task || selected.identity.process() != process {
        crate::serial::write_line("FATAL: dynamic user task binding mismatch");
        crate::halt_forever();
    }
    if let Some((old_task, old_identity)) = previous {
        if task == old_task
            || task.slot() != old_task.slot()
            || selected.identity == old_identity
            || selected.identity.process() != old_identity.process()
            || scheduler.lookup(old_task).is_ok()
            || process_roots::process_root_for_identity(old_identity).is_some()
        {
            return Err(Error::HardwareMismatch);
        }
        crate::serial::write_line("SORVETH M2-K.3u: stale task and root denied");
    }
    let root_guard =
        match unsafe { KernelRootGuard::enter(kernel, selected.root, selected.identity) } {
            Ok(guard) => guard,
            Err(_) => {
                crate::serial::write_line("FATAL: dynamic user root activation failed");
                crate::halt_forever();
            }
        };
    crate::serial::write_line("SORVETH M2-K.3r: scheduler authorized dynamic process root");
    let (fault_offset, exit_offset) = offsets;
    let exit_trap_offset = code_len.checked_sub(2).ok_or(Error::HardwareMismatch)?;
    if fault_offset.checked_add(5) != Some(exit_offset)
        || exit_offset.checked_add(17) != Some(exit_trap_offset)
        || code_len > 4096
    {
        return Err(Error::HardwareMismatch);
    }
    let fault_rip = code
        .virtual_address
        .checked_add(fault_offset as u64)
        .ok_or(Error::HardwareMismatch)?;
    let exit_entry = code
        .virtual_address
        .checked_add(exit_offset as u64)
        .ok_or(Error::HardwareMismatch)?;
    let exit_rip = code
        .virtual_address
        .checked_add(exit_trap_offset as u64)
        .ok_or(Error::HardwareMismatch)?;
    let returned = unsafe {
        crate::interrupts::run_returnable_user_probe(
            code.virtual_address,
            stack.virtual_address + 4096 - 16,
            cs,
            ss,
            fault_rip,
        )
    };
    if !returned {
        return Err(Error::HardwareMismatch);
    }
    crate::serial::write_line("SORVETH M2-K.3t: protection fault returned to supervisor");
    // A second bounded entry of the same task exercises voluntary exit,
    // independently of the previous protection-fault return.
    if !unsafe {
        crate::interrupts::run_returnable_user_exit(
            exit_entry,
            stack.virtual_address + 4096 - 16,
            cs,
            ss,
            exit_rip,
        )
    } {
        return Err(Error::HardwareMismatch);
    }
    drop(root_guard);
    if process_roots::root_reference_count(process) != Some(2) {
        return Err(Error::HardwareMismatch);
    }
    let active: u64;
    asm!("mov {}, cr3", out(reg) active, options(nomem, nostack, preserves_flags));
    if active & CR3_ADDRESS_MASK != kernel {
        return Err(Error::HardwareMismatch);
    }
    crate::serial::write_line("SORVETH M2-K.3s: trusted kernel continuation restored");
    crate::serial::write_line("SORVETH M2-K.3t: voluntary exit restored kernel CR3");

    if !crate::user::retire_broker_task() {
        return Err(Error::HardwareMismatch);
    }
    scheduler.exit(task)?;
    if scheduler.lookup(task).is_ok() || process_roots::root_reference_count(process) != Some(1) {
        return Err(Error::RootReferenceUnavailable);
    }
    unsafe { process_roots::unmap_dynamic_process_stack_page(process, stack, &crate::FRAME_POOL) }
        .map_err(|_| Error::RootReferenceUnavailable)?;
    unsafe { process_roots::unmap_dynamic_process_page(process, code, &crate::FRAME_POOL) }
        .map_err(|_| Error::RootReferenceUnavailable)?;
    unsafe { process_roots::retire_process_root(process, &crate::FRAME_POOL) }
        .map_err(|_| Error::RootReferenceUnavailable)?;
    if process_roots::process_root(process).is_some()
        || process_roots::process_root_for_identity(selected.identity).is_some()
    {
        return Err(Error::HardwareMismatch);
    }
    crate::serial::write_line("SORVETH M2-K.3s: task and dynamic root retired");
    Ok((task, selected.identity))
}

/// Run the separately linked test image under an audited, scheduler-selected root.
#[cfg(all(
    target_arch = "x86_64",
    any(feature = "qemu-native-fixture", feature = "qemu-space")
))]
pub(crate) unsafe fn run_linked_elf_fixture(
    process: Process,
    entry: u64,
    stack_top: u64,
    exit_rip: u64,
) -> Result<(), Error> {
    let kernel = crate::root::kernel_root_physical().ok_or(Error::MissingAddressSpace)?;
    let (cs, ss) = crate::tss::user_selectors().ok_or(Error::HardwareMismatch)?;
    if !crate::interrupts::install_user_gateway() {
        return Err(Error::HardwareMismatch);
    }
    let mut scheduler = AddressScheduler::<1>::new();
    let task = scheduler.spawn(ObjectId(0x1_3f1), process)?;
    let result = (|| {
        let selected = scheduler.authorize(task, |identity| unsafe {
            process_roots::checked_process_root_identity(identity)
        })?;
        if selected.task != task || selected.identity.process() != process {
            return Err(Error::HardwareMismatch);
        }
        let guard = unsafe { KernelRootGuard::enter(kernel, selected.root, selected.identity) }?;
        let returned = unsafe {
            crate::interrupts::run_returnable_linked_fixture(entry, stack_top, cs, ss, exit_rip)
        };
        drop(guard);
        let active: u64;
        unsafe {
            asm!("mov {}, cr3", out(reg) active, options(nomem, nostack, preserves_flags));
        }
        if !returned
            || active & CR3_ADDRESS_MASK != kernel
            || process_roots::root_reference_count(process) != Some(2)
        {
            return Err(Error::HardwareMismatch);
        }
        Ok(())
    })();
    scheduler.exit(task)?;
    if scheduler.lookup(task).is_ok() || process_roots::root_reference_count(process) != Some(1) {
        return Err(Error::RootReferenceUnavailable);
    }
    result
}

/// Run a QEMU-only bootstrap test of the kernel scheduler and CR3 switching.
/// Independent USER RW/NX data pages must have been installed by M2-I.2.
/// This returns with Sorveth's kernel root active on success or error.
///
/// # Safety
/// Requires CPL0, one CPU, interrupts disabled, stable process page roots,
/// and no concurrent task execution. Physical supervisor table and test
/// frame reads use Sorveth-owned mappings; other kernel mappings still
/// depend on the verified OVMF bootstrap environment.
/// Not valid on physical hardware or during preemptive scheduling.
pub unsafe fn verify_scheduled_switches() -> Result<(), Error> {
    let kernel = crate::root::kernel_root_physical().ok_or(Error::MissingAddressSpace)?;
    let (root_a, slot_a) =
        process_roots::process_root(Process::First).ok_or(Error::MissingAddressSpace)?;
    let (root_b, slot_b) =
        process_roots::process_root(Process::Second).ok_or(Error::MissingAddressSpace)?;
    let memory_a = process_roots::mapped_page(Process::First).ok_or(Error::MissingAddressSpace)?;
    let memory_b = process_roots::mapped_page(Process::Second).ok_or(Error::MissingAddressSpace)?;
    if root_a == root_b
        || root_a == kernel
        || root_b == kernel
        || slot_a == slot_b
        || memory_a.virtual_address == memory_b.virtual_address
        || memory_a.physical_address == memory_b.physical_address
    {
        return Err(Error::HardwareMismatch);
    }
    let mut observed: u64;
    asm!("mov {}, cr3", out(reg) observed, options(nomem, nostack, preserves_flags));
    if observed & CR3_ADDRESS_MASK != kernel {
        return Err(Error::HardwareMismatch);
    }
    if process_roots::read_process_root_slot(Process::First, slot_b) != Some(0)
        || process_roots::read_process_root_slot(Process::Second, slot_a) != Some(0)
    {
        return Err(Error::HardwareMismatch);
    }

    let mut scheduler = AddressScheduler::<2>::new();
    let a = scheduler.spawn(ObjectId(0x1_301), Process::First)?;
    let b = scheduler.spawn(ObjectId(0x1_302), Process::Second)?;
    if process_roots::root_reference_count(Process::First) != Some(2)
        || process_roots::root_reference_count(Process::Second) != Some(2)
    {
        return Err(Error::RootReferenceUnavailable);
    }
    if unsafe { process_roots::retire_process_roots(&crate::FRAME_POOL) }
        != Err(process_roots::Error::RootReferenceUnavailable)
    {
        return Err(Error::RootReferenceUnavailable);
    }
    let mut expected_a =
        process_roots::read_process_frame_word(Process::First).ok_or(Error::HardwareMismatch)?;
    let mut expected_b =
        process_roots::read_process_frame_word(Process::Second).ok_or(Error::HardwareMismatch)?;

    for (round, expected_process) in [
        Process::First,
        Process::Second,
        Process::First,
        Process::Second,
    ]
    .iter()
    .enumerate()
    {
        let (selected_id, selected_process) =
            scheduler.select_next()?.ok_or(Error::IncorrectSelection)?;
        if selected_process != *expected_process
            || selected_id
                != if selected_process == Process::First {
                    a
                } else {
                    b
                }
        {
            return Err(Error::IncorrectSelection);
        }
        // The task identity determines which of the two verified roots
        // the kernel loads. It is never specified by unprivileged code.
        let authorized = scheduler.authorize(selected_id, |p| unsafe {
            process_roots::checked_process_root_identity(p)
        })?;
        if authorized.task != selected_id || authorized.identity.process() != selected_process {
            return Err(Error::IncorrectSelection);
        }
        let (root, own_page, expected_value) = if selected_process == Process::First {
            (root_a, memory_a, expected_a)
        } else {
            (root_b, memory_b, expected_b)
        };
        if authorized.root != root {
            return Err(Error::HardwareMismatch);
        }
        let cross_slot = if selected_process == Process::First {
            slot_b
        } else {
            slot_a
        };
        if process_roots::read_process_root_slot(selected_process, cross_slot) != Some(0) {
            return Err(Error::HardwareMismatch);
        }
        let other_process = if selected_process == Process::First {
            Process::Second
        } else {
            Process::First
        };
        let other_before =
            process_roots::read_process_frame_word(other_process).ok_or(Error::HardwareMismatch)?;
        let next_value = expected_value ^ SENTINEL_SALT ^ ((round as u64) + 1);

        let process_guard = KernelRootGuard::enter(kernel, authorized.root, authorized.identity)?;
        if process_roots::root_reference_count(selected_process) != Some(3) {
            return Err(Error::RootReferenceUnavailable);
        }
        asm!("mov {}, cr3", out(reg) observed, options(nomem, nostack, preserves_flags));
        // These addresses were verified present by M2-I.2. Each access
        // takes place under the scheduler-selected process root.
        let root_correct = observed & CR3_ADDRESS_MASK == root;
        let initial_correct =
            ptr::read_volatile(own_page.virtual_address as *const u64) == expected_value;
        if root_correct && initial_correct {
            ptr::write_volatile(own_page.virtual_address as *mut u64, next_value);
        }
        let stored_correct = root_correct
            && initial_correct
            && ptr::read_volatile(own_page.virtual_address as *const u64) == next_value;

        // Always restore the kernel root before inspecting or returning.
        drop(process_guard);
        asm!("mov {}, cr3", out(reg) observed, options(nomem, nostack, preserves_flags));
        if !stored_correct
            || observed & CR3_ADDRESS_MASK != kernel
            || process_roots::root_reference_count(selected_process) != Some(2)
            || process_roots::read_process_frame_word(selected_process) != Some(next_value)
            || process_roots::read_process_frame_word(other_process) != Some(other_before)
        {
            return Err(Error::HardwareMismatch);
        }
        if selected_process == Process::First {
            expected_a = next_value;
        } else {
            expected_b = next_value;
        }
    }

    // Confirm scheduler state transitions still control which process runs.
    scheduler.block(a)?;
    if scheduler.select_next()? != Some((b, Process::Second)) {
        return Err(Error::IncorrectSelection);
    }
    scheduler.wake(a)?;
    scheduler.exit(b)?;
    if scheduler.select_next()? != Some((a, Process::First)) {
        return Err(Error::IncorrectSelection);
    }
    scheduler.exit(a)?;
    if scheduler.select_next()?.is_some() || scheduler.lookup(a).is_ok() {
        return Err(Error::IncorrectSelection);
    }
    if process_roots::root_reference_count(Process::First) != Some(1)
        || process_roots::root_reference_count(Process::Second) != Some(1)
    {
        return Err(Error::RootReferenceUnavailable);
    }
    if unsafe { process_roots::retire_process_roots(&crate::FRAME_POOL) }
        != Err(process_roots::Error::ProcessMappingsStillActive)
    {
        return Err(Error::RootReferenceUnavailable);
    }
    Ok(())
}

/// Verify dynamic root creation, scheduler pinning, retirement and stale identity.
pub unsafe fn verify_dynamic_process_roots() -> Result<(), Error> {
    let pages = crate::FRAME_POOL
        .status()
        .map_err(|_| Error::RootReferenceUnavailable)?
        .available_pages;
    let count = crate::FRAME_POOL
        .claim_count()
        .map_err(|_| Error::RootReferenceUnavailable)?;
    let process = unsafe { process_roots::create_process_root(&crate::FRAME_POOL) }
        .map_err(|_| Error::MissingAddressSpace)?;
    let (root, _) = process_roots::process_root(process).ok_or(Error::MissingAddressSpace)?;
    let old = process_roots::process_identity(process).ok_or(Error::MissingAddressSpace)?;
    if root == crate::root::kernel_root_physical().ok_or(Error::MissingAddressSpace)?
        || process_roots::process_root_for_identity(old).map(|v| v.0) != Some(root)
    {
        return Err(Error::HardwareMismatch);
    }

    let mapping = unsafe { process_roots::map_dynamic_process_page(process, &crate::FRAME_POOL) }
        .map_err(|_| Error::MissingAddressSpace)?;
    if mapping.page_count != 1 {
        return Err(Error::HardwareMismatch);
    }
    if mapping.virtual_address & 4095 != 0 {
        return Err(Error::HardwareMismatch);
    }
    if process_roots::mapped_page(process) != Some(mapping) {
        return Err(Error::HardwareMismatch);
    }
    if unsafe { process_roots::checked_process_root(process) } != Some(root) {
        return Err(Error::HardwareMismatch);
    }

    let mut scheduler = AddressScheduler::<1>::new();
    let task = scheduler.spawn(ObjectId(0x1_501), process)?;
    if process_roots::root_reference_count(process) != Some(2)
        || unsafe { process_roots::retire_process_root(process, &crate::FRAME_POOL) }
            != Err(process_roots::Error::ProcessMappingsStillActive)
        || unsafe {
            process_roots::unmap_dynamic_process_page(process, mapping, &crate::FRAME_POOL)
        } != Err(process_roots::Error::RootReferenceUnavailable)
        || scheduler
            .authorize(task, |id| process_roots::checked_process_root_identity(id))?
            .root
            != root
    {
        return Err(Error::RootReferenceUnavailable);
    }

    {
        let _guard = unsafe {
            KernelRootGuard::enter(
                crate::root::kernel_root_physical().ok_or(Error::MissingAddressSpace)?,
                root,
                old,
            )
        }?;
        let address = mapping.virtual_address as *mut u64;
        unsafe {
            core::ptr::write_volatile(address, 0x5356_5448_4d33_0001);
            if core::ptr::read_volatile(address) != 0x5356_5448_4d33_0001 {
                return Err(Error::HardwareMismatch);
            }
        }
    }

    scheduler.exit(task)?;
    if process_roots::root_reference_count(process) != Some(1) {
        return Err(Error::RootReferenceUnavailable);
    }
    unsafe { process_roots::unmap_dynamic_process_page(process, mapping, &crate::FRAME_POOL) }
        .map_err(|_| Error::RootReferenceUnavailable)?;
    if process_roots::mapped_page(process).is_some()
        || unsafe { process_roots::checked_process_root(process) }.is_some()
    {
        return Err(Error::HardwareMismatch);
    }
    unsafe { process_roots::retire_process_root(process, &crate::FRAME_POOL) }
        .map_err(|_| Error::RootReferenceUnavailable)?;
    if process_roots::process_root(process).is_some()
        || process_roots::process_root_for_identity(old).is_some()
    {
        return Err(Error::HardwareMismatch);
    }

    let replacement = unsafe { process_roots::create_process_root(&crate::FRAME_POOL) }
        .map_err(|_| Error::MissingAddressSpace)?;
    let new = process_roots::process_identity(replacement).ok_or(Error::MissingAddressSpace)?;
    if replacement != process
        || new == old
        || process_roots::process_root_for_identity(old).is_some()
        || process_roots::process_root_for_identity(new).map(|v| v.0)
            != process_roots::process_root(replacement).map(|v| v.0)
    {
        return Err(Error::HardwareMismatch);
    }
    let code = [0x90, 0x90, 0xeb, 0xfc];
    let code_mapping = unsafe {
        process_roots::map_dynamic_process_code_page(replacement, &code, &crate::FRAME_POOL)
    }
    .map_err(|_| Error::MissingAddressSpace)?;
    let stack_mapping =
        unsafe { process_roots::map_dynamic_process_stack_page(replacement, &crate::FRAME_POOL) }
            .map_err(|_| Error::MissingAddressSpace)?;
    if process_roots::mapped_page(replacement) != Some(code_mapping)
        || unsafe { process_roots::checked_process_root(replacement) }
            != process_roots::process_root(replacement).map(|v| v.0)
    {
        return Err(Error::HardwareMismatch);
    }
    {
        let root = process_roots::process_root(replacement)
            .ok_or(Error::MissingAddressSpace)?
            .0;
        let _guard = unsafe {
            KernelRootGuard::enter(
                crate::root::kernel_root_physical().ok_or(Error::MissingAddressSpace)?,
                root,
                new,
            )
        }?;
        let observed =
            unsafe { core::ptr::read_volatile(code_mapping.virtual_address as *const u8) };
        let stack_word = 0x5356_5354_4143_4b31u64;
        let stack_address = stack_mapping.virtual_address + 4096 - 8;
        unsafe {
            core::ptr::write_volatile(stack_address as *mut u64, stack_word);
            if core::ptr::read_volatile(stack_address as *const u64) != stack_word {
                return Err(Error::HardwareMismatch);
            }
        }
        if observed != code[0] {
            return Err(Error::HardwareMismatch);
        }
    }
    unsafe {
        process_roots::unmap_dynamic_process_stack_page(
            replacement,
            stack_mapping,
            &crate::FRAME_POOL,
        )
    }
    .map_err(|_| Error::RootReferenceUnavailable)?;
    unsafe {
        process_roots::unmap_dynamic_process_page(replacement, code_mapping, &crate::FRAME_POOL)
    }
    .map_err(|_| Error::RootReferenceUnavailable)?;
    unsafe { process_roots::retire_process_root(replacement, &crate::FRAME_POOL) }
        .map_err(|_| Error::RootReferenceUnavailable)?;
    if crate::FRAME_POOL
        .status()
        .map_err(|_| Error::RootReferenceUnavailable)?
        .available_pages
        != pages
        || crate::FRAME_POOL
            .claim_count()
            .map_err(|_| Error::RootReferenceUnavailable)?
            != count
    {
        return Err(Error::RootReferenceUnavailable);
    }
    Ok(())
}

/// A second QEMU-only negative acceptance proof: blocked, exited,
/// generation-stale or corrupted task/root mappings cannot be activated.
/// The deliberately damaged inactive PML4 entry is restored before CR3
/// changes, and the kernel CR3 must remain active for all failed requests.
///
/// # Safety
/// CPL0, single CPU, IRQs disabled, verified bootstrap kernel mappings;
/// neither process has been entered in ring 3 or scheduled concurrently.
/// Root entry access is through the registered owned supervisor window.
pub unsafe fn verify_lifecycle_hardening() -> Result<(), Error> {
    let kernel = crate::root::kernel_root_physical().ok_or(Error::MissingAddressSpace)?;
    let (root_a, _) =
        process_roots::process_root(Process::First).ok_or(Error::MissingAddressSpace)?;
    let (root_b, _) =
        process_roots::process_root(Process::Second).ok_or(Error::MissingAddressSpace)?;
    let identity_a =
        process_roots::process_identity(Process::First).ok_or(Error::MissingAddressSpace)?;
    let identity_b =
        process_roots::process_identity(Process::Second).ok_or(Error::MissingAddressSpace)?;
    let resolve = |identity| unsafe { process_roots::checked_process_root_identity(identity) };
    if resolve(identity_a) != Some(root_a) || resolve(identity_b) != Some(root_b) {
        return Err(Error::MissingAddressSpace);
    }
    let mut scheduler = AddressScheduler::<3>::new();
    let old = scheduler.spawn(ObjectId(0x1_401), Process::First)?;
    let sibling = scheduler.spawn(ObjectId(0x1_403), Process::First)?;
    let other = scheduler.spawn(ObjectId(0x1_402), Process::Second)?;
    if process_roots::root_reference_count(Process::First) != Some(3)
        || process_roots::root_reference_count(Process::Second) != Some(2)
    {
        return Err(Error::RootReferenceUnavailable);
    }
    let live_mapping =
        process_roots::mapped_page(Process::First).ok_or(Error::MissingAddressSpace)?;
    if unsafe { process_roots::teardown_address_spaces(&crate::FRAME_POOL) }
        != Err(process_roots::Error::RootReferenceUnavailable)
        || process_roots::mapped_page(Process::First) != Some(live_mapping)
        || process_roots::process_root(Process::First).map(|(root, _)| root) != Some(root_a)
    {
        return Err(Error::RootReferenceUnavailable);
    }
    if scheduler.authorize(old, resolve)?.root != root_a {
        return Err(Error::HardwareMismatch);
    }
    scheduler.block(old)?;
    if scheduler.authorize(old, resolve) != Err(Error::BlockedTask)
        || scheduler.select_next()? != Some((sibling, Process::First))
        || scheduler.select_next()? != Some((other, Process::Second))
    {
        return Err(Error::IncorrectSelection);
    }
    scheduler.wake(old)?;
    scheduler.exit(old)?;
    if scheduler.authorize(old, resolve) != Err(Error::Task(TaskError::InvalidTask)) {
        return Err(Error::IncorrectSelection);
    }
    let replacement = scheduler.spawn(ObjectId(0x1_404), Process::First)?;
    if replacement == old
        || scheduler.authorize(old, resolve) != Err(Error::Task(TaskError::InvalidTask))
        || scheduler.authorize(replacement, resolve)?.root != root_a
    {
        return Err(Error::IncorrectSelection);
    }

    // The owned-table helper restores this one known PML4 entry even when
    // the negative authorization predicate returns false.
    let denied = process_roots::verify_temporary_root_user_denial(Process::First, || {
        scheduler.authorize(replacement, resolve) == Err(Error::MissingAddressSpace)
    });
    if !denied || scheduler.authorize(replacement, resolve)?.root != root_a {
        return Err(Error::HardwareMismatch);
    }

    let decision = scheduler.authorize(replacement, resolve)?;
    {
        let _guard = KernelRootGuard::enter(kernel, decision.root, decision.identity)?;
        if process_roots::root_reference_count(Process::First) != Some(4) {
            return Err(Error::RootReferenceUnavailable);
        }
        let current: u64;
        asm!("mov {}, cr3", out(reg) current, options(nomem, nostack, preserves_flags));
        if current & CR3_ADDRESS_MASK != root_a {
            return Err(Error::HardwareMismatch);
        }
    }
    let restored: u64;
    asm!("mov {}, cr3", out(reg) restored, options(nomem, nostack, preserves_flags));
    if restored & CR3_ADDRESS_MASK != kernel {
        return Err(Error::HardwareMismatch);
    }
    scheduler.exit(replacement)?;
    scheduler.exit(sibling)?;
    scheduler.exit(other)?;
    if scheduler.authorize(replacement, resolve) != Err(Error::Task(TaskError::InvalidTask))
        || scheduler.authorize(other, resolve) != Err(Error::Task(TaskError::InvalidTask))
        || scheduler.select_next()?.is_some()
    {
        return Err(Error::IncorrectSelection);
    }
    if process_roots::root_reference_count(Process::First) != Some(1)
        || process_roots::root_reference_count(Process::Second) != Some(1)
    {
        return Err(Error::RootReferenceUnavailable);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scheduler_binding_tracks_ready_and_blocked_tasks() {
        let mut s = AddressScheduler::<2>::new_without_root_references();
        let a = s.spawn(ObjectId(101), Process::First).unwrap();
        let b = s.spawn(ObjectId(102), Process::Second).unwrap();
        assert_eq!(s.select_next(), Ok(Some((a, Process::First))));
        assert_eq!(s.select_next(), Ok(Some((b, Process::Second))));
        s.block(a).unwrap();
        assert_eq!(s.select_next(), Ok(Some((b, Process::Second))));
        s.wake(a).unwrap();
        assert_eq!(s.select_next(), Ok(Some((a, Process::First))));
    }

    #[test]
    fn multiple_tasks_share_a_process_and_stale_ids_fail_closed() {
        let mut s = AddressScheduler::<3>::new_without_root_references();
        let old = s.spawn(ObjectId(17), Process::First).unwrap();
        let sibling = s.spawn(ObjectId(18), Process::First).unwrap();
        let other = s.spawn(ObjectId(19), Process::Second).unwrap();
        assert_ne!(old, sibling);
        assert_eq!(s.select_next(), Ok(Some((old, Process::First))));
        assert_eq!(s.select_next(), Ok(Some((sibling, Process::First))));
        assert_eq!(s.select_next(), Ok(Some((other, Process::Second))));

        s.exit(old).unwrap();
        assert_eq!(s.lookup(old), Err(Error::Task(TaskError::InvalidTask)));
        assert_eq!(s.block(old), Err(Error::Task(TaskError::InvalidTask)));
        let replacement = s.spawn(ObjectId(21), Process::First).unwrap();
        assert_ne!(old, replacement);
        assert_eq!(
            s.lookup(replacement).map(ProcessIdentity::process),
            Ok(Process::First)
        );
        assert_eq!(
            s.lookup(sibling).map(ProcessIdentity::process),
            Ok(Process::First)
        );
        assert_eq!(
            s.lookup(other).map(ProcessIdentity::process),
            Ok(Process::Second)
        );
        assert_eq!(s.lookup(old), Err(Error::Task(TaskError::InvalidTask)));
    }

    #[test]
    fn a_blocked_or_stale_task_cannot_authorize_a_valid_root() {
        let mut s = AddressScheduler::<2>::new_without_root_references();
        let old = s.spawn(ObjectId(3), Process::First).unwrap();
        assert_eq!(s.authorize(old, |_| Some(0x1000)).unwrap().root, 0x1000);
        s.block(old).unwrap();
        assert_eq!(s.authorize(old, |_| Some(0x1000)), Err(Error::BlockedTask));
        s.wake(old).unwrap();
        s.exit(old).unwrap();
        let reused = s.spawn(ObjectId(4), Process::First).unwrap();
        assert_ne!(old, reused);
        assert_eq!(
            s.authorize(old, |_| Some(0x1000)),
            Err(Error::Task(TaskError::InvalidTask))
        );
        assert_eq!(s.authorize(reused, |_| Some(0x3000)).unwrap().root, 0x3000);
    }

    #[test]
    fn resolver_cannot_authorize_missing_or_misaligned_process_root() {
        let mut s = AddressScheduler::<2>::new_without_root_references();
        let id = s.spawn(ObjectId(11), Process::Second).unwrap();
        assert_eq!(s.authorize(id, |_| None), Err(Error::MissingAddressSpace));
        assert_eq!(s.authorize(id, |_| Some(0)), Err(Error::InvalidRoot));
        assert_eq!(s.authorize(id, |_| Some(0x1234)), Err(Error::InvalidRoot));
        assert_eq!(
            s.authorize(id, |p| if p.process() == Process::Second {
                Some(0x5000)
            } else {
                None
            }),
            Ok(AuthorizedSpace {
                task: id,
                identity: process_roots::test_process_identity(Process::Second),
                root: 0x5000
            })
        );
    }

    #[test]
    fn empty_and_exhausted_schedulers_behave_predictably() {
        let mut none = AddressScheduler::<0>::new_without_root_references();
        assert_eq!(none.select_next(), Ok(None));
        assert_eq!(
            none.spawn(ObjectId(1), Process::First),
            Err(Error::Task(TaskError::NoCapacity))
        );
        let mut s = AddressScheduler::<1>::new_without_root_references();
        let a = s.spawn(ObjectId(1), Process::First).unwrap();
        assert_eq!(
            s.spawn(ObjectId(2), Process::Second),
            Err(Error::Task(TaskError::NoCapacity))
        );
        s.exit(a).unwrap();
        assert_eq!(s.select_next(), Ok(None));
    }
}
