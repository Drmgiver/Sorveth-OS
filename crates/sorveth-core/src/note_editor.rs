//! First editor document model, intentionally small ASCII until native text
//! input and Unicode rendering exist. The disk record itself supports UTF-8.
use sorveth_note::Revision;

pub(crate) const CAPACITY: usize = 72;

pub(crate) struct Document {
    bytes: [u8; CAPACITY],
    len: usize,
    generation: u32,
    dirty: bool,
}

impl Document {
    pub(crate) fn from_revision(revision: Option<Revision<'_>>) -> Result<Self, ()> {
        let (text, generation) = revision.map_or(("", 0), |r| (r.text, r.generation));
        if text.len() > CAPACITY || !text.bytes().all(supported) {
            // Never turn an unsupported saved note into an empty draft.
            return Err(());
        }
        let mut bytes = [0; CAPACITY];
        bytes[..text.len()].copy_from_slice(text.as_bytes());
        Ok(Self {
            bytes,
            len: text.len(),
            generation,
            dirty: false,
        })
    }

    pub(crate) fn text(&self) -> &str {
        core::str::from_utf8(&self.bytes[..self.len]).expect("checked ASCII")
    }

    pub(crate) fn generation(&self) -> u32 {
        self.generation
    }
    pub(crate) fn dirty(&self) -> bool {
        self.dirty
    }
    pub(crate) fn append(&mut self, ch: u8) -> bool {
        if !supported(ch) || self.len == CAPACITY {
            return false;
        }
        self.bytes[self.len] = ch;
        self.len += 1;
        self.dirty = true;
        true
    }
    pub(crate) fn backspace(&mut self) {
        if self.len > 0 {
            self.len -= 1;
            self.bytes[self.len] = 0;
            self.dirty = true;
        }
    }
    pub(crate) fn saved(&mut self, generation: u32) -> bool {
        if self.generation.checked_add(1) != Some(generation) {
            return false;
        }
        self.generation = generation;
        self.dirty = false;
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
    #[test]
    fn bounded_document_and_save_generation() {
        let mut doc = Document::from_revision(None).unwrap();
        assert!(!doc.dirty());
        assert!(doc.append(b'A'));
        assert!(!doc.append(b'a'));
        assert!(!doc.saved(2));
        assert!(doc.dirty());
        assert!(doc.saved(1));
        assert!(!doc.dirty());
        for _ in 1..CAPACITY {
            assert!(doc.append(b'0'));
        }
        assert!(!doc.append(b'X'));
        doc.backspace();
        assert!(doc.append(b'Z'));
        assert!(doc.saved(2));
        assert_eq!(doc.text().len(), CAPACITY);
        assert!(Document::from_revision(Some(Revision {
            generation: 2,
            text: "unsupported"
        }))
        .is_err());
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
