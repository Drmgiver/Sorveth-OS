//! Feature-only trusted Space UI over the scoped file catalog.
//! The browser snapshot is presentation, not authority. It never exports
//! a file handle or any extent to the linked CPL3 Notes client.
use super::{Action, Scene, Surface, FOCUSED, INK, TEXT};
use crate::{
    catalog_note::{CatalogNote, Error as NoteError},
    catalog_service::Service,
    note_editor::{EditResult, Event, CAPACITY},
};
use sorveth_cap::Rights;
use sorveth_note::{
    catalog::{Catalog, File, MAX_FILES, MAX_NAME},
    catalog_io::BlockDevice,
};

const ROW_HEIGHT: u32 = 22;
const BROWSER_HEIGHT: u32 = 42 + MAX_FILES as u32 * ROW_HEIGHT;
const CANCEL: usize = MAX_FILES;
const ROW_KEYS: [&str; MAX_FILES] = ["1", "2", "3", "4", "5", "6", "7", "8"];

/// Name display preserves supported ASCII, and visibly substitutes a
/// question mark for each unsupported character. The immutable numeric
/// file ID is displayed separately so similar rendered names are distinct.
fn display_name(name: &str) -> ([u8; MAX_NAME], usize) {
    let mut bytes = [0; MAX_NAME];
    let mut len = 0;
    for ch in name.chars().take(MAX_NAME) {
        bytes[len] = if ch.is_ascii_alphanumeric() || ch == ' ' {
            ch as u8
        } else {
            b'?'
        };
        len += 1;
    }
    (bytes, len)
}

fn decimal(mut id: u32) -> ([u8; 10], usize) {
    let mut digits = [b'0'; 10];
    let mut start = digits.len();
    loop {
        start -= 1;
        digits[start] = b'0' + (id % 10) as u8;
        id /= 10;
        if id == 0 {
            return (digits, start);
        }
    }
}

pub(super) struct Browser {
    entries: [Option<File>; MAX_FILES],
    pressed: Option<usize>,
}

impl Browser {
    fn new(catalog: Catalog) -> Self {
        let mut entries = [None; MAX_FILES];
        for (slot, file) in entries.iter_mut().zip(catalog.files()) {
            *slot = Some(*file);
        }
        Self {
            entries,
            pressed: None,
        }
    }

    fn frame(width: u32, height: u32) -> (u32, u32, u32) {
        (width / 4 + 26, height / 4, width / 2)
    }

    fn hit(x: u32, y: u32, width: u32, height: u32) -> Option<usize> {
        let (left, top, w) = Self::frame(width, height);
        if !(left + 2..left + w - 2).contains(&x) {
            return None;
        }
        let offset = y.checked_sub(top)?;
        if (24 + MAX_FILES as u32 * ROW_HEIGHT..BROWSER_HEIGHT - 2).contains(&offset) {
            return Some(CANCEL);
        }
        let delta = offset.checked_sub(24)?;
        let row = (delta / ROW_HEIGHT) as usize;
        (row < MAX_FILES && delta % ROW_HEIGHT < ROW_HEIGHT - 1).then_some(row)
    }

    pub(super) fn pointer(
        &mut self,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
        held: bool,
        was_held: bool,
    ) -> Option<Action> {
        let row = Self::hit(x, y, width, height);
        if held && !was_held {
            self.pressed = row;
        } else if held && self.pressed != row {
            self.pressed = None;
        } else if !held {
            let armed = self.pressed.take();
            if was_held && armed == row {
                return match armed {
                    Some(CANCEL) => Some(Action::CloseFocused),
                    Some(row) => Some(Action::BrowseRow(row)),
                    None => None,
                };
            }
        }
        None
    }

    fn selected(&self, row: usize) -> Option<File> {
        self.entries.get(row).copied().flatten()
    }

    pub(super) fn draw(&self, width: u32, height: u32, surface: &mut impl Surface) {
        let (x, y, w) = Self::frame(width, height);
        surface.rect(x, y, w, BROWSER_HEIGHT, FOCUSED);
        surface.rect(x + 2, y + 2, w - 4, BROWSER_HEIGHT - 4, INK);
        surface.text(x + 8, y + 8, "SAVED FILES", 2, FOCUSED);
        for (row, entry) in self.entries.iter().enumerate() {
            let top = y + 26 + row as u32 * ROW_HEIGHT;
            surface.text(x + 8, top, ROW_KEYS[row], 1, FOCUSED);
            if let Some(file) = entry {
                let (bytes, len) = display_name(file.name());
                surface.text(
                    x + 20,
                    top,
                    core::str::from_utf8(&bytes[..len]).unwrap(),
                    1,
                    TEXT,
                );
                surface.text(x + 20, top + 9, "ID", 1, FOCUSED);
                let (digits, start) = decimal(file.id());
                surface.text(
                    x + 38,
                    top + 9,
                    core::str::from_utf8(&digits[start..]).unwrap(),
                    1,
                    TEXT,
                );
                surface.text(
                    x + 112,
                    top + 9,
                    if file.len() as usize > CAPACITY {
                        "TOO LARGE"
                    } else {
                        "OPEN NOTE"
                    },
                    1,
                    FOCUSED,
                );
            } else {
                surface.text(x + 20, top, "EMPTY", 1, TEXT);
            }
        }
        surface.text(
            x + 8,
            y + 28 + MAX_FILES as u32 * ROW_HEIGHT,
            "ESC CANCEL",
            1,
            TEXT,
        );
    }
}

pub(super) struct NoteView {
    name: [u8; MAX_NAME],
    name_len: usize,
    body: [u8; CAPACITY],
    body_len: usize,
}

impl NoteView {
    fn from_note(note: &CatalogNote) -> Self {
        let (name, name_len) = display_name(note.name());
        let mut body = [0; CAPACITY];
        let body_len = note.text().len();
        body[..body_len].copy_from_slice(note.text().as_bytes());
        Self {
            name,
            name_len,
            body,
            body_len,
        }
    }

    pub(super) fn draw(
        &self,
        x: u32,
        y: u32,
        width: u32,
        height: u32,
        status: &str,
        surface: &mut impl Surface,
    ) {
        // Two-scale title for short names, one for the longer file names.
        let scale = if self.name_len * 12 <= (width / 2 - 28) as usize {
            2
        } else {
            1
        };
        surface.text(
            x + 14,
            y + 36,
            core::str::from_utf8(&self.name[..self.name_len]).unwrap(),
            scale,
            FOCUSED,
        );
        for (line, bytes) in self.body[..self.body_len].chunks(18).enumerate() {
            surface.text(
                x + 14,
                y + 57 + line as u32 * 16,
                core::str::from_utf8(bytes).unwrap(),
                2,
                TEXT,
            );
        }
        surface.text(x + 14, y + height / 2 - 16, status, 1, FOCUSED);
    }
}

#[derive(Default)]
pub(super) struct View {
    pub(super) browser: Option<Browser>,
    pub(super) note: Option<NoteView>,
    pub(super) status: &'static str,
}

#[derive(Default)]
pub(super) struct Controller {
    note: Option<CatalogNote>,
    ledger: Option<(u64, usize)>,
}

impl Controller {
    fn ledger() -> (u64, usize) {
        (
            crate::FRAME_POOL
                .status()
                .unwrap_or_else(|_| crate::halt_forever())
                .available_pages,
            crate::FRAME_POOL
                .claim_count()
                .unwrap_or_else(|_| crate::halt_forever()),
        )
    }

    fn verify_reclaimed(&mut self) {
        if self.ledger.take() != Some(Self::ledger()) {
            crate::halt_forever();
        }
        crate::serial::write_line("SORVETH CATALOG SPACE: native root reclaimed");
    }

    fn status(scene: &mut Scene, status: &'static str, mark: &'static str) {
        scene.catalog.status = status;
        crate::serial::write_line(mark);
    }
    fn refresh(&self, scene: &mut Scene) {
        scene.catalog.note = self.note.as_ref().map(NoteView::from_note);
    }

    fn open<B: BlockDevice>(
        &mut self,
        scene: &mut Scene,
        service: &mut Service<'_, B>,
        chosen: File,
    ) {
        if self.note.is_some() {
            Self::status(
                scene,
                "CLOSE NOTE FIRST",
                "SORVETH CATALOG SPACE: open refused active note",
            );
            return;
        }
        // Reconcile the exact clicked inventory entry, never reuse a row
        // ordinal after a changed catalog. The client receives only a draft.
        if service
            .inventory()
            .ok()
            .and_then(|c| c.find(chosen.id()).copied())
            != Some(chosen)
        {
            Self::status(
                scene,
                "STORAGE CHANGED",
                "SORVETH CATALOG SPACE: stale selection refused",
            );
            return;
        }
        let Ok(grant) = service.grant(chosen.id(), Rights::READ | Rights::WRITE) else {
            Self::status(
                scene,
                "STORAGE REFUSED",
                "SORVETH CATALOG SPACE: grant refused",
            );
            return;
        };
        self.ledger = Some(Self::ledger());
        match CatalogNote::open(service, grant) {
            Ok(note) => {
                if note.id() != chosen.id() {
                    crate::halt_forever();
                }
                self.note = Some(note);
                scene.board = None;
                scene.opened[0] |= 1;
                scene.focus[0] = 0;
                self.refresh(scene);
                Self::status(
                    scene,
                    "LOADED FROM DISK",
                    "SORVETH CATALOG SPACE: native note opened",
                );
            }
            Err(error) => {
                if service.revoke(grant).is_err() {
                    crate::halt_forever();
                }
                self.verify_reclaimed();
                if matches!(error, NoteError::Unsupported) {
                    Self::status(
                        scene,
                        "UNSUPPORTED FILE",
                        "SORVETH CATALOG SPACE: unsupported file refused",
                    );
                } else {
                    Self::status(
                        scene,
                        "STORAGE REFUSED",
                        "SORVETH CATALOG SPACE: open refused",
                    );
                }
            }
        }
    }

    fn close<B: BlockDevice>(&mut self, scene: &mut Scene, service: &mut Service<'_, B>) -> bool {
        let Some(note) = self.note.take() else {
            return true;
        };
        let dirty = note.dirty();
        match note.close(service) {
            Ok(()) => {
                self.verify_reclaimed();
                self.refresh(scene);
                Self::status(scene, "", "SORVETH CATALOG SPACE: note closed");
                true
            }
            Err(note) => {
                self.note = Some(note);
                Self::status(
                    scene,
                    if dirty {
                        "SAVE OR F3 DISCARD"
                    } else {
                        "CLOSE REFUSED"
                    },
                    "SORVETH CATALOG SPACE: close refused",
                );
                false
            }
        }
    }

    // False delegates workspace-only actions to the established scene.
    pub(super) fn handle<B: BlockDevice>(
        &mut self,
        scene: &mut Scene,
        service: &mut Service<'_, B>,
        action: Action,
    ) -> bool {
        if scene.catalog.browser.is_some() {
            match action {
                Action::CloseFocused => {
                    scene.catalog.browser = None;
                    crate::serial::write_line("SORVETH CATALOG SPACE: browser cancelled");
                }
                Action::BrowseRow(row) => {
                    let Some(file) = scene.catalog.browser.as_ref().and_then(|b| b.selected(row))
                    else {
                        crate::serial::write_line("SORVETH CATALOG SPACE: empty row refused");
                        return true;
                    };
                    scene.catalog.browser = None;
                    self.open(scene, service, file);
                }
                _ => {}
            }
            return true;
        }
        match action {
            Action::BrowseNotes if scene.active == 0 => {
                if self.note.is_some() {
                    scene.focus[0] = 0;
                    Self::status(
                        scene,
                        "CLOSE NOTE FIRST",
                        "SORVETH CATALOG SPACE: browse refused active note",
                    );
                } else if let Ok(catalog) = service.inventory() {
                    scene.catalog.browser = Some(Browser::new(catalog));
                    scene.drag = None;
                    crate::serial::write_line("SORVETH CATALOG SPACE: browser opened");
                } else {
                    Self::status(
                        scene,
                        "STORAGE REFUSED",
                        "SORVETH CATALOG SPACE: browse refused",
                    );
                }
            }
            Action::BrowseNotes
            | Action::BrowseRow(_)
            | Action::BrowseNew
            | Action::OpenNote(_)
            | Action::CreateNote(_)
            | Action::NoteRename
            | Action::RenameConfirm => {}
            Action::NoteChar(_) | Action::NoteBackspace if scene.note_focused() => {
                let note = self.note.as_mut().unwrap();
                let event = match action {
                    Action::NoteChar(ch) => Event::Append(ch),
                    _ => Event::Backspace,
                };
                let status = match note.edit(event) {
                    Ok(EditResult::Changed) if note.dirty() => "UNSAVED",
                    Ok(EditResult::Changed) => "NO CHANGES",
                    Ok(EditResult::Full) => "NOTE FULL",
                    Ok(EditResult::Unchanged) if note.dirty() => "UNSAVED",
                    Ok(EditResult::Unchanged) => "NO CHANGES",
                    Err(()) => "EDIT REFUSED",
                };
                self.refresh(scene);
                Self::status(scene, status, "SORVETH CATALOG SPACE: native edit");
            }
            Action::NoteSave if scene.note_focused() => {
                match self.note.as_mut().unwrap().save(service) {
                    Ok(true) => {
                        Self::status(scene, "SAVED TO DISK", "SORVETH CATALOG SPACE: saved")
                    }
                    Ok(false) => Self::status(
                        scene,
                        "NO CHANGES",
                        "SORVETH CATALOG SPACE: unchanged save skipped",
                    ),
                    Err(_) => {
                        Self::status(scene, "SAVE FAILED", "SORVETH CATALOG SPACE: save refused")
                    }
                }
                self.refresh(scene);
            }
            Action::NoteReload if scene.note_focused() => {
                match self.note.as_mut().unwrap().reload(service) {
                    Ok(()) => {
                        Self::status(scene, "LOADED FROM DISK", "SORVETH CATALOG SPACE: reloaded")
                    }
                    Err(_) => Self::status(
                        scene,
                        "RELOAD FAILED",
                        "SORVETH CATALOG SPACE: reload refused",
                    ),
                }
                self.refresh(scene);
            }
            Action::CloseFocused if scene.note_focused() => {
                if self.close(scene, service) {
                    scene.close_focused();
                }
            }
            Action::OpenBoard if scene.active == 0 && self.note.is_some() => {
                scene.focus[0] = 0;
                if self.close(scene, service) {
                    let Some(frame) = (unsafe { crate::process_roots::run_space_board(None) })
                    else {
                        crate::halt_forever();
                    };
                    scene.show_board(frame);
                }
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn browse_pointer_requires_same_press_release_and_bounded_rows() {
        let mut browser = Browser {
            entries: [None; MAX_FILES],
            pressed: None,
        };
        let (x, y, _) = Browser::frame(800, 600);
        let p = |b: &mut Browser, row, down, previous| {
            b.pointer(x + 5, y + 25 + row * ROW_HEIGHT, 800, 600, down, previous)
        };
        assert_eq!(p(&mut browser, 0, true, false), None);
        assert_eq!(p(&mut browser, 1, true, true), None);
        assert_eq!(p(&mut browser, 0, false, true), None);
        assert_eq!(p(&mut browser, 7, true, false), None);
        assert_eq!(p(&mut browser, 7, false, true), Some(Action::BrowseRow(7)));
        assert_eq!(browser.selected(8), None);
        assert_eq!(
            Browser::hit(x + 5, y + 24 + 8 * ROW_HEIGHT, 800, 600),
            Some(CANCEL)
        );
        assert_eq!(Browser::hit(x - 1, y + 25, 800, 600), None);
    }
    #[test]
    fn browser_carries_exact_catalog_identity_not_slot_number() {
        use sorveth_note::{catalog, SLOT_SIZE};
        let g = catalog::Geometry::new(*b"SORVETH-SPACE-01", 64).unwrap();
        let mut slots = [[0; SLOT_SIZE]; 2];
        let p = catalog::format(g, &slots).unwrap();
        slots[p.index] = p.metadata;
        for name in ["Alpha", "Beta"] {
            let p = catalog::put(g, &slots, None, name, b"NOTE").unwrap();
            slots[p.index] = p.metadata;
        }
        let before = Browser::new(catalog::open(g, &slots).unwrap());
        let old = before.selected(0).unwrap();
        assert_eq!(old.id(), 1);
        let p = catalog::remove(g, &slots, 1).unwrap();
        slots[p.index] = p.metadata;
        let p = catalog::put(g, &slots, None, "New", b"NEW").unwrap();
        slots[p.index] = p.metadata;
        let now = catalog::open(g, &slots).unwrap();
        assert!(now.find(old.id()).is_none());
        let after = Browser::new(now);
        assert_eq!(after.selected(0).unwrap().id(), 3);
        assert_eq!(after.selected(1).unwrap().id(), 2);
        assert_eq!(before.selected(0), Some(old));
    }
    #[test]
    fn name_display_and_identity_are_bounded() {
        let (bytes, len) = display_name("Alpha é");
        assert_eq!(&bytes[..len], b"Alpha ?");
        let (num, start) = decimal(u32::MAX);
        assert_eq!(&num[start..], b"4294967295");
    }
}
