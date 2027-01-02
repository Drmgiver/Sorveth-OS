//! Privileged, session-local file authority for the experimental catalog.
//! The supervisor selects the session and issues grants. No userspace ABI,
//! raw sector access, cross-task handle transfer or global disk authority.
use core::sync::atomic::{AtomicU64, Ordering};
use sorveth_cap::{CapabilitySpace, Handle, ObjectId, ObjectKind, Rights};
use sorveth_note::{
    catalog::{Catalog, File},
    catalog_io::{self, BlockDevice, Volume},
};

const MAX_GRANTS: usize = 16;
static NEXT_SESSION: AtomicU64 = AtomicU64::new(1);
const FILE_RIGHTS: Rights = Rights::READ.union(Rights::WRITE).union(Rights::MANAGE);
// Bounded first broker request; the on-disk catalog itself supports larger
// files. No truncation or partial updates at this service boundary.
pub(crate) const MAX_REQUEST: usize = 64 * 1024;

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Error<E> {
    Authority,
    Missing,
    Stale,
    TooLarge,
    RecoveryRequired,
    Storage(catalog_io::Error<E>),
}
impl<E> From<catalog_io::Error<E>> for Error<E> {
    fn from(error: catalog_io::Error<E>) -> Self {
        Self::Storage(error)
    }
}

/// Kernel-held witness, never decoded from caller-supplied disk metadata.
/// Any catalog mutation invalidates it, even one concerning another file.
/// Conservative first revision model avoids overwriting a stale selection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Snapshot {
    session: u64,
    grant: Handle,
    generation: u64,
    file: File,
}
impl Snapshot {
    pub(crate) fn id(self) -> u32 {
        self.file.id()
    }
    pub(crate) fn name(&self) -> &str {
        self.file.name()
    }
    pub(crate) fn len(self) -> u32 {
        self.file.len()
    }
    #[cfg(feature = "qemu-catalog-note-client")]
    pub(crate) fn same_grant(self, other: Self) -> bool {
        self.session == other.session && self.grant == other.grant && self.id() == other.id()
    }
}

/// One kernel-selected session on one exclusively borrowed authorized
/// volume. Numeric handles are local to this table and not credentials
/// outside it. Only privileged control-plane code may provision or grant.
pub(crate) struct Service<'a, B: BlockDevice> {
    volume: Volume<'a, B>,
    caps: CapabilitySpace<MAX_GRANTS>,
    session: u64,
    uncertain: bool,
    observed: Option<Catalog>,
}

impl<'a, B: BlockDevice> Service<'a, B> {
    pub(crate) fn new(volume: Volume<'a, B>) -> Result<Self, Error<B::Error>> {
        // A witness from an earlier table must never be accepted just because
        // the first numeric handle was allocated again. Epochs are in-memory,
        // never persisted or exposed as an app ABI.
        let session = NEXT_SESSION
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .map_err(|_| Error::Authority)?;
        Ok(Self {
            volume,
            caps: CapabilitySpace::new(),
            session,
            uncertain: false,
            observed: None,
        })
    }

    fn ready(&self) -> Result<(), Error<B::Error>> {
        if self.uncertain {
            Err(Error::RecoveryRequired)
        } else {
            Ok(())
        }
    }

    fn observed_catalog(&mut self) -> Result<Catalog, Error<B::Error>> {
        self.ready()?;
        let catalog = self.volume.catalog()?;
        if self.observed.is_some_and(|last| catalog != last) {
            // This exclusive service did not publish the change. An older
            // fallback must not resurrect an identity or authorize old data.
            self.uncertain = true;
            return Err(Error::RecoveryRequired);
        }
        self.observed = Some(catalog);
        Ok(catalog)
    }

    fn mutation(
        &mut self,
        result: Result<Catalog, catalog_io::Error<B::Error>>,
    ) -> Result<Catalog, Error<B::Error>> {
        if matches!(result, Err(catalog_io::Error::Uncertain)) {
            // Do not retry against an old witness after a possible commit.
            // Drop the service, rebind/reopen and request new grants instead.
            self.uncertain = true;
        }
        let catalog = result?;
        self.observed = Some(catalog);
        Ok(catalog)
    }

    /// Supervisor-only inventory, not an enumeration call for an app.
    pub(crate) fn inventory(&mut self) -> Result<Catalog, Error<B::Error>> {
        self.observed_catalog()
    }

    /// Trusted volume accounting; never exposes an extent or grant to apps.
    #[cfg(feature = "qemu-catalog-space")]
    pub(crate) fn usage(&mut self) -> Result<sorveth_note::catalog::Usage, Error<B::Error>> {
        let expected = self.observed_catalog()?;
        let usage = self.volume.usage(expected)?;
        if self.observed_catalog()? != expected {
            return Err(Error::Stale);
        }
        Ok(usage)
    }

    /// Explicit trusted health scan; no app-facing capability or payload export.
    #[cfg(feature = "qemu-catalog-space")]
    pub(crate) fn check_files(
        &mut self,
        expected: Catalog,
        usage: sorveth_note::catalog::Usage,
    ) -> Result<catalog_io::FileCheck, Error<B::Error>> {
        if self.observed_catalog()? != expected {
            return Err(Error::Stale);
        }
        let result = self.volume.check_files(expected, usage, MAX_REQUEST);
        if self.observed_catalog()? != expected {
            return Err(Error::Stale);
        }
        result.map_err(Into::into)
    }

    /// Supervisor explicitly creates a file. No automatic grant or format.
    pub(crate) fn provision(&mut self, name: &str, bytes: &[u8]) -> Result<u32, Error<B::Error>> {
        self.ready()?;
        Self::bounded(bytes.len())?;
        self.observed_catalog()?;
        let result = self.volume.put(None, name, bytes);
        let catalog = self.mutation(result)?;
        let id = catalog
            .files()
            .find(|file| file.name() == name)
            .map(|file| file.id());
        id.ok_or(Error::Missing)
    }

    /// Supervisor grants only a current file and the specified least rights.
    pub(crate) fn grant(&mut self, id: u32, rights: Rights) -> Result<Handle, Error<B::Error>> {
        if rights.is_empty() || !FILE_RIGHTS.contains(rights) || !rights.contains(Rights::READ) {
            return Err(Error::Authority);
        }
        if self.observed_catalog()?.find(id).is_none() {
            return Err(Error::Missing);
        }
        self.caps
            .grant_root(ObjectId(id.into()), ObjectKind::Resource, rights)
            .map_err(|_| Error::Authority)
    }

    pub(crate) fn revoke(&mut self, handle: Handle) -> Result<(), Error<B::Error>> {
        self.caps.revoke(handle).map_err(|_| Error::Authority)
    }

    #[cfg(feature = "qemu-catalog-note-client")]
    pub(crate) fn inspect_bound(
        &mut self,
        expected: Snapshot,
    ) -> Result<Snapshot, Error<B::Error>> {
        // Reload may accept a newer revision, but never another service or
        // another grant. Check the identity before touching either medium.
        if expected.session != self.session
            || self.identity(expected.grant, Rights::READ)? != expected.id()
        {
            return Err(Error::Authority);
        }
        self.inspect(expected.grant)
    }

    #[cfg(feature = "qemu-catalog-note-client")]
    pub(crate) fn revoke_snapshot(&mut self, expected: Snapshot) -> Result<(), Error<B::Error>> {
        // The owner can close the bound session even during recovery; do not
        // resolve a possibly recycled numeric handle in another service.
        if expected.session != self.session
            || self.identity(expected.grant, Rights::READ)? != expected.id()
        {
            return Err(Error::Authority);
        }
        self.revoke(expected.grant)
    }

    fn identity(&self, handle: Handle, rights: Rights) -> Result<u32, Error<B::Error>> {
        let cap = self
            .caps
            .authorize(handle, rights)
            .map_err(|_| Error::Authority)?;
        if cap.kind != ObjectKind::Resource {
            return Err(Error::Authority);
        }
        u32::try_from(cap.object.0).map_err(|_| Error::Authority)
    }

    fn snapshot(&mut self, handle: Handle, rights: Rights) -> Result<Snapshot, Error<B::Error>> {
        // Denied requests never even inspect the disk.
        let id = self.identity(handle, rights)?;
        let catalog = self.observed_catalog()?;
        let file = *catalog.find(id).ok_or(Error::Missing)?;
        Ok(Snapshot {
            session: self.session,
            grant: handle,
            generation: catalog.generation(),
            file,
        })
    }

    pub(crate) fn inspect(&mut self, handle: Handle) -> Result<Snapshot, Error<B::Error>> {
        self.snapshot(handle, Rights::READ)
    }

    fn current(
        &mut self,
        handle: Handle,
        expected: Snapshot,
        required: Rights,
    ) -> Result<Snapshot, Error<B::Error>> {
        self.identity(handle, required)?;
        if expected.session != self.session || expected.grant != handle {
            return Err(Error::Authority);
        }
        let current = self.snapshot(handle, required)?;
        if current != expected {
            return Err(Error::Stale);
        }
        Ok(current)
    }

    fn bounded(length: usize) -> Result<(), Error<B::Error>> {
        if length > MAX_REQUEST {
            Err(Error::TooLarge)
        } else {
            Ok(())
        }
    }

    /// A request cannot choose another file identity, volume or raw sector.
    /// No stale, denied or corrupted read may leak a partially filled buffer.
    pub(crate) fn read(
        &mut self,
        handle: Handle,
        expected: Snapshot,
        output: &mut [u8],
    ) -> Result<(), Error<B::Error>> {
        let result = (|| {
            let current = self.current(handle, expected, Rights::READ)?;
            Self::bounded(output.len())?;
            self.volume.read_file(current.id(), output)?;
            Ok(())
        })();
        if result.is_err() {
            output.fill(0);
        }
        result
    }

    /// Read-only bounded integrity check under the exact file grant.
    /// No data buffer or file extent crosses the service boundary.
    #[cfg(feature = "qemu-catalog-space")]
    pub(crate) fn verify(
        &mut self,
        handle: Handle,
        expected: Snapshot,
    ) -> Result<(), Error<B::Error>> {
        let current = self.current(handle, expected, Rights::READ)?;
        Self::bounded(current.len() as usize)?;
        let baseline = self.observed.ok_or(Error::Missing)?;
        let result = self.volume.verify_file(baseline, current.id());
        // Reconcile any externally changed catalog before returning success.
        self.observed_catalog()?;
        result.map_err(Into::into)
    }

    pub(crate) fn replace(
        &mut self,
        handle: Handle,
        expected: Snapshot,
        bytes: &[u8],
    ) -> Result<Snapshot, Error<B::Error>> {
        let current = self.current(handle, expected, Rights::READ | Rights::WRITE)?;
        Self::bounded(bytes.len())?;
        let result = self.volume.put(Some(current.id()), current.name(), bytes);
        let catalog = self.mutation(result)?;
        self.published(handle, current.id(), catalog)
    }

    /// Trusted copy-to-new-file with no destination grant and no bytes
    /// entering an application mailbox. READ alone cannot provision files.
    #[cfg(feature = "qemu-catalog-space")]
    pub(crate) fn duplicate(
        &mut self,
        handle: Handle,
        expected: Snapshot,
        name: &str,
    ) -> Result<u32, Error<B::Error>> {
        let source = self.current(handle, expected, Rights::READ | Rights::MANAGE)?;
        Self::bounded(source.len() as usize)?;
        let baseline = self.observed.ok_or(Error::Missing)?;
        let result = self.volume.duplicate(baseline, source.id(), name);
        let catalog = self.mutation(result)?;
        let new = catalog
            .files()
            .find(|file| file.name() == name)
            .ok_or(Error::Missing)?;
        if new.id() == source.id()
            || new.len() != source.len()
            || catalog.find(source.id()) != baseline.find(source.id())
        {
            crate::halt_forever();
        }
        Ok(new.id())
    }

    pub(crate) fn rename(
        &mut self,
        handle: Handle,
        expected: Snapshot,
        name: &str,
    ) -> Result<Snapshot, Error<B::Error>> {
        // Content WRITE is deliberately insufficient for metadata changes.
        let current = self.current(handle, expected, Rights::READ | Rights::MANAGE)?;
        if name == current.name() {
            return Ok(current);
        }
        let result = self.volume.rename(current.id(), name);
        let catalog = self.mutation(result)?;
        self.published(handle, current.id(), catalog)
    }

    pub(crate) fn remove(
        &mut self,
        handle: Handle,
        expected: Snapshot,
    ) -> Result<(), Error<B::Error>> {
        let current = self.current(handle, expected, Rights::READ | Rights::MANAGE)?;
        let result = self.volume.remove(current.id());
        self.mutation(result)?;
        // Other grants for this removed id can no longer resolve: catalog
        // identities are never reused. Revoke this specific grant too.
        self.revoke(handle)
    }

    fn published(
        &self,
        grant: Handle,
        id: u32,
        catalog: Catalog,
    ) -> Result<Snapshot, Error<B::Error>> {
        let file = *catalog.find(id).ok_or(Error::Missing)?;
        Ok(Snapshot {
            session: self.session,
            grant,
            generation: catalog.generation(),
            file,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::Cell;
    use sorveth_note::{catalog::Geometry, Slot, SLOT_SIZE};
    #[derive(Default)]
    struct IoProbe {
        reads: Cell<usize>,
        writes: Cell<usize>,
        fail: Cell<Option<u32>>,
        fail_publish: Cell<bool>,
        corrupt_read: Cell<Option<u32>>,
    }
    struct Disk<'a> {
        sectors: [Slot; 32],
        probe: &'a IoProbe,
    }
    impl<'a> Disk<'a> {
        fn new(probe: &'a IoProbe) -> Self {
            Self {
                sectors: [[0; SLOT_SIZE]; 32],
                probe,
            }
        }
    }
    impl BlockDevice for Disk<'_> {
        type Error = ();
        fn geometry(&self) -> Geometry {
            Geometry::new([3; 16], 32).unwrap()
        }
        fn read_sector(&mut self, index: u32) -> Result<Slot, ()> {
            self.probe.reads.set(self.probe.reads.get() + 1);
            if self.probe.fail.get() == Some(index) {
                return Err(());
            }
            let mut sector = self.sectors[index as usize];
            if self.probe.corrupt_read.get() == Some(index) {
                sector[44] ^= 1;
            }
            Ok(sector)
        }
        fn write_sector(&mut self, index: u32, bytes: &Slot) -> Result<(), ()> {
            self.probe.writes.set(self.probe.writes.get() + 1);
            self.sectors[index as usize] = *bytes;
            if index < 2 && self.probe.fail_publish.get() {
                return Err(());
            }
            Ok(())
        }
        fn flush(&mut self) -> Result<(), ()> {
            Ok(())
        }
    }
    fn setup(disk: &mut Disk<'_>) {
        let mut v = Volume::new(disk);
        v.format_blank().unwrap();
        v.put(None, "First", &[1; 600]).unwrap();
        v.put(None, "Second", &[2; 600]).unwrap();
    }

    #[test]
    fn read_only_scope_cross_grant_and_revocation_denied_without_io() {
        let probe = IoProbe::default();
        let mut disk = Disk::new(&probe);
        setup(&mut disk);
        let baseline = disk.sectors;
        let mut s = Service::new(Volume::new(&mut disk)).unwrap();
        assert_eq!(s.grant(1, Rights::EXECUTE), Err(Error::Authority));
        assert_eq!(s.grant(1, Rights::WRITE), Err(Error::Authority));
        assert_eq!(s.grant(99, Rights::READ), Err(Error::Missing));
        let a = s.grant(1, Rights::READ | Rights::WRITE).unwrap();
        let b = s.grant(2, Rights::READ).unwrap();
        let a0 = s.inspect(a).unwrap();
        let b0 = s.inspect(b).unwrap();
        let mut bytes = [9; 600];
        s.read(b, b0, &mut bytes).unwrap();
        assert_eq!(bytes, [2; 600]);
        let before = (probe.reads.get(), probe.writes.get());
        assert_eq!(s.replace(b, b0, &[3; 600]), Err(Error::Authority));
        assert_eq!(s.rename(b, b0, "No"), Err(Error::Authority));
        assert_eq!(s.rename(a, a0, "No"), Err(Error::Authority));
        assert_eq!(s.remove(a, a0), Err(Error::Authority));
        assert_eq!(s.read(a, b0, &mut bytes), Err(Error::Authority));
        assert_eq!(bytes, [0; 600]);
        assert_eq!((probe.reads.get(), probe.writes.get()), before);
        s.revoke(a).unwrap();
        let next = s.grant(1, Rights::READ).unwrap();
        assert_ne!(next, a);
        assert_eq!(s.read(a, a0, &mut bytes), Err(Error::Authority));
        assert_eq!(s.inspect(Handle::from_raw(0)), Err(Error::Authority));
        let next0 = s.inspect(next).unwrap();
        assert_eq!(s.read(next, a0, &mut bytes), Err(Error::Authority));
        s.read(next, next0, &mut bytes).unwrap();
        assert_eq!(bytes, [1; 600]);
        drop(s);
        assert_eq!(disk.sectors, baseline);
    }

    #[cfg(feature = "qemu-catalog-space")]
    #[test]
    fn verify_is_read_only_exact_scoped_and_distinguishes_corruption() {
        let probe = IoProbe::default();
        let mut disk = Disk::new(&probe);
        setup(&mut disk);
        let baseline = disk.sectors;
        let mut s = Service::new(Volume::new(&mut disk)).unwrap();
        let a = s.grant(1, Rights::READ).unwrap();
        let b = s.grant(2, Rights::READ).unwrap();
        let a0 = s.inspect(a).unwrap();
        let b0 = s.inspect(b).unwrap();
        let file = *s.inventory().unwrap().find(1).unwrap();
        let before = (probe.reads.get(), probe.writes.get());
        assert_eq!(s.verify(a, b0), Err(Error::Authority));
        assert_eq!((probe.reads.get(), probe.writes.get()), before);
        assert_eq!(s.verify(a, a0), Ok(()));
        probe.corrupt_read.set(Some(file.start()));
        assert_eq!(
            s.verify(a, a0),
            Err(Error::Storage(catalog_io::Error::Catalog(
                sorveth_note::catalog::Error::BadData
            )))
        );
        assert_eq!(s.verify(b, b0), Ok(()));
        probe.corrupt_read.set(None);
        probe.fail.set(Some(file.start()));
        assert_eq!(
            s.verify(a, a0),
            Err(Error::Storage(catalog_io::Error::Io(())))
        );
        probe.fail.set(None);
        s.revoke(a).unwrap();
        let reads = probe.reads.get();
        assert_eq!(s.verify(a, a0), Err(Error::Authority));
        assert_eq!(probe.reads.get(), reads);
        assert_eq!(probe.writes.get(), before.1);
        drop(s);
        assert_eq!(disk.sectors, baseline);
    }

    #[test]
    fn metadata_grant_cannot_replace_and_same_name_is_noop() {
        let probe = IoProbe::default();
        let mut disk = Disk::new(&probe);
        setup(&mut disk);
        let mut s = Service::new(Volume::new(&mut disk)).unwrap();
        let managed = s.grant(1, Rights::READ | Rights::MANAGE).unwrap();
        let snapshot = s.inspect(managed).unwrap();
        let before = (probe.reads.get(), probe.writes.get());
        assert_eq!(s.replace(managed, snapshot, b"NO"), Err(Error::Authority));
        assert_eq!((probe.reads.get(), probe.writes.get()), before);
        assert_eq!(s.rename(managed, snapshot, "First"), Ok(snapshot));
        assert_eq!(probe.writes.get(), before.1);
        let renamed = s.rename(managed, snapshot, "New name").unwrap();
        assert_eq!(renamed.id(), snapshot.id());
        assert_eq!(renamed.len(), snapshot.len());
        assert_eq!(probe.writes.get(), before.1 + 1);
        let mut bytes = [0; 600];
        s.read(managed, renamed, &mut bytes).unwrap();
        assert_eq!(bytes, [1; 600]);
        s.revoke(managed).unwrap();
        assert_eq!(s.rename(managed, renamed, "No"), Err(Error::Authority));
    }

    #[test]
    fn stale_mutations_delete_and_nonreused_identity() {
        let probe = IoProbe::default();
        let mut disk = Disk::new(&probe);
        setup(&mut disk);
        let mut s = Service::new(Volume::new(&mut disk)).unwrap();
        let a = s.grant(1, FILE_RIGHTS).unwrap();
        let other = s.grant(1, Rights::READ).unwrap();
        let b = s.grant(2, Rights::READ).unwrap();
        let a0 = s.inspect(a).unwrap();
        let b0 = s.inspect(b).unwrap();
        let changed = s.replace(a, a0, &[5; 1200]).unwrap();
        assert_eq!(changed.id(), 1);
        assert_eq!(changed.len(), 1200);
        assert_eq!(s.replace(a, a0, &[9]), Err(Error::Stale));
        assert_eq!(s.rename(a, a0, "Stale"), Err(Error::Stale));
        let mut bytes = [9; 600];
        assert_eq!(s.read(b, b0, &mut bytes), Err(Error::Stale));
        assert_eq!(bytes, [0; 600]);
        let renamed = s.rename(a, changed, "Renamed").unwrap();
        assert_eq!(renamed.name(), "Renamed");
        assert_eq!(s.remove(a, changed), Err(Error::Stale));
        s.remove(a, renamed).unwrap();
        assert_eq!(s.inspect(a), Err(Error::Authority));
        assert_eq!(s.inspect(other), Err(Error::Missing));
        assert_eq!(s.provision("First", &[7]), Ok(3));
        assert_eq!(s.inspect(other), Err(Error::Missing));
        let b1 = s.inspect(b).unwrap();
        s.read(b, b1, &mut bytes).unwrap();
        assert_eq!(bytes, [2; 600]);
    }

    #[test]
    fn denied_requests_do_not_touch_device_and_grant_capacity_is_bounded() {
        let probe = IoProbe::default();
        let mut disk = Disk::new(&probe);
        setup(&mut disk);
        let mut s = Service::new(Volume::new(&mut disk)).unwrap();
        let a = s.grant(1, Rights::READ).unwrap();
        let a0 = s.inspect(a).unwrap();
        for _ in 1..MAX_GRANTS {
            s.grant(1, Rights::READ).unwrap();
        }
        assert_eq!(s.grant(1, Rights::READ), Err(Error::Authority));
        // Fail all metadata reads; denied operations must not touch them.
        probe.fail.set(Some(0));
        let before = (probe.reads.get(), probe.writes.get());
        assert_eq!(s.replace(a, a0, &[0]), Err(Error::Authority));
        assert_eq!(s.remove(a, a0), Err(Error::Authority));
        s.revoke(a).unwrap();
        let mut output = [1; 600];
        assert_eq!(s.read(a, a0, &mut output), Err(Error::Authority));
        assert_eq!(output, [0; 600]);
        assert_eq!((probe.reads.get(), probe.writes.get()), before);
        probe.fail.set(None);
        drop(s);
        let mut s = Service::new(Volume::new(&mut disk)).unwrap();
        let a = s.grant(1, Rights::READ).unwrap();
        let a0 = s.inspect(a).unwrap();
        let mut output = [1; 599];
        assert!(matches!(s.read(a, a0, &mut output), Err(Error::Storage(_))));
        assert_eq!(output, [0; 599]);
        // First data sector was readable, second fails. Scrub all bytes.
        probe.fail.set(Some(3));
        let mut output = [1; 600];
        assert!(matches!(s.read(a, a0, &mut output), Err(Error::Storage(_))));
        assert_eq!(output, [0; 600]);
    }

    #[test]
    fn uncertain_publication_requires_reopen_and_new_witness() {
        let probe = IoProbe::default();
        let mut disk = Disk::new(&probe);
        setup(&mut disk);
        let mut service = Service::new(Volume::new(&mut disk)).unwrap();
        let handle = service.grant(1, FILE_RIGHTS).unwrap();
        let before = service.inspect(handle).unwrap();
        let too_big = [0; MAX_REQUEST + 1];
        let writes = probe.writes.get();
        assert_eq!(
            service.replace(handle, before, &too_big),
            Err(Error::TooLarge)
        );
        assert_eq!(probe.writes.get(), writes);
        // Mock commits the metadata then reports I/O failure. The previous
        // generation cannot be assumed, even if the medium now reads fine.
        probe.fail_publish.set(true);
        assert_eq!(
            service.replace(handle, before, &[7; 600]),
            Err(Error::Storage(catalog_io::Error::Uncertain))
        );
        probe.fail_publish.set(false);
        let io = (probe.reads.get(), probe.writes.get());
        assert_eq!(service.inspect(handle), Err(Error::RecoveryRequired));
        assert_eq!(
            service.replace(handle, before, &[8]),
            Err(Error::RecoveryRequired)
        );
        assert_eq!(service.provision("New", &[]), Err(Error::RecoveryRequired));
        assert_eq!(service.grant(2, Rights::READ), Err(Error::RecoveryRequired));
        let mut output = [9; 600];
        assert_eq!(
            service.read(handle, before, &mut output),
            Err(Error::RecoveryRequired)
        );
        assert_eq!(output, [0; 600]);
        assert_eq!((probe.reads.get(), probe.writes.get()), io);
        drop(service);

        let mut service = Service::new(Volume::new(&mut disk)).unwrap();
        let next = service.grant(1, FILE_RIGHTS).unwrap();
        // Handle slots can be reused; the new table's epoch cannot.
        assert_eq!(next, handle);
        assert_eq!(
            service.read(next, before, &mut output),
            Err(Error::Authority)
        );
        let recovered = service.inspect(next).unwrap();
        service.read(next, recovered, &mut output).unwrap();
        assert_eq!(output, [7; 600]);
    }

    #[cfg(feature = "qemu-catalog-space")]
    #[test]
    fn duplicate_requires_management_and_quarantines_uncertain_publish() {
        let probe = IoProbe::default();
        let mut disk = Disk::new(&probe);
        setup(&mut disk);
        let mut service = Service::new(Volume::new(&mut disk)).unwrap();
        let read = service.grant(1, Rights::READ).unwrap();
        let manager = service.grant(1, Rights::READ | Rights::MANAGE).unwrap();
        let witness = service.inspect(manager).unwrap();
        let read_witness = service.inspect(read).unwrap();
        let io = (probe.reads.get(), probe.writes.get());
        assert_eq!(
            service.duplicate(read, read_witness, "Copy"),
            Err(Error::Authority)
        );
        assert_eq!(
            service.duplicate(manager, read_witness, "Copy"),
            Err(Error::Authority)
        );
        assert_eq!((probe.reads.get(), probe.writes.get()), io);
        probe.fail_publish.set(true);
        assert_eq!(
            service.duplicate(manager, witness, "Copy"),
            Err(Error::Storage(catalog_io::Error::Uncertain))
        );
        probe.fail_publish.set(false);
        let io = (probe.reads.get(), probe.writes.get());
        assert_eq!(
            service.duplicate(manager, witness, "Retry"),
            Err(Error::RecoveryRequired)
        );
        assert_eq!(service.inventory(), Err(Error::RecoveryRequired));
        assert_eq!((probe.reads.get(), probe.writes.get()), io);
        service.revoke(read).unwrap();
        service.revoke(manager).unwrap();
        drop(service);
        let mut service = Service::new(Volume::new(&mut disk)).unwrap();
        let catalog = service.inventory().unwrap();
        assert_eq!(catalog.find(3).unwrap().name(), "Copy");
        assert_ne!(
            catalog.find(1).unwrap().start(),
            catalog.find(3).unwrap().start()
        );
        for id in [1, 3] {
            let handle = service.grant(id, Rights::READ).unwrap();
            let witness = service.inspect(handle).unwrap();
            let mut output = [0; 600];
            service.read(handle, witness, &mut output).unwrap();
            assert_eq!(output, [1; 600]);
            service.revoke(handle).unwrap();
        }
    }

    #[test]
    fn unexpected_fallback_requires_reopen_not_old_authority() {
        let probe = IoProbe::default();
        let mut disk = Disk::new(&probe);
        setup(&mut disk);
        let mut s = Service::new(Volume::new(&mut disk)).unwrap();
        let a = s.grant(1, FILE_RIGHTS).unwrap();
        let a0 = s.inspect(a).unwrap();
        // Current gen3 is sector 0; the intact gen2 is valid but older.
        probe.corrupt_read.set(Some(0));
        let writes = probe.writes.get();
        let mut output = [9; 600];
        assert_eq!(s.read(a, a0, &mut output), Err(Error::RecoveryRequired));
        assert_eq!(output, [0; 600]);
        assert_eq!(s.replace(a, a0, &[8]), Err(Error::RecoveryRequired));
        probe.corrupt_read.set(None);
        assert_eq!(s.inspect(a), Err(Error::RecoveryRequired));
        assert_eq!(probe.writes.get(), writes);
        drop(s);
        let mut s = Service::new(Volume::new(&mut disk)).unwrap();
        let a = s.grant(1, Rights::READ).unwrap();
        let recovered = s.inspect(a).unwrap();
        s.read(a, recovered, &mut output).unwrap();
        assert_eq!(output, [1; 600]);
    }
    #[cfg(feature = "qemu-catalog-note-client")]
    #[test]
    fn bound_reload_and_close_never_resolve_recycled_foreign_grant() {
        let probe_a = IoProbe::default();
        let probe_b = IoProbe::default();
        let mut disk_a = Disk::new(&probe_a);
        let mut disk_b = Disk::new(&probe_b);
        setup(&mut disk_a);
        setup(&mut disk_b);
        let mut a = Service::new(Volume::new(&mut disk_a)).unwrap();
        let mut b = Service::new(Volume::new(&mut disk_b)).unwrap();
        let ha = a.grant(1, FILE_RIGHTS).unwrap();
        let hb = b.grant(2, FILE_RIGHTS).unwrap();
        assert_eq!(ha, hb);
        let sa = a.inspect(ha).unwrap();
        let sb = b.inspect(hb).unwrap();
        let before = (probe_b.reads.get(), probe_b.writes.get());
        assert_eq!(b.inspect_bound(sa), Err(Error::Authority));
        assert_eq!(b.revoke_snapshot(sa), Err(Error::Authority));
        assert!(!sa.same_grant(sb));
        assert_eq!((probe_b.reads.get(), probe_b.writes.get()), before);
        let next = a.replace(ha, sa, &[7]).unwrap();
        assert!(next.same_grant(sa));
        assert_eq!(a.inspect_bound(sa), Ok(next)); // trusted explicit reload
        a.revoke_snapshot(sa).unwrap(); // same scope, even after mutation
        assert_eq!(a.inspect(ha), Err(Error::Authority));
        assert_eq!(b.inspect(hb), Ok(sb));
    }
}
