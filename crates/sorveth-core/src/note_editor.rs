//! First editor document model, intentionally small ASCII until native text
//! input and Unicode rendering exist. The disk record itself supports UTF-8.
use sorveth_note::{DocumentId, Revision};

pub(crate) const CAPACITY: usize = 72;
pub(crate) const MAILBOX_SIZE: usize = 4 + CAPACITY;
pub(crate) const FRAME_SIZE: usize = 133;

#[derive(Clone, Copy)]
pub(crate) enum Event {
    Append(u8),
    Backspace,
}
impl Event {
    #[cfg(feature = "qemu-catalog-note-client")]
    pub(crate) fn valid(self) -> bool {
        match self {
            Self::Append(ch) => supported(ch),
            Self::Backspace => true,
        }
    }

    pub(crate) fn mailbox(self) -> [u8; MAILBOX_SIZE] {
        let (op, ch) = match self {
            Self::Append(ch) => (1, ch),
            Self::Backspace => (2, 0),
        };
        let mut input = [0; MAILBOX_SIZE];
        input[..3].copy_from_slice(&[1, op, ch]);
        input
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum EditResult {
    Changed,
    Unchanged,
    Full,
}

/// Trusted UI intent. The client may request only this exact operation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub(crate) enum StorageIntent {
    Open = 3,
    Save = 4,
    Reload = 5,
}

impl StorageIntent {
    pub(crate) fn mailbox(self) -> [u8; MAILBOX_SIZE] {
        let mut input = [0; MAILBOX_SIZE];
        input[..2].copy_from_slice(&[1, self as u8]);
        input
    }

    pub(crate) fn accepts(self, output: &[u8; FRAME_SIZE]) -> bool {
        output[..2] == [1, self as u8] && output[2..].iter().all(|&b| b == 0)
    }
}

#[cfg(test)]
#[test]
fn storage_request_is_exact_and_carries_no_payload() {
    for intent in [
        StorageIntent::Open,
        StorageIntent::Save,
        StorageIntent::Reload,
    ] {
        assert_eq!(&intent.mailbox()[..2], &[1, intent as u8]);
        assert!(intent.mailbox()[2..].iter().all(|&b| b == 0));
        let mut frame = [0; FRAME_SIZE];
        frame[..2].copy_from_slice(&[1, intent as u8]);
        assert!(intent.accepts(&frame));
        for index in 0..FRAME_SIZE {
            frame[index] ^= 1;
            assert!(!intent.accepts(&frame));
            frame[index] ^= 1;
        }
        for other in [
            StorageIntent::Open,
            StorageIntent::Save,
            StorageIntent::Reload,
        ] {
            assert_eq!(other.accepts(&frame), intent == other);
        }
    }
}

/// Validated app-private contents and the last confirmed persistent baseline.
/// Identity and revision policy belong to the selected storage service, not
/// the edit mailbox. Both the legacy and catalog paths share this validator.
pub(crate) struct Draft {
    bytes: [u8; CAPACITY],
    len: usize,
    saved_bytes: [u8; CAPACITY],
    saved_len: usize,
}

impl Draft {
    pub(crate) fn from_text(text: &[u8]) -> Result<Self, ()> {
        if text.len() > CAPACITY || !text.iter().copied().all(supported) {
            // Never turn unsupported persisted content into an empty draft.
            return Err(());
        }
        let mut bytes = [0; CAPACITY];
        bytes[..text.len()].copy_from_slice(text);
        Ok(Self {
            bytes,
            len: text.len(),
            saved_bytes: bytes,
            saved_len: text.len(),
        })
    }

    pub(crate) fn saved_bytes(&self) -> &[u8] {
        &self.saved_bytes[..self.saved_len]
    }

    pub(crate) fn text(&self) -> &str {
        core::str::from_utf8(&self.bytes[..self.len]).expect("checked ASCII")
    }

    pub(crate) fn dirty(&self) -> bool {
        self.len != self.saved_len || self.bytes != self.saved_bytes
    }
    /// Send a disk snapshot only on open or explicit reload, never on edits.
    pub(crate) fn load_mailbox(&self) -> [u8; MAILBOX_SIZE] {
        let mut input = [0; MAILBOX_SIZE];
        input[..4].copy_from_slice(&[1, 6, 0, self.len as u8]);
        input[4..4 + self.len].copy_from_slice(&self.bytes[..self.len]);
        input
    }

    pub(crate) fn accepts_load(&self, frame: &[u8; FRAME_SIZE]) -> bool {
        frame[..4] == [1, 6, self.len as u8, 0]
            && frame[4..4 + self.len] == self.bytes[..self.len]
            && frame[4 + self.len..].iter().all(|&b| b == 0)
    }

    /// Validate the entire untrusted returned frame before changing the
    /// kernel snapshot. This intentionally tiny contract permits only the exact
    /// requested edit, not a client-selected generation, storage operation,
    /// hidden bytes or unrelated changes. Malformed frames are atomic refusals.
    pub(crate) fn accept(
        &mut self,
        event: Event,
        frame: &[u8; FRAME_SIZE],
    ) -> Result<EditResult, ()> {
        let len = usize::from(frame[2]);
        if frame[0] != 1
            || frame[3] != 0
            || len > CAPACITY
            || !frame[4..4 + len].iter().copied().all(supported)
            || frame[4 + len..].iter().any(|&b| b != 0)
        {
            return Err(());
        }
        let text = &frame[4..4 + len];
        let prior = &self.bytes[..self.len];
        let result = match event {
            Event::Append(ch) if !supported(ch) => return Err(()),
            Event::Append(_) if self.len == CAPACITY => {
                if frame[1] != 3 || text != prior {
                    return Err(());
                }
                EditResult::Full
            }
            Event::Append(ch) => {
                if frame[1] != 1
                    || len != self.len + 1
                    || text[..self.len] != *prior
                    || text[self.len] != ch
                {
                    return Err(());
                }
                EditResult::Changed
            }
            Event::Backspace if self.len == 0 => {
                if frame[1] != 2 || len != 0 {
                    return Err(());
                }
                EditResult::Unchanged
            }
            Event::Backspace => {
                if frame[1] != 1 || len + 1 != self.len || text != &prior[..len] {
                    return Err(());
                }
                EditResult::Changed
            }
        };
        if result == EditResult::Changed {
            self.bytes.fill(0);
            self.bytes[..len].copy_from_slice(text);
            self.len = len;
        }
        Ok(result)
    }

    /// Called only by the storage owner after exact verified publication.
    pub(crate) fn mark_saved(&mut self) {
        self.saved_bytes = self.bytes;
        self.saved_len = self.len;
    }
}

/// Legacy fixed-slot editor document. Its storage identity and name metadata
/// remain unchanged; it uses the same app draft validator as the catalog.
pub(crate) struct Document {
    id: DocumentId,
    label: sorveth_note::names::Label,
    name_revision: Result<Option<sorveth_note::names::Revision>, sorveth_note::Error>,
    draft: Draft,
    generation: u32,
}

impl Document {
    pub(crate) fn from_revision(
        id: DocumentId,
        revision: Option<Revision<'_>>,
    ) -> Result<Self, ()> {
        let (text, generation) = revision.map_or(("", 0), |r| (r.text, r.generation));
        Ok(Self {
            id,
            label: sorveth_note::names::label(id, Ok(None)),
            name_revision: Ok(None),
            draft: Draft::from_text(text.as_bytes())?,
            generation,
        })
    }

    pub(crate) fn id(&self) -> DocumentId {
        self.id
    }

    pub(crate) fn set_name_revision(
        &mut self,
        id: DocumentId,
        revision: Result<Option<sorveth_note::names::Revision>, sorveth_note::Error>,
    ) -> Result<(), ()> {
        if id != self.id {
            return Err(());
        }
        self.label = sorveth_note::names::label(id, revision);
        self.name_revision = revision;
        Ok(())
    }

    pub(crate) fn name_revision(
        &self,
    ) -> Result<Option<sorveth_note::names::Revision>, sorveth_note::Error> {
        self.name_revision
    }

    pub(crate) fn label(&self) -> &str {
        self.label.name.as_str()
    }

    /// Check the committed baseline, not the working draft, including the
    /// selected identity. Equal generations on different documents or
    /// records cannot authorize a write.
    pub(crate) fn matches_revision(&self, id: DocumentId, revision: Option<Revision<'_>>) -> bool {
        if id != self.id {
            return false;
        }
        match revision {
            None => self.generation == 0,
            Some(r) => {
                self.generation == r.generation && r.text.as_bytes() == self.draft.saved_bytes()
            }
        }
    }

    pub(crate) fn draft(&self) -> &Draft {
        &self.draft
    }

    pub(crate) fn text(&self) -> &str {
        self.draft.text()
    }

    pub(crate) fn generation(&self) -> u32 {
        self.generation
    }

    pub(crate) fn dirty(&self) -> bool {
        self.draft.dirty()
    }

    pub(crate) fn load_mailbox(&self) -> [u8; MAILBOX_SIZE] {
        self.draft.load_mailbox()
    }

    pub(crate) fn accepts_load(&self, frame: &[u8; FRAME_SIZE]) -> bool {
        self.draft.accepts_load(frame)
    }

    pub(crate) fn accept(
        &mut self,
        event: Event,
        frame: &[u8; FRAME_SIZE],
    ) -> Result<EditResult, ()> {
        self.draft.accept(event, frame)
    }

    pub(crate) fn saved(&mut self, generation: u32) -> bool {
        if self.generation.checked_add(1) != Some(generation) {
            return false;
        }
        self.generation = generation;
        self.draft.mark_saved();
        true
    }
}

fn supported(ch: u8) -> bool {
    ch.is_ascii_uppercase() || ch.is_ascii_digit() || ch == b' '
}

// Set 1 (translated) and native Set 2 make bytes only. Releases and extended
// sequences are handled by Space's existing decoder before this mapping.
pub(crate) fn character(translated: bool, byte: u8) -> Option<u8> {
    let codes = if translated {
        [
            0x1e, 0x30, 0x2e, 0x20, 0x12, 0x21, 0x22, 0x23, 0x17, 0x24, 0x25, 0x26, 0x32, 0x31,
            0x18, 0x19, 0x10, 0x13, 0x1f, 0x14, 0x16, 0x2f, 0x11, 0x2d, 0x15, 0x2c, 0x0b, 0x02,
            0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x39,
        ]
    } else {
        [
            0x1c, 0x32, 0x21, 0x23, 0x24, 0x2b, 0x34, 0x33, 0x43, 0x3b, 0x42, 0x4b, 0x3a, 0x31,
            0x44, 0x4d, 0x15, 0x2d, 0x1b, 0x2c, 0x3c, 0x2a, 0x1d, 0x22, 0x35, 0x1a, 0x45, 0x16,
            0x1e, 0x26, 0x25, 0x2e, 0x36, 0x3d, 0x3e, 0x46, 0x29,
        ]
    };
    codes
        .iter()
        .position(|&code| code == byte)
        .map(|i| b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789 "[i])
}

#[cfg(test)]
mod tests {
    use super::*;
    fn result(status: u8, text: &[u8]) -> [u8; FRAME_SIZE] {
        let mut frame = [0; FRAME_SIZE];
        frame[..3].copy_from_slice(&[1, status, text.len() as u8]);
        frame[4..4 + text.len()].copy_from_slice(text);
        frame
    }

    #[test]
    fn name_is_scoped_and_never_changes_the_content_revision() {
        use sorveth_note::names::{self, Name, NameState};
        let first = DocumentId::First;
        let second = DocumentId::Second;
        let revision = Revision {
            generation: 2,
            text: "NOTE 27A",
        };
        let mut doc = Document::from_revision(first, Some(revision)).unwrap();
        assert_eq!(doc.label(), "LOCAL NOTE 1");
        let custom = Name::new("DATA NOTES").unwrap();
        let name_revision = names::Revision {
            generation: 1,
            name: custom,
        };
        assert!(doc
            .set_name_revision(second, Ok(Some(name_revision)))
            .is_err());
        assert_eq!(doc.label(), "LOCAL NOTE 1");
        doc.set_name_revision(first, Ok(Some(name_revision)))
            .unwrap();
        assert_eq!(doc.label(), "DATA NOTES");
        assert_eq!(doc.name_revision(), Ok(Some(name_revision)));
        assert_eq!(doc.text(), revision.text);
        assert_eq!(doc.generation(), 2);
        assert!(doc.matches_revision(first, Some(revision)));
        assert!(!doc.dirty());
        let invalid = names::label(first, Err(sorveth_note::Error::Incompatible));
        assert_eq!(invalid.state, NameState::Invalid);
        doc.set_name_revision(first, Err(sorveth_note::Error::Incompatible))
            .unwrap();
        assert_eq!(doc.label(), "LOCAL NOTE 1");
        assert_eq!(doc.text(), revision.text);
        assert!(!doc.dirty());
    }

    #[test]
    fn committed_identity_and_baseline_are_checked_before_saving() {
        let first = DocumentId::First;
        let second = DocumentId::Second;
        let revision = Revision {
            generation: 3,
            text: "AB",
        };
        let mut doc = Document::from_revision(second, Some(revision)).unwrap();
        assert_eq!(doc.id(), second);
        assert!(doc.matches_revision(second, Some(revision)));
        assert!(!doc.matches_revision(first, Some(revision)));
        assert!(!doc.matches_revision(
            second,
            Some(Revision {
                generation: 3,
                text: "AC"
            })
        ));
        assert!(!doc.matches_revision(second, None));
        doc.accept(Event::Append(b'X'), &result(1, b"ABX")).unwrap();
        assert!(doc.matches_revision(second, Some(revision)));
        assert!(!doc.matches_revision(
            second,
            Some(Revision {
                generation: 3,
                text: "ABX"
            })
        ));
        assert!(doc.saved(4));
        assert!(!doc.matches_revision(second, Some(revision)));
        assert!(doc.matches_revision(
            second,
            Some(Revision {
                generation: 4,
                text: "ABX"
            })
        ));
        let blank = Document::from_revision(first, None).unwrap();
        assert!(blank.matches_revision(first, None));
        assert!(!blank.matches_revision(second, None));
    }

    #[test]
    fn only_load_carries_draft_and_acknowledgment_is_exact() {
        let doc = Document::from_revision(
            DocumentId::First,
            Some(Revision {
                generation: 3,
                text: "NOTE 27",
            }),
        )
        .unwrap();
        let input = doc.load_mailbox();
        assert_eq!(&input[..11], b"\x01\x06\x00\x07NOTE 27");
        assert!(input[11..].iter().all(|&b| b == 0));
        for (event, op, ch) in [(Event::Append(b'X'), 1, b'X'), (Event::Backspace, 2, 0)] {
            let input = event.mailbox();
            assert_eq!(input[..3], [1, op, ch]);
            assert!(input[3..].iter().all(|&b| b == 0));
        }
        let mut frame = result(6, b"NOTE 27");
        assert!(doc.accepts_load(&frame));
        for i in 0..FRAME_SIZE {
            frame[i] ^= 1;
            assert!(!doc.accepts_load(&frame));
            frame[i] ^= 1;
        }
    }

    #[test]
    fn bounded_document_and_save_generation() {
        let mut doc = Document::from_revision(DocumentId::First, None).unwrap();
        assert!(!doc.dirty());
        assert_eq!(
            doc.accept(Event::Backspace, &result(2, b"")),
            Ok(EditResult::Unchanged)
        );
        assert!(!doc.dirty());
        assert_eq!(&Event::Append(b'A').mailbox()[..4], &[1, 1, b'A', 0]);
        assert_eq!(
            doc.accept(Event::Append(b'A'), &result(1, b"A")),
            Ok(EditResult::Changed)
        );
        assert!(doc.accept(Event::Append(b'a'), &result(1, b"Aa")).is_err());
        assert!(!doc.saved(2));
        assert!(doc.dirty());
        assert!(doc.saved(1));
        assert!(!doc.dirty());
        let mut text = [b'0'; CAPACITY];
        text[0] = b'A';
        for n in 2..=CAPACITY {
            assert_eq!(
                doc.accept(Event::Append(b'0'), &result(1, &text[..n])),
                Ok(EditResult::Changed)
            );
        }
        assert_eq!(
            doc.accept(Event::Append(b'X'), &result(3, &text)),
            Ok(EditResult::Full)
        );
        assert_eq!(
            doc.accept(Event::Backspace, &result(1, &text[..CAPACITY - 1])),
            Ok(EditResult::Changed)
        );
        text[CAPACITY - 1] = b'Z';
        assert_eq!(
            doc.accept(Event::Append(b'Z'), &result(1, &text)),
            Ok(EditResult::Changed)
        );
        assert!(doc.saved(2));
        assert_eq!(doc.text().len(), CAPACITY);
        assert!(Document::from_revision(
            DocumentId::First,
            Some(Revision {
                generation: 2,
                text: "unsupported"
            })
        )
        .is_err());
    }

    #[test]
    fn dirty_tracks_exact_committed_revision_not_edit_history() {
        let mut doc = Document::from_revision(
            DocumentId::First,
            Some(Revision {
                generation: 5,
                text: "AB",
            }),
        )
        .unwrap();
        assert_eq!(
            doc.accept(Event::Backspace, &result(1, b"A")),
            Ok(EditResult::Changed)
        );
        assert!(doc.dirty());
        assert_eq!(
            doc.accept(Event::Append(b'C'), &result(1, b"AC")),
            Ok(EditResult::Changed)
        );
        assert!(doc.dirty()); // Equal length is not equal content.
        assert!(!doc.saved(7));
        assert!(doc.dirty());
        assert_eq!(
            doc.accept(Event::Backspace, &result(1, b"A")),
            Ok(EditResult::Changed)
        );
        assert_eq!(
            doc.accept(Event::Append(b'B'), &result(1, b"AB")),
            Ok(EditResult::Changed)
        );
        assert!(!doc.dirty());
        assert_eq!(doc.generation(), 5);
        assert_eq!(
            doc.accept(Event::Append(b'X'), &result(1, b"ABX")),
            Ok(EditResult::Changed)
        );
        assert!(doc.saved(6));
        assert!(!doc.dirty());
        assert_eq!(
            doc.accept(Event::Backspace, &result(1, b"AB")),
            Ok(EditResult::Changed)
        );
        assert!(doc.dirty()); // The accepted save established a new baseline.
        assert!(doc.accept(Event::Append(b'X'), &result(1, b"ABY")).is_err());
        assert!(doc.dirty());
        assert_eq!(
            doc.accept(Event::Append(b'X'), &result(1, b"ABX")),
            Ok(EditResult::Changed)
        );
        assert!(!doc.dirty());

        let mut blank = Document::from_revision(DocumentId::First, None).unwrap();
        assert_eq!(
            blank.accept(Event::Append(b'Z'), &result(1, b"Z")),
            Ok(EditResult::Changed)
        );
        assert!(blank.dirty());
        assert_eq!(
            blank.accept(Event::Backspace, &result(1, b"")),
            Ok(EditResult::Changed)
        );
        assert!(!blank.dirty());
        assert_eq!(blank.generation(), 0);
    }

    #[test]
    fn malformed_client_frames_are_atomic_refusals() {
        let mut doc = Document::from_revision(
            DocumentId::First,
            Some(Revision {
                generation: 7,
                text: "ABC",
            }),
        )
        .unwrap();
        let event = Event::Append(b'D');
        let valid = result(1, b"ABCD");
        for (index, value) in [
            (0, 2),
            (1, 2),
            (2, 73),
            (3, 1),
            (4, b'X'),
            (7, b'E'),
            (8, b'A'),
            (132, 1),
        ] {
            let mut bad = valid;
            bad[index] = value;
            assert!(doc.accept(event, &bad).is_err());
            assert_eq!(doc.text(), "ABC");
            assert_eq!(doc.generation(), 7);
            assert!(!doc.dirty());
        }
        assert_eq!(doc.accept(event, &valid), Ok(EditResult::Changed));
        assert_eq!(doc.text(), "ABCD");
        assert_eq!(doc.generation(), 7);
        assert!(doc.dirty());
        assert!(doc.accept(Event::Backspace, &result(1, b"XBC")).is_err());
        assert_eq!(doc.text(), "ABCD");
    }

    #[test]
    fn both_scan_sets_map_text_and_not_function_keys() {
        for (one, two, ch) in [
            (0x1e, 0x1c, b'A'),
            (0x30, 0x32, b'B'),
            (0x31, 0x31, b'N'),
            (0x39, 0x29, b' '),
            (0x02, 0x16, b'1'),
        ] {
            assert_eq!(character(true, one), Some(ch));
            assert_eq!(character(false, two), Some(ch));
        }
        assert_eq!(character(true, 0x3c), None);
        assert_eq!(character(false, 0x06), None);
    }
}
