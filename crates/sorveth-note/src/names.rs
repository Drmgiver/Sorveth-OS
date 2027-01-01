//! Authoritative name records, separate from note bodies and rebuildable
//! listings. No disk I/O, path resolution, or capability authority here.
use super::{checksum, DocumentId, Error, Slot, Write, SLOT_SIZE};

const FIRST_MAGIC: [u8; 8] = *b"SVNAM1\r\n";
const SECOND_MAGIC: [u8; 8] = *b"SVNAM2\r\n";
const PAYLOAD: usize = 20;
pub const MAX_NAME_BYTES: usize = 18;

fn magic(id: DocumentId) -> [u8; 8] {
    match id {
        DocumentId::First => FIRST_MAGIC,
        DocumentId::Second => SECOND_MAGIC,
        DocumentId::Third => *b"SVNAM3\r\n",
        DocumentId::Fourth => *b"SVNAM4\r\n",
    }
}

/// Separate pair-local metadata sectors, never a note-body sector.
pub fn sector(id: DocumentId, index: usize) -> Option<usize> {
    if index >= 2 {
        return None;
    }
    Some(match id {
        DocumentId::First => 4 + index,
        DocumentId::Second => 6 + index,
        DocumentId::Third => 12 + index,
        DocumentId::Fourth => 14 + index,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Name {
    bytes: [u8; MAX_NAME_BYTES],
    len: u8,
}

impl Name {
    /// Bounded native glyph repertoire for this fixture. Names are labels,
    /// not paths or identifiers. Identity never derives from the label.
    pub fn new(text: &str) -> Option<Self> {
        if text.is_empty()
            || text.len() > MAX_NAME_BYTES
            || text.starts_with(' ')
            || text.ends_with(' ')
            || !text
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b' ')
        {
            return None;
        }
        let mut bytes = [0; MAX_NAME_BYTES];
        bytes[..text.len()].copy_from_slice(text.as_bytes());
        Some(Self {
            bytes,
            len: text.len() as u8,
        })
    }

    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.bytes[..usize::from(self.len)]).expect("validated name")
    }

    pub fn fallback(id: DocumentId) -> Self {
        Self::new(match id {
            DocumentId::First => "LOCAL NOTE 1",
            DocumentId::Second => "LOCAL NOTE 2",
            DocumentId::Third => "LOCAL NOTE 3",
            DocumentId::Fourth => "LOCAL NOTE 4",
        })
        .expect("valid fallback")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Revision {
    pub generation: u32,
    pub name: Name,
}

enum Read {
    Blank,
    Incompatible,
    Damaged,
    Valid(Revision),
}

fn inspect(id: DocumentId, slot: &Slot) -> Read {
    if slot.iter().all(|&b| b == 0) {
        return Read::Blank;
    }
    if slot[..8] != magic(id) || u16::from_le_bytes([slot[8], slot[9]]) != 1 {
        return Read::Incompatible;
    }
    let len = usize::from(u16::from_le_bytes([slot[10], slot[11]]));
    let generation = u32::from_le_bytes(slot[12..16].try_into().unwrap());
    let crc = u32::from_le_bytes(slot[16..20].try_into().unwrap());
    if len == 0
        || len > MAX_NAME_BYTES
        || generation == 0
        || checksum(slot) != crc
        || slot[PAYLOAD + len..].iter().any(|&b| b != 0)
    {
        return Read::Damaged;
    }
    match core::str::from_utf8(&slot[PAYLOAD..PAYLOAD + len])
        .ok()
        .and_then(Name::new)
    {
        Some(name) => Read::Valid(Revision { generation, name }),
        None => Read::Damaged,
    }
}

fn latest(id: DocumentId, slots: &[Slot; 2]) -> Result<Option<(usize, Revision)>, Error> {
    use Read::*;
    match (inspect(id, &slots[0]), inspect(id, &slots[1])) {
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

pub fn open(id: DocumentId, slots: &[Slot; 2]) -> Result<Option<Revision>, Error> {
    Ok(latest(id, slots)?.map(|(_, r)| r))
}

/// A derived listing entry never drops the identity. Invalid name metadata
/// is distinguishable from a legacy blank pair and cannot suppress content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Label {
    pub id: DocumentId,
    pub name: Name,
    pub state: NameState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameState {
    Legacy,
    Named,
    Invalid,
}

pub fn label(id: DocumentId, result: Result<Option<Revision>, Error>) -> Label {
    let (name, state) = match result {
        Ok(Some(r)) => (r.name, NameState::Named),
        Ok(None) => (Name::fallback(id), NameState::Legacy),
        Err(_) => (Name::fallback(id), NameState::Invalid),
    };
    Label { id, name, state }
}

/// A rename updates precisely one alternate metadata sector; no content
/// write plan or app authority is issued. Unknown metadata is not erased.
pub fn plan_save(id: DocumentId, slots: &[Slot; 2], name: Name) -> Result<Option<Write>, Error> {
    let current = latest(id, slots)?;
    if current.map_or(Name::fallback(id), |(_, r)| r.name) == name {
        return Ok(None);
    }
    let (index, generation) = match current {
        Some((index, r)) => (
            1 - index,
            r.generation
                .checked_add(1)
                .ok_or(Error::GenerationExhausted)?,
        ),
        None => (0, 1),
    };
    if matches!(inspect(id, &slots[index]), Read::Incompatible) {
        return Err(Error::Incompatible);
    }
    let mut bytes = [0; SLOT_SIZE];
    bytes[..8].copy_from_slice(&magic(id));
    bytes[8..10].copy_from_slice(&1u16.to_le_bytes());
    bytes[10..12].copy_from_slice(&u16::from(name.len).to_le_bytes());
    bytes[12..16].copy_from_slice(&generation.to_le_bytes());
    bytes[PAYLOAD..PAYLOAD + usize::from(name.len)].copy_from_slice(name.as_str().as_bytes());
    let crc = checksum(&bytes);
    bytes[16..20].copy_from_slice(&crc.to_le_bytes());
    Ok(Some(Write { index, bytes }))
}

#[cfg(test)]
mod tests {
    use super::*;
    const FIRST: DocumentId = DocumentId::First;
    const SECOND: DocumentId = DocumentId::Second;
    const BLANK: [Slot; 2] = [[0; SLOT_SIZE]; 2];

    fn name(text: &str) -> Name {
        Name::new(text).unwrap()
    }
    fn save(id: DocumentId, slots: &mut [Slot; 2], n: Name) {
        let p = plan_save(id, slots, n).unwrap().unwrap();
        slots[p.index] = p.bytes;
    }

    #[test]
    fn stable_ids_and_strict_labels() {
        assert_eq!(
            [
                sector(FIRST, 0),
                sector(FIRST, 1),
                sector(SECOND, 0),
                sector(SECOND, 1)
            ],
            [Some(4), Some(5), Some(6), Some(7)]
        );
        for id in [FIRST, SECOND] {
            assert_eq!(sector(id, 2), None);
            assert_eq!(sector(id, usize::MAX), None);
            assert_eq!(
                label(id, open(id, &BLANK)),
                Label {
                    id,
                    name: Name::fallback(id),
                    state: NameState::Legacy
                }
            );
            assert_eq!(plan_save(id, &BLANK, Name::fallback(id)), Ok(None));
        }
        for bad in [
            "",
            " ",
            " NOTE",
            "NOTE ",
            "note",
            "A/B",
            "A\nB",
            "NÉ",
            "ABCDEFGHIJKLMNOPQRS",
        ] {
            assert_eq!(Name::new(bad), None);
        }
        assert!(Name::new("ABCDEFGHIJKLMNOPQR").is_some());
    }

    #[test]
    fn independent_names_and_alternate_recovery() {
        let mut a = BLANK;
        let mut b = BLANK;
        save(FIRST, &mut a, name("DATA NOTES"));
        let old = a[0];
        save(FIRST, &mut a, name("NEW NAME"));
        assert_eq!(a[0], old);
        save(SECOND, &mut b, name("DATA NOTES"));
        assert_eq!(
            open(FIRST, &a),
            Ok(Some(Revision {
                generation: 2,
                name: name("NEW NAME")
            }))
        );
        assert_eq!(
            open(SECOND, &b),
            Ok(Some(Revision {
                generation: 1,
                name: name("DATA NOTES")
            }))
        );
        assert_eq!(plan_save(FIRST, &a, name("NEW NAME")), Ok(None));
        assert_eq!(open(SECOND, &a), Err(Error::Incompatible));
        assert_eq!(label(SECOND, open(SECOND, &a)).name, Name::fallback(SECOND));
        assert_eq!(label(SECOND, open(SECOND, &a)).state, NameState::Invalid);
        assert_eq!(
            plan_save(SECOND, &a, name("OTHER")),
            Err(Error::Incompatible)
        );
        // The previous committed name remains recoverable through damage
        // to any byte in its newer partner; arbitrary foreign sectors
        // may be read around, but never overwritten.
        for i in 0..SLOT_SIZE {
            let mut damaged = a;
            damaged[1][i] ^= 1;
            assert_eq!(
                open(FIRST, &damaged),
                Ok(Some(Revision {
                    generation: 1,
                    name: name("DATA NOTES")
                }))
            );
        }
        let mixed = [a[0], b[0]];
        assert_eq!(
            open(FIRST, &mixed),
            Ok(Some(Revision {
                generation: 1,
                name: name("DATA NOTES")
            }))
        );
        assert_eq!(
            plan_save(FIRST, &mixed, name("OTHER")),
            Err(Error::Incompatible)
        );
    }

    #[test]
    fn invalid_and_conflicting_metadata_never_hide_identity() {
        let mut a = BLANK;
        save(FIRST, &mut a, name("DATA NOTES"));
        let mut invalid = a;
        invalid[0][PAYLOAD] = b'/';
        let crc = checksum(&invalid[0]);
        invalid[0][16..20].copy_from_slice(&crc.to_le_bytes());
        assert_eq!(open(FIRST, &invalid), Err(Error::NoIntactCopy));
        assert_eq!(
            label(FIRST, open(FIRST, &invalid)),
            Label {
                id: FIRST,
                name: Name::fallback(FIRST),
                state: NameState::Invalid
            }
        );
        assert_eq!(
            plan_save(FIRST, &invalid, name("OTHER")),
            Err(Error::NoIntactCopy)
        );
        let different = plan_save(FIRST, &BLANK, name("OTHER"))
            .unwrap()
            .unwrap()
            .bytes;
        assert_eq!(
            open(FIRST, &[a[0], different]),
            Err(Error::ConflictingCopies)
        );
        let mut exhausted = a;
        exhausted[0][12..16].copy_from_slice(&u32::MAX.to_le_bytes());
        let crc = checksum(&exhausted[0]);
        exhausted[0][16..20].copy_from_slice(&crc.to_le_bytes());
        assert_eq!(
            plan_save(FIRST, &exhausted, name("OTHER")),
            Err(Error::GenerationExhausted)
        );
    }
}
