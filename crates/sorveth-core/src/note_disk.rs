//! Disposable PC/PIIX QEMU storage fixture only. Never enabled on a normal
//! kernel. No arbitrary LBA access or firmware calls; no stable app ABI.
use core::arch::asm;
use sorveth_note::{DocumentId, Slot, SLOT_SIZE};

const BASE: u16 = 0x170;
const ALT: u16 = 0x376;
const SERIAL: &[u8; 20] = b"SVNOTE-VM-DATA-ONLY ";
#[cfg(feature = "qemu-note-disk")]
const TEXT: &str = "Sorveth native disk probe";
#[cfg(feature = "qemu-note-disk")]
const SECOND_DRAFT: &str = "Second independent note";
#[cfg(feature = "qemu-note-disk")]
const SECOND_TEXT: &str = "Second revised note";
const BUSY: u8 = 0x80;
const DRQ: u8 = 8;
const ERROR: u8 = 0x21;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Failure {
    Unsupported,
    WrongDevice,
    Timeout,
    Device,
    Record,
}

unsafe fn out8(p: u16, v: u8) {
    asm!("out dx, al", in("dx") p, in("al") v, options(nomem, nostack, preserves_flags));
}
unsafe fn in8(p: u16) -> u8 {
    let v;
    asm!("in al, dx", in("dx") p, out("al") v, options(nomem, nostack, preserves_flags));
    v
}
unsafe fn out16(p: u16, v: u16) {
    asm!("out dx, ax", in("dx") p, in("ax") v, options(nomem, nostack, preserves_flags));
}
unsafe fn in16(p: u16) -> u16 {
    let v;
    asm!("in ax, dx", in("dx") p, out("ax") v, options(nomem, nostack, preserves_flags));
    v
}
unsafe fn pci(offset: u32) -> u32 {
    let value;
    asm!("out dx, eax", in("dx") 0xcf8u16, in("eax") 0x80000900u32 | offset,
        options(nomem, nostack, preserves_flags));
    asm!("in eax, dx", in("dx") 0xcfcu16, out("eax") value,
        options(nomem, nostack, preserves_flags));
    value
}

unsafe fn delay() {
    for _ in 0..4 {
        let _ = in8(ALT);
    }
}

// Preserve the existing readiness rules. The disposable IDE fixture uses
// bounded polls, not a calibrated wall clock. FLUSH CACHE can wait on a
// host backing-file sync; repeated real guest timeouts showed BUSY at
// the original budget. Only this command gets more polls of the SAME
// in-flight command, never a second command or a weakened completion.
const IO_POLLS: u32 = 1_000_000;
const FLUSH_POLLS: u32 = 16_000_000;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Poll {
    Pending,
    Ready,
    DeviceError,
}

fn poll_status(status: u8, data: bool) -> Poll {
    if status == 0xff || status == 0 {
        Poll::DeviceError
    } else if status & BUSY != 0 {
        Poll::Pending
    } else if status & ERROR != 0 {
        Poll::DeviceError
    } else if (status & DRQ != 0) == data {
        Poll::Ready
    } else {
        Poll::Pending
    }
}

fn report_wait_failure(stage: &str, status: u8, data: bool, timeout: bool) {
    crate::serial::write("SORVETH NOTE ATA: ");
    crate::serial::write(stage);
    crate::serial::write(if timeout { " timeout" } else { " device error" });
    crate::serial::write(if data {
        " expected DRQ status="
    } else {
        " expected idle status="
    });
    crate::serial::write_hex_u64(u64::from(status));
    crate::serial::write_line("");
}

// Factored loop so host tests exercise the very same bounded policy as
// port I/O. The last status is returned without an extra device read.
fn poll_until(
    mut sample: impl FnMut() -> u8,
    data: bool,
    budget: u32,
) -> Result<u32, (Failure, u8, u32)> {
    let mut status = 0;
    for attempt in 1..=budget {
        status = sample();
        match poll_status(status, data) {
            Poll::DeviceError => return Err((Failure::Device, status, attempt)),
            Poll::Ready => return Ok(attempt),
            Poll::Pending => core::hint::spin_loop(),
        }
    }
    Err((Failure::Timeout, status, budget))
}

unsafe fn wait_with_budget(stage: &str, data: bool, budget: u32) -> Result<(), Failure> {
    match poll_until(|| in8(ALT), data, budget) {
        Ok(polls) => {
            if polls > IO_POLLS {
                crate::serial::write("SORVETH NOTE ATA: ");
                crate::serial::write(stage);
                crate::serial::write(" extended completion polls=");
                crate::serial::write_hex_u64(u64::from(polls));
                crate::serial::write_line("");
            }
            Ok(())
        }
        Err((failure, status, polls)) => {
            report_wait_failure(stage, status, data, failure == Failure::Timeout);
            crate::serial::write("SORVETH NOTE ATA: poll count=");
            crate::serial::write_hex_u64(u64::from(polls));
            crate::serial::write_line("");
            Err(failure)
        }
    }
}

unsafe fn wait(stage: &str, data: bool) -> Result<(), Failure> {
    wait_with_budget(stage, data, IO_POLLS)
}

fn identify_ok(words: &[u16; 256]) -> bool {
    identify_serial(words, SERIAL)
}

fn identify_serial(words: &[u16; 256], expected: &[u8; 20]) -> bool {
    let mut serial = [0; 20];
    for (pair, word) in serial.chunks_exact_mut(2).zip(&words[10..20]) {
        pair.copy_from_slice(&word.to_be_bytes());
    }
    let capacity = u32::from(words[60]) | (u32::from(words[61]) << 16);
    // Only a 2 MiB fixture with the assigned serial and LBA/flush support.
    // Reject explicitly advertised non-512-byte logical sectors.
    let long_sector = words[106] & 0xc000 == 0x4000 && words[106] & 0x1000 != 0;
    &serial == expected
        && capacity == 4096
        && words[49] & (1 << 9) != 0
        && words[83] & (1 << 12) != 0
        && !long_sector
}

// Sector identity is derived only from a bounded pair-local mapping.
#[derive(Clone, Copy)]
enum FixtureSector {
    Content(DocumentId, usize),
    Name(DocumentId, usize),
}
impl FixtureSector {
    fn index(self) -> Option<usize> {
        match self {
            Self::Content(id, index) => id.sector(index),
            Self::Name(id, index) => sorveth_note::names::sector(id, index),
        }
    }
}

struct Disk;

impl Disk {
    unsafe fn bind() -> Result<Self, Failure> {
        Self::bind_serial(SERIAL)
    }

    unsafe fn bind_serial(expected: &[u8; 20]) -> Result<Self, Failure> {
        // The harness explicitly uses machine pc, with PIIX3 IDE at 00:01.1.
        // Refuse native-mode controllers, disabled I/O and other hardware.
        if pci(0) != 0x7010_8086 || pci(4) & 1 == 0 || pci(8) & 0xffff_0400 != 0x0101_0000 {
            return Err(Failure::Unsupported);
        }
        out8(ALT, 2); // nIEN: polled secondary channel
        out8(BASE + 6, 0xa0); // secondary master ONLY
        delay();
        wait("identify selected", false)?;
        for reg in 2..=5 {
            out8(BASE + reg, 0);
        }
        out8(BASE + 7, 0xec); // IDENTIFY DEVICE
        delay();
        wait("identify data", true)?;
        let mut words = [0u16; 256];
        for word in &mut words {
            *word = in16(BASE);
        }
        delay();
        wait("identify completion", false)?;
        if !identify_serial(&words, expected) {
            return Err(Failure::WrongDevice);
        }
        Ok(Self)
    }

    unsafe fn select_lba(&self, slot: u32) -> Result<(), Failure> {
        if slot >= 4096 {
            return Err(Failure::Unsupported);
        }
        wait("sector preselect", false)?;
        out8(BASE + 6, 0xe0);
        delay();
        wait("sector selected", false)?;
        out8(BASE + 2, 1);
        out8(BASE + 3, slot as u8);
        out8(BASE + 4, (slot >> 8) as u8);
        out8(BASE + 5, 0);
        Ok(())
    }

    unsafe fn read(&self, slot: FixtureSector) -> Result<Slot, Failure> {
        self.read_lba(slot.index().ok_or(Failure::Unsupported)? as u32)
    }

    unsafe fn read_lba(&self, slot: u32) -> Result<Slot, Failure> {
        self.select_lba(slot)?;
        out8(BASE + 7, 0x20);
        delay();
        wait("read data", true)?;
        let mut bytes = [0; SLOT_SIZE];
        for chunk in bytes.chunks_exact_mut(2) {
            chunk.copy_from_slice(&in16(BASE).to_le_bytes());
        }
        delay();
        wait("read completion", false)?;
        Ok(bytes)
    }

    unsafe fn read_pair(&self, document: DocumentId) -> Result<[Slot; 2], Failure> {
        Ok([
            self.read(FixtureSector::Content(document, 0))?,
            self.read(FixtureSector::Content(document, 1))?,
        ])
    }

    unsafe fn write(
        &self,
        document: DocumentId,
        plan: &sorveth_note::Write,
    ) -> Result<(), Failure> {
        self.write_sector(FixtureSector::Content(document, plan.index), &plan.bytes)
    }

    unsafe fn read_names(&self, document: DocumentId) -> Result<[Slot; 2], Failure> {
        Ok([
            self.read(FixtureSector::Name(document, 0))?,
            self.read(FixtureSector::Name(document, 1))?,
        ])
    }

    #[cfg(any(feature = "qemu-note-names", feature = "qemu-note-editor"))]
    unsafe fn write_name(
        &self,
        document: DocumentId,
        plan: &sorveth_note::Write,
    ) -> Result<(), Failure> {
        self.write_sector(FixtureSector::Name(document, plan.index), &plan.bytes)
    }

    unsafe fn write_sector(&self, sector: FixtureSector, bytes: &Slot) -> Result<(), Failure> {
        let slot = sector.index().ok_or(Failure::Unsupported)? as u32;
        self.write_lba(slot, bytes)?;
        self.flush()?;
        if &self.read_lba(slot)? != bytes {
            return Err(Failure::Record);
        }
        Ok(())
    }

    unsafe fn write_lba(&self, slot: u32, bytes: &Slot) -> Result<(), Failure> {
        self.select_lba(slot)?;
        out8(BASE + 7, 0x30);
        delay();
        wait("write data", true)?;
        for chunk in bytes.chunks_exact(2) {
            out16(BASE, u16::from_le_bytes([chunk[0], chunk[1]]));
        }
        delay();
        wait("write completion", false)
    }

    unsafe fn flush(&self) -> Result<(), Failure> {
        out8(BASE + 7, 0xe7); // flush before any success marker
        delay();
        wait_with_budget("flush completion", false, FLUSH_POLLS)
    }
}

#[cfg(feature = "qemu-note-disk")]
unsafe fn check() -> Result<(), Failure> {
    let disk = Disk::bind()?;
    let slots = disk.read_pair(DocumentId::First)?;
    match sorveth_note::open(&slots).map_err(|_| Failure::Record)? {
        None => {
            crate::serial::write_line("SORVETH NOTE DISK: blank");
            let plan = sorveth_note::plan_save(&slots, TEXT).map_err(|_| Failure::Record)?;
            disk.write(DocumentId::First, &plan)?;
            let reread = disk.read_pair(DocumentId::First)?;
            if sorveth_note::open(&reread).map_err(|_| Failure::Record)?
                != Some(sorveth_note::Revision {
                    generation: 1,
                    text: TEXT,
                })
            {
                return Err(Failure::Record);
            }
            crate::serial::write_line("SORVETH NOTE DISK: write flushed and reread");
        }
        Some(r) if r.generation == 1 && r.text == TEXT => {
            crate::serial::write_line("SORVETH NOTE DISK: previous record recovered");
        }
        Some(_) => return Err(Failure::Record),
    }
    // The second document uses independent sectors and a distinct record
    // identity. Do not change the first pair, including its redundant sector.
    let primary = disk.read_pair(DocumentId::First)?;
    let second = DocumentId::Second;
    let slots = disk.read_pair(second)?;
    match sorveth_note::open_document(second, &slots).map_err(|_| Failure::Record)? {
        None => {
            let initial = sorveth_note::plan_document_save(second, &slots, SECOND_DRAFT)
                .map_err(|_| Failure::Record)?;
            disk.write(second, &initial)?;
            let slots = disk.read_pair(second)?;
            if sorveth_note::open_document(second, &slots).map_err(|_| Failure::Record)?
                != Some(sorveth_note::Revision {
                    generation: 1,
                    text: SECOND_DRAFT,
                })
            {
                return Err(Failure::Record);
            }
            let next = sorveth_note::plan_document_save(second, &slots, SECOND_TEXT)
                .map_err(|_| Failure::Record)?;
            disk.write(second, &next)?;
            crate::serial::write_line("SORVETH NOTE DISK: second pair write flushed");
        }
        Some(r) if r.generation == 2 && r.text == SECOND_TEXT => {
            crate::serial::write_line("SORVETH NOTE DISK: second pair recovered");
        }
        Some(_) => return Err(Failure::Record),
    }
    let reread = disk.read_pair(second)?;
    if disk.read_pair(DocumentId::First)? != primary
        || sorveth_note::open_document(second, &reread).map_err(|_| Failure::Record)?
            != Some(sorveth_note::Revision {
                generation: 2,
                text: SECOND_TEXT,
            })
        || sorveth_note::open_document(DocumentId::First, &reread)
            != Err(sorveth_note::Error::Incompatible)
        || sorveth_note::open_document(second, &primary) != Err(sorveth_note::Error::Incompatible)
    {
        return Err(Failure::Record);
    }
    crate::serial::write_line("SORVETH NOTE DISK: document pairs isolated");
    Ok(())
}

#[cfg(feature = "qemu-note-disk")]
pub(crate) fn probe() -> ! {
    let code = match unsafe { check() } {
        Ok(()) => 0x10u8,
        Err(Failure::WrongDevice) => {
            crate::serial::write_line("SORVETH NOTE DISK: refused wrong device");
            0x11
        }
        Err(error) => {
            crate::serial::write_line(match error {
                Failure::Unsupported => "SORVETH NOTE DISK: unsupported controller",
                Failure::Timeout => "SORVETH NOTE DISK: timeout",
                Failure::Device => "SORVETH NOTE DISK: device failure",
                _ => "SORVETH NOTE DISK: record failure",
            });
            0x12
        }
    };
    // Test-only exit, after the write flush and independent reread.
    unsafe { out8(0xf4, code) };
    crate::halt_forever()
}

/// Privileged disposable fixture only. The M3-Q editor's already committed
/// note bodies are the prerequisite; no client rename operation is exposed.
#[cfg(feature = "qemu-note-names")]
unsafe fn check_names() -> Result<(), Failure> {
    use sorveth_note::{names, Revision};
    let disk = Disk::bind()?;
    let first = DocumentId::First;
    let second = DocumentId::Second;
    let primary = disk.read_pair(first)?;
    let secondary = disk.read_pair(second)?;
    let names_first = disk.read_names(first)?;
    let names_second = disk.read_names(second)?;
    let custom = names::Name::new("DATA NOTES").ok_or(Failure::Record)?;
    let first_before = names::open(first, &names_first).map_err(|_| Failure::Record)?;
    if sorveth_note::open_document(first, &primary).map_err(|_| Failure::Record)?
        != Some(Revision {
            generation: 2,
            text: "NOTE 27A",
        })
        || sorveth_note::open_document(second, &secondary).map_err(|_| Failure::Record)?
            != Some(Revision {
                generation: 2,
                text: "NOTE 2D",
            })
        || names::open(second, &names_second)
            .map_err(|_| Failure::Record)?
            .is_some()
    {
        return Err(Failure::Record);
    }
    match first_before {
        None => {
            if names::label(first, Ok(None)).name != names::Name::fallback(first)
                || names::label(second, Ok(None)).name != names::Name::fallback(second)
            {
                return Err(Failure::Record);
            }
            crate::serial::write_line("SORVETH NAME DISK: legacy fallback names");
            let plan = names::plan_save(first, &names_first, custom)
                .map_err(|_| Failure::Record)?
                .ok_or(Failure::Record)?;
            disk.write_name(first, &plan)?;
            crate::serial::write_line("SORVETH NAME DISK: rename flushed and reread");
        }
        Some(r)
            if r == (names::Revision {
                generation: 1,
                name: custom,
            }) =>
        {
            crate::serial::write_line("SORVETH NAME DISK: recovered authoritative name");
        }
        _ => return Err(Failure::Record),
    }
    let reread = disk.read_names(first)?;
    let first_label = names::label(first, names::open(first, &reread));
    let second_label = names::label(second, names::open(second, &disk.read_names(second)?));
    if disk.read_pair(first)? != primary
        || disk.read_pair(second)? != secondary
        || disk.read_names(second)? != names_second
        || names::open(first, &reread)
            != Ok(Some(names::Revision {
                generation: 1,
                name: custom,
            }))
        || first_label
            != (names::Label {
                id: first,
                name: custom,
                state: names::NameState::Named,
            })
        || second_label
            != (names::Label {
                id: second,
                name: names::Name::fallback(second),
                state: names::NameState::Legacy,
            })
        || names::plan_save(first, &reread, custom) != Ok(None)
    {
        return Err(Failure::Record);
    }
    crate::serial::write_line(
        "SORVETH NAME DISK: rebuilt labels preserve stable ids and exact revisions",
    );
    Ok(())
}

#[cfg(feature = "qemu-note-names")]
pub(crate) fn names_probe() -> ! {
    let code = match unsafe { check_names() } {
        Ok(()) => 0x10u8,
        Err(Failure::WrongDevice) => {
            crate::serial::write_line("SORVETH NAME DISK: refused wrong device");
            0x11
        }
        Err(_) => {
            crate::serial::write_line("SORVETH NAME DISK: rejected metadata or note state");
            0x12
        }
    };
    unsafe { out8(0xf4, code) };
    crate::halt_forever()
}

/// Read exactly the two guarded slots into a bounded editor document.
#[cfg(feature = "qemu-note-editor")]
pub(crate) fn open_document(
    permit: crate::process_roots::NoteStoragePermit,
) -> Result<crate::note_editor::Document, ()> {
    use crate::note_editor::StorageIntent;
    let (intent, document) = permit.into_scope();
    if !matches!(intent, StorageIntent::Open | StorageIntent::Reload) {
        return Err(());
    }
    let disk = unsafe { Disk::bind() }.map_err(|_| ())?;
    let slots = unsafe { disk.read_pair(document) }.map_err(|_| ())?;
    let revision = sorveth_note::open_document(document, &slots).map_err(|_| ())?;
    // Name access is confined to this same Open/Reload permit's identity.
    // A failed metadata read cannot hide or replace the validated body.
    use sorveth_note::names;
    let name_result = unsafe { disk.read_names(document) }
        .map_err(|_| sorveth_note::Error::NoIntactCopy)
        .and_then(|slots| names::open(document, &slots));
    let label = names::label(document, name_result);
    match label.state {
        names::NameState::Named => {
            crate::serial::write_line("SORVETH NOTE NAME: authoritative label")
        }
        names::NameState::Invalid => {
            crate::serial::write_line("SORVETH NOTE NAME: invalid metadata, fallback")
        }
        names::NameState::Legacy => {}
    }
    let mut doc = crate::note_editor::Document::from_revision(document, revision)?;
    doc.set_name_revision(document, name_result)?;
    Ok(doc)
}

/// Read committed labels for the bounded identities. The trusted desk
/// capability cannot write or import a client-selected sector. A bad name
/// retains the valid body's fallback identity; a bad body is never listed
/// as a saved document. The returned snapshot conveys no storage authority.
#[cfg(feature = "qemu-note-editor")]
pub(crate) fn browse_documents(
    _permit: crate::space::BrowsePermit,
) -> [crate::space::BrowseEntry; DocumentId::ALL.len()] {
    use crate::space::BrowseEntry;
    use sorveth_note::names;
    let Ok(disk) = (unsafe { Disk::bind() }) else {
        return [BrowseEntry::Refused; DocumentId::ALL.len()];
    };
    DocumentId::ALL.map(|id| {
        let body = unsafe { disk.read_pair(id) }
            .map_err(|_| sorveth_note::Error::NoIntactCopy)
            .and_then(|slots| sorveth_note::open_document(id, &slots).map(|r| r.is_some()));
        match body {
            // Orphaned, invalid, or unreadable name metadata must not
            // advertise the identity as a fresh blank document.
            Ok(false) => match unsafe { disk.read_names(id) }
                .map_err(|_| sorveth_note::Error::NoIntactCopy)
                .and_then(|slots| names::open(id, &slots))
            {
                Ok(None) => BrowseEntry::Empty,
                _ => BrowseEntry::Refused,
            },
            Err(_) => BrowseEntry::Refused,
            Ok(true) => {
                let name = unsafe { disk.read_names(id) }
                    .map_err(|_| sorveth_note::Error::NoIntactCopy)
                    .and_then(|slots| names::open(id, &slots));
                BrowseEntry::Saved(names::label(id, name))
            }
        }
    })
}

/// Trusted desktop-only rename. The consumed permit carries the exact
/// document and name revision displayed when the user opened the dialog.
#[cfg(feature = "qemu-note-editor")]
pub(crate) fn rename_document(
    permit: crate::space::RenamePermit,
    doc: &mut crate::note_editor::Document,
) -> Result<bool, ()> {
    use sorveth_note::names;
    let (id, baseline, name) = permit.into_scope();
    if doc.id() != id || doc.generation() == 0 || doc.name_revision() != Ok(baseline) {
        return Err(());
    }
    let disk = unsafe { Disk::bind() }.map_err(|_| ())?;
    let body = unsafe { disk.read_pair(id) }.map_err(|_| ())?;
    let body_revision = sorveth_note::open_document(id, &body).map_err(|_| ())?;
    if !doc.matches_revision(id, body_revision) {
        return Err(());
    }
    let slots = unsafe { disk.read_names(id) }.map_err(|_| ())?;
    if names::open(id, &slots).map_err(|_| ())? != baseline {
        return Err(());
    }
    let Some(plan) = names::plan_save(id, &slots, name).map_err(|_| ())? else {
        return Ok(false);
    };
    let generation = baseline
        .map_or(0, |r| r.generation)
        .checked_add(1)
        .ok_or(())?;
    unsafe { disk.write_name(id, &plan) }.map_err(|_| ())?;
    let reread = unsafe { disk.read_names(id) }.map_err(|_| ())?;
    let expected = Some(names::Revision { generation, name });
    if names::open(id, &reread) != Ok(expected)
        || unsafe { disk.read_pair(id) }.map_err(|_| ())? != body
    {
        return Err(());
    }
    doc.set_name_revision(id, Ok(expected))?;
    Ok(true)
}

/// Serialize the single editor's save on the guarded disk. Refuse an
/// unexpected on-disk generation, then flush and reread the exact new record.
#[cfg(feature = "qemu-note-editor")]
pub(crate) fn save_document(
    permit: crate::process_roots::NoteStoragePermit,
    doc: &crate::note_editor::Document,
) -> Result<u32, ()> {
    let (intent, document) = permit.into_scope();
    if intent != crate::note_editor::StorageIntent::Save || doc.id() != document {
        return Err(());
    }
    let disk = unsafe { Disk::bind() }.map_err(|_| ())?;
    let slots = unsafe { disk.read_pair(document) }.map_err(|_| ())?;
    let revision = sorveth_note::open_document(document, &slots).map_err(|_| ())?;
    if !doc.matches_revision(document, revision) {
        return Err(());
    }
    let generation = doc.generation();
    let plan = sorveth_note::plan_document_save(document, &slots, doc.text()).map_err(|_| ())?;
    unsafe { disk.write(document, &plan) }.map_err(|_| ())?;
    let reread = unsafe { disk.read_pair(document) }.map_err(|_| ())?;
    let expected = generation.checked_add(1).ok_or(())?;
    if sorveth_note::open_document(document, &reread).map_err(|_| ())?
        != Some(sorveth_note::Revision {
            generation: expected,
            text: doc.text(),
        })
    {
        return Err(());
    }
    Ok(expected)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polling_classification_preserves_all_existing_status_rules() {
        for status in 0u8..=u8::MAX {
            for data in [false, true] {
                let expected = if status == 0 || status == 0xff {
                    Poll::DeviceError
                } else if status & BUSY == 0 && status & ERROR != 0 {
                    Poll::DeviceError
                } else if status & BUSY == 0 && (status & DRQ != 0) == data {
                    Poll::Ready
                } else {
                    Poll::Pending
                };
                assert_eq!(poll_status(status, data), expected);
            }
        }
    }

    #[test]
    fn flush_budget_is_bounded_and_does_not_accept_busy() {
        // Ordinary read/write budget must still reject this completion.
        let mut count = 0;
        let mut delayed = || {
            count += 1;
            if count <= IO_POLLS {
                0xc0
            } else {
                0x40
            }
        };
        assert_eq!(
            poll_until(&mut delayed, false, IO_POLLS),
            Err((Failure::Timeout, 0xc0, IO_POLLS))
        );
        assert_eq!(count, IO_POLLS);

        let mut count = 0;
        assert_eq!(
            poll_until(
                || {
                    count += 1;
                    if count <= IO_POLLS {
                        0xc0
                    } else {
                        0x40
                    }
                },
                false,
                FLUSH_POLLS
            ),
            Ok(IO_POLLS + 1)
        );
        assert_eq!(count, IO_POLLS + 1);
        assert!(FLUSH_POLLS > IO_POLLS);
        // Small budgets are sufficient to prove exact poll boundaries.
        assert_eq!(
            poll_until(|| 0xc0, false, 4),
            Err((Failure::Timeout, 0xc0, 4))
        );
        assert_eq!(
            poll_until(|| 0x48, false, 4),
            Err((Failure::Timeout, 0x48, 4))
        );
        assert_eq!(
            poll_until(|| 0x40, true, 4),
            Err((Failure::Timeout, 0x40, 4))
        );
        for bad in [0x00, 0xff, 0x41, 0x60] {
            let mut sample = [0xc0, bad, 0x40].into_iter();
            assert_eq!(
                poll_until(|| sample.next().unwrap(), false, FLUSH_POLLS),
                Err((Failure::Device, bad, 2))
            );
            assert_eq!(sample.next(), Some(0x40)); // no read after device error
        }
    }

    #[test]
    fn only_the_fixture_identity_and_geometry_are_accepted() {
        let mut words = [0u16; 256];
        for (word, bytes) in words[10..20].iter_mut().zip(SERIAL.chunks_exact(2)) {
            *word = u16::from_be_bytes([bytes[0], bytes[1]]);
        }
        words[49] = 1 << 9;
        words[60] = 4096;
        words[83] = 1 << 12;
        assert!(identify_ok(&words));
        let catalog_serial = b"SVCAT-VM-DATA-ONLY  ";
        assert!(!identify_serial(&words, catalog_serial));
        let mut catalog = words;
        for (word, bytes) in catalog[10..20]
            .iter_mut()
            .zip(catalog_serial.chunks_exact(2))
        {
            *word = u16::from_be_bytes([bytes[0], bytes[1]]);
        }
        assert!(!identify_ok(&catalog));
        assert!(identify_serial(&catalog, catalog_serial));
        for (index, value) in [
            (10, 0),
            (49, 0),
            (60, 4095),
            (61, 1),
            (83, 0),
            (106, 0x5000),
        ] {
            let mut other = words;
            other[index] = value;
            assert!(!identify_ok(&other));
            let mut wrong_catalog = catalog;
            wrong_catalog[index] = value;
            assert!(!identify_serial(&wrong_catalog, catalog_serial));
        }
    }
}

#[cfg(feature = "qemu-storage-catalog")]
pub(crate) struct CatalogDisk(Disk, sorveth_note::catalog::Geometry);

#[cfg(feature = "qemu-storage-catalog")]
impl sorveth_note::catalog_io::BlockDevice for CatalogDisk {
    type Error = Failure;
    fn geometry(&self) -> sorveth_note::catalog::Geometry {
        self.1
    }
    fn read_sector(&mut self, index: u32) -> Result<Slot, Failure> {
        unsafe { self.0.read_lba(index) }
    }
    fn write_sector(&mut self, index: u32, bytes: &Slot) -> Result<(), Failure> {
        unsafe { self.0.write_lba(index, bytes) }
    }
    fn flush(&mut self) -> Result<(), Failure> {
        unsafe { self.0.flush() }
    }
}

// Separate feature-only catalog device. No normal kernel or app can mount it.
// The old note fixture's serial never grants this authority.
#[cfg(feature = "qemu-storage-catalog")]
mod catalog_probe {
    use super::*;
    use sorveth_note::{
        catalog::{self, Geometry},
        catalog_io::{self, Volume},
    };
    const ID: &[u8; 20] = b"SVCAT-VM-DATA-ONLY  ";
    const A: [u8; 1407] = [0x35; 1407];
    const B: [u8; 513] = [0x92; 513];
    const C: [u8; 1800] = [0x71; 1800];
    fn check() -> Result<(), Failure> {
        use crate::catalog_service::{Error as ServiceError, Service};
        use sorveth_cap::{Handle, Rights};

        let disk = unsafe { Disk::bind_serial(ID) }?;
        let mut disk = CatalogDisk(
            disk,
            Geometry::new(*b"SORVETH-CAT-V001", 4096).map_err(|_| Failure::Record)?,
        );
        let mut volume = Volume::new(&mut disk);
        let fresh = match volume.catalog() {
            Err(catalog_io::Error::Catalog(catalog::Error::Unformatted)) => {
                volume.format_blank().map_err(|_| Failure::Record)?;
                true
            }
            Ok(c) if c.generation() == 5 => {
                crate::serial::write_line("SORVETH CATALOG: existing catalog recovered");
                false
            }
            _ => return Err(Failure::Record),
        };
        // The supervisor is the only code that selects and grants a file.
        // The request path below receives a scoped handle and revision, not
        // a device, path, file id, extent or mutable catalog from the caller.
        let mut service = Service::new(volume).map_err(|_| Failure::Record)?;
        if fresh {
            if service
                .provision("Research", &A)
                .map_err(|_| Failure::Record)?
                != 1
                || service
                    .provision("Reference", &B)
                    .map_err(|_| Failure::Record)?
                    != 2
            {
                return Err(Failure::Record);
            }
        }
        let a = service
            .grant(1, Rights::READ | Rights::WRITE)
            .map_err(|_| Failure::Record)?;
        let b = service
            .grant(2, Rights::READ)
            .map_err(|_| Failure::Record)?;
        let a0 = service.inspect(a).map_err(|_| Failure::Record)?;
        let b0 = service.inspect(b).map_err(|_| Failure::Record)?;
        let mut rejected = [0xff; 513];
        if service.replace(b, b0, &B) != Err(ServiceError::Authority)
            || service.rename(b, b0, "Rejected") != Err(ServiceError::Authority)
            || service.rename(a, a0, "Rejected") != Err(ServiceError::Authority)
            || service.remove(a, a0) != Err(ServiceError::Authority)
            || service.read(a, b0, &mut rejected) != Err(ServiceError::Authority)
            || rejected != [0; 513]
            || service.inspect(Handle::from_raw(0)) != Err(ServiceError::Authority)
        {
            return Err(Failure::Record);
        }
        let temporary = service
            .grant(2, Rights::READ)
            .map_err(|_| Failure::Record)?;
        let t0 = service.inspect(temporary).map_err(|_| Failure::Record)?;
        service.revoke(temporary).map_err(|_| Failure::Record)?;
        let replacement = service
            .grant(2, Rights::READ)
            .map_err(|_| Failure::Record)?;
        rejected.fill(0xff);
        if replacement == temporary
            || service.read(temporary, t0, &mut rejected) != Err(ServiceError::Authority)
            || rejected != [0; 513]
        {
            return Err(Failure::Record);
        }
        crate::serial::write_line(
            "SORVETH CATALOG: file scope, read-only and revoked grants enforced",
        );

        if fresh {
            let mut original = [0; 1407];
            service
                .read(a, a0, &mut original)
                .map_err(|_| Failure::Record)?;
            if original != A {
                return Err(Failure::Record);
            }
            let manage = service
                .grant(1, Rights::READ | Rights::MANAGE)
                .map_err(|_| Failure::Record)?;
            let manage0 = service.inspect(manage).map_err(|_| Failure::Record)?;
            let changed = service.replace(a, a0, &C).map_err(|_| Failure::Record)?;
            if service.replace(a, a0, &A) != Err(ServiceError::Stale)
                || service.rename(manage, manage0, "Stale") != Err(ServiceError::Stale)
                || service.rename(a, changed, "Rejected") != Err(ServiceError::Authority)
            {
                return Err(Failure::Record);
            }
            rejected.fill(0xff);
            if service.read(b, b0, &mut rejected) != Err(ServiceError::Stale)
                || rejected != [0; 513]
            {
                return Err(Failure::Record);
            }
            let manage1 = service.inspect(manage).map_err(|_| Failure::Record)?;
            if service.replace(manage, manage1, &A) != Err(ServiceError::Authority) {
                return Err(Failure::Record);
            }
            let renamed = service
                .rename(manage, manage1, "Revised research")
                .map_err(|_| Failure::Record)?;
            service.revoke(manage).map_err(|_| Failure::Record)?;
            if renamed.id() != 1 || renamed.name() != "Revised research" || renamed.len() != 1800 {
                return Err(Failure::Record);
            }
            crate::serial::write_line("SORVETH CATALOG: stale revision requests refused");
            crate::serial::write_line(
                "SORVETH CATALOG: multi-sector transactions flushed and reread",
            );
        }
        let c = service.inventory().map_err(|_| Failure::Record)?;
        if c.generation() != 5
            || c.files().count() != 2
            || c.find(1).map(|f| f.name()) != Some("Revised research")
            || c.find(2).map(|f| f.name()) != Some("Reference")
        {
            return Err(Failure::Record);
        }
        let a1 = service.inspect(a).map_err(|_| Failure::Record)?;
        let b1 = service.inspect(b).map_err(|_| Failure::Record)?;
        let mut first = [0; 1800];
        let mut second = [0; 513];
        service
            .read(a, a1, &mut first)
            .map_err(|_| Failure::Record)?;
        service
            .read(b, b1, &mut second)
            .map_err(|_| Failure::Record)?;
        if first != C || second != B {
            return Err(Failure::Record);
        }
        crate::serial::write_line("SORVETH CATALOG: exact contents and identities verified");
        Ok(())
    }
    pub(super) fn run() -> ! {
        let code = match check() {
            Ok(()) => 0x10,
            Err(Failure::WrongDevice) => {
                crate::serial::write_line("SORVETH CATALOG: refused wrong device");
                0x11
            }
            Err(_) => {
                crate::serial::write_line("SORVETH CATALOG: refused invalid or nonblank volume");
                0x12
            }
        };
        unsafe { out8(0xf4, code) };
        crate::halt_forever()
    }
}
#[cfg(feature = "qemu-storage-catalog")]
pub(crate) fn storage_probe() -> ! {
    catalog_probe::run()
}

/// Separate fixture that runs only after the audited native process roots
/// are available. Never accepts the old fixed-note or catalog-only serials.
#[cfg(feature = "qemu-catalog-note-client")]
mod catalog_note_fixture {
    use super::*;
    use crate::{
        catalog_note::{CatalogNote, Error as NoteError},
        catalog_service::{Error as ServiceError, Service},
        note_editor::{EditResult, Event},
    };
    use sorveth_cap::Rights;
    use sorveth_note::{
        catalog::{self, Geometry},
        catalog_io::{self, Volume},
    };

    const SERIAL: &[u8; 20] = b"SVNOTE-CATALOG-ONLY ";
    const ARCHIVE: [u8; 513] = [0x99; 513];

    fn check() -> Result<(), Failure> {
        let disk = unsafe { Disk::bind_serial(SERIAL) }?;
        let mut disk = CatalogDisk(
            disk,
            Geometry::new(*b"SORVETH-NOTE-V01", 4096).map_err(|_| Failure::Record)?,
        );
        let mut volume = Volume::new(&mut disk);
        let fresh = match volume.catalog() {
            Err(catalog_io::Error::Catalog(catalog::Error::Unformatted)) => {
                volume.format_blank().map_err(|_| Failure::Record)?;
                true
            }
            Ok(c) if c.generation() == 5 => false,
            _ => return Err(Failure::Record),
        };
        let mut service = Service::new(volume).map_err(|_| Failure::Record)?;
        if fresh {
            // Supervisor creates dynamically allocated files; the native
            // client receives none of the ids, names, capabilities or LBAs.
            if service
                .provision("Alpha", b"ALPHA")
                .map_err(|_| Failure::Record)?
                != 1
                || service
                    .provision("Beta", b"BETA")
                    .map_err(|_| Failure::Record)?
                    != 2
                || service
                    .provision("Archive", &ARCHIVE)
                    .map_err(|_| Failure::Record)?
                    != 3
            {
                return Err(Failure::Record);
            }
        }
        let before = crate::FRAME_POOL.status().map_err(|_| Failure::Record)?;
        let claims = crate::FRAME_POOL
            .claim_count()
            .map_err(|_| Failure::Record)?;
        let a = service
            .grant(1, Rights::READ | Rights::WRITE)
            .map_err(|_| Failure::Record)?;
        let mut alpha = CatalogNote::open(&mut service, a).map_err(|_| Failure::Record)?;
        if alpha.id() != 1
            || alpha.name() != "Alpha"
            || alpha.text() != if fresh { "ALPHA" } else { "ALPHAX" }
            || alpha.dirty()
        {
            return Err(Failure::Record);
        }
        if fresh {
            if alpha.edit(Event::Append(b'x')) != Err(())
                || alpha.text() != "ALPHA"
                || alpha.dirty()
                || alpha.edit(Event::Append(b'X')) != Ok(EditResult::Changed)
                || alpha.text() != "ALPHAX"
                || !alpha.dirty()
            {
                return Err(Failure::Record);
            }
            let mut alpha_after_refusal = match alpha.close(&mut service) {
                Ok(()) => return Err(Failure::Record),
                Err(note) => note,
            };
            if alpha_after_refusal.save(&mut service) != Ok(true)
                || alpha_after_refusal.dirty()
                || alpha_after_refusal.save(&mut service) != Ok(false)
                || alpha_after_refusal.edit(Event::Append(b'Y')) != Ok(EditResult::Changed)
                || alpha_after_refusal.text() != "ALPHAXY"
            {
                return Err(Failure::Record);
            }
            alpha_after_refusal
                .reload(&mut service)
                .map_err(|_| Failure::Record)?;
            if alpha_after_refusal.text() != "ALPHAX" || alpha_after_refusal.dirty() {
                return Err(Failure::Record);
            }
            alpha = alpha_after_refusal;
            crate::serial::write_line(
                "SORVETH CATALOG CLIENT: saved native edit, dirty close refused, reload restored",
            );
        }
        alpha.close(&mut service).map_err(|_| Failure::Record)?;
        if service.inspect(a) != Err(ServiceError::Authority) {
            return Err(Failure::Record);
        }

        // A new linked session is explicitly granted only Beta read access.
        // Native Save intent succeeds at the mailbox but storage denies it.
        let b = service
            .grant(2, Rights::READ)
            .map_err(|_| Failure::Record)?;
        let mut beta = CatalogNote::open(&mut service, b).map_err(|_| Failure::Record)?;
        if beta.id() != 2
            || beta.name() != "Beta"
            || beta.text() != "BETA"
            || beta.edit(Event::Append(b'Z')) != Ok(EditResult::Changed)
            || beta.save(&mut service) != Err(NoteError::Storage(ServiceError::Authority))
            || beta.text() != "BETAZ"
            || !beta.dirty()
        {
            return Err(Failure::Record);
        }
        beta.reload(&mut service).map_err(|_| Failure::Record)?;
        if beta.text() != "BETA" || beta.dirty() {
            return Err(Failure::Record);
        }
        beta.close(&mut service).map_err(|_| Failure::Record)?;
        if service.inspect(b) != Err(ServiceError::Authority) {
            return Err(Failure::Record);
        }
        crate::serial::write_line(
            "SORVETH CATALOG CLIENT: native read-only save refused and draft preserved",
        );

        let c = service
            .grant(3, Rights::READ)
            .map_err(|_| Failure::Record)?;
        if !matches!(
            CatalogNote::open(&mut service, c),
            Err(NoteError::Unsupported)
        ) {
            return Err(Failure::Record);
        }
        let mut archive = [0; 513];
        let c0 = service.inspect(c).map_err(|_| Failure::Record)?;
        service
            .read(c, c0, &mut archive)
            .map_err(|_| Failure::Record)?;
        if archive != ARCHIVE {
            return Err(Failure::Record);
        }
        service.revoke(c).map_err(|_| Failure::Record)?;
        crate::serial::write_line("SORVETH CATALOG CLIENT: unsupported file refused intact");

        // Reopen Alpha through an entirely new native address space and grant.
        let a2 = service
            .grant(1, Rights::READ)
            .map_err(|_| Failure::Record)?;
        let alpha = CatalogNote::open(&mut service, a2).map_err(|_| Failure::Record)?;
        if a == a2 || alpha.text() != "ALPHAX" || alpha.dirty() {
            return Err(Failure::Record);
        }
        alpha.close(&mut service).map_err(|_| Failure::Record)?;
        let inventory = service.inventory().map_err(|_| Failure::Record)?;
        if inventory.generation() != 5
            || inventory.files().count() != 3
            || crate::FRAME_POOL
                .status()
                .map_err(|_| Failure::Record)?
                .available_pages
                != before.available_pages
            || crate::FRAME_POOL
                .claim_count()
                .map_err(|_| Failure::Record)?
                != claims
        {
            return Err(Failure::Record);
        }
        crate::serial::write_line(if fresh {
            "SORVETH CATALOG CLIENT: distinct grants and native roots reclaimed"
        } else {
            "SORVETH CATALOG CLIENT: fresh boot recovered named file contents without save"
        });
        Ok(())
    }

    pub(super) fn run() -> ! {
        let code = match check() {
            Ok(()) => 0x10,
            Err(Failure::WrongDevice) => {
                crate::serial::write_line("SORVETH CATALOG CLIENT: refused wrong device");
                0x11
            }
            Err(_) => {
                crate::serial::write_line(
                    "SORVETH CATALOG CLIENT: refused invalid or nonblank volume",
                );
                0x12
            }
        };
        unsafe { out8(0xf4, code) };
        crate::halt_forever()
    }
}

#[cfg(feature = "qemu-catalog-note-client")]
pub(crate) fn catalog_note_probe() -> ! {
    catalog_note_fixture::run()
}

// The GUI fixture must distinguish rejected media from transient device
// errors and uncertain publication. A failed format/seed is never retried
// automatically or mislabeled as a nonblank disk.
#[cfg(feature = "qemu-catalog-space")]
mod space_mount {
    use crate::catalog_service::{Error as ServiceError, Service};
    use sorveth_note::{
        catalog::{self, Error as CatalogError},
        catalog_io::{BlockDevice, Error as IoError, Volume},
    };

    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub(super) enum Kind {
        InvalidMedia,
        DeviceIo,
        RecoveryRequired,
        Refused,
    }

    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub(super) struct MountError {
        pub phase: &'static str,
        pub kind: Kind,
    }

    fn classify_io<E>(error: IoError<E>, media: bool) -> Kind {
        match error {
            IoError::Io(_) => Kind::DeviceIo,
            IoError::Uncertain
            | IoError::Changed
            | IoError::Catalog(CatalogError::RecoveryRequired) => Kind::RecoveryRequired,
            IoError::Nonblank if media => Kind::InvalidMedia,
            IoError::Catalog(
                CatalogError::Corrupt | CatalogError::Conflict | CatalogError::WrongVolume,
            ) if media => Kind::InvalidMedia,
            _ => Kind::Refused,
        }
    }

    fn classify_service<E>(error: ServiceError<E>) -> Kind {
        match error {
            ServiceError::Storage(error) => classify_io(error, false),
            ServiceError::RecoveryRequired => Kind::RecoveryRequired,
            _ => Kind::Refused,
        }
    }

    pub(super) fn mount<'a, B: BlockDevice>(
        disk: &'a mut B,
        mut stage: impl FnMut(&'static str),
    ) -> Result<Service<'a, B>, MountError> {
        let mut volume = Volume::new(disk);
        stage("inspect catalog");
        let fresh = match volume.catalog() {
            Err(IoError::Catalog(catalog::Error::Unformatted)) => {
                stage("format blank");
                volume.format_blank().map_err(|error| MountError {
                    phase: "format blank",
                    kind: classify_io(error, true),
                })?;
                stage("format committed");
                true
            }
            Ok(_) => {
                stage("existing catalog");
                false
            }
            Err(error) => {
                return Err(MountError {
                    phase: "inspect catalog",
                    kind: classify_io(error, true),
                })
            }
        };
        let mut service = Service::new(volume).map_err(|error| MountError {
            phase: "create service",
            kind: classify_service(error),
        })?;
        if fresh {
            for (phase, name, bytes) in [
                ("seed Alpha", "Alpha", &b"ALPHA"[..]),
                ("seed Beta", "Beta", &b"BETA"[..]),
                ("seed Archive", "Archive", &[0x99; 513][..]),
            ] {
                stage(phase);
                service.provision(name, bytes).map_err(|error| MountError {
                    phase,
                    kind: classify_service(error),
                })?;
            }
            stage("seed committed");
        }
        Ok(service)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use sorveth_note::{catalog::Geometry, Slot, SLOT_SIZE};

        struct Disk {
            blocks: [Slot; 32],
            writes: usize,
            reads: usize,
            flushes: usize,
            fail_read: bool,
            fail_flush: Option<usize>,
        }
        impl Disk {
            fn blank() -> Self {
                Self {
                    blocks: [[0; SLOT_SIZE]; 32],
                    writes: 0,
                    reads: 0,
                    flushes: 0,
                    fail_read: false,
                    fail_flush: None,
                }
            }
        }
        impl BlockDevice for Disk {
            type Error = ();
            fn geometry(&self) -> Geometry {
                Geometry::new(*b"SORVETH-SPACE-01", 32).unwrap()
            }
            fn read_sector(&mut self, i: u32) -> Result<Slot, ()> {
                self.reads += 1;
                if self.fail_read {
                    Err(())
                } else {
                    Ok(self.blocks[i as usize])
                }
            }
            fn write_sector(&mut self, i: u32, bytes: &Slot) -> Result<(), ()> {
                self.writes += 1;
                self.blocks[i as usize] = *bytes;
                Ok(())
            }
            fn flush(&mut self) -> Result<(), ()> {
                self.flushes += 1;
                if self.fail_flush == Some(self.flushes) {
                    Err(())
                } else {
                    Ok(())
                }
            }
        }

        #[test]
        fn mount_refusal_classifies_phase_without_retrying_or_writing_foreign_media() {
            let mut disk = Disk::blank();
            disk.blocks[31][511] = 7;
            assert_eq!(
                mount(&mut disk, |_| {}).err(),
                Some(MountError {
                    phase: "format blank",
                    kind: Kind::InvalidMedia,
                })
            );
            assert_eq!(disk.writes, 0);
            disk.blocks[0][0] = 7;
            assert_eq!(
                mount(&mut disk, |_| {}).err(),
                Some(MountError {
                    phase: "inspect catalog",
                    kind: Kind::InvalidMedia,
                })
            );
            assert_eq!(disk.writes, 0);
            let mut disk = Disk::blank();
            disk.fail_read = true;
            assert_eq!(
                mount(&mut disk, |_| {}).err(),
                Some(MountError {
                    phase: "inspect catalog",
                    kind: Kind::DeviceIo,
                })
            );
            assert_eq!(disk.writes, 0);
            assert_eq!(disk.reads, 1);
            let mut disk = Disk::blank();
            // First flush is the blank metadata publication: the write may
            // have completed even if the completion poll timed out.
            disk.fail_flush = Some(1);
            assert_eq!(
                mount(&mut disk, |_| {}).err(),
                Some(MountError {
                    phase: "format blank",
                    kind: Kind::RecoveryRequired,
                })
            );
            assert_eq!(disk.writes, 1);
            assert_eq!(disk.flushes, 1);
            let mut disk = Disk::blank();
            // Second flush is Alpha's data, third its metadata.
            disk.fail_flush = Some(2);
            assert_eq!(
                mount(&mut disk, |_| {}).err(),
                Some(MountError {
                    phase: "seed Alpha",
                    kind: Kind::DeviceIo,
                })
            );
            assert_eq!(disk.writes, 2);
            assert_eq!(disk.flushes, 2);
            let mut disk = Disk::blank();
            disk.fail_flush = Some(3);
            assert_eq!(
                mount(&mut disk, |_| {}).err(),
                Some(MountError {
                    phase: "seed Alpha",
                    kind: Kind::RecoveryRequired,
                })
            );
            assert_eq!(disk.writes, 3);
            assert_eq!(disk.flushes, 3);
        }

        #[test]
        fn fresh_seed_then_existing_catalog_is_read_only() {
            let mut disk = Disk::blank();
            let mut stages = [""; 8];
            let mut count = 0;
            let mut service = mount(&mut disk, |phase| {
                stages[count] = phase;
                count += 1;
            })
            .unwrap();
            let catalog = service.inventory().unwrap();
            assert_eq!(catalog.generation(), 4);
            assert_eq!(catalog.files().count(), 3);
            assert_eq!(
                &stages[..count],
                &[
                    "inspect catalog",
                    "format blank",
                    "format committed",
                    "seed Alpha",
                    "seed Beta",
                    "seed Archive",
                    "seed committed",
                ]
            );
            drop(service);
            let writes = disk.writes;
            let mut service = mount(&mut disk, |_| {}).unwrap();
            assert_eq!(service.inventory().unwrap(), catalog);
            drop(service);
            assert_eq!(disk.writes, writes);
        }
    }
}

// Independent GUI fixture; an unknown disk or nonblank unformatted media
// never becomes a catalog. The fixed seed names belong only to the QEMU
// test disk; a valid existing catalog is opened without provisioning.
#[cfg(feature = "qemu-catalog-space")]
pub(crate) fn catalog_space_run(
    fb: &sorveth_abi::FramebufferInfo,
    board: crate::space::ClientFrame,
) -> ! {
    use sorveth_note::catalog::Geometry;
    use space_mount::Kind;
    const SERIAL: &[u8; 20] = b"SVSPACE-CATALOG-ONLY";
    fn bind() -> Result<CatalogDisk, Failure> {
        let disk = unsafe { Disk::bind_serial(SERIAL) }?;
        Ok(CatalogDisk(
            disk,
            Geometry::new(*b"SORVETH-SPACE-01", 4096).map_err(|_| Failure::Record)?,
        ))
    }
    let mut disk = match bind() {
        Ok(d) => d,
        Err(Failure::WrongDevice) => {
            crate::serial::write_line("SORVETH CATALOG SPACE: refused wrong device");
            unsafe { out8(0xf4, 0x11) };
            crate::halt_forever();
        }
        Err(_) => {
            crate::serial::write_line("SORVETH CATALOG SPACE: startup failed device binding");
            unsafe { out8(0xf4, 0x13) };
            crate::halt_forever();
        }
    };
    match space_mount::mount(&mut disk, |phase| {
        crate::serial::write("SORVETH CATALOG SPACE: mount phase=");
        crate::serial::write_line(phase);
    }) {
        Ok(mut service) => {
            crate::serial::write_line("SORVETH CATALOG SPACE: volume ready");
            crate::space::run(fb, board, &mut service)
        }
        Err(error) => {
            crate::serial::write("SORVETH CATALOG SPACE: failed phase=");
            crate::serial::write_line(error.phase);
            let code = match error.kind {
                Kind::InvalidMedia => {
                    crate::serial::write_line(
                        "SORVETH CATALOG SPACE: refused invalid or nonblank volume",
                    );
                    0x12
                }
                Kind::DeviceIo => {
                    crate::serial::write_line("SORVETH CATALOG SPACE: startup failed device IO");
                    0x13
                }
                Kind::RecoveryRequired => {
                    crate::serial::write_line(
                        "SORVETH CATALOG SPACE: startup failed recovery required",
                    );
                    0x14
                }
                Kind::Refused => {
                    crate::serial::write_line(
                        "SORVETH CATALOG SPACE: startup failed catalog refused",
                    );
                    0x15
                }
            };
            unsafe { out8(0xf4, code) };
            crate::halt_forever();
        }
    }
}
