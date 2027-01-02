//! Serialized transaction executor for the experimental extent catalog.
//! A privileged caller must prove the exact device's identity and exclusive
//! ownership before implementing this trait. No app or raw disk capabilities.
use crate::{
    catalog::{self, Catalog, File, Geometry, Plan},
    Slot, SLOT_SIZE,
};

pub trait BlockDevice {
    type Error;
    fn geometry(&self) -> Geometry;
    fn read_sector(&mut self, index: u32) -> Result<Slot, Self::Error>;
    fn write_sector(&mut self, index: u32, bytes: &Slot) -> Result<(), Self::Error>;
    fn flush(&mut self) -> Result<(), Self::Error>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error<E> {
    Catalog(catalog::Error),
    Io(E),
    Nonblank,
    BufferLength,
    DataMismatch,
    Changed,
    /// Publication was attempted; reread the volume before retrying.
    Uncertain,
}

/// Read-only results for the selected catalog, not a repair or authenticity proof.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct FileCheck {
    pub checked_ok: u32,
    pub damaged: u32,
    pub skipped: u32,
}

impl<E> From<catalog::Error> for Error<E> {
    fn from(error: catalog::Error) -> Self {
        Self::Catalog(error)
    }
}

/// Exclusive mutable borrow of an already-authorized dedicated volume.
/// The device implementation must not change geometry or allow concurrent
/// access during this borrow; geometry is not a security credential itself.
pub struct Volume<'a, B: BlockDevice> {
    disk: &'a mut B,
    geometry: Geometry,
}

impl<'a, B: BlockDevice> Volume<'a, B> {
    pub fn new(disk: &'a mut B) -> Self {
        let geometry = disk.geometry();
        Self { disk, geometry }
    }

    fn read(&mut self, index: u32) -> Result<Slot, Error<B::Error>> {
        if self.disk.geometry() != self.geometry || index >= self.geometry.sectors() {
            return Err(Error::Changed);
        }
        self.disk.read_sector(index).map_err(Error::Io)
    }

    fn slots(&mut self) -> Result<[Slot; 2], Error<B::Error>> {
        Ok([self.read(0)?, self.read(1)?])
    }

    pub fn catalog(&mut self) -> Result<Catalog, Error<B::Error>> {
        Ok(catalog::open(self.geometry, &self.slots()?)?)
    }

    /// Read only the two metadata sectors twice; do not read payloads.
    pub fn usage(&mut self, expected: Catalog) -> Result<catalog::Usage, Error<B::Error>> {
        let old = self.slots()?;
        let (current, usage) = catalog::usage(self.geometry, &old)?;
        if current != expected || self.slots()? != old {
            return Err(Error::Changed);
        }
        Ok(usage)
    }

    /// Check all bounded live payloads against one exact metadata pair.
    /// Oversized entries are reported, not silently treated as healthy.
    /// I/O or metadata changes invalidate the entire report.
    pub fn check_files(
        &mut self,
        expected: Catalog,
        expected_usage: catalog::Usage,
        max_bytes: usize,
    ) -> Result<FileCheck, Error<B::Error>> {
        let old = self.slots()?;
        let (current, usage) = catalog::usage(self.geometry, &old)?;
        if current != expected || usage != expected_usage {
            return Err(Error::Changed);
        }
        let mut result = FileCheck::default();
        for file in current.files() {
            if file.len() as usize > max_bytes {
                result.skipped += 1;
                continue;
            }
            match self.verify_extent(*file) {
                Ok(()) => result.checked_ok += 1,
                Err(Error::DataMismatch | Error::Catalog(catalog::Error::BadData)) => {
                    result.damaged += 1;
                }
                Err(error) => return Err(error),
            }
        }
        if self.slots()? != old {
            return Err(Error::Changed);
        }
        Ok(result)
    }

    /// Explicit initialization only; scan the entire dedicated device rather
    /// than mistaking two blank metadata sectors for a blank volume.
    pub fn format_blank(&mut self) -> Result<Catalog, Error<B::Error>> {
        let old = self.slots()?;
        let plan = catalog::format(self.geometry, &old)?;
        for index in 2..self.geometry.sectors() {
            if self.read(index)?.iter().any(|&b| b != 0) {
                return Err(Error::Nonblank);
            }
        }
        self.commit(old, plan, &[])
    }

    pub fn put(
        &mut self,
        id: Option<u32>,
        name: &str,
        bytes: &[u8],
    ) -> Result<Catalog, Error<B::Error>> {
        let old = self.slots()?;
        let plan = catalog::put(self.geometry, &old, id, name, bytes)?;
        self.commit(old, plan, bytes)
    }

    /// Copy a source descriptor from the exact observed catalog to a new
    /// identity. A sector-sized read verifies padding and the whole source
    /// checksum before any data is written. The readback pass compares all
    /// copied sectors and rechecks their checksum before publication.
    pub fn duplicate(
        &mut self,
        expected: Catalog,
        id: u32,
        name: &str,
    ) -> Result<Catalog, Error<B::Error>> {
        let old = self.slots()?;
        if catalog::open(self.geometry, &old)? != expected {
            return Err(Error::Changed);
        }
        let source = *expected.find(id).ok_or(catalog::Error::NotFound)?;
        let plan = catalog::duplicate(self.geometry, &old, source, name)?;
        self.verify_extent(source)?;
        if let Some(target) = plan.data {
            for i in 0..source.sectors() {
                let sector = self.read(source.start() + i)?;
                self.disk
                    .write_sector(target.start() + i, &sector)
                    .map_err(Error::Io)?;
            }
            self.disk.flush().map_err(Error::Io)?;
            let mut checksum = !0;
            for i in 0..source.sectors() {
                let original = self.read(source.start() + i)?;
                let copied = self.read(target.start() + i)?;
                let len = (source.len() as usize - i as usize * SLOT_SIZE).min(SLOT_SIZE);
                if copied != original || copied[len..].iter().any(|&b| b != 0) {
                    return Err(Error::DataMismatch);
                }
                checksum = catalog::crc_update(checksum, &copied[..len]);
            }
            if !checksum != source.checksum() {
                return Err(Error::Catalog(catalog::Error::BadData));
            }
        }
        self.publish(old, plan)
    }

    /// Verify the exact catalog member's payload checksum and padding.
    /// No bytes are exported and no sectors are written or flushed.
    pub fn verify_file(&mut self, expected: Catalog, id: u32) -> Result<(), Error<B::Error>> {
        let old = self.slots()?;
        if catalog::open(self.geometry, &old)? != expected {
            return Err(Error::Changed);
        }
        let file = *expected.find(id).ok_or(catalog::Error::NotFound)?;
        let result = self.verify_extent(file);
        if self.slots()? != old {
            return Err(Error::Changed);
        }
        result
    }

    fn verify_extent(&mut self, file: File) -> Result<(), Error<B::Error>> {
        let mut checksum = !0;
        for i in 0..file.sectors() {
            let sector = self.read(file.start() + i)?;
            let len = (file.len() as usize - i as usize * SLOT_SIZE).min(SLOT_SIZE);
            if sector[len..].iter().any(|&b| b != 0) {
                return Err(Error::DataMismatch);
            }
            checksum = catalog::crc_update(checksum, &sector[..len]);
        }
        if !checksum != file.checksum() {
            return Err(Error::Catalog(catalog::Error::BadData));
        }
        Ok(())
    }

    pub fn rename(&mut self, id: u32, name: &str) -> Result<Catalog, Error<B::Error>> {
        let old = self.slots()?;
        let plan = catalog::rename(self.geometry, &old, id, name)?;
        self.commit(old, plan, &[])
    }

    pub fn remove(&mut self, id: u32) -> Result<Catalog, Error<B::Error>> {
        let old = self.slots()?;
        let plan = catalog::remove(self.geometry, &old, id)?;
        self.commit(old, plan, &[])
    }

    // No external write plans are accepted: this method is private and only
    // receives a plan derived from the current pair under the exclusive borrow.
    fn commit(
        &mut self,
        old: [Slot; 2],
        plan: Plan,
        bytes: &[u8],
    ) -> Result<Catalog, Error<B::Error>> {
        if self.disk.geometry() != self.geometry {
            return Err(Error::Changed);
        }
        if let Some(file) = plan.data {
            file.verify(bytes)?;
            for (i, chunk) in bytes.chunks(SLOT_SIZE).enumerate() {
                let mut sector = [0; SLOT_SIZE];
                sector[..chunk.len()].copy_from_slice(chunk);
                self.disk
                    .write_sector(file.start() + i as u32, &sector)
                    .map_err(Error::Io)?;
            }
            self.disk.flush().map_err(Error::Io)?;
            // Compare complete zero-padded sectors, not just an in-memory CRC.
            for (i, chunk) in bytes.chunks(SLOT_SIZE).enumerate() {
                let got = self.read(file.start() + i as u32)?;
                if got[..chunk.len()] != *chunk || got[chunk.len()..].iter().any(|&v| v != 0) {
                    return Err(Error::DataMismatch);
                }
            }
        } else if !bytes.is_empty() {
            return Err(Error::DataMismatch);
        }
        self.publish(old, plan)
    }

    fn publish(&mut self, old: [Slot; 2], plan: Plan) -> Result<Catalog, Error<B::Error>> {
        if self.slots()? != old {
            return Err(Error::Changed);
        }
        let mut expected = old;
        expected[plan.index] = plan.metadata;
        let expected_catalog = catalog::open(self.geometry, &expected)?;
        // Once attempted, even an I/O error could mean a partial or complete
        // publication. Never report that the previous revision is guaranteed.
        self.disk
            .write_sector(plan.index as u32, &plan.metadata)
            .map_err(|_| Error::Uncertain)?;
        self.disk.flush().map_err(|_| Error::Uncertain)?;
        let actual = self.slots().map_err(|_| Error::Uncertain)?;
        if actual != expected || catalog::open(self.geometry, &actual) != Ok(expected_catalog) {
            return Err(Error::Uncertain);
        }
        Ok(expected_catalog)
    }

    /// Read only an extant identity in the current catalog. Return no
    /// unverified contents; scrub the destination on every failure.
    pub fn read_file(&mut self, id: u32, output: &mut [u8]) -> Result<(), Error<B::Error>> {
        let result = self.read_file_inner(id, output);
        if result.is_err() {
            output.fill(0);
        }
        result
    }

    fn read_file_inner(&mut self, id: u32, output: &mut [u8]) -> Result<(), Error<B::Error>> {
        let file = *self.catalog()?.find(id).ok_or(catalog::Error::NotFound)?;
        if output.len() != file.len() as usize {
            return Err(Error::BufferLength);
        }
        for (i, chunk) in output.chunks_mut(SLOT_SIZE).enumerate() {
            let sector = self.read(file.start() + i as u32)?;
            let len = chunk.len();
            if sector[len..].iter().any(|&b| b != 0) {
                return Err(Error::DataMismatch);
            }
            chunk.copy_from_slice(&sector[..len]);
        }
        file.verify(output)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const G: u32 = 16;
    #[derive(Clone)]
    struct Mock {
        disk: [Slot; G as usize],
        geometry: Geometry,
        calls: usize,
        fail: Option<usize>,
        corrupt: Option<u32>,
        writes: [u32; 16],
        count: usize,
    }
    impl Mock {
        fn new() -> Self {
            Self {
                disk: [[0; SLOT_SIZE]; G as usize],
                geometry: Geometry::new([2; 16], G).unwrap(),
                calls: 0,
                fail: None,
                corrupt: None,
                writes: [0; 16],
                count: 0,
            }
        }
        fn step(&mut self) -> Result<(), ()> {
            self.calls += 1;
            if self.fail == Some(self.calls) {
                Err(())
            } else {
                Ok(())
            }
        }
    }
    impl BlockDevice for Mock {
        type Error = ();
        fn geometry(&self) -> Geometry {
            self.geometry
        }
        fn read_sector(&mut self, index: u32) -> Result<Slot, ()> {
            self.step()?;
            let mut b = self.disk[index as usize];
            if self.corrupt == Some(index) {
                b[0] ^= 1;
            }
            Ok(b)
        }
        fn write_sector(&mut self, index: u32, bytes: &Slot) -> Result<(), ()> {
            self.step()?;
            self.writes[self.count] = index;
            self.count += 1;
            self.disk[index as usize] = *bytes;
            Ok(())
        }
        fn flush(&mut self) -> Result<(), ()> {
            self.step()
        }
    }

    #[test]
    fn usage_reads_metadata_only_and_refuses_stale_or_failed_reads() {
        let mut d = Mock::new();
        let mut v = Volume::new(&mut d);
        let empty = v.format_blank().unwrap();
        let loaded = v.put(None, "A", &[1; 513]).unwrap();
        let baseline = d.disk;
        let writes = d.count;
        d.calls = 0;
        let usage = Volume::new(&mut d).usage(loaded).unwrap();
        assert_eq!(
            (usage.files, usage.live_sectors, usage.valid_slots),
            (1, 2, 2)
        );
        assert_eq!(d.calls, 4);
        for failed in 1..=4 {
            d.calls = 0;
            d.fail = Some(failed);
            assert_eq!(Volume::new(&mut d).usage(loaded), Err(Error::Io(())));
        }
        d.fail = None;
        assert_eq!(Volume::new(&mut d).usage(empty), Err(Error::Changed));
        assert_eq!(d.disk, baseline);
        assert_eq!(d.count, writes);
        // Current is intact, but the older metadata checksum is damaged.
        d.disk[0][44] ^= 1;
        let damaged = d.disk;
        let usage = Volume::new(&mut d).usage(loaded).unwrap();
        assert_eq!(usage.valid_slots, 1);
        assert_eq!(
            usage.metadata_slots,
            [
                catalog::MetadataSlot::Invalid,
                catalog::MetadataSlot::Valid(2)
            ]
        );
        assert_eq!(usage.selected_slot, 1);
        assert_eq!(usage.live_sectors, 2);
        assert!(usage.recovery_read_only);
        assert_eq!(
            (usage.free_sectors, usage.previous_only, usage.largest_run),
            (0, 0, 0)
        );
        assert_eq!(d.disk, damaged);
        assert_eq!(d.count, writes);
    }

    #[test]
    fn file_check_distinguishes_damage_skips_and_io_failure_without_mutation() {
        let mut d = Mock::new();
        let mut v = Volume::new(&mut d);
        v.format_blank().unwrap();
        v.put(None, "A", b"ALPHA").unwrap();
        v.put(None, "B", &[3; 513]).unwrap();
        let c = v.put(None, "EMPTY", &[]).unwrap();
        let usage = v.usage(c).unwrap();
        let expected = d.disk;
        let writes = d.count;
        assert_eq!(
            Volume::new(&mut d).check_files(c, usage, 512).unwrap(),
            FileCheck {
                checked_ok: 2,
                damaged: 0,
                skipped: 1
            }
        );
        d.disk[c.find(1).unwrap().start() as usize][0] ^= 1;
        d.disk[c.find(2).unwrap().start() as usize + 1][511] = 1;
        let damaged = d.disk;
        assert_eq!(
            Volume::new(&mut d).check_files(c, usage, 65536).unwrap(),
            FileCheck {
                checked_ok: 1,
                damaged: 2,
                skipped: 0
            }
        );
        d.calls = 0;
        d.fail = Some(3);
        assert_eq!(
            Volume::new(&mut d).check_files(c, usage, 65536),
            Err(Error::Io(()))
        );
        d.fail = None;
        assert_eq!(d.disk, damaged);
        d.disk = expected;
        // Even a changed alternate with the same selected generation is stale.
        d.disk[0][44] ^= 1;
        let changed = d.disk;
        assert_eq!(
            Volume::new(&mut d).check_files(c, usage, 65536),
            Err(Error::Changed)
        );
        assert_eq!(d.disk, changed);
        assert_eq!(d.count, writes);
    }

    #[test]
    fn degraded_snapshot_reads_but_all_mutations_refuse_without_writes() {
        let mut initial = Mock::new();
        let mut v = Volume::new(&mut initial);
        v.format_blank().unwrap();
        v.put(None, "A", b"ALPHA").unwrap();
        v.put(None, "B", b"BETA").unwrap();
        // Both fallback situations and an erased alternate after genesis.
        for (slot, blank) in [(0, false), (1, false), (1, true)] {
            let mut d = initial.clone();
            if blank {
                d.disk[slot] = [0; SLOT_SIZE];
            } else {
                d.disk[slot][44] ^= 1;
            }
            let before = d.disk;
            let writes = d.count;
            let mut v = Volume::new(&mut d);
            let catalog = v.catalog().unwrap();
            let usage = v.usage(catalog).unwrap();
            assert!(usage.recovery_read_only);
            assert_eq!(usage.selected_slot, 1 - slot);
            assert_eq!(
                usage.metadata_slots[slot],
                if blank {
                    catalog::MetadataSlot::Blank
                } else {
                    catalog::MetadataSlot::Invalid
                }
            );
            assert_eq!(
                usage.metadata_slots[1 - slot],
                catalog::MetadataSlot::Valid(catalog.generation())
            );
            let mut out = [0; 5];
            v.read_file(1, &mut out).unwrap();
            assert_eq!(&out, b"ALPHA");
            v.verify_file(catalog, 1).unwrap();
            let refused = Err(Error::Catalog(catalog::Error::RecoveryRequired));
            assert_eq!(v.put(None, "C", b"C"), refused);
            assert_eq!(v.put(Some(1), "A", b"X"), refused);
            assert_eq!(v.rename(1, "X"), refused);
            assert_eq!(v.remove(1), refused);
            assert_eq!(v.duplicate(catalog, 1, "COPY"), refused);
            assert_eq!(d.disk, before);
            assert_eq!(d.count, writes);
        }
    }

    #[test]
    fn full_blank_scan_and_no_writes_on_foreign_data() {
        let mut d = Mock::new();
        d.disk[15][511] = 7;
        assert_eq!(Volume::new(&mut d).format_blank(), Err(Error::Nonblank));
        assert_eq!(d.count, 0);
        assert_eq!(d.disk[15][511], 7);
        d.disk[15][511] = 0;
        assert_eq!(Volume::new(&mut d).format_blank().unwrap().generation(), 1);
        assert_eq!(&d.writes[..d.count], &[0]);
        assert_eq!(
            Volume::new(&mut d).format_blank(),
            Err(Error::Catalog(catalog::Error::AlreadyFormatted))
        );
    }
    #[test]
    fn multi_sector_write_then_metadata_and_fresh_read() {
        let mut d = Mock::new();
        let data = [17; 1041];
        let mut v = Volume::new(&mut d);
        v.format_blank().unwrap();
        let c = v.put(None, "File", &data).unwrap();
        assert_eq!(c.find(1).unwrap().start(), 2);
        assert_eq!(&d.writes[..d.count], &[0, 2, 3, 4, 1]);
        assert!(d.disk[4][17..].iter().all(|&b| b == 0));
        let mut v = Volume::new(&mut d);
        let mut output = [0; 1041];
        v.read_file(1, &mut output).unwrap();
        assert_eq!(output, data);
        v.rename(1, "Renamed").unwrap();
        v.read_file(1, &mut output).unwrap();
        assert_eq!(output, data);
        v.remove(1).unwrap();
        assert_eq!(
            v.read_file(1, &mut output),
            Err(Error::Catalog(catalog::Error::NotFound))
        );
        assert_eq!(output, [0; 1041]);
    }
    #[test]
    fn exact_file_verification_rejects_stale_payload_and_padding_without_writes() {
        let mut d = Mock::new();
        let mut v = Volume::new(&mut d);
        v.format_blank().unwrap();
        let before = v.put(None, "File", &[3; 513]).unwrap();
        let c = v.put(None, "Empty", &[]).unwrap();
        assert_eq!(v.verify_file(before, 1), Err(Error::Changed));
        assert_eq!(v.verify_file(c, 1), Ok(()));
        assert_eq!(v.verify_file(c, 2), Ok(()));
        assert_eq!(
            v.verify_file(c, 99),
            Err(Error::Catalog(catalog::Error::NotFound))
        );
        let writes = d.count;
        let file = *c.find(1).unwrap();
        d.disk[file.start() as usize][0] ^= 1;
        assert_eq!(
            Volume::new(&mut d).verify_file(c, 1),
            Err(Error::Catalog(catalog::Error::BadData))
        );
        d.disk[file.start() as usize][0] ^= 1;
        d.disk[file.start() as usize + 1][1] = 9;
        let damaged = d.disk;
        assert_eq!(
            Volume::new(&mut d).verify_file(c, 1),
            Err(Error::DataMismatch)
        );
        assert_eq!(Volume::new(&mut d).verify_file(c, 2), Ok(()));
        assert_eq!(d.count, writes);
        assert_eq!(d.disk, damaged);
    }

    #[test]
    fn fault_at_each_io_boundary_never_publishes_unverified_data() {
        let mut initial = Mock::new();
        let old = [3; 700];
        let new = [9; 1300];
        let mut v = Volume::new(&mut initial);
        v.format_blank().unwrap();
        v.put(None, "File", &old).unwrap();
        let mut complete = initial.clone();
        complete.calls = 0;
        complete.count = 0;
        Volume::new(&mut complete)
            .put(Some(1), "File", &new)
            .unwrap();
        let calls = complete.calls;
        for i in 1..=calls {
            let mut d = initial.clone();
            d.calls = 0;
            d.count = 0;
            d.fail = Some(i);
            let r = Volume::new(&mut d).put(Some(1), "File", &new);
            assert!(r.is_err());
            d.fail = None;
            let mut v = Volume::new(&mut d);
            let c = v.catalog().unwrap();
            if c.generation() == 2 {
                let mut out = [0; 700];
                v.read_file(1, &mut out).unwrap();
                assert_eq!(out, old);
            } else {
                assert_eq!(r, Err(Error::Uncertain));
                let mut out = [0; 1300];
                v.read_file(1, &mut out).unwrap();
                assert_eq!(out, new);
            }
        }
    }
    #[test]
    fn streaming_duplicate_preserves_source_and_verifies_every_boundary() {
        let mut initial = Mock::new();
        let data = [0x97; 1041];
        let mut v = Volume::new(&mut initial);
        v.format_blank().unwrap();
        let before = v.put(None, "Source", &data).unwrap();
        let mut complete = initial.clone();
        complete.calls = 0;
        complete.count = 0;
        let after = Volume::new(&mut complete)
            .duplicate(before, 1, "Copy")
            .unwrap();
        assert_eq!(after.find(1), before.find(1));
        assert_eq!(after.find(2).unwrap().start(), 5);
        assert_eq!(&complete.writes[..complete.count], &[5, 6, 7, 0]);
        let calls = complete.calls;
        for i in 1..=calls {
            let mut d = initial.clone();
            d.calls = 0;
            d.count = 0;
            d.fail = Some(i);
            let result = Volume::new(&mut d).duplicate(before, 1, "Copy");
            assert!(result.is_err(), "fault {i}");
            d.fail = None;
            let mut volume = Volume::new(&mut d);
            let catalog = volume.catalog().unwrap();
            let mut out = [0; 1041];
            volume.read_file(1, &mut out).unwrap();
            assert_eq!(out, data);
            if catalog.generation() == after.generation() {
                assert_eq!(result, Err(Error::Uncertain));
                assert_eq!(catalog, after);
                volume.read_file(2, &mut out).unwrap();
                assert_eq!(out, data);
            } else {
                assert_eq!(catalog, before);
            }
        }
        for (lba, offset) in [(2, 0), (4, 511)] {
            let mut bad = initial.clone();
            bad.count = 0;
            bad.disk[lba][offset] ^= 1;
            assert!(Volume::new(&mut bad).duplicate(before, 1, "Copy").is_err());
            assert_eq!(bad.count, 0);
        }
        let mut bad = initial.clone();
        bad.count = 0;
        bad.corrupt = Some(5);
        assert_eq!(
            Volume::new(&mut bad).duplicate(before, 1, "Copy"),
            Err(Error::DataMismatch)
        );
        assert_eq!(&bad.writes[..bad.count], &[5, 6, 7]);
        bad.corrupt = None;
        assert_eq!(Volume::new(&mut bad).catalog().unwrap(), before);

        let mut v = Volume::new(&mut complete);
        let mut out = [0; 1041];
        v.read_file(2, &mut out).unwrap();
        assert_eq!(out, data);
        assert_eq!(v.duplicate(before, 1, "Stale"), Err(Error::Changed));
        assert_eq!(
            v.duplicate(after, 1, "Copy"),
            Err(Error::Catalog(catalog::Error::DuplicateName))
        );
    }

    #[test]
    fn duplicate_empty_and_no_space_do_not_alias_or_overwrite() {
        let mut disk = Mock::new();
        let mut volume = Volume::new(&mut disk);
        volume.format_blank().unwrap();
        let before = volume.put(None, "Empty", &[]).unwrap();
        let after = volume.duplicate(before, 1, "Empty copy").unwrap();
        assert_eq!(after.find(1), before.find(1));
        assert!(after.find(2).unwrap().is_empty());
        volume.read_file(2, &mut []).unwrap();
        let before = volume.put(None, "Large", &[0x72; 8 * SLOT_SIZE]).unwrap();
        assert_eq!(
            volume.duplicate(before, 3, "Copy large"),
            Err(Error::Catalog(catalog::Error::NoSpace))
        );
        assert_eq!(volume.catalog().unwrap(), before);
    }

    #[test]
    fn corrupt_readback_blocks_publication_and_corrupt_reads_are_scrubbed() {
        let mut d = Mock::new();
        Volume::new(&mut d).format_blank().unwrap();
        d.corrupt = Some(2);
        assert_eq!(
            Volume::new(&mut d).put(None, "File", b"abc"),
            Err(Error::DataMismatch)
        );
        assert_eq!(d.count, 2);
        assert_eq!(d.writes[1], 2);
        d.corrupt = None;
        assert_eq!(Volume::new(&mut d).catalog().unwrap().generation(), 1);
        Volume::new(&mut d).put(None, "File", b"abc").unwrap();
        d.disk[2][0] ^= 1;
        let mut out = [0xff; 3];
        assert_eq!(
            Volume::new(&mut d).read_file(1, &mut out),
            Err(Error::Catalog(catalog::Error::BadData))
        );
        assert_eq!(out, [0; 3]);
    }
}
