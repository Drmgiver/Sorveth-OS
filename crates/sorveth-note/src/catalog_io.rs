//! Serialized transaction executor for the experimental extent catalog.
//! A privileged caller must prove the exact device's identity and exclusive
//! ownership before implementing this trait. No app or raw disk capabilities.
use crate::{
    catalog::{self, Catalog, Geometry, Plan},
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
