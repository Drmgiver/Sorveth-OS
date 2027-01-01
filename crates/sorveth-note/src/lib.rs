#![no_std]

//! Experimental bounded pairs of slots for portable UTF-8 notes. This crate only
//! plans writes; it has no disk access and cannot grant any storage authority.

pub mod catalog;
pub mod catalog_io;
pub mod names;

pub const SLOT_SIZE: usize = 512;
pub const MAX_TEXT_BYTES: usize = 492;
pub type Slot = [u8; SLOT_SIZE];

const MAGIC: [u8; 8] = *b"SVNOTE\r\n";
const SECOND_MAGIC: [u8; 8] = *b"SVNOT2\r\n";
const VERSION: u16 = 1;

/// Fixed document identities in the disposable fixture. These are not
/// capabilities: the privileged caller must still authorize access.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocumentId {
    First,
    Second,
    Third,
    Fourth,
}

impl DocumentId {
    pub const ALL: [Self; 4] = [Self::First, Self::Second, Self::Third, Self::Fourth];

    const fn magic(self) -> [u8; 8] {
        match self {
            Self::First => MAGIC,
            Self::Second => SECOND_MAGIC,
            Self::Third => *b"SVNOT3\r\n",
            Self::Fourth => *b"SVNOT4\r\n",
        }
    }

    /// Map a pair-local index to a reserved sector, preserving the original two pairs.
    pub const fn sector(self, index: usize) -> Option<usize> {
        if index >= 2 {
            return None;
        }
        Some(match self {
            Self::First => index,
            Self::Second => 2 + index,
            Self::Third => 8 + index,
            Self::Fourth => 10 + index,
        })
    }
}

const PAYLOAD: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Incompatible,
    NoIntactCopy,
    ConflictingCopies,
    GenerationExhausted,
    TooLong,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Revision<'a> {
    pub generation: u32,
    pub text: &'a str,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Write {
    pub index: usize,
    pub bytes: Slot,
}

enum Read<'a> {
    Blank,
    Incompatible,
    Damaged,
    Valid(Revision<'a>),
}

fn checksum(bytes: &Slot) -> u32 {
    let mut crc = !0u32;
    for (i, &byte) in bytes.iter().enumerate() {
        let byte = if (16..20).contains(&i) { 0 } else { byte };
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    !crc
}

fn inspect(document: DocumentId, slot: &Slot) -> Read<'_> {
    if slot.iter().all(|&byte| byte == 0) {
        return Read::Blank;
    }
    if slot[..8] != document.magic() || u16::from_le_bytes([slot[8], slot[9]]) != VERSION {
        return Read::Incompatible;
    }
    let len = usize::from(u16::from_le_bytes([slot[10], slot[11]]));
    let generation = u32::from_le_bytes([slot[12], slot[13], slot[14], slot[15]]);
    let expected = u32::from_le_bytes([slot[16], slot[17], slot[18], slot[19]]);
    if len > MAX_TEXT_BYTES || generation == 0 || checksum(slot) != expected {
        return Read::Damaged;
    }
    let end = PAYLOAD + len;
    if slot[end..].iter().any(|&byte| byte != 0) {
        return Read::Damaged;
    }
    match core::str::from_utf8(&slot[PAYLOAD..end]) {
        Ok(text) => Read::Valid(Revision { generation, text }),
        Err(_) => Read::Damaged,
    }
}

fn latest(document: DocumentId, slots: &[Slot; 2]) -> Result<Option<(usize, Revision<'_>)>, Error> {
    use Read::*;
    let (a, b) = (inspect(document, &slots[0]), inspect(document, &slots[1]));
    match (a, b) {
        (Incompatible, Valid(r)) => Ok(Some((1, r))),
        (Valid(r), Incompatible) => Ok(Some((0, r))),
        (Incompatible, _) | (_, Incompatible) => Err(Error::Incompatible),
        (Blank, Blank) => Ok(None),
        (Valid(a), Valid(b)) if a.generation == b.generation && a != b => {
            Err(Error::ConflictingCopies)
        }
        (Valid(a), Valid(b)) if b.generation > a.generation => Ok(Some((1, b))),
        (Valid(a), _) => Ok(Some((0, a))),
        (_, Valid(b)) => Ok(Some((1, b))),
        _ => Err(Error::NoIntactCopy),
    }
}

/// Recover text without modifying the supplied storage. A nonblank disk with
/// no intact supported revision is never reported as a new empty note.
pub fn open(slots: &[Slot; 2]) -> Result<Option<Revision<'_>>, Error> {
    open_document(DocumentId::First, slots)
}

/// Recover only a record belonging to the given document identity. A record
/// copied from the other pair is incompatible, never a valid revision.
pub fn open_document(
    document: DocumentId,
    slots: &[Slot; 2],
) -> Result<Option<Revision<'_>>, Error> {
    Ok(latest(document, slots)?.map(|(_, revision)| revision))
}

/// Plan exactly one write, preserving the newest intact slot. The caller must
/// have authorized this disk, serialize writers, flush the write and handle I/O
/// failure; a plan is not proof of durability. Unknown data is never overwritten.
pub fn plan_save(slots: &[Slot; 2], text: &str) -> Result<Write, Error> {
    plan_document_save(DocumentId::First, slots, text)
}

/// Return a pair-local write plan. Its sector must be resolved with the same
/// authorized document identity by the caller.
pub fn plan_document_save(
    document: DocumentId,
    slots: &[Slot; 2],
    text: &str,
) -> Result<Write, Error> {
    if text.len() > MAX_TEXT_BYTES {
        return Err(Error::TooLong);
    }
    let (index, generation) = match latest(document, slots)? {
        Some((current, revision)) => (
            1 - current,
            revision
                .generation
                .checked_add(1)
                .ok_or(Error::GenerationExhausted)?,
        ),
        None => (0, 1),
    };
    if matches!(inspect(document, &slots[index]), Read::Incompatible) {
        return Err(Error::Incompatible);
    }
    let mut bytes = [0; SLOT_SIZE];
    bytes[..8].copy_from_slice(&document.magic());
    bytes[8..10].copy_from_slice(&VERSION.to_le_bytes());
    bytes[10..12].copy_from_slice(&(text.len() as u16).to_le_bytes());
    bytes[12..16].copy_from_slice(&generation.to_le_bytes());
    bytes[PAYLOAD..PAYLOAD + text.len()].copy_from_slice(text.as_bytes());
    let crc = checksum(&bytes);
    bytes[16..20].copy_from_slice(&crc.to_le_bytes());
    Ok(Write { index, bytes })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn save(slots: &mut [Slot; 2], text: &str) -> usize {
        let plan = plan_save(slots, text).unwrap();
        slots[plan.index] = plan.bytes;
        plan.index
    }

    #[test]
    fn expanded_pairs_are_disjoint_and_reject_other_identities() {
        let mut disk = [[0; SLOT_SIZE]; 16];
        let mut used = [false; 16];
        for id in DocumentId::ALL {
            for index in 0..2 {
                for sector in [id.sector(index).unwrap(), names::sector(id, index).unwrap()] {
                    assert!(!used[sector]);
                    used[sector] = true;
                }
            }
            assert_eq!(id.sector(2), None);
            assert_eq!(names::sector(id, 2), None);
            let pair = [[0; SLOT_SIZE]; 2];
            let body = plan_document_save(id, &pair, names::Name::fallback(id).as_str()).unwrap();
            let title = names::plan_save(id, &pair, names::Name::new("CUSTOM").unwrap())
                .unwrap()
                .unwrap();
            disk[id.sector(body.index).unwrap()] = body.bytes;
            disk[names::sector(id, title.index).unwrap()] = title.bytes;
        }
        assert!(used.into_iter().all(|bit| bit));
        for source in DocumentId::ALL {
            let body = [
                disk[source.sector(0).unwrap()],
                disk[source.sector(1).unwrap()],
            ];
            let metadata = [
                disk[names::sector(source, 0).unwrap()],
                disk[names::sector(source, 1).unwrap()],
            ];
            for target in DocumentId::ALL {
                if source == target {
                    assert_eq!(
                        open_document(target, &body).unwrap().unwrap().text,
                        names::Name::fallback(target).as_str()
                    );
                    assert_eq!(
                        names::open(target, &metadata)
                            .unwrap()
                            .unwrap()
                            .name
                            .as_str(),
                        "CUSTOM"
                    );
                } else {
                    assert_eq!(open_document(target, &body), Err(Error::Incompatible));
                    assert_eq!(names::open(target, &metadata), Err(Error::Incompatible));
                    assert_eq!(
                        plan_document_save(target, &body, "bad"),
                        Err(Error::Incompatible)
                    );
                    assert_eq!(
                        names::plan_save(target, &metadata, names::Name::new("BAD").unwrap()),
                        Err(Error::Incompatible)
                    );
                }
            }
        }
    }

    #[test]
    fn document_pairs_are_disjoint_and_preserve_legacy_wire_format() {
        let first = DocumentId::First;
        let second = DocumentId::Second;
        assert_eq!(
            [
                first.sector(0),
                first.sector(1),
                second.sector(0),
                second.sector(1)
            ],
            [Some(0), Some(1), Some(2), Some(3)]
        );
        for id in [first, second] {
            assert_eq!(id.sector(2), None);
            assert_eq!(id.sector(usize::MAX), None);
        }
        let blank = [[0; SLOT_SIZE]; 2];
        assert_eq!(
            plan_document_save(first, &blank, "abc"),
            plan_save(&blank, "abc")
        );
        assert_eq!(open_document(second, &blank), Ok(None));
        let mut disk = [[0; SLOT_SIZE]; 4];
        let mut put = |id: DocumentId, text: &str| {
            let pair = [disk[id.sector(0).unwrap()], disk[id.sector(1).unwrap()]];
            let plan = plan_document_save(id, &pair, text).unwrap();
            disk[id.sector(plan.index).unwrap()] = plan.bytes;
        };
        put(first, "primary");
        put(second, "second");
        put(second, "second edited");
        let a = [disk[0], disk[1]];
        let b = [disk[2], disk[3]];
        assert_eq!(
            open_document(first, &a),
            Ok(Some(Revision {
                generation: 1,
                text: "primary"
            }))
        );
        assert_eq!(
            open_document(second, &b),
            Ok(Some(Revision {
                generation: 2,
                text: "second edited"
            }))
        );
        assert_eq!(open_document(first, &b), Err(Error::Incompatible));
        assert_eq!(open_document(second, &a), Err(Error::Incompatible));
        assert_eq!(
            plan_document_save(first, &b, "overwrite"),
            Err(Error::Incompatible)
        );
        assert_eq!(
            plan_document_save(second, &a, "overwrite"),
            Err(Error::Incompatible)
        );
        let mut damaged = b;
        damaged[1][PAYLOAD] ^= 1;
        assert_eq!(
            open_document(second, &damaged).unwrap().unwrap().text,
            "second"
        );
        // A foreign record alongside an intact local revision may be read
        // around, but cannot be overwritten by a save.
        let mixed = [a[0], b[1]];
        assert_eq!(
            open_document(second, &mixed).unwrap().unwrap().text,
            "second edited"
        );
        assert_eq!(
            plan_document_save(second, &mixed, "unsafe"),
            Err(Error::Incompatible)
        );
    }

    #[test]
    fn blank_and_saved_empty_are_distinct_and_slots_alternate() {
        let mut slots = [[0; SLOT_SIZE]; 2];
        assert_eq!(open(&slots), Ok(None));
        assert_eq!(save(&mut slots, ""), 0);
        assert_eq!(
            open(&slots),
            Ok(Some(Revision {
                generation: 1,
                text: ""
            }))
        );
        assert_eq!(save(&mut slots, "Studio\n雪"), 1);
        assert_eq!(save(&mut slots, "Research"), 0);
        assert_eq!(
            open(&slots),
            Ok(Some(Revision {
                generation: 3,
                text: "Research"
            }))
        );
    }

    #[test]
    fn every_single_byte_fault_in_newest_recovers_previous_revision() {
        let mut slots = [[0; SLOT_SIZE]; 2];
        save(&mut slots, "previous");
        save(&mut slots, "newest");
        for i in 0..SLOT_SIZE {
            let mut faulty = slots;
            faulty[1][i] ^= 1;
            assert_eq!(open(&faulty).unwrap().unwrap().text, "previous", "{i}");
        }
    }

    #[test]
    fn interrupted_write_cannot_turn_a_draft_into_an_empty_note() {
        let mut slots = [[0; SLOT_SIZE]; 2];
        save(&mut slots, "committed");
        let plan = plan_save(&slots, "a longer uncommitted edit").unwrap();
        slots[plan.index][..23].copy_from_slice(&plan.bytes[..23]);
        assert_eq!(open(&slots).unwrap().unwrap().text, "committed");
        assert_eq!(save(&mut slots, "retry"), 1);
        assert_eq!(open(&slots).unwrap().unwrap().text, "retry");
    }

    #[test]
    fn unknown_version_is_read_around_but_never_overwritten() {
        let mut slots = [[0; SLOT_SIZE]; 2];
        save(&mut slots, "known");
        slots[1] = slots[0];
        slots[1][8] = 2;
        assert_eq!(open(&slots).unwrap().unwrap().text, "known");
        assert_eq!(plan_save(&slots, "do not write"), Err(Error::Incompatible));
        slots[0] = [0; SLOT_SIZE];
        assert_eq!(open(&slots), Err(Error::Incompatible));
    }

    #[test]
    fn bounds_apply_to_bytes_without_truncation() {
        let mut slots = [[0; SLOT_SIZE]; 2];
        let input = [b'x'; MAX_TEXT_BYTES + 1];
        let text = core::str::from_utf8(&input[..MAX_TEXT_BYTES]).unwrap();
        save(&mut slots, text);
        assert_eq!(open(&slots).unwrap().unwrap().text, text);
        assert_eq!(
            plan_save(&slots, core::str::from_utf8(&input).unwrap()),
            Err(Error::TooLong)
        );
    }

    #[test]
    fn conflicting_generation_refuses_to_pick_a_winner() {
        let blank = [[0; SLOT_SIZE]; 2];
        let slots = [
            plan_save(&blank, "one").unwrap().bytes,
            plan_save(&blank, "two").unwrap().bytes,
        ];
        assert_eq!(open(&slots), Err(Error::ConflictingCopies));
        assert_eq!(plan_save(&slots, "three"), Err(Error::ConflictingCopies));
    }

    #[test]
    fn wire_format_matches_independent_crc_vector_and_rejects_invalid_utf8() {
        let mut slots = [[0; SLOT_SIZE]; 2];
        save(&mut slots, "abc");
        assert_eq!(&slots[0][16..20], &0x288e_703bu32.to_le_bytes());
        slots[0][PAYLOAD] = 0xff;
        let crc = checksum(&slots[0]);
        slots[0][16..20].copy_from_slice(&crc.to_le_bytes());
        assert_eq!(open(&slots), Err(Error::NoIntactCopy));
    }

    #[test]
    fn damaged_only_is_not_blank_and_counters_do_not_wrap() {
        let mut slots = [[0; SLOT_SIZE]; 2];
        save(&mut slots, "last");
        slots[0][12..16].copy_from_slice(&u32::MAX.to_le_bytes());
        let crc = checksum(&slots[0]);
        slots[0][16..20].copy_from_slice(&crc.to_le_bytes());
        assert_eq!(plan_save(&slots, "next"), Err(Error::GenerationExhausted));
        slots[0][PAYLOAD] ^= 1;
        assert_eq!(open(&slots), Err(Error::NoIntactCopy));
    }
}
