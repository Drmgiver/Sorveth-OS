//! Experimental, heap-free extent catalog. This is a pure planner, not a
//! filesystem driver or authority. No legacy fixture sectors are accessed.
//! The caller must bind a dedicated volume, serialize transactions, flush
//! data before publishing metadata, and verify actual readback.
use crate::{Slot, SLOT_SIZE};

const MAGIC: &[u8; 8] = b"SVCAT1\r\n";
const HEADER: usize = 48;
const ENTRY: usize = 56;
pub const MAX_FILES: usize = 8;
pub const FIRST_DATA: u32 = 2;
pub const MAX_NAME: usize = 32;
const VERSION: u16 = 1;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    InvalidGeometry,
    WrongVolume,
    Unformatted,
    AlreadyFormatted,
    Corrupt,
    RecoveryRequired,
    Conflict,
    Exhausted,
    InvalidName,
    DuplicateName,
    NotFound,
    Full,
    TooLarge,
    NoSpace,
    BadData,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Geometry {
    volume: [u8; 16],
    sectors: u32,
}

impl Geometry {
    pub fn new(volume: [u8; 16], sectors: u32) -> Result<Self, Error> {
        if volume == [0; 16] || sectors <= FIRST_DATA {
            return Err(Error::InvalidGeometry);
        }
        Ok(Self { volume, sectors })
    }
    pub fn sectors(self) -> u32 {
        self.sectors
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct File {
    id: u32,
    start: u32,
    len: u32,
    crc: u32,
    name: [u8; MAX_NAME],
}

const EMPTY: File = File {
    id: 0,
    start: 0,
    len: 0,
    crc: 0,
    name: [0; MAX_NAME],
};

impl File {
    pub fn id(self) -> u32 {
        self.id
    }
    pub fn start(self) -> u32 {
        self.start
    }
    pub fn len(self) -> u32 {
        self.len
    }
    pub fn is_empty(self) -> bool {
        self.len == 0
    }
    pub fn sectors(self) -> u32 {
        self.len / SLOT_SIZE as u32 + u32::from(self.len % SLOT_SIZE as u32 != 0)
    }
    pub fn name(&self) -> &str {
        let end = self.name.iter().position(|&b| b == 0).unwrap_or(MAX_NAME);
        // Fields are private and all constructors and decoders validate UTF-8.
        core::str::from_utf8(&self.name[..end]).unwrap()
    }
    pub(crate) fn checksum(self) -> u32 {
        self.crc
    }
    pub fn verify(self, bytes: &[u8]) -> Result<(), Error> {
        if bytes.len() == self.len as usize && crc(bytes) == self.crc {
            Ok(())
        } else {
            Err(Error::BadData)
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Catalog {
    generation: u64,
    next_id: u32,
    files: [File; MAX_FILES],
}

impl Catalog {
    pub fn generation(self) -> u64 {
        self.generation
    }
    pub fn files(&self) -> impl Iterator<Item = &File> {
        self.files.iter().filter(|f| f.id != 0)
    }
    pub fn find(&self, id: u32) -> Option<&File> {
        self.files().find(|f| f.id == id)
    }
}

#[derive(Debug, Eq, PartialEq)]
pub struct Plan {
    /// Data extent to write and flush BEFORE publishing catalog; None for
    /// empty content or metadata-only changes.
    pub data: Option<File>,
    /// Pair-local metadata sector. The current catalog is never overwritten.
    pub index: usize,
    pub metadata: Slot,
}

pub(crate) fn crc_update(mut crc: u32, bytes: &[u8]) -> u32 {
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    crc
}

fn crc(bytes: &[u8]) -> u32 {
    !crc_update(!0, bytes)
}

fn metadata_crc(slot: &Slot) -> u32 {
    let mut copy = *slot;
    copy[44..48].fill(0);
    crc(&copy)
}

fn name_bytes(name: &str) -> Result<[u8; MAX_NAME], Error> {
    if name.is_empty()
        || name.len() > MAX_NAME
        || name == "."
        || name == ".."
        || name
            .chars()
            .any(|c| c.is_control() || c == '/' || c == '\\')
    {
        return Err(Error::InvalidName);
    }
    let mut out = [0; MAX_NAME];
    out[..name.len()].copy_from_slice(name.as_bytes());
    Ok(out)
}
fn read32(s: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(s[i..i + 4].try_into().unwrap())
}
fn put32(s: &mut [u8], i: usize, v: u32) {
    s[i..i + 4].copy_from_slice(&v.to_le_bytes());
}

fn encode(g: Geometry, c: Catalog) -> Slot {
    let mut s = [0; SLOT_SIZE];
    s[..8].copy_from_slice(MAGIC);
    s[8..10].copy_from_slice(&VERSION.to_le_bytes());
    s[12..28].copy_from_slice(&g.volume);
    put32(&mut s, 28, g.sectors);
    s[32..40].copy_from_slice(&c.generation.to_le_bytes());
    put32(&mut s, 40, c.next_id);
    for (i, f) in c.files.iter().enumerate() {
        let o = HEADER + i * ENTRY;
        for (j, v) in [f.id, f.start, f.len, f.crc].into_iter().enumerate() {
            put32(&mut s, o + j * 4, v);
        }
        s[o + 16..o + 48].copy_from_slice(&f.name);
    }
    let sum = metadata_crc(&s);
    put32(&mut s, 44, sum);
    s
}

fn overlap(a: File, b: File) -> bool {
    !a.is_empty()
        && !b.is_empty()
        && a.start < b.start + b.sectors()
        && b.start < a.start + a.sectors()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Read {
    Blank,
    Foreign,
    Bad,
    Good(Catalog),
}

fn decode(g: Geometry, s: &Slot) -> Read {
    if s.iter().all(|&b| b == 0) {
        return Read::Blank;
    }
    if &s[..8] != MAGIC
        || s[8..10] != VERSION.to_le_bytes()
        || s[12..28] != g.volume
        || read32(s, 28) != g.sectors
    {
        return Read::Foreign;
    }
    if s[10..12] != [0; 2]
        || metadata_crc(s) != read32(s, 44)
        || s[HEADER + ENTRY * MAX_FILES..].iter().any(|&b| b != 0)
    {
        return Read::Bad;
    }
    let mut c = Catalog {
        generation: u64::from_le_bytes(s[32..40].try_into().unwrap()),
        next_id: read32(s, 40),
        files: [EMPTY; MAX_FILES],
    };
    if c.generation == 0 || c.next_id == 0 {
        return Read::Bad;
    }
    for i in 0..MAX_FILES {
        let o = HEADER + i * ENTRY;
        let f = File {
            id: read32(s, o),
            start: read32(s, o + 4),
            len: read32(s, o + 8),
            crc: read32(s, o + 12),
            name: s[o + 16..o + 48].try_into().unwrap(),
        };
        if s[o + 48..o + ENTRY].iter().any(|&b| b != 0) {
            return Read::Bad;
        }
        if f.id == 0 {
            if f != EMPTY {
                return Read::Bad;
            }
            continue;
        }
        let end = f.name.iter().position(|&b| b == 0).unwrap_or(MAX_NAME);
        let Ok(name) = core::str::from_utf8(&f.name[..end]) else {
            return Read::Bad;
        };
        if name_bytes(name) != Ok(f.name) || f.id >= c.next_id {
            return Read::Bad;
        }
        if f.len == 0 {
            if f.start != 0 || f.crc != crc(&[]) {
                return Read::Bad;
            }
        } else if f.start < FIRST_DATA
            || f.start
                .checked_add(f.sectors())
                .map_or(true, |e| e > g.sectors)
        {
            return Read::Bad;
        }
        if c.files()
            .any(|other| other.id == f.id || other.name == f.name || overlap(*other, f))
        {
            return Read::Bad;
        }
        c.files[i] = f;
    }
    Read::Good(c)
}

fn current(g: Geometry, slots: &[Slot; 2]) -> Result<(usize, Catalog, Option<Catalog>), Error> {
    use Read::*;
    match (decode(g, &slots[0]), decode(g, &slots[1])) {
        (Foreign, _) | (_, Foreign) => Err(Error::WrongVolume),
        (Blank, Blank) => Err(Error::Unformatted),
        (Good(a), Good(b)) if a.generation == b.generation && a != b => Err(Error::Conflict),
        (Good(a), Good(b)) if b.generation > a.generation => Ok((1, b, Some(a))),
        (Good(a), Good(b)) => Ok((0, a, Some(b))),
        (Good(a), _) => Ok((0, a, None)),
        (_, Good(b)) => Ok((1, b, None)),
        _ => Err(Error::Corrupt),
    }
}

pub fn open(g: Geometry, slots: &[Slot; 2]) -> Result<Catalog, Error> {
    current(g, slots).map(|(_, c, _)| c)
}

// Only pristine genesis may have a missing alternate. An unreadable
// snapshot may still describe extents or identities absent from the fallback.
// Never allocate or overwrite metadata until an explicit recovery exists.
fn recovery_read_only(
    g: Geometry,
    slots: &[Slot; 2],
    index: usize,
    c: Catalog,
    previous: Option<Catalog>,
) -> bool {
    previous.is_none()
        && !(index == 0
            && c.generation == 1
            && c.next_id == 1
            && c.files().next().is_none()
            && matches!(decode(g, &slots[1]), Read::Blank))
}

fn writable(g: Geometry, slots: &[Slot; 2]) -> Result<(usize, Catalog, Option<Catalog>), Error> {
    let (index, c, previous) = current(g, slots)?;
    if recovery_read_only(g, slots, index, c, previous) {
        return Err(Error::RecoveryRequired);
    }
    Ok((index, c, previous))
}

/// Observed metadata sector state. A valid generation certifies metadata
/// structure/CRC only, not payload integrity or authenticity.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MetadataSlot {
    Blank,
    Invalid,
    Valid(u64),
}

/// Metadata-only space accounting. Counts exclude the two catalog sectors;
/// previous-only extents remain reserved until another publication replaces
/// that snapshot. Neither free sectors nor the largest run confer authority.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Usage {
    pub files: u32,
    pub data_sectors: u32,
    pub live_sectors: u32,
    pub previous_only: u32,
    pub free_sectors: u32,
    pub largest_run: u32,
    pub valid_slots: u32,
    pub metadata_slots: [MetadataSlot; 2],
    pub selected_slot: usize,
    /// When true, previous-only, free and largest-run counts are unknown
    /// and encoded as zero; callers must not display them as available.
    pub recovery_read_only: bool,
}

pub fn usage(g: Geometry, slots: &[Slot; 2]) -> Result<(Catalog, Usage), Error> {
    let (index, c, previous) = current(g, slots)?;
    let read_only = recovery_read_only(g, slots, index, c, previous);
    let live = c.files().map(|f| f.sectors()).sum::<u32>();
    let mut extents = [(0u32, 0u32); MAX_FILES * 2];
    let mut count = 0;
    for f in c.files().chain(previous.iter().flat_map(|p| p.files())) {
        if !f.is_empty() {
            extents[count] = (f.start(), f.start() + f.sectors());
            count += 1;
        }
    }
    // Sort only the bounded validated extents. Union overlaps across
    // snapshots (including identical extents) rather than counting twice.
    extents[..count].sort_unstable();
    let mut cursor = FIRST_DATA;
    let mut free = 0;
    let mut largest = 0;
    for &(start, end) in &extents[..count] {
        let gap = start.saturating_sub(cursor);
        free += gap;
        largest = largest.max(gap);
        cursor = cursor.max(end);
    }
    let tail = g.sectors - cursor;
    free += tail;
    largest = largest.max(tail);
    let data = g.sectors - FIRST_DATA;
    Ok((
        c,
        Usage {
            files: c.files().count() as u32,
            data_sectors: data,
            live_sectors: live,
            previous_only: if read_only { 0 } else { data - free - live },
            free_sectors: if read_only { 0 } else { free },
            largest_run: if read_only { 0 } else { largest },
            valid_slots: 1 + u32::from(previous.is_some()),
            metadata_slots: slots.each_ref().map(|slot| match decode(g, slot) {
                Read::Blank => MetadataSlot::Blank,
                Read::Good(catalog) => MetadataSlot::Valid(catalog.generation()),
                Read::Bad | Read::Foreign => MetadataSlot::Invalid,
            }),
            selected_slot: index,
            recovery_read_only: read_only,
        },
    ))
}

/// Only a caller explicitly authorized to initialize a dedicated blank device
/// may execute this plan. Blank metadata alone does not prove the device is empty.
pub fn format(g: Geometry, slots: &[Slot; 2]) -> Result<Plan, Error> {
    if slots.iter().flatten().any(|&b| b != 0) {
        return Err(Error::AlreadyFormatted);
    }
    let c = Catalog {
        generation: 1,
        next_id: 1,
        files: [EMPTY; MAX_FILES],
    };
    Ok(Plan {
        data: None,
        index: 0,
        metadata: encode(g, c),
    })
}

fn allocate(g: Geometry, c: Catalog, previous: Option<Catalog>, count: u32) -> Result<u32, Error> {
    if count == 0 {
        return Ok(0);
    }
    let mut start = FIRST_DATA;
    // Skip entire intersecting extents; loop is bounded by 2*MAX_FILES.
    loop {
        let end = start.checked_add(count).ok_or(Error::NoSpace)?;
        if end > g.sectors {
            return Err(Error::NoSpace);
        }
        let next = c
            .files()
            .chain(previous.iter().flat_map(|p| p.files()))
            .filter(|f| !f.is_empty() && start < f.start + f.sectors() && f.start < end)
            .map(|f| f.start + f.sectors())
            .max();
        match next {
            Some(n) => start = n,
            None => return Ok(start),
        }
    }
}

fn publish(g: Geometry, index: usize, mut c: Catalog, data: Option<File>) -> Result<Plan, Error> {
    c.generation = c.generation.checked_add(1).ok_or(Error::Exhausted)?;
    Ok(Plan {
        data,
        index: 1 - index,
        metadata: encode(g, c),
    })
}

/// A new file takes a monotonic identity; replacement preserves identity.
/// Reserve extents from BOTH intact snapshots until the older one is replaced.
/// A failure before metadata publish therefore cannot damage either snapshot.
pub fn put(
    g: Geometry,
    slots: &[Slot; 2],
    id: Option<u32>,
    name: &str,
    bytes: &[u8],
) -> Result<Plan, Error> {
    let len = u32::try_from(bytes.len()).map_err(|_| Error::TooLarge)?;
    put_descriptor(g, slots, id, name, len, crc(bytes))
}

// Only the executor can duplicate an extant file descriptor. Its data is
// verified independently before this new catalog is actually published.
pub(crate) fn duplicate(
    g: Geometry,
    slots: &[Slot; 2],
    source: File,
    name: &str,
) -> Result<Plan, Error> {
    if open(g, slots)?.find(source.id()) != Some(&source) {
        return Err(Error::NotFound);
    }
    put_descriptor(g, slots, None, name, source.len(), source.checksum())
}

fn put_descriptor(
    g: Geometry,
    slots: &[Slot; 2],
    id: Option<u32>,
    name: &str,
    len: u32,
    checksum: u32,
) -> Result<Plan, Error> {
    let (index, mut c, previous) = writable(g, slots)?;
    let name = name_bytes(name)?;
    if c.files().any(|f| f.name == name && Some(f.id) != id) {
        return Err(Error::DuplicateName);
    }
    let (entry, id) = match id {
        Some(id) if id != 0 => (
            c.files
                .iter()
                .position(|f| f.id == id)
                .ok_or(Error::NotFound)?,
            id,
        ),
        Some(_) => return Err(Error::NotFound),
        None => {
            let entry = c.files.iter().position(|f| f.id == 0).ok_or(Error::Full)?;
            let id = c.next_id;
            c.next_id = id.checked_add(1).ok_or(Error::Exhausted)?;
            (entry, id)
        }
    };
    let mut f = File {
        id,
        start: 0,
        len,
        crc: checksum,
        name,
    };
    f.start = allocate(g, c, previous, f.sectors())?;
    c.files[entry] = f;
    publish(g, index, c, if f.is_empty() { None } else { Some(f) })
}

pub fn rename(g: Geometry, slots: &[Slot; 2], id: u32, name: &str) -> Result<Plan, Error> {
    let (index, mut c, _) = writable(g, slots)?;
    let name = name_bytes(name)?;
    if c.files().any(|f| f.name == name && f.id != id) {
        return Err(Error::DuplicateName);
    }
    let f = c
        .files
        .iter_mut()
        .find(|f| f.id != 0 && f.id == id)
        .ok_or(Error::NotFound)?;
    f.name = name;
    publish(g, index, c, None)
}

pub fn remove(g: Geometry, slots: &[Slot; 2], id: u32) -> Result<Plan, Error> {
    let (index, mut c, _) = writable(g, slots)?;
    *c.files
        .iter_mut()
        .find(|f| f.id != 0 && f.id == id)
        .ok_or(Error::NotFound)? = EMPTY;
    publish(g, index, c, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn geometry(n: u32) -> Geometry {
        Geometry::new([7; 16], n).unwrap()
    }
    fn formatted(g: Geometry) -> [Slot; 2] {
        let mut slots = [[0; SLOT_SIZE]; 2];
        assert_eq!(open(g, &slots), Err(Error::Unformatted));
        assert_eq!(put(g, &slots, None, "A", b"x"), Err(Error::Unformatted));
        let p = format(g, &slots).unwrap();
        slots[p.index] = p.metadata;
        slots
    }
    fn commit(slots: &mut [Slot; 2], p: Plan) {
        slots[p.index] = p.metadata;
    }
    fn write_data(disk: &mut [Slot], f: File, bytes: &[u8]) {
        assert_eq!(f.verify(bytes), Ok(()));
        for (i, chunk) in bytes.chunks(SLOT_SIZE).enumerate() {
            let sector = &mut disk[f.start as usize + i];
            sector.fill(0);
            sector[..chunk.len()].copy_from_slice(chunk);
        }
    }
    fn check_file(disk: &[Slot], f: File, bytes: &[u8]) {
        assert_eq!(f.len() as usize, bytes.len());
        for (i, chunk) in bytes.chunks(SLOT_SIZE).enumerate() {
            assert_eq!(&disk[f.start as usize + i][..chunk.len()], chunk);
        }
        assert_eq!(f.verify(bytes), Ok(()));
    }

    #[test]
    fn usage_excludes_both_snapshots_and_counts_fragmentation() {
        let g = geometry(12);
        let mut slots = formatted(g);
        assert_eq!(
            usage(g, &slots).unwrap().1,
            Usage {
                files: 0,
                data_sectors: 10,
                live_sectors: 0,
                previous_only: 0,
                free_sectors: 10,
                largest_run: 10,
                valid_slots: 1,
                metadata_slots: [MetadataSlot::Valid(1), MetadataSlot::Blank],
                selected_slot: 0,
                recovery_read_only: false,
            }
        );
        let p = put(g, &slots, None, "A", &[1; 513]).unwrap();
        commit(&mut slots, p);
        let p = put(g, &slots, None, "B", &[2; 513]).unwrap();
        commit(&mut slots, p);
        let p = put(g, &slots, Some(1), "A", &[3; 1]).unwrap();
        commit(&mut slots, p);
        assert_eq!(
            usage(g, &slots).unwrap().1,
            Usage {
                files: 2,
                data_sectors: 10,
                live_sectors: 3,
                previous_only: 2,
                free_sectors: 5,
                largest_run: 5,
                valid_slots: 2,
                metadata_slots: [MetadataSlot::Valid(3), MetadataSlot::Valid(4)],
                selected_slot: 1,
                recovery_read_only: false,
            }
        );
        let p = put(g, &slots, None, "Empty", &[]).unwrap();
        commit(&mut slots, p);
        assert_eq!(
            usage(g, &slots).unwrap().1,
            Usage {
                files: 3,
                data_sectors: 10,
                live_sectors: 3,
                previous_only: 0,
                free_sectors: 7,
                largest_run: 5,
                valid_slots: 2,
                metadata_slots: [MetadataSlot::Valid(5), MetadataSlot::Valid(4)],
                selected_slot: 0,
                recovery_read_only: false,
            }
        );
        assert_eq!(
            put(g, &slots, None, "Too big", &[0; 6 * 512]),
            Err(Error::NoSpace)
        );
        assert!(put(g, &slots, None, "Fits", &[0; 5 * 512]).is_ok());
    }

    #[test]
    fn variable_length_files_and_stable_identity_after_restart() {
        let g = geometry(64);
        let mut slots = formatted(g);
        let mut disk = [[0; SLOT_SIZE]; 64];
        let a = [0xa5; 1407];
        let b = [0x19; 513];
        let p = put(g, &slots, None, "Research notes", &a).unwrap();
        let f = p.data.unwrap();
        assert_eq!((f.id(), f.start(), f.sectors()), (1, 2, 3));
        write_data(&mut disk, f, &a);
        commit(&mut slots, p);
        let p = put(g, &slots, None, "Other file", &b).unwrap();
        let f = p.data.unwrap();
        assert_eq!((f.id(), f.start(), f.sectors()), (2, 5, 2));
        write_data(&mut disk, f, &b);
        commit(&mut slots, p);
        let c = open(g, &slots).unwrap();
        check_file(&disk, *c.find(1).unwrap(), &a);
        check_file(&disk, *c.find(2).unwrap(), &b);
        let p = rename(g, &slots, 1, "Renamed 📝").unwrap();
        assert!(p.data.is_none());
        commit(&mut slots, p);
        let c = open(g, &slots).unwrap();
        assert_eq!(c.find(1).unwrap().name(), "Renamed 📝");
        check_file(&disk, *c.find(1).unwrap(), &a);
        assert_eq!(c.find(1).unwrap().verify(&b), Err(Error::BadData));
        let p = remove(g, &slots, 1).unwrap();
        commit(&mut slots, p);
        let p = put(g, &slots, None, "Empty", b"").unwrap();
        assert!(p.data.is_none());
        commit(&mut slots, p);
        let c = open(g, &slots).unwrap();
        assert!(c.find(1).is_none());
        assert_eq!(c.find(3).unwrap().verify(b""), Ok(()));
        assert_eq!(c.find(3).unwrap().start(), 0);
        check_file(&disk, *c.find(2).unwrap(), &b);
    }

    #[test]
    fn interrupted_data_and_metadata_preserve_two_prior_snapshots() {
        let g = geometry(16);
        let mut slots = formatted(g);
        let mut disk = [[0; SLOT_SIZE]; 16];
        let a = [1; 900];
        let b = [2; 1200];
        let c = [3; 1500];
        let p = put(g, &slots, None, "A", &a).unwrap();
        let old = p.data.unwrap();
        write_data(&mut disk, old, &a);
        commit(&mut slots, p);
        let p = put(g, &slots, Some(1), "A", &b).unwrap();
        let active = p.data.unwrap();
        write_data(&mut disk, active, &b);
        commit(&mut slots, p);
        let p = put(g, &slots, Some(1), "A", &c).unwrap();
        let next = p.data.unwrap();
        assert!(!overlap(old, next) && !overlap(active, next));
        // Simulate power cuts after each data sector, before catalog publication.
        for (i, chunk) in c.chunks(SLOT_SIZE).enumerate() {
            disk[next.start as usize + i][..chunk.len()].copy_from_slice(chunk);
            check_file(&disk, *open(g, &slots).unwrap().find(1).unwrap(), &b);
            check_file(&disk, old, &a);
        }
        let mut torn = slots;
        torn[p.index][..HEADER + 8].copy_from_slice(&p.metadata[..HEADER + 8]);
        assert_eq!(open(g, &torn).unwrap().find(1), Some(&active));
        commit(&mut slots, p);
        check_file(&disk, *open(g, &slots).unwrap().find(1).unwrap(), &c);
        // Now the oldest extent may be reused but neither intact snapshot.
        let p = put(g, &slots, None, "B", &a).unwrap();
        assert_eq!(p.data.unwrap().start(), old.start());
        assert!(!overlap(p.data.unwrap(), active));
        assert!(!overlap(p.data.unwrap(), next));
    }

    #[test]
    fn removable_extents_are_not_reused_until_fallback_retired() {
        let g = geometry(4);
        let mut slots = formatted(g);
        let p = put(g, &slots, None, "Full", &[1; 1024]).unwrap();
        commit(&mut slots, p);
        let p = remove(g, &slots, 1).unwrap();
        commit(&mut slots, p);
        assert_eq!(put(g, &slots, None, "New", b"x"), Err(Error::NoSpace));
        let p = put(g, &slots, None, "Empty", b"").unwrap();
        commit(&mut slots, p);
        let p = put(g, &slots, None, "New", b"x").unwrap();
        assert_eq!((p.data.unwrap().id(), p.data.unwrap().start()), (3, 2));
    }

    #[test]
    fn foreign_unknown_and_conflicting_metadata_refused() {
        let g = geometry(16);
        let mut slots = formatted(g);
        assert_eq!(format(g, &slots), Err(Error::AlreadyFormatted));
        assert_eq!(
            open(Geometry::new([8; 16], 16).unwrap(), &slots),
            Err(Error::WrongVolume)
        );
        assert_eq!(open(geometry(17), &slots), Err(Error::WrongVolume));
        let mut foreign = slots;
        foreign[1][0] = 1;
        assert_eq!(put(g, &foreign, None, "X", b"x"), Err(Error::WrongVolume));
        let c = open(g, &slots).unwrap();
        let mut other = c;
        other.next_id = 2;
        slots[1] = encode(g, other);
        assert_eq!(open(g, &slots), Err(Error::Conflict));
        slots[1] = [0; SLOT_SIZE];
        slots[0][100] ^= 1;
        assert_eq!(open(g, &slots), Err(Error::Corrupt));
        assert_eq!(put(g, &slots, None, "X", b"x"), Err(Error::Corrupt));
    }

    #[test]
    fn structurally_invalid_but_checksummed_records_rejected() {
        let g = geometry(16);
        let mut slots = formatted(g);
        let p = put(g, &slots, None, "A", b"a").unwrap();
        commit(&mut slots, p);
        let p = put(g, &slots, None, "B", b"b").unwrap();
        commit(&mut slots, p);
        let valid = open(g, &slots).unwrap();
        for kind in 0..8 {
            let mut bad = valid;
            match kind {
                0 => bad.files[0].start = 0,
                1 => bad.files[0].start = u32::MAX,
                2 => bad.files[1].start = bad.files[0].start,
                3 => bad.files[1].id = bad.files[0].id,
                4 => bad.files[1].name = bad.files[0].name,
                5 => bad.files[0].name[0] = 0xff,
                6 => bad.files[0].len = 0,
                _ => bad.next_id = 1,
            }
            assert_eq!(decode(g, &encode(g, bad)), Read::Bad);
        }
    }

    #[test]
    fn bound_name_capacity_and_counter_exhaustion() {
        let g = geometry(64);
        let mut slots = formatted(g);
        for name in [
            "",
            ".",
            "..",
            "slash/name",
            "back\\slash",
            "nul\0name",
            "123456789012345678901234567890123",
        ] {
            assert_eq!(put(g, &slots, None, name, b"x"), Err(Error::InvalidName));
        }
        let names = ["A", "B", "C", "D", "E", "F", "G", "H"];
        for name in names {
            let p = put(g, &slots, None, name, b"").unwrap();
            commit(&mut slots, p);
        }
        assert_eq!(put(g, &slots, None, "A", b"x"), Err(Error::DuplicateName));
        assert_eq!(put(g, &slots, None, "I", b"x"), Err(Error::Full));
        assert_eq!(rename(g, &slots, 1, "B"), Err(Error::DuplicateName));
        assert_eq!(remove(g, &slots, 0), Err(Error::NotFound));
        let mut c = open(g, &slots).unwrap();
        c.generation = u64::MAX;
        // Both slots valid: isolate exhaustion from degraded-metadata refusal.
        slots = [encode(g, c), encode(g, c)];
        assert_eq!(rename(g, &slots, 1, "I"), Err(Error::Exhausted));
        c.generation = 1;
        c.next_id = u32::MAX;
        c.files[0] = EMPTY;
        slots = [encode(g, c), encode(g, c)];
        assert_eq!(put(g, &slots, None, "I", b"x"), Err(Error::Exhausted));
    }
}
