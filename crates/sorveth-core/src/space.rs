//! QEMU-only native Space experiment. The bounded scene model is independent
//! of input and rendering; it is not a window-server or a user-space ABI.

#[cfg(feature = "qemu-note-editor")]
use sorveth_note::{names, DocumentId};

#[cfg(feature = "qemu-catalog-space")]
#[path = "catalog_space.rs"]
mod catalog_ui;

const DESK: u32 = 0x101827;
const RAIL: u32 = 0x1d2a3c;
const FOCUSED: u32 = 0x49dfc2;
const UNFOCUSED: u32 = 0x46617e;
const INK: u32 = 0x121e2f;
const TEXT: u32 = 0xeaf3fc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    FocusNext,
    SwitchSpace,
    AdvanceBoard,
    CloseFocused,
    OpenBoard,
    #[cfg(feature = "qemu-note-editor")]
    OpenNote(DocumentId),
    #[cfg(feature = "qemu-note-editor")]
    NoteChar(u8),
    #[cfg(feature = "qemu-note-editor")]
    NoteBackspace,
    #[cfg(feature = "qemu-note-editor")]
    NoteSave,
    #[cfg(feature = "qemu-note-editor")]
    NoteReload,
    #[cfg(feature = "qemu-note-editor")]
    NoteRename,
    #[cfg(feature = "qemu-note-editor")]
    RenameConfirm,
    #[cfg(feature = "qemu-note-editor")]
    BrowseNotes,
    #[cfg(feature = "qemu-note-editor")]
    BrowseRow(usize),
    #[cfg(feature = "qemu-note-editor")]
    BrowseNew,
    #[cfg(feature = "qemu-catalog-space")]
    DeleteFile,
    #[cfg(feature = "qemu-catalog-space")]
    CopyFile,
    #[cfg(feature = "qemu-catalog-space")]
    FileInfo,
    #[cfg(feature = "qemu-catalog-space")]
    StorageInfo,
    #[cfg(feature = "qemu-note-editor")]
    CreateNote(DocumentId),
}

// This capability has no app mailbox representation. Its fields are
// private to the trusted Space UI; confirmation consumes the dialog.
#[cfg(feature = "qemu-note-editor")]
pub(crate) struct RenamePermit {
    id: DocumentId,
    baseline: Option<names::Revision>,
    name: names::Name,
}

#[cfg(feature = "qemu-note-editor")]
impl RenamePermit {
    pub(crate) fn into_scope(self) -> (DocumentId, Option<names::Revision>, names::Name) {
        (self.id, self.baseline, self.name)
    }
}

#[cfg(feature = "qemu-note-editor")]
struct RenameDialog {
    id: DocumentId,
    baseline: Option<names::Revision>,
    bytes: [u8; names::MAX_NAME_BYTES],
    len: usize,
}

#[cfg(feature = "qemu-note-editor")]
impl RenameDialog {
    fn start(doc: &crate::note_editor::Document) -> Option<Self> {
        (doc.generation() != 0).then_some(())?;
        Some(Self {
            id: doc.id(),
            baseline: doc.name_revision().ok()?,
            bytes: [0; names::MAX_NAME_BYTES],
            len: 0,
        })
    }

    fn text(&self) -> &str {
        core::str::from_utf8(&self.bytes[..self.len]).expect("validated input")
    }

    fn append(&mut self, ch: u8) {
        if self.len < self.bytes.len()
            && (ch.is_ascii_uppercase() || ch.is_ascii_digit() || ch == b' ')
        {
            self.bytes[self.len] = ch;
            self.len += 1;
        }
    }

    fn backspace(&mut self) {
        if self.len != 0 {
            self.len -= 1;
            self.bytes[self.len] = 0;
        }
    }

    fn confirm(self) -> Option<RenamePermit> {
        Some(RenamePermit {
            id: self.id,
            baseline: self.baseline,
            name: names::Name::new(self.text())?,
        })
    }
}

// A separate, read-only desktop capability. No client app can mint it;
// selected entries still use the usual document-scoped Open permit.
#[cfg(feature = "qemu-note-editor")]
pub(crate) struct BrowsePermit(());

#[cfg(feature = "qemu-note-editor")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BrowseEntry {
    Saved(names::Label),
    Empty,
    Refused,
}

#[cfg(feature = "qemu-note-editor")]
struct NoteBrowser {
    entries: [BrowseEntry; DocumentId::ALL.len()],
    pressed_row: Option<usize>,
    creating: bool,
}

#[cfg(feature = "qemu-note-editor")]
impl NoteBrowser {
    fn new(entries: [BrowseEntry; DocumentId::ALL.len()]) -> Self {
        Self {
            entries,
            pressed_row: None,
            creating: false,
        }
    }

    fn for_creation(entries: [BrowseEntry; DocumentId::ALL.len()]) -> Self {
        Self {
            creating: true,
            ..Self::new(entries)
        }
    }

    // Match the drawn modal; the entry count is also the cancel index.
    fn hit(x: u32, y: u32, width: u32, height: u32) -> Option<usize> {
        let left = width / 4 + 26;
        let top = height / 4;
        if !(left + 2..left + width / 2 - 2).contains(&x) {
            return None;
        }
        let y = y.checked_sub(top)?;
        let count = DocumentId::ALL.len();
        let footer = 37 + count as u32 * 41;
        if (footer..=footer + 20).contains(&y) {
            return Some(count);
        }
        let delta = y.checked_sub(32)?;
        let row = (delta / 41) as usize;
        (row < count && delta % 41 < 40).then_some(row)
    }

    // Activate only on a matched press/release, never a held button
    // arriving from a different window or a drag across a row boundary.
    fn pointer(&mut self, row: Option<usize>, pressed: bool, was_pressed: bool) -> Option<Action> {
        if pressed && !was_pressed {
            self.pressed_row = row;
        } else if pressed && self.pressed_row != row {
            self.pressed_row = None;
        } else if !pressed {
            let armed = self.pressed_row.take();
            if was_pressed && armed == row {
                return match armed {
                    Some(row) if row < DocumentId::ALL.len() => Some(Action::BrowseRow(row)),
                    Some(row) if row == DocumentId::ALL.len() => Some(Action::CloseFocused),
                    _ => None,
                };
            }
        }
        None
    }

    fn select(&self, row: usize) -> Option<Action> {
        match (self.creating, self.entries.get(row)?) {
            (false, BrowseEntry::Saved(label)) => Some(Action::OpenNote(label.id)),
            (true, BrowseEntry::Empty) => Some(Action::CreateNote(DocumentId::ALL[row])),
            _ => None,
        }
    }
}

#[cfg(feature = "qemu-note-editor")]
fn can_create_blank(doc: &crate::note_editor::Document) -> bool {
    doc.generation() == 0 && doc.name_revision() == Ok(None)
}

trait Surface {
    fn rect(&mut self, x: u32, y: u32, w: u32, h: u32, color: u32);
    fn text(&mut self, x: u32, y: u32, text: &str, scale: u32, color: u32);
}

// QEMU client output, not a stable app ABI. The loader copies only the
// fixed frame and its selection byte from the audited private data page.
pub(crate) struct ClientFrame([u8; 132], u8);

impl ClientFrame {
    pub(crate) fn parse(bytes: [u8; 132], selection: u8) -> Option<Self> {
        let (header, pixels) = bytes.split_at(4);
        if header != [1, 16, 8, 16] || selection > 4 || pixels.iter().any(|&p| p > 3) {
            return None;
        }
        Some(Self(bytes, selection))
    }

    fn draw(&self, x: u32, y: u32, surface: &mut impl Surface) {
        let palette = [INK, 0x49dfc2, 0xf8be72, 0x9d9bf4];
        for (i, &color) in self.0[4..].iter().enumerate() {
            surface.rect(
                x + i as u32 % 16 * 4,
                y + i as u32 / 16 * 4,
                4,
                4,
                palette[color as usize],
            );
        }
    }
}

struct Scene {
    active: usize,
    opened: [u8; 2],
    focus: [usize; 2],
    positions: [[Option<(u32, u32)>; 2]; 2],
    pointer: Option<(u32, u32)>,
    pressed: bool,
    drag: Option<(usize, u32, u32)>,
    board: Option<ClientFrame>,
    #[cfg(feature = "qemu-note-editor")]
    note: Option<crate::note_editor::Document>,
    #[cfg(feature = "qemu-note-editor")]
    note_status: &'static str,
    #[cfg(feature = "qemu-note-editor")]
    rename: Option<RenameDialog>,
    #[cfg(feature = "qemu-note-editor")]
    browser: Option<NoteBrowser>,
    #[cfg(feature = "qemu-catalog-space")]
    catalog: catalog_ui::View,
}

impl Default for Scene {
    fn default() -> Self {
        Self {
            active: 0,
            opened: [0b11; 2],
            focus: [0; 2],
            positions: [[None; 2]; 2],
            pointer: None,
            pressed: false,
            drag: None,
            board: None,
            #[cfg(feature = "qemu-note-editor")]
            note: None,
            #[cfg(feature = "qemu-note-editor")]
            note_status: "",
            #[cfg(feature = "qemu-note-editor")]
            rename: None,
            #[cfg(feature = "qemu-note-editor")]
            browser: None,
            #[cfg(feature = "qemu-catalog-space")]
            catalog: catalog_ui::View::default(),
        }
    }
}

impl Scene {
    fn is_open(&self, id: usize) -> bool {
        self.opened[self.active] & (1 << id) != 0
    }

    fn focused(&self) -> Option<usize> {
        let id = self.focus[self.active];
        self.is_open(id).then_some(id)
    }

    fn show_board(&mut self, frame: ClientFrame) {
        debug_assert_eq!(self.active, 0);
        self.board = Some(frame);
        #[cfg(feature = "qemu-note-editor")]
        {
            self.note = None;
            self.note_status = "";
        }
        self.opened[0] |= 1;
        self.focus[0] = 0;
    }

    fn close_focused(&mut self) {
        let Some(id) = self.focused() else {
            return;
        };
        #[cfg(feature = "qemu-note-editor")]
        if self.active == 0 && id == 0 {
            if self.note.as_ref().is_some_and(|doc| doc.dirty()) {
                self.note_status = "SAVE OR F3 DISCARD";
                return;
            }
            self.note = None;
            self.note_status = "";
        }
        self.opened[self.active] &= !(1 << id);
        self.positions[self.active][id] = None;
        self.focus[self.active] = id ^ 1;
        self.drag = None;
        if self.active == 0 && id == 0 {
            self.board = None;
        }
    }

    fn apply(&mut self, action: Action) {
        match action {
            Action::FocusNext => {
                let other = self.focus[self.active] ^ 1;
                if self.is_open(other) {
                    self.focus[self.active] = other;
                }
            }
            Action::SwitchSpace => {
                self.active ^= 1;
                self.drag = None;
            }
            Action::CloseFocused => self.close_focused(),
            Action::AdvanceBoard | Action::OpenBoard => {}
            #[cfg(feature = "qemu-catalog-space")]
            Action::DeleteFile | Action::CopyFile | Action::FileInfo | Action::StorageInfo => {}
            #[cfg(feature = "qemu-note-editor")]
            Action::OpenNote(_)
            | Action::NoteChar(_)
            | Action::NoteBackspace
            | Action::NoteSave
            | Action::NoteReload
            | Action::NoteRename
            | Action::RenameConfirm
            | Action::BrowseNotes
            | Action::BrowseRow(_)
            | Action::BrowseNew
            | Action::CreateNote(_) => {}
        }
    }

    #[cfg(feature = "qemu-note-editor")]
    fn note_focused(&self) -> bool {
        let open = self.note.is_some();
        #[cfg(feature = "qemu-catalog-space")]
        let open = open || self.catalog.note.is_some();
        self.active == 0 && self.focused() == Some(0) && open
    }

    #[cfg(feature = "qemu-note-editor")]
    fn show_note(&mut self, note: crate::note_editor::Document) {
        self.board = None;
        self.note_status = if note.generation() == 0 {
            "NEW NOTE"
        } else {
            "LOADED FROM DISK"
        };
        self.note = Some(note);
        self.opened[0] |= 1;
        self.focus[0] = 0;
    }

    fn board_selection(&self) -> Option<u8> {
        if self.active == 0 && self.focused() == Some(0) {
            self.board.as_ref().map(|frame| frame.1)
        } else {
            None
        }
    }

    fn position(&self, id: usize, w: u32, h: u32) -> (u32, u32) {
        self.positions[self.active][id].unwrap_or((
            w / 4 + 20 + id as u32 * (w / 8),
            h / 8 + 24 + id as u32 * (h / 8),
        ))
    }

    fn pointer_event(&mut self, event: PointerEvent, w: u32, h: u32) -> Option<Action> {
        let (x, y) = self.pointer.unwrap_or((w / 4, 0));
        let x = (x as i32 + event.dx).clamp(0, w as i32 - 1) as u32;
        let y = (y as i32 + event.dy).clamp(0, h as i32 - 1) as u32;
        self.pointer = Some((x, y));
        #[cfg(feature = "qemu-catalog-space")]
        if self.catalog.name_dialog.is_some()
            || self.catalog.info_dialog.is_some()
            || self.catalog.storage_dialog.is_some()
        {
            self.pressed = event.left;
            self.drag = None;
            return None;
        }
        #[cfg(feature = "qemu-catalog-space")]
        if let Some(browser) = self.catalog.browser.as_mut() {
            let action = browser.pointer(x, y, w, h, event.left, self.pressed);
            self.pressed = event.left;
            self.drag = None;
            return action;
        }
        #[cfg(feature = "qemu-note-editor")]
        if let Some(browser) = self.browser.as_mut() {
            let action = browser.pointer(NoteBrowser::hit(x, y, w, h), event.left, self.pressed);
            self.pressed = event.left;
            self.drag = None;
            return action;
        }
        #[cfg(feature = "qemu-note-editor")]
        if self.rename.is_some() {
            self.pressed = event.left;
            self.drag = None;
            return None;
        }
        if event.left && !self.pressed {
            let focus = self.focus[self.active];
            for id in [focus, focus ^ 1] {
                if !self.is_open(id) {
                    continue;
                }
                let (wx, wy) = self.position(id, w, h);
                if (wx..wx + w / 2).contains(&x) && (wy..wy + h / 2).contains(&y) {
                    self.focus[self.active] = id;
                    if y < wy + 25 {
                        self.drag = Some((id, x - wx, y - wy));
                    }
                    break;
                }
            }
        }
        if let Some((id, grab_x, grab_y)) = self.drag {
            let wx = x.saturating_sub(grab_x).clamp(w / 4, w - w / 2);
            let wy = y.saturating_sub(grab_y).min(h - h / 2);
            self.positions[self.active][id] = Some((wx, wy));
        }
        if !event.left {
            self.drag = None;
        }
        self.pressed = event.left;
        None
    }

    fn draw(&self, width: u32, height: u32, surface: &mut impl Surface) {
        let rail = width / 4;
        surface.rect(0, 0, width, height, DESK);
        surface.rect(0, 0, rail, height, RAIL);
        surface.text(16, 24, "SORVETH", 3, TEXT);
        surface.text(16, 52, "SPACE", 2, FOCUSED);
        for (index, title) in ["STUDIO", "RESEARCH"].iter().enumerate() {
            let row = 88 + index as u32 * 40;
            let active = index == self.active;
            surface.rect(
                10,
                row,
                rail.saturating_sub(20),
                32,
                if active { FOCUSED } else { DESK },
            );
            surface.text(18, row + 10, title, 2, if active { INK } else { TEXT });
        }
        surface.text(16, height - 78, "TAB FOCUS", 1, TEXT);
        surface.text(16, height - 62, "F4 SWITCH SPACE", 1, TEXT);
        #[cfg(all(feature = "qemu-note-editor", not(feature = "qemu-catalog-space")))]
        if self.active == 0 {
            surface.text(16, height - 142, "F7 SAVED NOTES", 1, FOCUSED);
            surface.text(16, height - 158, "F8 NEW NOTE", 1, FOCUSED);
        }
        #[cfg(all(feature = "qemu-note-editor", not(feature = "qemu-catalog-space")))]
        if self.note_focused() {
            surface.text(16, height - 110, "F6 RENAME", 1, FOCUSED);
            surface.text(16, height - 94, "F2 SAVE", 1, FOCUSED);
            surface.text(16, height - 46, "F3 DISCARD", 1, TEXT);
        } else {
            if self.active == 0 {
                surface.text(16, height - 94, "N NOTE 1", 1, FOCUSED);
                surface.text(16, height - 126, "F5 NOTE 2", 1, FOCUSED);
                if self.note_status == "STORAGE REFUSED" {
                    surface.text(16, height - 110, "STORAGE REFUSED", 1, TEXT);
                }
            }
        }
        #[cfg(feature = "qemu-catalog-space")]
        if self.active == 0 {
            surface.text(16, height - 142, "F7 SAVED FILES", 1, FOCUSED);
            if self.note_focused() {
                surface.text(16, height - 94, "F2 SAVE", 1, FOCUSED);
                surface.text(16, height - 46, "F3 DISCARD", 1, TEXT);
            } else if self.catalog.note.is_none() {
                if height >= 390 {
                    surface.text(16, height - 222, "F10 STORAGE", 1, FOCUSED);
                }
                surface.text(16, height - 206, "F9 FILE INFO", 1, FOCUSED);
                surface.text(16, height - 190, "F12 COPY FILE", 1, FOCUSED);
                surface.text(16, height - 174, "F11 DELETE FILE", 1, FOCUSED);
                surface.text(16, height - 158, "F8 NEW NOTE", 1, FOCUSED);
                surface.text(16, height - 126, "F6 RENAME FILE", 1, FOCUSED);
                surface.text(16, height - 110, self.catalog.status, 1, TEXT);
            }
        }
        #[cfg(feature = "qemu-note-editor")]
        let show_board_shortcut = !self.note_focused();
        #[cfg(not(feature = "qemu-note-editor"))]
        let show_board_shortcut = true;
        if self.active == 0 && show_board_shortcut {
            surface.text(16, height - 46, "B STUDY BOARD", 1, TEXT);
        }
        if self.focused().is_some() {
            surface.text(16, height - 30, "ESC CLOSE", 1, TEXT);
        }
        if self.board_selection().is_some() {
            surface.text(16, height - 14, "ENTER NEXT BAR", 1, TEXT);
        }

        let focused = self.focus[self.active];
        for id in [focused ^ 1, focused] {
            if !self.is_open(id) {
                continue;
            }
            let (x, y) = self.position(id, width, height);
            surface.rect(x + 5, y + 7, width / 2, height / 2, 0x080d16);
            surface.rect(x, y, width / 2, height / 2, UNFOCUSED);
            surface.rect(x + 1, y + 25, width / 2 - 2, height / 2 - 26, INK);
            surface.rect(
                x + 1,
                y + 1,
                width / 2 - 2,
                24,
                if id == focused { FOCUSED } else { UNFOCUSED },
            );
            let title = [["NOTES", "RESOURCES"], ["READING", "REFERENCES"]][self.active][id];
            surface.text(
                x + 10,
                y + 8,
                title,
                2,
                if id == focused { INK } else { TEXT },
            );
            #[cfg(feature = "qemu-catalog-space")]
            if let (0, 0, Some(note)) = (self.active, id, &self.catalog.note) {
                note.draw(x, y, width, height, self.catalog.status, surface);
                continue;
            }
            #[cfg(feature = "qemu-note-editor")]
            if let (0, 0, Some(note)) = (self.active, id, &self.note) {
                surface.text(x + 14, y + 36, note.label(), 2, FOCUSED);
                for (line, bytes) in note.text().as_bytes().chunks(18).enumerate() {
                    if let Ok(text) = core::str::from_utf8(bytes) {
                        surface.text(x + 14, y + 57 + line as u32 * 16, text, 2, TEXT);
                    }
                }
                let status = if note.dirty()
                    && self.note_status != "SAVE FAILED"
                    && self.note_status != "SAVE OR F3 DISCARD"
                    && self.note_status != "NOTE FULL"
                    && self.note_status != "EDIT REFUSED"
                    && self.note_status != "RENAME REFUSED"
                {
                    "UNSAVED"
                } else {
                    self.note_status
                };
                surface.text(x + 14, y + height / 2 - 16, status, 1, FOCUSED);
                continue;
            }
            if let (0, 0, Some(board)) = (self.active, id, &self.board) {
                surface.text(x + 14, y + 57, "LOCAL STUDIES", 2, TEXT);
                board.draw(x + 14, y + 85, surface);
            } else {
                surface.rect(x + 12, y + 48, width / 6, 3, FOCUSED);
            }
        }
        #[cfg(feature = "qemu-note-editor")]
        if let Some(dialog) = &self.rename {
            let x = width / 4 + 26;
            let y = height / 4;
            surface.rect(x, y, width / 2, 116, FOCUSED);
            surface.rect(x + 2, y + 2, width / 2 - 4, 112, INK);
            surface.text(x + 12, y + 12, "RENAME DOCUMENT", 2, FOCUSED);
            surface.text(x + 12, y + 34, dialog.text(), 2, TEXT);
            surface.text(x + 12, y + 62, "TYPE A NEW NAME", 1, TEXT);
            surface.text(x + 12, y + 82, "ENTER CONFIRM  ESC CANCEL", 1, TEXT);
        }
        #[cfg(feature = "qemu-note-editor")]
        if let Some(browser) = &self.browser {
            let x = width / 4 + 26;
            let y = height / 4;
            let height = 60 + DocumentId::ALL.len() as u32 * 41;
            surface.rect(x, y, width / 2, height, FOCUSED);
            surface.rect(x + 2, y + 2, width / 2 - 4, height - 4, INK);
            surface.text(
                x + 12,
                y + 12,
                if browser.creating {
                    "NEW NOTE"
                } else {
                    "SAVED NOTES"
                },
                2,
                FOCUSED,
            );
            for (row, entry) in browser.entries.iter().enumerate() {
                let top = y + 35 + row as u32 * 41;
                let (label, state) = match entry {
                    BrowseEntry::Saved(label) => (
                        label.name.as_str(),
                        match label.state {
                            names::NameState::Named => "SAVED",
                            names::NameState::Legacy => "LEGACY NAME",
                            names::NameState::Invalid => "NAME INVALID",
                        },
                    ),
                    BrowseEntry::Empty => ("EMPTY SLOT", "NOT SAVED"),
                    BrowseEntry::Refused => ("UNAVAILABLE", "STORAGE REFUSED"),
                };
                surface.text(x + 12, top, label, 2, TEXT);
                surface.text(
                    x + 12,
                    top + 17,
                    ["F1 FIRST", "F5 SECOND", "F9 THIRD", "F10 FOURTH"][row],
                    1,
                    FOCUSED,
                );
                surface.text(x + 92, top + 17, state, 1, TEXT);
                let hint = match (browser.creating, entry) {
                    (false, BrowseEntry::Saved(_)) => "CLICK TO OPEN",
                    (true, BrowseEntry::Empty) => "CLICK TO CREATE",
                    (true, BrowseEntry::Saved(_)) => "ALREADY SAVED",
                    _ => "",
                };
                surface.text(x + 220, top + 17, hint, 1, FOCUSED);
            }
            surface.text(
                x + 12,
                y + 40 + 41 * DocumentId::ALL.len() as u32,
                "ESC CANCEL OR CLICK HERE",
                1,
                TEXT,
            );
        }
        #[cfg(feature = "qemu-catalog-space")]
        if let Some(browser) = &self.catalog.browser {
            browser.draw(width, height, surface);
        }
        #[cfg(feature = "qemu-catalog-space")]
        if let Some(dialog) = &self.catalog.name_dialog {
            dialog.draw(width, height, surface);
        }
        #[cfg(feature = "qemu-catalog-space")]
        if let Some(dialog) = &self.catalog.info_dialog {
            dialog.draw(width, height, surface);
        }
        #[cfg(feature = "qemu-catalog-space")]
        if let Some(dialog) = &self.catalog.storage_dialog {
            dialog.draw(width, height, surface);
        }
        if let Some((x, y)) = self.pointer {
            surface.rect(x, y, 3, 12, TEXT);
            surface.rect(x, y, 9, 3, TEXT);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PointerEvent {
    dx: i32,
    dy: i32,
    left: bool,
}

#[derive(Default)]
struct Mouse {
    bytes: [u8; 3],
    len: usize,
}

impl Mouse {
    fn feed(&mut self, byte: u8) -> Option<PointerEvent> {
        if self.len == 0 && byte & 8 == 0 {
            return None;
        }
        self.bytes[self.len] = byte;
        self.len += 1;
        if self.len < 3 {
            return None;
        }
        self.len = 0;
        let [flags, dx, dy] = self.bytes;
        // An overflow packet can still release the button: suppress only movement.
        let axis = |value: u8, sign: u8, overflow: u8| {
            if flags & overflow != 0 {
                0
            } else {
                i32::from(value) - if flags & sign != 0 { 256 } else { 0 }
            }
        };
        Some(PointerEvent {
            dx: axis(dx, 0x10, 0x40),
            dy: -axis(dy, 0x20, 0x80),
            left: flags & 1 != 0,
        })
    }
}

#[derive(Default)]
struct Keyboard {
    extended: bool,
    released: bool,
    translated: bool,
    close_held: bool,
    switch_held: bool,
    #[cfg(feature = "qemu-note-editor")]
    editing: bool,
    #[cfg(feature = "qemu-note-editor")]
    renaming: bool,
    #[cfg(feature = "qemu-note-editor")]
    browsing: bool,
}

impl Keyboard {
    fn feed(&mut self, byte: u8) -> Option<Action> {
        match byte {
            0xe0 | 0xe1 => {
                self.extended = true;
                return None;
            }
            0xf0 => {
                self.released = true;
                return None;
            }
            _ => {}
        }
        let extended = core::mem::take(&mut self.extended);
        let released = core::mem::take(&mut self.released);
        if extended {
            return None;
        }
        let close_scan = if self.translated { 0x01 } else { 0x76 };
        if (self.translated && byte == 0x81) || (released && byte == close_scan) {
            self.close_held = false;
            return None;
        }
        let switch_scan = if self.translated { 0x3e } else { 0x0c };
        if (self.translated && byte == (switch_scan | 0x80)) || (released && byte == switch_scan) {
            self.switch_held = false;
            return None;
        }
        if released {
            return None;
        }
        // F4 belongs to the workspace, not to the focused application.
        if byte == switch_scan {
            return (!core::mem::replace(&mut self.switch_held, true))
                .then_some(Action::SwitchSpace);
        }
        if byte == close_scan {
            return (!core::mem::replace(&mut self.close_held, true))
                .then_some(Action::CloseFocused);
        }
        #[cfg(feature = "qemu-note-editor")]
        if byte == if self.translated { 0x41 } else { 0x83 } {
            return Some(Action::BrowseNotes);
        }
        #[cfg(feature = "qemu-note-editor")]
        if byte == if self.translated { 0x42 } else { 0x0a } {
            return Some(Action::BrowseNew);
        }
        #[cfg(feature = "qemu-catalog-space")]
        if byte == if self.translated { 0x40 } else { 0x0b } {
            return Some(Action::NoteRename);
        }
        #[cfg(feature = "qemu-catalog-space")]
        if byte == if self.translated { 0x57 } else { 0x78 } {
            return Some(Action::DeleteFile);
        }
        #[cfg(feature = "qemu-catalog-space")]
        if byte == if self.translated { 0x58 } else { 0x07 } {
            return Some(Action::CopyFile);
        }
        #[cfg(feature = "qemu-catalog-space")]
        if !self.browsing && byte == if self.translated { 0x43 } else { 0x01 } {
            return Some(Action::FileInfo);
        }
        #[cfg(feature = "qemu-catalog-space")]
        if !self.browsing && byte == if self.translated { 0x44 } else { 0x09 } {
            return Some(Action::StorageInfo);
        }
        #[cfg(feature = "qemu-catalog-space")]
        if self.browsing {
            let row = if self.translated {
                [0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09]
            } else {
                [0x16, 0x1e, 0x26, 0x25, 0x2e, 0x36, 0x3d, 0x3e]
            }
            .iter()
            .position(|&scan| scan == byte);
            if let Some(row) = row {
                return Some(Action::BrowseRow(row));
            }
        }
        #[cfg(feature = "qemu-note-editor")]
        if self.browsing {
            let row = match (self.translated, byte) {
                (true, 0x3b) | (false, 0x05) => Some(0),
                (true, 0x3f) | (false, 0x03) => Some(1),
                (true, 0x43) | (false, 0x01) => Some(2),
                (true, 0x44) | (false, 0x09) => Some(3),
                _ => None,
            };
            if let Some(row) = row {
                return Some(Action::BrowseRow(row));
            }
        }
        #[cfg(feature = "qemu-note-editor")]
        if byte == if self.translated { 0x3f } else { 0x03 } {
            return Some(Action::OpenNote(DocumentId::Second));
        }
        #[cfg(feature = "qemu-note-editor")]
        if self.editing {
            if self.renaming && byte == if self.translated { 0x1c } else { 0x5a } {
                return Some(Action::RenameConfirm);
            }
            return match (self.translated, byte) {
                (true, 0x0f) | (false, 0x0d) => Some(Action::FocusNext),
                (true, 0x0e) | (false, 0x66) => Some(Action::NoteBackspace),
                (true, 0x3c) | (false, 0x06) => Some(Action::NoteSave),
                (true, 0x3d) | (false, 0x04) => Some(Action::NoteReload),
                (true, 0x40) | (false, 0x0b) => Some(Action::NoteRename),
                _ => crate::note_editor::character(self.translated, byte).map(Action::NoteChar),
            };
        }
        match (self.translated, byte) {
            (true, 0x0f) | (false, 0x0d) => Some(Action::FocusNext),
            (true, 0x39) | (false, 0x29) => Some(Action::SwitchSpace),
            (true, 0x1c) | (false, 0x5a) => Some(Action::AdvanceBoard),
            (true, 0x30) | (false, 0x32) => Some(Action::OpenBoard),
            #[cfg(feature = "qemu-note-editor")]
            (true, 0x31) | (false, 0x31) => Some(Action::OpenNote(DocumentId::First)),
            _ => None,
        }
    }
}

#[cfg(all(target_arch = "x86_64", feature = "qemu-space"))]
pub(crate) fn run(
    fb: &sorveth_abi::FramebufferInfo,
    board: ClientFrame,
    #[cfg(feature = "qemu-catalog-space")] service: &mut crate::catalog_service::Service<
        '_,
        crate::note_disk::CatalogDisk,
    >,
) -> ! {
    use core::arch::asm;

    fn read(port: u16) -> u8 {
        let value: u8;
        unsafe {
            asm!("in al, dx", in("dx") port, out("al") value,
            options(nomem, nostack, preserves_flags))
        }
        value
    }

    fn write_ready(port: u16, value: u8) -> Option<()> {
        for _ in 0..100_000 {
            if read(0x64) & 2 == 0 {
                unsafe {
                    asm!("out dx, al", in("dx") port, in("al") value,
                        options(nomem, nostack, preserves_flags));
                }
                return Some(());
            }
        }
        None
    }

    fn mouse_command(cmd: u8) -> Option<()> {
        write_ready(0x64, 0xd4)?;
        write_ready(0x60, cmd)?;
        for _ in 0..100_000 {
            let status = read(0x64);
            if status & 1 != 0 {
                let reply = read(0x60);
                if status & 0xe0 == 0x20 {
                    return (reply == 0xfa).then_some(());
                }
            }
        }
        None
    }

    if !fb.is_usable()
        || fb.address & 3 != 0
        || fb.width < 480
        || fb.height < 320
        || fb.width > 4096
        || fb.height > 2160
    {
        crate::serial::write_line("FATAL: Space framebuffer is unavailable");
        crate::halt_forever();
    }
    impl Surface for crate::screen::Canvas<'_> {
        fn rect(&mut self, x: u32, y: u32, w: u32, h: u32, color: u32) {
            crate::screen::Canvas::rect(self, x, y, w, h, color);
        }
        fn text(&mut self, x: u32, y: u32, text: &str, scale: u32, color: u32) {
            crate::screen::Canvas::text(self, x, y, text, scale, color);
        }
    }
    let mut surface = crate::screen::Canvas::new(fb);
    let mut scene = Scene {
        pointer: Some((fb.width / 4, 0)),
        board: Some(board),
        ..Scene::default()
    };
    // Drop stale firmware key bytes before announcing readiness. This narrow
    // test backend assumes the QEMU q35 controller is already configured.
    for _ in 0..32 {
        if read(0x64) & 1 == 0 {
            break;
        }
        let _ = read(0x60);
    }
    let Some(config) = (|| {
        for _ in 0..100_000 {
            if read(0x64) & 2 == 0 {
                // Read controller configuration without changing translation.
                unsafe {
                    asm!("out dx, al", in("dx") 0x64u16, in("al") 0x20u8,
                        options(nomem, nostack, preserves_flags));
                }
                for _ in 0..100_000 {
                    if read(0x64) & 1 != 0 {
                        return Some(read(0x60));
                    }
                }
                break;
            }
        }
        None
    })() else {
        crate::serial::write_line("FATAL: Space keyboard controller did not respond");
        crate::halt_forever();
    };
    let mut keyboard = Keyboard {
        translated: config & 0x40 != 0,
        ..Keyboard::default()
    };
    if write_ready(0x64, 0xa8)
        .and_then(|_| mouse_command(0xf6))
        .and_then(|_| mouse_command(0xf4))
        .is_none()
    {
        crate::serial::write_line("FATAL: Space PS/2 pointer did not initialize");
        crate::halt_forever();
    }
    let mut mouse = Mouse::default();
    scene.draw(fb.width, fb.height, &mut surface);
    crate::serial::write_line("SORVETH SPACE PROBE: ready");
    #[cfg(feature = "qemu-catalog-space")]
    let mut catalog_controller = catalog_ui::Controller::default();
    #[cfg(all(feature = "qemu-note-editor", not(feature = "qemu-catalog-space")))]
    let mut note_session: Option<crate::process_roots::NoteSession> = None;
    loop {
        let status = read(0x64);
        if status & 1 == 0 {
            core::hint::spin_loop();
            continue;
        }
        let byte = read(0x60);
        if status & 0xc0 != 0 {
            mouse.len = 0;
            continue;
        }
        let action = if status & 0x20 != 0 {
            if let Some(event) = mouse.feed(byte) {
                let was_pressed = scene.pressed;
                let action = scene.pointer_event(event, fb.width, fb.height);
                scene.draw(fb.width, fb.height, &mut surface);
                crate::serial::write_line(if event.left && !was_pressed {
                    "SORVETH SPACE PROBE: pointer press"
                } else if !event.left && was_pressed {
                    "SORVETH SPACE PROBE: pointer release"
                } else {
                    "SORVETH SPACE PROBE: pointer move"
                });
                action
            } else {
                None
            }
        } else {
            #[cfg(feature = "qemu-note-editor")]
            {
                keyboard.editing = scene.note_focused();
                keyboard.renaming = scene.rename.is_some();
                keyboard.browsing = scene.browser.is_some();
                #[cfg(feature = "qemu-catalog-space")]
                {
                    keyboard.browsing |= scene.catalog.browser.is_some();
                    keyboard.renaming |= scene.catalog.name_dialog.is_some();
                    keyboard.editing |= scene.catalog.name_dialog.is_some();
                }
            }
            keyboard.feed(byte)
        };
        if let Some(action) = action {
            #[cfg(feature = "qemu-catalog-space")]
            if catalog_controller.handle(&mut scene, service, action) {
                scene.draw(fb.width, fb.height, &mut surface);
                continue;
            }
            #[cfg(all(feature = "qemu-note-editor", not(feature = "qemu-catalog-space")))]
            {
                use crate::note_editor::StorageIntent;
                use crate::process_roots::{request_note_storage, NoteSession};
                // While the trusted modal is open all other actions are
                // swallowed; no key reaches the Notes client or switches focus.
                if let Some(dialog) = scene.rename.as_mut() {
                    match action {
                        Action::NoteChar(ch) => dialog.append(ch),
                        Action::NoteBackspace => dialog.backspace(),
                        Action::CloseFocused => {
                            scene.rename = None;
                            crate::serial::write_line("SORVETH NOTE RENAME: cancelled");
                        }
                        Action::RenameConfirm => {
                            let dialog = scene.rename.take().unwrap();
                            match dialog.confirm().ok_or(()).and_then(|permit| {
                                crate::note_disk::rename_document(
                                    permit,
                                    scene.note.as_mut().unwrap(),
                                )
                            }) {
                                Ok(true) => {
                                    scene.note_status = "NAME SAVED";
                                    crate::serial::write_line(
                                        "SORVETH NOTE RENAME: saved and verified",
                                    );
                                }
                                Ok(false) => {
                                    scene.note_status = "NAME UNCHANGED";
                                    crate::serial::write_line("SORVETH NOTE RENAME: unchanged");
                                }
                                Err(()) => {
                                    scene.note_status = "RENAME REFUSED";
                                    crate::serial::write_line("SORVETH NOTE RENAME: refused");
                                }
                            }
                        }
                        _ => {}
                    }
                    scene.draw(fb.width, fb.height, &mut surface);
                    continue;
                }
                // The browser is modal: all unrelated input is swallowed.
                // Opening follows the existing per-document session path.
                let action = if let Some(browser) = &scene.browser {
                    let row = match action {
                        Action::BrowseRow(row) => Some(row),
                        Action::CloseFocused => {
                            scene.browser = None;
                            crate::serial::write_line("SORVETH NOTE BROWSER: cancelled");
                            scene.draw(fb.width, fb.height, &mut surface);
                            continue;
                        }
                        _ => None,
                    };
                    let Some(row) = row else { continue };
                    let Some(selection) = browser.select(row) else {
                        crate::serial::write_line("SORVETH NOTE BROWSER: selection refused");
                        continue;
                    };
                    scene.browser = None;
                    crate::serial::write_line("SORVETH NOTE BROWSER: identity selected");
                    selection
                } else {
                    action
                };
                let mut handled = true;
                match action {
                    Action::BrowseNotes | Action::BrowseNew if scene.active == 0 => {
                        let entries = crate::note_disk::browse_documents(BrowsePermit(()));
                        scene.browser = Some(if action == Action::BrowseNew {
                            NoteBrowser::for_creation(entries)
                        } else {
                            NoteBrowser::new(entries)
                        });
                        scene.drag = None;
                        crate::serial::write_line("SORVETH NOTE BROWSER: opened");
                    }
                    Action::BrowseNotes | Action::BrowseRow(_) | Action::BrowseNew => {}
                    Action::NoteRename if scene.note_focused() => {
                        scene.rename = RenameDialog::start(scene.note.as_ref().unwrap());
                        scene.drag = None;
                        if scene.rename.is_some() {
                            crate::serial::write_line("SORVETH NOTE RENAME: dialog opened");
                        } else {
                            scene.note_status = "RENAME REFUSED";
                            crate::serial::write_line("SORVETH NOTE RENAME: refused");
                        }
                    }
                    Action::OpenNote(document) | Action::CreateNote(document)
                        if scene.active == 0 =>
                    {
                        let creating = matches!(action, Action::CreateNote(_));
                        if let Some(doc) = scene.note.as_ref() {
                            scene.focus[0] = 0;
                            if creating || doc.id() != document {
                                scene.note_status = if doc.dirty() {
                                    "SAVE OR F3 DISCARD"
                                } else {
                                    "CLOSE NOTE FIRST"
                                };
                                crate::serial::write_line(
                                    "SORVETH NOTE EDITOR: document switch refused",
                                );
                            }
                        } else {
                            let mut session = NoteSession::start(document).unwrap_or_else(|| {
                                crate::serial::write_line("FATAL: Notes session could not start");
                                crate::halt_forever()
                            });
                            match request_note_storage(&mut session, StorageIntent::Open)
                                .and_then(crate::note_disk::open_document)
                                .and_then(|doc| {
                                    // Creation is a trusted UI intent, never an overwrite.
                                    // Recheck a blank body and blank metadata after the
                                    // read-only browser snapshot, under the scoped Open.
                                    if creating && !can_create_blank(&doc) {
                                        return Err(());
                                    }
                                    session.load_draft(&doc)?;
                                    Ok(doc)
                                }) {
                                Ok(doc) => {
                                    let restored = doc.generation() != 0;
                                    scene.show_note(doc);
                                    note_session = Some(session);
                                    if creating {
                                        crate::serial::write_line(
                                            "SORVETH NOTE CREATE: blank draft opened",
                                        );
                                    }
                                    crate::serial::write_line(match document {
                                        DocumentId::First => "SORVETH NOTE EDITOR: selected first",
                                        DocumentId::Second => {
                                            "SORVETH NOTE EDITOR: selected second"
                                        }
                                        DocumentId::Third => "SORVETH NOTE EDITOR: selected third",
                                        DocumentId::Fourth => {
                                            "SORVETH NOTE EDITOR: selected fourth"
                                        }
                                    });
                                    crate::serial::write_line(if restored {
                                        "SORVETH NOTE EDITOR: recovered"
                                    } else {
                                        "SORVETH NOTE EDITOR: blank"
                                    });
                                }
                                Err(()) => {
                                    if session.retire().is_none() {
                                        crate::halt_forever();
                                    }
                                    scene.note_status = "STORAGE REFUSED";
                                    crate::serial::write_line(
                                        "SORVETH NOTE EDITOR: storage refused",
                                    );
                                }
                            }
                        }
                    }
                    Action::OpenNote(_) | Action::CreateNote(_) => {}
                    Action::NoteChar(ch) if scene.note_focused() => {
                        let doc = scene.note.as_mut().unwrap();
                        use crate::note_editor::{EditResult, Event};
                        let event = Event::Append(ch);
                        let Some(frame) = note_session.as_mut().unwrap().dispatch(&event.mailbox())
                        else {
                            crate::serial::write_line(
                                "FATAL: linked Notes event did not finish cleanly",
                            );
                            crate::halt_forever();
                        };
                        scene.note_status = match doc.accept(event, &frame) {
                            Ok(EditResult::Changed) => {
                                crate::serial::write_line(
                                    "SORVETH NOTE CLIENT: linked edit accepted",
                                );
                                if doc.dirty() {
                                    "UNSAVED"
                                } else {
                                    "NO CHANGES"
                                }
                            }
                            Ok(EditResult::Full) => "NOTE FULL",
                            _ => "EDIT REFUSED",
                        };
                    }
                    Action::NoteBackspace if scene.note_focused() => {
                        let doc = scene.note.as_mut().unwrap();
                        use crate::note_editor::{EditResult, Event};
                        let event = Event::Backspace;
                        let Some(frame) = note_session.as_mut().unwrap().dispatch(&event.mailbox())
                        else {
                            crate::serial::write_line(
                                "FATAL: linked Notes event did not finish cleanly",
                            );
                            crate::halt_forever();
                        };
                        scene.note_status = match doc.accept(event, &frame) {
                            Ok(EditResult::Changed) => {
                                crate::serial::write_line(
                                    "SORVETH NOTE CLIENT: linked edit accepted",
                                );
                                if doc.dirty() {
                                    "UNSAVED"
                                } else {
                                    "NO CHANGES"
                                }
                            }
                            Ok(EditResult::Unchanged) => {
                                if doc.dirty() {
                                    "UNSAVED"
                                } else {
                                    "NO CHANGES"
                                }
                            }
                            _ => "EDIT REFUSED",
                        };
                    }
                    Action::NoteSave if scene.note_focused() => {
                        let doc = scene.note.as_mut().unwrap();
                        if doc.dirty() || doc.generation() == 0 {
                            match request_note_storage(
                                note_session.as_mut().unwrap(),
                                StorageIntent::Save,
                            )
                            .and_then(|permit| crate::note_disk::save_document(permit, doc))
                            {
                                Ok(generation) if doc.saved(generation) => {
                                    scene.note_status = "SAVED TO DISK";
                                    crate::serial::write_line(
                                        "SORVETH NOTE EDITOR: saved and verified",
                                    );
                                }
                                _ => {
                                    scene.note_status = "SAVE FAILED";
                                    crate::serial::write_line("SORVETH NOTE EDITOR: save refused");
                                }
                            }
                        } else {
                            scene.note_status = "NO CHANGES";
                            crate::serial::write_line(
                                "SORVETH NOTE EDITOR: unchanged save skipped",
                            );
                        }
                    }
                    Action::NoteReload if scene.note_focused() => {
                        match request_note_storage(
                            note_session.as_mut().unwrap(),
                            StorageIntent::Reload,
                        )
                        .and_then(crate::note_disk::open_document)
                        {
                            Ok(doc) => {
                                if note_session.as_mut().unwrap().load_draft(&doc).is_err() {
                                    // A mismatched load reply cannot safely reconcile two drafts.
                                    crate::serial::write_line("FATAL: Notes reload draft mismatch");
                                    crate::halt_forever();
                                }
                                scene.show_note(doc);
                            }
                            Err(()) => scene.note_status = "SAVE FAILED",
                        }
                    }
                    Action::OpenBoard if scene.active == 0 && scene.note.is_some() => {
                        if scene.note.as_ref().is_some_and(|doc| doc.dirty()) {
                            scene.focus[0] = 0;
                            scene.note_status = "SAVE OR F3 DISCARD";
                        } else {
                            if note_session.take().unwrap().retire().is_none() {
                                crate::halt_forever();
                            }
                            let Some(frame) =
                                (unsafe { crate::process_roots::run_space_board(None) })
                            else {
                                crate::halt_forever();
                            };
                            scene.show_board(frame);
                        }
                    }
                    _ => handled = false,
                }
                if handled {
                    scene.draw(fb.width, fb.height, &mut surface);
                    continue;
                }
            }
            if action == Action::AdvanceBoard {
                let Some(previous) = scene.board_selection() else {
                    crate::serial::write_line("SORVETH SPACE PROBE: Board input not focused");
                    continue;
                };
                let Some(board) =
                    (unsafe { crate::process_roots::run_space_board(Some(previous)) })
                else {
                    // Probe failures can leave owned frames live. Stop rather
                    // than running another request on an unverified allocator.
                    crate::serial::write_line("FATAL: Space Board event did not finish cleanly");
                    crate::halt_forever();
                };
                scene.board = Some(board);
                scene.draw(fb.width, fb.height, &mut surface);
                crate::serial::write_line("SORVETH SPACE PROBE: linked Board event frame accepted");
                continue;
            }
            if action == Action::OpenBoard {
                if scene.active != 0 {
                    crate::serial::write_line("SORVETH SPACE PROBE: Board launch outside Studio");
                    continue;
                }
                if !scene.is_open(0) {
                    let Some(frame) = (unsafe { crate::process_roots::run_space_board(None) })
                    else {
                        crate::serial::write_line("FATAL: Space Board relaunch failed");
                        crate::halt_forever();
                    };
                    scene.show_board(frame);
                    scene.draw(fb.width, fb.height, &mut surface);
                    crate::serial::write_line("SORVETH SPACE PROBE: linked Board reopened");
                    continue;
                }
                scene.focus[0] = 0;
            }
            scene.apply(action);
            #[cfg(all(feature = "qemu-note-editor", not(feature = "qemu-catalog-space")))]
            if scene.note.is_none() {
                if let Some(session) = note_session.take() {
                    if session.retire().is_none() {
                        crate::halt_forever();
                    }
                }
            }
            scene.draw(fb.width, fb.height, &mut surface);
            crate::serial::write_line(match (scene.active, scene.focused()) {
                (0, Some(0)) => "SORVETH SPACE PROBE: studio notes",
                (0, Some(_)) => "SORVETH SPACE PROBE: studio resources",
                (0, None) => "SORVETH SPACE PROBE: studio empty",
                (1, Some(0)) => "SORVETH SPACE PROBE: research reading",
                (1, Some(_)) => "SORVETH SPACE PROBE: research references",
                _ => "SORVETH SPACE PROBE: research empty",
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;
    use std::vec::Vec;

    #[derive(Default)]
    struct Recorder {
        labels: Vec<&'static str>,
        last_header: Option<u32>,
    }

    impl Surface for Recorder {
        fn rect(&mut self, _: u32, _: u32, _: u32, h: u32, color: u32) {
            if h == 24 {
                self.last_header = Some(color);
            }
        }
        fn text(&mut self, _: u32, _: u32, label: &str, _: u32, _: u32) {
            if let Some(title) = ["NOTES", "RESOURCES", "READING", "REFERENCES"]
                .into_iter()
                .find(|x| *x == label)
            {
                self.labels.push(title);
            }
        }
    }

    #[test]
    fn focus_is_per_space_and_front_window_paints_last() {
        let mut scene = Scene::default();
        scene.apply(Action::FocusNext);
        let mut first = Recorder::default();
        scene.draw(800, 600, &mut first);
        assert_eq!(first.labels, ["NOTES", "RESOURCES"]);
        assert_eq!(first.last_header, Some(FOCUSED));
        scene.apply(Action::SwitchSpace);
        let mut second = Recorder::default();
        scene.draw(800, 600, &mut second);
        assert_eq!(second.labels, ["REFERENCES", "READING"]);
        scene.apply(Action::SwitchSpace);
        assert_eq!((scene.active, scene.focus), (0, [1, 0]));
    }

    #[test]
    fn keyboard_actions_ignore_release_and_extended_sequences() {
        let mut keyboard = Keyboard {
            translated: true,
            ..Keyboard::default()
        };
        assert_eq!(keyboard.feed(0x0f), Some(Action::FocusNext));
        assert_eq!(keyboard.feed(0x8f), None);
        assert_eq!(keyboard.feed(0x29), None);
        assert_eq!(keyboard.feed(0x1c), Some(Action::AdvanceBoard));
        assert_eq!(keyboard.feed(0x9c), None);
        let mut keyboard = Keyboard::default();
        assert_eq!(keyboard.feed(0x0d), Some(Action::FocusNext));
        assert_eq!(keyboard.feed(0xf0), None);
        assert_eq!(keyboard.feed(0x29), None);
        assert_eq!(keyboard.feed(0xe0), None);
        assert_eq!(keyboard.feed(0x39), None);
        assert_eq!(keyboard.feed(0x29), Some(Action::SwitchSpace));
        assert_eq!(keyboard.feed(0x5a), Some(Action::AdvanceBoard));
        assert_eq!(keyboard.feed(0xf0), None);
        assert_eq!(keyboard.feed(0x5a), None);
    }

    #[test]
    fn closes_only_visible_windows_and_reopens_board_with_fresh_state() {
        let mut pixels = [0; 132];
        pixels[..4].copy_from_slice(&[1, 16, 8, 16]);
        let mut scene = Scene::default();
        scene.show_board(ClientFrame::parse(pixels, 3).unwrap());
        scene.positions[0][0] = Some((300, 150));
        scene.apply(Action::CloseFocused);
        assert_eq!(scene.focused(), Some(1));
        assert!(scene.board.is_none());
        assert_eq!(scene.positions[0][0], None);
        scene.apply(Action::FocusNext);
        assert_eq!(scene.focused(), Some(1));
        scene.apply(Action::CloseFocused);
        scene.apply(Action::CloseFocused);
        let mut empty = Recorder::default();
        scene.draw(800, 600, &mut empty);
        assert!(empty.labels.is_empty());
        assert_eq!(scene.focused(), None);
        scene.apply(Action::SwitchSpace);
        assert_eq!(scene.focused(), Some(0));
        scene.apply(Action::SwitchSpace);
        scene.show_board(ClientFrame::parse(pixels, 0).unwrap());
        assert_eq!(scene.board_selection(), Some(0));
        assert_eq!(scene.opened, [1, 3]);
    }

    #[test]
    fn close_action_does_not_repeat_while_held() {
        let mut key = Keyboard {
            translated: true,
            ..Keyboard::default()
        };
        assert_eq!(key.feed(0x01), Some(Action::CloseFocused));
        assert_eq!(key.feed(0x01), None);
        assert_eq!(key.feed(0x81), None);
        assert_eq!(key.feed(0x01), Some(Action::CloseFocused));
        assert_eq!(key.feed(0x30), Some(Action::OpenBoard));
        let mut key = Keyboard::default();
        assert_eq!(key.feed(0x76), Some(Action::CloseFocused));
        assert_eq!(key.feed(0x76), None);
        assert_eq!(key.feed(0xf0), None);
        assert_eq!(key.feed(0x76), None);
        assert_eq!(key.feed(0x76), Some(Action::CloseFocused));
        assert_eq!(key.feed(0x32), Some(Action::OpenBoard));
    }

    #[test]
    fn f4_switches_once_per_press_in_both_scan_sets() {
        for (translated, make, release, space) in [
            (true, 0x3e, &[0xbe][..], 0x39),
            (false, 0x0c, &[0xf0, 0x0c][..], 0x29),
        ] {
            let mut keyboard = Keyboard {
                translated,
                ..Keyboard::default()
            };
            #[cfg(feature = "qemu-note-editor")]
            {
                keyboard.editing = true;
                assert_eq!(keyboard.feed(space), Some(Action::NoteChar(b' ')));
            }
            assert_eq!(keyboard.feed(make), Some(Action::SwitchSpace));
            #[cfg(feature = "qemu-note-editor")]
            {
                keyboard.editing = false;
            }
            assert_eq!(keyboard.feed(make), None);
            for &byte in release {
                assert_eq!(keyboard.feed(byte), None);
            }
            assert_eq!(keyboard.feed(make), Some(Action::SwitchSpace));
            assert_eq!(keyboard.feed(space), Some(Action::SwitchSpace));
        }
    }

    #[test]
    fn board_events_only_target_the_focused_studio_notes() {
        let mut frame = [0; 132];
        frame[..4].copy_from_slice(&[1, 16, 8, 16]);
        let mut scene = Scene {
            board: ClientFrame::parse(frame, 2),
            ..Scene::default()
        };
        assert_eq!(scene.board_selection(), Some(2));
        scene.apply(Action::FocusNext);
        assert_eq!(scene.board_selection(), None);
        scene.apply(Action::SwitchSpace);
        assert_eq!(scene.board_selection(), None);
        scene.apply(Action::SwitchSpace);
        scene.apply(Action::FocusNext);
        assert_eq!(scene.board_selection(), Some(2));
    }
    #[cfg(feature = "qemu-note-editor")]
    #[test]
    fn note_input_is_separate_from_board_and_saved_close_is_explicit() {
        let mut scene = Scene::default();
        scene.show_note(
            crate::note_editor::Document::from_revision(DocumentId::First, None).unwrap(),
        );
        assert!(scene.note_focused());
        assert!(scene.board_selection().is_none());
        let mut keyboard = Keyboard {
            translated: true,
            editing: true,
            ..Keyboard::default()
        };
        assert_eq!(keyboard.feed(0x30), Some(Action::NoteChar(b'B')));
        assert_eq!(keyboard.feed(0xb0), None);
        assert_eq!(keyboard.feed(0x39), Some(Action::NoteChar(b' ')));
        assert_eq!(keyboard.feed(0x3c), Some(Action::NoteSave));
        assert_eq!(
            keyboard.feed(0x3f),
            Some(Action::OpenNote(DocumentId::Second))
        );
        assert_eq!(keyboard.feed(0xbf), None);
        let mut native = Keyboard::default();
        assert_eq!(
            native.feed(0x03),
            Some(Action::OpenNote(DocumentId::Second))
        );
        assert_eq!(native.feed(0xf0), None);
        assert_eq!(native.feed(0x03), None);
        assert_eq!(native.feed(0x31), Some(Action::OpenNote(DocumentId::First)));
        assert_eq!(keyboard.feed(0x3e), Some(Action::SwitchSpace));
        let doc = scene.note.as_mut().unwrap();
        let mut frame = [0; crate::note_editor::FRAME_SIZE];
        frame[..5].copy_from_slice(&[1, 1, 1, 0, b'X']);
        doc.accept(crate::note_editor::Event::Append(b'X'), &frame)
            .unwrap();
        scene.close_focused();
        assert!(scene.note_focused());
        assert_eq!(scene.note.as_ref().unwrap().text(), "X");
        assert!(scene.note.as_mut().unwrap().saved(1));
        scene.close_focused();
        assert!(scene.note.is_none());
        assert_eq!(scene.focused(), Some(1));
    }

    #[cfg(feature = "qemu-note-editor")]
    #[test]
    fn trusted_rename_dialog_binds_exact_identity_and_baseline() {
        use sorveth_note::{names::Name, Revision};
        let mut doc =
            crate::note_editor::Document::from_revision(DocumentId::Second, None).unwrap();
        assert!(RenameDialog::start(&doc).is_none());
        doc = crate::note_editor::Document::from_revision(
            DocumentId::Second,
            Some(Revision {
                generation: 2,
                text: "NOTE 2D",
            }),
        )
        .unwrap();
        let old = names::Revision {
            generation: 7,
            name: Name::new("OLD NAME").unwrap(),
        };
        doc.set_name_revision(DocumentId::Second, Ok(Some(old)))
            .unwrap();
        let mut dialog = RenameDialog::start(&doc).unwrap();
        dialog.append(b' ');
        assert!(dialog.confirm().is_none());
        let mut dialog = RenameDialog::start(&doc).unwrap();
        for ch in b"NEW NAMX" {
            dialog.append(*ch);
        }
        dialog.backspace();
        dialog.append(b'/');
        dialog.append(b'E');
        assert_eq!(
            dialog.confirm().unwrap().into_scope(),
            (
                DocumentId::Second,
                Some(old),
                Name::new("NEW NAME").unwrap()
            )
        );
        assert_eq!(doc.text(), "NOTE 2D");
        assert_eq!(doc.generation(), 2);
        assert!(!doc.dirty());
        assert_eq!(doc.label(), "OLD NAME");
        doc.set_name_revision(DocumentId::Second, Err(sorveth_note::Error::Incompatible))
            .unwrap();
        assert!(RenameDialog::start(&doc).is_none());
        let mut keyboard = Keyboard {
            translated: true,
            editing: true,
            ..Keyboard::default()
        };
        assert_eq!(keyboard.feed(0x40), Some(Action::NoteRename));
        assert_eq!(keyboard.feed(0xc0), None);
        assert_eq!(keyboard.feed(0x1c), None);
        keyboard.renaming = true;
        assert_eq!(keyboard.feed(0x1c), Some(Action::RenameConfirm));
        assert_eq!(keyboard.feed(0x9c), None);
    }

    #[cfg(feature = "qemu-catalog-space")]
    #[test]
    fn delete_shortcut_is_distinct_from_existing_browser_keys() {
        for (translated, f11) in [(true, 0x57), (false, 0x78)] {
            let mut keyboard = Keyboard {
                translated,
                ..Keyboard::default()
            };
            assert_eq!(keyboard.feed(f11), Some(Action::DeleteFile));
            if translated {
                assert_eq!(keyboard.feed(f11 | 0x80), None);
            } else {
                assert_eq!(keyboard.feed(0xf0), None);
                assert_eq!(keyboard.feed(f11), None);
            }
            let f12 = if translated { 0x58 } else { 0x07 };
            assert_eq!(keyboard.feed(f12), Some(Action::CopyFile));
            if translated {
                assert_eq!(keyboard.feed(f12 | 0x80), None);
            } else {
                assert_eq!(keyboard.feed(0xf0), None);
                assert_eq!(keyboard.feed(f12), None);
            }
            let f9 = if translated { 0x43 } else { 0x01 };
            assert_eq!(keyboard.feed(f9), Some(Action::FileInfo));
            if translated {
                assert_eq!(keyboard.feed(f9 | 0x80), None);
            } else {
                assert_eq!(keyboard.feed(0xf0), None);
                assert_eq!(keyboard.feed(f9), None);
            }
            let f10 = if translated { 0x44 } else { 0x09 };
            assert_eq!(keyboard.feed(f10), Some(Action::StorageInfo));
            if translated {
                assert_eq!(keyboard.feed(f10 | 0x80), None);
            } else {
                assert_eq!(keyboard.feed(0xf0), None);
                assert_eq!(keyboard.feed(f10), None);
            }
            keyboard.browsing = true;
            assert_eq!(
                keyboard.feed(if translated { 0x03 } else { 0x1e }),
                Some(Action::BrowseRow(1))
            );
            assert_eq!(
                keyboard.feed(if translated { 0x43 } else { 0x01 }),
                Some(Action::BrowseRow(2))
            );
            assert_eq!(keyboard.feed(f10), Some(Action::BrowseRow(3)));
        }
    }

    #[cfg(feature = "qemu-note-editor")]
    #[test]
    fn note_browser_uses_identity_not_name_and_refuses_unsaved_rows() {
        let shared = names::Name::new("SAME NAME").unwrap();
        let label = |id| {
            BrowseEntry::Saved(names::Label {
                id,
                name: shared,
                state: names::NameState::Named,
            })
        };
        let browser = NoteBrowser::new([
            label(DocumentId::First),
            label(DocumentId::Second),
            label(DocumentId::Third),
            label(DocumentId::Fourth),
        ]);
        assert_eq!(browser.select(0), Some(Action::OpenNote(DocumentId::First)));
        assert_eq!(
            browser.select(1),
            Some(Action::OpenNote(DocumentId::Second))
        );
        assert_eq!(browser.select(2), Some(Action::OpenNote(DocumentId::Third)));
        assert_eq!(
            browser.select(3),
            Some(Action::OpenNote(DocumentId::Fourth))
        );
        assert_eq!(browser.select(4), None);
        let blocked = NoteBrowser::new([
            BrowseEntry::Empty,
            BrowseEntry::Refused,
            BrowseEntry::Empty,
            BrowseEntry::Refused,
        ]);
        assert_eq!(blocked.select(0), None);
        assert_eq!(blocked.select(1), None);
        let create = NoteBrowser::for_creation([
            BrowseEntry::Empty,
            BrowseEntry::Refused,
            BrowseEntry::Empty,
            BrowseEntry::Refused,
        ]);
        assert_eq!(
            create.select(0),
            Some(Action::CreateNote(DocumentId::First))
        );
        assert_eq!(create.select(1), None);
        let create = NoteBrowser::for_creation([
            label(DocumentId::First),
            BrowseEntry::Empty,
            BrowseEntry::Empty,
            BrowseEntry::Empty,
        ]);
        assert_eq!(create.select(0), None);
        assert_eq!(
            create.select(1),
            Some(Action::CreateNote(DocumentId::Second))
        );
        assert_eq!(
            create.select(2),
            Some(Action::CreateNote(DocumentId::Third))
        );
        assert_eq!(
            create.select(3),
            Some(Action::CreateNote(DocumentId::Fourth))
        );
        assert_eq!(create.select(4), None);
        let mut scene = Scene::default();
        scene.browser = Some(browser);
        let _ = scene.pointer_event(
            PointerEvent {
                dx: 250,
                dy: 110,
                left: true,
            },
            800,
            600,
        );
        assert_eq!(scene.focused(), Some(0));
        assert!(scene.drag.is_none());
        for (translated, f7, f1, f5) in [(true, 0x41, 0x3b, 0x3f), (false, 0x83, 0x05, 0x03)] {
            let mut keyboard = Keyboard {
                translated,
                ..Keyboard::default()
            };
            assert_eq!(keyboard.feed(f7), Some(Action::BrowseNotes));
            assert_eq!(
                keyboard.feed(if translated { 0x42 } else { 0x0a }),
                Some(Action::BrowseNew)
            );
            assert_eq!(keyboard.feed(f1), None);
            keyboard.browsing = true;
            assert_eq!(keyboard.feed(f1), Some(Action::BrowseRow(0)));
            assert_eq!(keyboard.feed(f5), Some(Action::BrowseRow(1)));
            assert_eq!(
                keyboard.feed(if translated { 0x43 } else { 0x01 }),
                Some(Action::BrowseRow(2))
            );
            assert_eq!(
                keyboard.feed(if translated { 0x44 } else { 0x09 }),
                Some(Action::BrowseRow(3))
            );
            if !translated {
                assert_eq!(keyboard.feed(0xf0), None);
                assert_eq!(keyboard.feed(f7), None);
            } else {
                assert_eq!(keyboard.feed(f7 | 0x80), None);
            }
        }
    }

    #[cfg(feature = "qemu-note-editor")]
    #[test]
    fn creation_rechecks_committed_body_and_metadata_after_selection() {
        use crate::note_editor::Document;
        use sorveth_note::{Error, Revision};
        let id = DocumentId::First;
        let mut blank = Document::from_revision(id, None).unwrap();
        assert!(can_create_blank(&blank));
        blank
            .set_name_revision(
                id,
                Ok(Some(names::Revision {
                    generation: 1,
                    name: names::Name::new("ORPHAN").unwrap(),
                })),
            )
            .unwrap();
        assert!(!can_create_blank(&blank));
        blank
            .set_name_revision(id, Err(Error::Incompatible))
            .unwrap();
        assert!(!can_create_blank(&blank));
        let committed = Document::from_revision(
            id,
            Some(Revision {
                generation: 1,
                text: "",
            }),
        )
        .unwrap();
        assert!(!can_create_blank(&committed)); // saved empty content is still occupied
    }

    #[cfg(feature = "qemu-note-editor")]
    #[test]
    fn browser_pointer_requires_matching_press_release_and_never_drags_window() {
        let mut scene = Scene::default();
        scene.browser = Some(NoteBrowser::new([
            BrowseEntry::Empty,
            BrowseEntry::Refused,
            BrowseEntry::Empty,
            BrowseEntry::Refused,
        ]));
        let mut event = |dx, dy, left| scene.pointer_event(PointerEvent { dx, dy, left }, 800, 600);
        // Pointer starts at (200,0). The modal begins at (226,150).
        assert_eq!(event(120, 194, false), None);
        assert_eq!(event(0, 0, true), None);
        assert_eq!(event(0, 41, true), None); // drag across rows cancels
        assert_eq!(event(0, 0, false), None);
        assert_eq!(event(0, 0, true), None);
        assert_eq!(event(0, 0, false), Some(Action::BrowseRow(1)));
        assert_eq!(event(0, -41, false), None);
        assert_eq!(event(0, 0, true), None);
        assert_eq!(event(0, 0, false), Some(Action::BrowseRow(0)));
        assert_eq!(event(-120, 0, false), None); // outside modal
        assert_eq!(event(0, 0, true), None);
        assert_eq!(event(120, 166, true), None); // enter while held
        assert_eq!(event(0, 0, false), None);
        assert_eq!(event(0, 0, true), None);
        assert_eq!(event(0, 0, false), Some(Action::CloseFocused));
        assert_eq!(scene.focused(), Some(0));
        assert!(scene.drag.is_none());
        assert_eq!(scene.position(0, 800, 600), (220, 99));
        assert_eq!(scene.browser.as_ref().unwrap().select(0), None);
        assert_eq!(scene.browser.as_ref().unwrap().select(1), None);
    }

    #[test]
    fn ps2_packets_decode_signed_axes_and_keep_button_on_overflow() {
        let mut mouse = Mouse::default();
        assert_eq!(mouse.feed(0), None);
        assert_eq!(mouse.feed(0x39), None);
        assert_eq!(mouse.feed(0xff), None);
        assert_eq!(
            mouse.feed(0xfd),
            Some(PointerEvent {
                dx: -1,
                dy: 3,
                left: true
            })
        );
        assert_eq!(mouse.feed(0xc8), None);
        assert_eq!(mouse.feed(0xff), None);
        assert_eq!(
            mouse.feed(0xff),
            Some(PointerEvent {
                dx: 0,
                dy: 0,
                left: false
            })
        );
    }

    #[test]
    fn pointer_raises_visible_window_and_drag_is_local_to_one_space() {
        let mut scene = Scene::default();
        scene.apply(Action::FocusNext);
        let _ = scene.pointer_event(
            PointerEvent {
                dx: 30,
                dy: 110,
                left: false,
            },
            800,
            600,
        );
        let _ = scene.pointer_event(
            PointerEvent {
                dx: 0,
                dy: 0,
                left: true,
            },
            800,
            600,
        );
        assert_eq!(scene.focus[0], 0);
        let _ = scene.pointer_event(
            PointerEvent {
                dx: 53,
                dy: 37,
                left: true,
            },
            800,
            600,
        );
        let _ = scene.pointer_event(
            PointerEvent {
                dx: 0,
                dy: 0,
                left: false,
            },
            800,
            600,
        );
        assert_eq!(scene.position(0, 800, 600), (273, 136));
        scene.apply(Action::SwitchSpace);
        assert_eq!(scene.position(0, 800, 600), (220, 99));
        scene.apply(Action::SwitchSpace);
        assert_eq!(scene.position(0, 800, 600), (273, 136));
    }
    #[test]
    fn client_frame_rejects_wrong_shape_stride_version_and_palette() {
        let mut bytes = [0; 132];
        bytes[..4].copy_from_slice(&[1, 16, 8, 16]);
        bytes[27] = 3;
        assert!(ClientFrame::parse(bytes, 4).is_some());
        assert!(ClientFrame::parse(bytes, 5).is_none());
        for (index, value) in [(0, 2), (1, 0), (2, 255), (3, 32), (27, 4)] {
            let mut bad = bytes;
            bad[index] = value;
            assert!(ClientFrame::parse(bad, 0).is_none());
        }
    }
}
