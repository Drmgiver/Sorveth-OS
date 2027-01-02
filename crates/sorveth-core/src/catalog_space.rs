//! Feature-only trusted Space UI over the scoped file catalog.
//! The browser snapshot is presentation, not authority. It never exports
//! a file handle or any extent to the linked CPL3 Notes client.
use super::{Action, Scene, Surface, FOCUSED, INK, TEXT};
use crate::{
    catalog_note::{CatalogNote, Error as NoteError},
    catalog_service::{Error as ServiceError, Service, MAX_REQUEST},
    note_editor::{EditResult, Event, CAPACITY},
};
use sorveth_cap::Rights;
use sorveth_note::{
    catalog::{Catalog, Error as CatalogError, File, MetadataSlot, MAX_FILES, MAX_NAME},
    catalog_io::{self, BlockDevice},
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

// Full on-disk u64 generation, without truncation or heap formatting.
fn generation_decimal(mut value: u64) -> ([u8; 20], usize) {
    let mut digits = [b'0'; 20];
    let mut start = digits.len();
    loop {
        start -= 1;
        digits[start] = b'0' + (value % 10) as u8;
        value /= 10;
        if value == 0 {
            return (digits, start);
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BrowserMode {
    Open,
    Rename,
    Delete,
    Copy,
    Info,
}

pub(super) struct Browser {
    entries: [Option<File>; MAX_FILES],
    baseline: Catalog,
    mode: BrowserMode,
    pressed: Option<usize>,
}

impl Browser {
    fn new(catalog: Catalog, mode: BrowserMode) -> Self {
        let mut entries = [None; MAX_FILES];
        for (slot, file) in entries.iter_mut().zip(catalog.files()) {
            *slot = Some(*file);
        }
        Self {
            entries,
            baseline: catalog,
            mode,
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
        surface.text(
            x + 8,
            y + 8,
            match self.mode {
                BrowserMode::Open => "SAVED FILES",
                BrowserMode::Rename => "RENAME FILES",
                BrowserMode::Delete => "DELETE FILES",
                BrowserMode::Copy => "COPY FILES",
                BrowserMode::Info => "FILE INFO",
            },
            2,
            FOCUSED,
        );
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
                    match self.mode {
                        BrowserMode::Rename => "RENAME FILE",
                        BrowserMode::Delete => "DELETE FILE",
                        BrowserMode::Copy if file.len() as usize > MAX_REQUEST => "TOO LARGE",
                        BrowserMode::Copy => "COPY FILE",
                        BrowserMode::Info => "INSPECT",
                        BrowserMode::Open if file.len() as usize > CAPACITY => "TOO LARGE",
                        BrowserMode::Open => "OPEN NOTE",
                    },
                    1,
                    FOCUSED,
                );
                // Byte count is independent of the name and stable ID.
                // The guarded 2 MiB fixture fits its decimal count in this
                // column even at the 480px minimum supported framebuffer.
                surface.text(x + 184, top + 9, "B", 1, FOCUSED);
                let (digits, start) = decimal(file.len());
                surface.text(
                    x + 196,
                    top + 9,
                    core::str::from_utf8(&digits[start..]).unwrap(),
                    1,
                    TEXT,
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

pub(super) struct StorageDialog {
    usage: sorveth_note::catalog::Usage,
    baseline: Catalog,
    check: Option<Result<catalog_io::FileCheck, &'static str>>,
}

impl StorageDialog {
    fn run_check<B: BlockDevice>(&mut self, service: &mut Service<'_, B>) -> bool {
        if self.check.is_some() {
            return false;
        }
        self.check = Some(
            service
                .check_files(self.baseline, self.usage)
                .map_err(storage_status),
        );
        true
    }

    pub(super) fn draw(&self, width: u32, height: u32, surface: &mut impl Surface) {
        let (x, y, w) = Browser::frame(width, height);
        let h = 189;
        surface.rect(x, y, w, h, FOCUSED);
        surface.rect(x + 2, y + 2, w - 4, h - 4, INK);
        if let Some(check) = self.check {
            surface.text(x + 8, y + 8, "FILE CHECK", 2, FOCUSED);
            match check {
                Ok(result) => {
                    for (row, (label, value)) in [
                        ("CHECKSUM OK", result.checked_ok),
                        ("DATA DAMAGED", result.damaged),
                        ("TOO LARGE", result.skipped),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let top = y + 32 + row as u32 * 17;
                        let (digits, start) = decimal(value);
                        surface.text(x + 8, top, label, 1, FOCUSED);
                        surface.text(
                            x + 112,
                            top,
                            core::str::from_utf8(&digits[start..]).unwrap(),
                            1,
                            TEXT,
                        );
                    }
                    surface.text(x + 8, y + 93, "LIVE FILES ONLY", 1, TEXT);
                    surface.text(x + 8, y + 106, "NO REPAIR PERFORMED", 1, TEXT);
                    if self.usage.recovery_read_only {
                        surface.text(x + 8, y + 119, "RECOVERY READ ONLY", 1, TEXT);
                    }
                }
                Err(status) => surface.text(x + 8, y + 32, status, 1, TEXT),
            }
            surface.text(x + 8, y + 175, "ESC CLOSE", 1, TEXT);
            return;
        }
        surface.text(x + 8, y + 8, "STORAGE", 2, FOCUSED);
        let rows = [
            ("FILES", self.usage.files),
            ("DATA SECTORS", self.usage.data_sectors),
            ("LIVE SECTORS", self.usage.live_sectors),
            ("PREVIOUS ONLY", self.usage.previous_only),
            ("FREE SECTORS", self.usage.free_sectors),
            ("LARGEST RUN", self.usage.largest_run),
            ("VALID SLOTS", self.usage.valid_slots),
        ];
        for (row, (label, value)) in rows.into_iter().enumerate() {
            let top = y + 29 + row as u32 * 13;
            surface.text(x + 8, top, label, 1, FOCUSED);
            let (digits, start) = decimal(value);
            let value = if self.usage.recovery_read_only && (3..=5).contains(&row) {
                "UNKNOWN"
            } else {
                core::str::from_utf8(&digits[start..]).unwrap()
            };
            surface.text(x + 112, top, value, 1, TEXT);
            if row == 0 {
                surface.text(x + 130, top, "OF 8", 1, TEXT);
            }
        }
        surface.text(x + 8, y + 121, "METADATA GENERATIONS", 1, FOCUSED);
        for (slot, state) in self.usage.metadata_slots.into_iter().enumerate() {
            let top = y + 134 + slot as u32 * 13;
            let label = match (slot, slot == self.usage.selected_slot) {
                (0, true) => "SLOT 0 ACTIVE",
                (1, true) => "SLOT 1 ACTIVE",
                (0, false) => "SLOT 0",
                _ => "SLOT 1",
            };
            surface.text(x + 8, top, label, 1, FOCUSED);
            match state {
                MetadataSlot::Blank => surface.text(x + 112, top, "BLANK", 1, TEXT),
                MetadataSlot::Invalid => surface.text(x + 112, top, "INVALID", 1, TEXT),
                MetadataSlot::Valid(generation) => {
                    let (digits, start) = generation_decimal(generation);
                    surface.text(
                        x + 112,
                        top,
                        core::str::from_utf8(&digits[start..]).unwrap(),
                        1,
                        TEXT,
                    );
                }
            }
        }
        surface.text(
            x + 8,
            y + 161,
            if self.usage.recovery_read_only {
                "RECOVERY READ ONLY"
            } else {
                "512 BYTES PER SECTOR"
            },
            1,
            TEXT,
        );
        surface.text(x + 8, y + 175, "ESC CLOSE   V CHECK FILES", 1, TEXT);
    }
}

// This modal contains only the trusted metadata and integrity result.
// It has no handle, mutation action, extent, or app session.
pub(super) struct InfoDialog {
    name: [u8; MAX_NAME],
    name_len: usize,
    id: u32,
    bytes: u32,
    integrity: &'static str,
}

impl InfoDialog {
    fn inspect<B: BlockDevice>(
        baseline: Catalog,
        file: File,
        service: &mut Service<'_, B>,
    ) -> Result<Self, &'static str> {
        let current = service.inventory().map_err(storage_status)?;
        if current != baseline || current.find(file.id()).copied() != Some(file) {
            return Err("STORAGE CHANGED");
        }
        let integrity = if file.len() as usize > MAX_REQUEST {
            "CHECK TOO LARGE"
        } else {
            let grant = service
                .grant(file.id(), Rights::READ)
                .map_err(storage_status)?;
            let result = service
                .inspect(grant)
                .and_then(|snap| service.verify(grant, snap));
            if service.revoke(grant).is_err() {
                crate::halt_forever();
            }
            match result {
                Ok(()) => "CHECKSUM OK",
                Err(ServiceError::Storage(
                    catalog_io::Error::DataMismatch
                    | catalog_io::Error::Catalog(CatalogError::BadData),
                )) => "DATA CHECK FAILED",
                Err(error) => match storage_status(error) {
                    "STORAGE CHANGED" => return Err("STORAGE CHANGED"),
                    "RECOVERY REQUIRED" => return Err("RECOVERY REQUIRED"),
                    _ => "CHECK FAILED",
                },
            }
        };
        let (name, name_len) = display_name(file.name());
        Ok(Self {
            name,
            name_len,
            id: file.id(),
            bytes: file.len(),
            integrity,
        })
    }

    pub(super) fn draw(&self, width: u32, height: u32, surface: &mut impl Surface) {
        let (x, y, w) = Browser::frame(width, height);
        surface.rect(x, y, w, 130, FOCUSED);
        surface.rect(x + 2, y + 2, w - 4, 126, INK);
        surface.text(x + 8, y + 8, "FILE DETAILS", 2, FOCUSED);
        surface.text(
            x + 8,
            y + 32,
            core::str::from_utf8(&self.name[..self.name_len]).unwrap(),
            1,
            TEXT,
        );
        for (label, value, top) in [("ID", self.id, 43), ("BYTES", self.bytes, 56)] {
            surface.text(x + 8, y + top, label, 1, FOCUSED);
            let (digits, start) = decimal(value);
            surface.text(
                x + 62,
                y + top,
                core::str::from_utf8(&digits[start..]).unwrap(),
                1,
                TEXT,
            );
        }
        surface.text(x + 8, y + 72, self.integrity, 1, FOCUSED);
        surface.text(x + 8, y + 90, "READ ONLY", 1, TEXT);
        surface.text(x + 8, y + 107, "ESC CLOSE", 1, TEXT);
    }
}

// A modal name edit is an explicit trusted user intent. It carries the
// exact catalog observed when opening, not an app-supplied handle or ID.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum NameIntent {
    Create,
    Rename(File),
    Delete(File),
    Copy(File),
}
pub(super) struct NameDialog {
    baseline: Catalog,
    intent: NameIntent,
    bytes: [u8; MAX_NAME],
    len: usize,
    status: &'static str,
}

impl NameDialog {
    fn new(baseline: Catalog, intent: NameIntent) -> Self {
        Self {
            baseline,
            intent,
            bytes: [0; MAX_NAME],
            len: 0,
            status: if matches!(intent, NameIntent::Delete(_)) {
                "TYPE DELETE"
            } else {
                "TYPE A NAME"
            },
        }
    }
    fn text(&self) -> &str {
        core::str::from_utf8(&self.bytes[..self.len]).unwrap()
    }
    fn append(&mut self, ch: u8) {
        if self.len < MAX_NAME && (ch.is_ascii_uppercase() || ch.is_ascii_digit() || ch == b' ') {
            self.bytes[self.len] = ch;
            self.len += 1;
            self.status = self.confirmation_status();
        } else if self.len == MAX_NAME {
            self.status = "NAME FULL";
        }
    }
    fn backspace(&mut self) {
        if self.len > 0 {
            self.len -= 1;
            self.bytes[self.len] = 0;
        }
        self.status = self.confirmation_status();
    }
    fn confirmation_status(&self) -> &'static str {
        if matches!(self.intent, NameIntent::Delete(_)) && self.text() != "DELETE" {
            "TYPE DELETE"
        } else {
            "ENTER TO CONFIRM"
        }
    }
    pub(super) fn draw(&self, width: u32, height: u32, surface: &mut impl Surface) {
        let (x, y, w) = Browser::frame(width, height);
        surface.rect(x, y, w, 130, FOCUSED);
        surface.rect(x + 2, y + 2, w - 4, 126, INK);
        let title = match self.intent {
            NameIntent::Create => "NEW NOTE",
            NameIntent::Rename(_) => "RENAME FILE",
            NameIntent::Delete(_) => "DELETE FILE",
            NameIntent::Copy(_) => "COPY FILE",
        };
        surface.text(x + 8, y + 8, title, 2, FOCUSED);
        if let NameIntent::Rename(file) | NameIntent::Delete(file) | NameIntent::Copy(file) =
            self.intent
        {
            let (bytes, len) = display_name(file.name());
            surface.text(
                x + 8,
                y + 32,
                core::str::from_utf8(&bytes[..len]).unwrap(),
                1,
                TEXT,
            );
            surface.text(x + 8, y + 43, "ID", 1, FOCUSED);
            let (digits, start) = decimal(file.id());
            surface.text(
                x + 26,
                y + 43,
                core::str::from_utf8(&digits[start..]).unwrap(),
                1,
                TEXT,
            );
            surface.text(x + 104, y + 43, "BYTES", 1, FOCUSED);
            let (digits, start) = decimal(file.len());
            surface.text(
                x + 140,
                y + 43,
                core::str::from_utf8(&digits[start..]).unwrap(),
                1,
                TEXT,
            );
        }
        surface.text(x + 8, y + 61, self.text(), 1, TEXT);
        surface.text(x + 8, y + 78, self.status, 1, FOCUSED);
        if matches!(self.intent, NameIntent::Delete(_)) {
            surface.text(x + 8, y + 94, "REMOVE FILE  NO UNDO", 1, TEXT);
        }
        surface.text(x + 8, y + 107, "ENTER CONFIRM  ESC CANCEL", 1, TEXT);
    }

    fn commit<B: BlockDevice>(
        &self,
        service: &mut Service<'_, B>,
    ) -> Result<NameOutcome, &'static str> {
        let name = self.text();
        if matches!(self.intent, NameIntent::Delete(_)) {
            if name != "DELETE" {
                return Err("TYPE DELETE");
            }
        } else if name.is_empty() || name.starts_with(' ') || name.ends_with(' ') {
            return Err("NAME REQUIRED");
        }
        let current = service.inventory().map_err(storage_status)?;
        if current != self.baseline {
            return Err("STORAGE CHANGED");
        }
        let id = match self.intent {
            NameIntent::Create => {
                if current.files().count() == MAX_FILES {
                    return Err("CATALOG FULL");
                }
                let id = service.provision(name, &[]).map_err(storage_status)?;
                return Ok(NameOutcome::Created(id));
            }
            NameIntent::Rename(file) => {
                if current.find(file.id()).copied() != Some(file) {
                    return Err("STORAGE CHANGED");
                }
                if file.name() == name {
                    return Ok(NameOutcome::Unchanged);
                }
                file.id()
            }
            NameIntent::Delete(file) | NameIntent::Copy(file) => {
                if current.find(file.id()).copied() != Some(file) {
                    return Err("STORAGE CHANGED");
                }
                if matches!(self.intent, NameIntent::Copy(_)) && file.len() as usize > MAX_REQUEST {
                    return Err("FILE TOO LARGE");
                }
                file.id()
            }
        };
        // Only the selected identity gets transient metadata authority.
        // READ|MANAGE cannot replace bytes, and the native Notes app
        // never receives the grant, even while this modal is on screen.
        let grant = service
            .grant(id, Rights::READ | Rights::MANAGE)
            .map_err(storage_status)?;
        if matches!(self.intent, NameIntent::Delete(_)) {
            let result = service
                .inspect(grant)
                .and_then(|snapshot| service.remove(grant, snapshot));
            // Successful removal retires this grant in the service.
            // A failed/uncertain publication must retire it here, even
            // if the service now refuses all storage operations.
            if let Err(error) = result {
                if service.revoke(grant).is_err() {
                    crate::halt_forever();
                }
                return Err(storage_status(error));
            }
            return Ok(NameOutcome::Deleted);
        }
        if matches!(self.intent, NameIntent::Copy(_)) {
            let result = service
                .inspect(grant)
                .and_then(|snapshot| service.duplicate(grant, snapshot, name))
                .map(|_| NameOutcome::Copied)
                .map_err(storage_status);
            if service.revoke(grant).is_err() {
                crate::halt_forever();
            }
            return result;
        }
        let result = (|| {
            let snapshot = service.inspect(grant).map_err(storage_status)?;
            let renamed = service
                .rename(grant, snapshot, name)
                .map_err(storage_status)?;
            if renamed.id() != id || renamed.name() != name || renamed.len() != snapshot.len() {
                crate::halt_forever();
            }
            Ok(NameOutcome::Renamed)
        })();
        if service.revoke(grant).is_err() {
            crate::halt_forever();
        }
        result
    }
}

#[derive(Debug, Eq, PartialEq)]
enum NameOutcome {
    Created(u32),
    Renamed,
    Deleted,
    Copied,
    Unchanged,
}

fn storage_status<E>(error: ServiceError<E>) -> &'static str {
    match error {
        ServiceError::Stale | ServiceError::Storage(catalog_io::Error::Changed) => {
            "STORAGE CHANGED"
        }
        ServiceError::TooLarge => "FILE TOO LARGE",
        ServiceError::Storage(catalog_io::Error::Catalog(CatalogError::NoSpace)) => "NO FREE SPACE",
        ServiceError::Storage(catalog_io::Error::Catalog(CatalogError::DuplicateName)) => {
            "NAME EXISTS"
        }
        ServiceError::Storage(catalog_io::Error::Catalog(CatalogError::Full)) => "CATALOG FULL",
        ServiceError::RecoveryRequired
        | ServiceError::Storage(
            catalog_io::Error::Uncertain
            | catalog_io::Error::Catalog(CatalogError::RecoveryRequired),
        ) => "RECOVERY REQUIRED",
        _ => "STORAGE REFUSED",
    }
}

// Distinguish a potentially published revision from a refused write.
// CatalogNote retains its dirty draft on every error; this is display
// guidance only, not authority to retry or discard it.
fn note_save_status<E>(error: NoteError<E>) -> &'static str {
    match error {
        NoteError::Storage(error) => match storage_status(error) {
            "STORAGE REFUSED" => "SAVE FAILED",
            specific => specific,
        },
        _ => "SAVE FAILED",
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
    pub(super) name_dialog: Option<NameDialog>,
    pub(super) info_dialog: Option<InfoDialog>,
    pub(super) storage_dialog: Option<StorageDialog>,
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
        if scene.catalog.storage_dialog.is_some() {
            if action == Action::CloseFocused {
                scene.catalog.storage_dialog = None;
                Self::status(scene, "", "SORVETH CATALOG SPACE: storage closed");
            } else if action == Action::NoteChar(b'V') {
                let dialog = scene.catalog.storage_dialog.as_mut().unwrap();
                if dialog.run_check(service) {
                    crate::serial::write_line("SORVETH CATALOG SPACE: file check finished");
                } else {
                    crate::serial::write_line("SORVETH CATALOG SPACE: storage input ignored");
                }
            } else {
                crate::serial::write_line("SORVETH CATALOG SPACE: storage input ignored");
            }
            return true;
        }
        if scene.catalog.info_dialog.is_some() {
            if action == Action::CloseFocused {
                scene.catalog.info_dialog = None;
                Self::status(scene, "", "SORVETH CATALOG SPACE: info closed");
            } else {
                crate::serial::write_line("SORVETH CATALOG SPACE: info input ignored");
            }
            return true;
        }
        if scene.catalog.name_dialog.is_some() {
            match action {
                Action::CloseFocused => {
                    scene.catalog.name_dialog = None;
                    Self::status(scene, "", "SORVETH CATALOG SPACE: name cancelled");
                }
                Action::NoteChar(ch) => {
                    scene.catalog.name_dialog.as_mut().unwrap().append(ch);
                    crate::serial::write_line("SORVETH CATALOG SPACE: name edited");
                }
                Action::NoteBackspace => {
                    scene.catalog.name_dialog.as_mut().unwrap().backspace();
                    crate::serial::write_line("SORVETH CATALOG SPACE: name edited");
                }
                Action::RenameConfirm => {
                    let dialog = scene.catalog.name_dialog.take().unwrap();
                    match dialog.commit(service) {
                        Ok(NameOutcome::Created(id)) => {
                            crate::serial::write_line("SORVETH CATALOG SPACE: file created");
                            let file = service.inventory().ok().and_then(|c| c.find(id).copied());
                            if let Some(file) = file {
                                self.open(scene, service, file);
                            } else {
                                Self::status(
                                    scene,
                                    "CREATED REOPEN FILES",
                                    "SORVETH CATALOG SPACE: created file lookup refused",
                                );
                            }
                        }
                        Ok(NameOutcome::Renamed) => Self::status(
                            scene,
                            "FILE RENAMED",
                            "SORVETH CATALOG SPACE: file renamed",
                        ),
                        Ok(NameOutcome::Copied) => {
                            Self::status(scene, "FILE COPIED", "SORVETH CATALOG SPACE: file copied")
                        }
                        Ok(NameOutcome::Deleted) => Self::status(
                            scene,
                            "FILE DELETED",
                            "SORVETH CATALOG SPACE: file deleted",
                        ),
                        Ok(NameOutcome::Unchanged) => Self::status(
                            scene,
                            "NO CHANGES",
                            "SORVETH CATALOG SPACE: unchanged name",
                        ),
                        Err(status) => {
                            scene.catalog.name_dialog = Some(NameDialog { status, ..dialog });
                            crate::serial::write_line("SORVETH CATALOG SPACE: name refused");
                        }
                    }
                }
                _ => {}
            }
            return true;
        }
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
                    let browser = scene.catalog.browser.take().unwrap();
                    match browser.mode {
                        BrowserMode::Open => self.open(scene, service, file),
                        BrowserMode::Info => {
                            match InfoDialog::inspect(browser.baseline, file, service) {
                                Ok(info) => {
                                    scene.catalog.info_dialog = Some(info);
                                    crate::serial::write_line("SORVETH CATALOG SPACE: info opened");
                                }
                                Err(status) => Self::status(
                                    scene,
                                    status,
                                    "SORVETH CATALOG SPACE: info refused",
                                ),
                            }
                        }
                        BrowserMode::Rename => {
                            scene.catalog.name_dialog =
                                Some(NameDialog::new(browser.baseline, NameIntent::Rename(file)));
                            crate::serial::write_line(
                                "SORVETH CATALOG SPACE: rename dialog opened",
                            );
                        }
                        BrowserMode::Copy => {
                            scene.catalog.name_dialog =
                                Some(NameDialog::new(browser.baseline, NameIntent::Copy(file)));
                            crate::serial::write_line("SORVETH CATALOG SPACE: copy dialog opened");
                        }
                        BrowserMode::Delete => {
                            scene.catalog.name_dialog =
                                Some(NameDialog::new(browser.baseline, NameIntent::Delete(file)));
                            crate::serial::write_line(
                                "SORVETH CATALOG SPACE: delete dialog opened",
                            );
                        }
                    }
                }
                _ => {}
            }
            return true;
        }
        if action == Action::StorageInfo && scene.active == 0 {
            if self.note.is_some() {
                scene.focus[0] = 0;
                Self::status(
                    scene,
                    "CLOSE NOTE FIRST",
                    "SORVETH CATALOG SPACE: browse refused active note",
                );
            } else {
                match service
                    .inventory()
                    .and_then(|baseline| service.usage().map(|usage| (baseline, usage)))
                {
                    Ok((baseline, usage)) => {
                        scene.drag = None;
                        scene.catalog.storage_dialog = Some(StorageDialog {
                            usage,
                            baseline,
                            check: None,
                        });
                        crate::serial::write_line("SORVETH CATALOG SPACE: storage opened");
                    }
                    Err(error) => Self::status(
                        scene,
                        storage_status(error),
                        "SORVETH CATALOG SPACE: storage refused",
                    ),
                }
            }
            return true;
        }
        match action {
            Action::BrowseNew
            | Action::NoteRename
            | Action::BrowseNotes
            | Action::DeleteFile
            | Action::CopyFile
            | Action::FileInfo
                if scene.active == 0 =>
            {
                if self.note.is_some() {
                    scene.focus[0] = 0;
                    Self::status(
                        scene,
                        "CLOSE NOTE FIRST",
                        "SORVETH CATALOG SPACE: browse refused active note",
                    );
                } else if let Ok(catalog) = service.inventory() {
                    scene.drag = None;
                    match action {
                        Action::BrowseNew if catalog.files().count() == MAX_FILES => {
                            Self::status(
                                scene,
                                "CATALOG FULL",
                                "SORVETH CATALOG SPACE: create refused full",
                            );
                        }
                        Action::BrowseNew => {
                            scene.catalog.name_dialog =
                                Some(NameDialog::new(catalog, NameIntent::Create));
                            crate::serial::write_line(
                                "SORVETH CATALOG SPACE: create dialog opened",
                            );
                        }
                        Action::NoteRename => {
                            scene.catalog.browser =
                                Some(Browser::new(catalog, BrowserMode::Rename));
                            crate::serial::write_line(
                                "SORVETH CATALOG SPACE: rename browser opened",
                            );
                        }
                        Action::FileInfo => {
                            scene.catalog.browser = Some(Browser::new(catalog, BrowserMode::Info));
                            crate::serial::write_line("SORVETH CATALOG SPACE: info browser opened");
                        }
                        Action::CopyFile => {
                            scene.catalog.browser = Some(Browser::new(catalog, BrowserMode::Copy));
                            crate::serial::write_line("SORVETH CATALOG SPACE: copy browser opened");
                        }
                        Action::DeleteFile => {
                            scene.catalog.browser =
                                Some(Browser::new(catalog, BrowserMode::Delete));
                            crate::serial::write_line(
                                "SORVETH CATALOG SPACE: delete browser opened",
                            );
                        }
                        _ => {
                            scene.catalog.browser = Some(Browser::new(catalog, BrowserMode::Open));
                            crate::serial::write_line("SORVETH CATALOG SPACE: browser opened");
                        }
                    }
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
            | Action::RenameConfirm
            | Action::DeleteFile
            | Action::CopyFile
            | Action::FileInfo
            | Action::StorageInfo => {}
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
                    Err(error) => {
                        let status = note_save_status(error);
                        crate::serial::write("SORVETH CATALOG SPACE: save failure reason=");
                        crate::serial::write_line(status);
                        Self::status(scene, status, "SORVETH CATALOG SPACE: save refused")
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
        let g = sorveth_note::catalog::Geometry::new(*b"SORVETH-SPACE-01", 64).unwrap();
        let mut slots = [[0; sorveth_note::SLOT_SIZE]; 2];
        let p = sorveth_note::catalog::format(g, &slots).unwrap();
        slots[p.index] = p.metadata;
        let mut browser = Browser::new(
            sorveth_note::catalog::open(g, &slots).unwrap(),
            BrowserMode::Open,
        );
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
    fn uncertain_save_reports_recovery_not_success_or_generic_failure() {
        assert_eq!(
            note_save_status::<()>(NoteError::Storage(ServiceError::Storage(
                catalog_io::Error::Uncertain
            ))),
            "RECOVERY REQUIRED"
        );
        assert_eq!(
            note_save_status::<()>(NoteError::Storage(ServiceError::RecoveryRequired)),
            "RECOVERY REQUIRED"
        );
        assert_eq!(
            note_save_status::<()>(NoteError::Storage(ServiceError::Storage(
                catalog_io::Error::Catalog(CatalogError::RecoveryRequired)
            ))),
            "RECOVERY REQUIRED"
        );
        assert_eq!(
            note_save_status::<()>(NoteError::Storage(ServiceError::Stale)),
            "STORAGE CHANGED"
        );
        assert_eq!(
            note_save_status::<()>(NoteError::Storage(ServiceError::Storage(
                catalog_io::Error::Catalog(CatalogError::NoSpace)
            ))),
            "NO FREE SPACE"
        );
        assert_eq!(
            note_save_status(NoteError::Storage(ServiceError::Storage(
                catalog_io::Error::Io(())
            ))),
            "SAVE FAILED"
        );
        assert_eq!(note_save_status::<()>(NoteError::Client), "SAVE FAILED");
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
        let before = Browser::new(catalog::open(g, &slots).unwrap(), BrowserMode::Open);
        let old = before.selected(0).unwrap();
        assert_eq!(old.id(), 1);
        let p = catalog::remove(g, &slots, 1).unwrap();
        slots[p.index] = p.metadata;
        let p = catalog::put(g, &slots, None, "New", b"NEW").unwrap();
        slots[p.index] = p.metadata;
        let now = catalog::open(g, &slots).unwrap();
        assert!(now.find(old.id()).is_none());
        let after = Browser::new(now, BrowserMode::Open);
        assert_eq!(after.selected(0).unwrap().id(), 3);
        assert_eq!(after.selected(1).unwrap().id(), 2);
        assert_eq!(before.selected(0), Some(old));
    }
    struct TestDisk {
        blocks: [sorveth_note::Slot; 32],
        writes: usize,
    }
    impl BlockDevice for TestDisk {
        type Error = ();
        fn geometry(&self) -> sorveth_note::catalog::Geometry {
            sorveth_note::catalog::Geometry::new(*b"SORVETH-SPACE-01", 32).unwrap()
        }
        fn read_sector(&mut self, index: u32) -> Result<sorveth_note::Slot, ()> {
            Ok(self.blocks[index as usize])
        }
        fn write_sector(&mut self, index: u32, bytes: &sorveth_note::Slot) -> Result<(), ()> {
            self.blocks[index as usize] = *bytes;
            self.writes += 1;
            Ok(())
        }
        fn flush(&mut self) -> Result<(), ()> {
            Ok(())
        }
    }
    fn named(c: Catalog, intent: NameIntent, name: &[u8]) -> NameDialog {
        let mut dlg = NameDialog::new(c, intent);
        for &byte in name {
            dlg.append(byte);
        }
        dlg
    }
    #[test]
    fn storage_modal_fits_smallest_frame_and_consumes_pointer() {
        struct Witness {
            labels: usize,
            unknown: usize,
            recovery: bool,
            max_generation: bool,
            selected_slot: bool,
            invalid: bool,
            blank: bool,
        }
        impl Surface for Witness {
            fn rect(&mut self, x: u32, y: u32, w: u32, h: u32, _: u32) {
                assert!(x + w <= 480 && y + h <= 320);
            }
            fn text(&mut self, x: u32, y: u32, text: &str, scale: u32, _: u32) {
                assert!(x + text.len() as u32 * 6 * scale <= 386 && y + 8 * scale <= 269);
                self.labels += 1;
                self.unknown += usize::from(text == "UNKNOWN");
                self.recovery |= text == "RECOVERY READ ONLY";
                self.max_generation |= text == "18446744073709551615";
                self.selected_slot |= text == "SLOT 0 ACTIVE";
                self.invalid |= text == "INVALID";
                self.blank |= text == "BLANK";
            }
        }
        let geometry = sorveth_note::catalog::Geometry::new([1; 16], 32).unwrap();
        let mut slots = [[0; sorveth_note::SLOT_SIZE]; 2];
        let plan = sorveth_note::catalog::format(geometry, &slots).unwrap();
        slots[plan.index] = plan.metadata;
        let baseline = sorveth_note::catalog::open(geometry, &slots).unwrap();
        let mut dialog = StorageDialog {
            baseline,
            check: None,
            usage: sorveth_note::catalog::Usage {
                files: 8,
                data_sectors: u32::MAX - 2,
                live_sectors: 1,
                previous_only: 1,
                free_sectors: u32::MAX - 4,
                largest_run: u32::MAX - 4,
                valid_slots: 2,
                metadata_slots: [
                    MetadataSlot::Valid(u64::MAX),
                    MetadataSlot::Valid(u64::MAX - 1),
                ],
                selected_slot: 0,
                recovery_read_only: false,
            },
        };
        let mut witness = Witness {
            labels: 0,
            unknown: 0,
            recovery: false,
            max_generation: false,
            selected_slot: false,
            invalid: false,
            blank: false,
        };
        dialog.draw(480, 320, &mut witness);
        assert_eq!(witness.labels, 23);
        assert_eq!(witness.unknown, 0);
        assert!(!witness.recovery);
        assert!(witness.max_generation && witness.selected_slot);
        assert!(!witness.invalid && !witness.blank);
        dialog.usage.recovery_read_only = true;
        dialog.usage.valid_slots = 1;
        dialog.usage.metadata_slots[1] = MetadataSlot::Invalid;
        dialog.draw(480, 320, &mut witness);
        assert_eq!(witness.labels, 46);
        assert_eq!(witness.unknown, 3);
        assert!(witness.recovery && witness.invalid);
        dialog.usage.metadata_slots[1] = MetadataSlot::Blank;
        dialog.draw(480, 320, &mut witness);
        assert!(witness.blank);
        let mut scene = Scene::default();
        scene.catalog.storage_dialog = Some(dialog);
        let active = scene.active;
        assert_eq!(
            scene.pointer_event(
                super::super::PointerEvent {
                    dx: 80,
                    dy: 60,
                    left: true
                },
                480,
                320
            ),
            None
        );
        assert_eq!(scene.active, active);
        assert!(scene.drag.is_none());
    }

    #[test]
    fn explicit_file_check_is_modal_bounded_and_read_only() {
        use sorveth_note::catalog_io::Volume;
        let mut disk = TestDisk {
            blocks: [[0; sorveth_note::SLOT_SIZE]; 32],
            writes: 0,
        };
        let mut volume = Volume::new(&mut disk);
        volume.format_blank().unwrap();
        let mut service = Service::new(volume).unwrap();
        service.provision("A", b"DATA").unwrap();
        service.provision("EMPTY", &[]).unwrap();
        let baseline = service.inventory().unwrap();
        let usage = service.usage().unwrap();
        let mut dialog = StorageDialog {
            usage,
            baseline,
            check: None,
        };
        assert!(dialog.run_check(&mut service));
        assert_eq!(
            dialog.check,
            Some(Ok(catalog_io::FileCheck {
                checked_ok: 2,
                damaged: 0,
                skipped: 0,
            }))
        );
        struct Witness {
            bits: u32,
        }
        impl Surface for Witness {
            fn rect(&mut self, x: u32, y: u32, w: u32, h: u32, _: u32) {
                assert!(x + w <= 480 && y + h <= 320);
            }
            fn text(&mut self, x: u32, y: u32, text: &str, scale: u32, _: u32) {
                assert!(x + text.len() as u32 * 6 * scale <= 386 && y + 8 * scale <= 269);
                self.bits |= match text {
                    "FILE CHECK" => 1,
                    "CHECKSUM OK" => 2,
                    "DATA DAMAGED" => 4,
                    "TOO LARGE" => 8,
                    "LIVE FILES ONLY" => 16,
                    "NO REPAIR PERFORMED" => 32,
                    "ESC CLOSE" => 64,
                    _ => 0,
                };
            }
        }
        let mut witness = Witness { bits: 0 };
        dialog.draw(480, 320, &mut witness);
        assert_eq!(witness.bits, 127);
        assert!(!dialog.run_check(&mut service));
        assert_eq!(
            dialog.check,
            Some(Ok(catalog_io::FileCheck {
                checked_ok: 2,
                damaged: 0,
                skipped: 0,
            }))
        );
        drop(service);
        assert_eq!(disk.writes, 4);
    }

    #[test]
    fn storage_usage_is_read_only_and_counts_retained_extent() {
        use sorveth_note::catalog_io::Volume;
        let mut disk = TestDisk {
            blocks: [[0; sorveth_note::SLOT_SIZE]; 32],
            writes: 0,
        };
        let mut volume = Volume::new(&mut disk);
        volume.format_blank().unwrap();
        volume.put(None, "A", &[7; 513]).unwrap();
        volume.put(Some(1), "A", &[8]).unwrap();
        let baseline = disk.blocks;
        let writes = disk.writes;
        let mut service = Service::new(Volume::new(&mut disk)).unwrap();
        for _ in 0..40 {
            let usage = service.usage().unwrap();
            assert_eq!(
                (
                    usage.files,
                    usage.live_sectors,
                    usage.previous_only,
                    usage.free_sectors,
                    usage.largest_run,
                    usage.valid_slots
                ),
                (1, 1, 2, 27, 27, 2)
            );
        }
        drop(service);
        assert_eq!(disk.blocks, baseline);
        assert_eq!(disk.writes, writes);
    }

    #[test]
    fn file_info_checks_current_identity_and_retires_every_read_grant() {
        use sorveth_note::catalog_io::Volume;
        let mut disk = TestDisk {
            blocks: [[0; sorveth_note::SLOT_SIZE]; 32],
            writes: 0,
        };
        let mut volume = Volume::new(&mut disk);
        volume.format_blank().unwrap();
        let mut service = Service::new(volume).unwrap();
        service.provision("ARCHIVE", &[7; 513]).unwrap();
        service.provision("EMPTY FILE", &[]).unwrap();
        let base = service.inventory().unwrap();
        for _ in 0..40 {
            for id in [1, 2] {
                let file = *base.find(id).unwrap();
                let info = InfoDialog::inspect(base, file, &mut service).unwrap();
                assert_eq!(info.id, file.id());
                assert_eq!(info.bytes, file.len());
                assert_eq!(&info.name[..info.name_len], file.name().as_bytes());
                assert_eq!(info.integrity, "CHECKSUM OK");
            }
        }
        assert_eq!(service.inventory().unwrap(), base);
        service.provision("OTHER", &[]).unwrap();
        assert!(matches!(
            InfoDialog::inspect(base, *base.find(1).unwrap(), &mut service),
            Err("STORAGE CHANGED")
        ));
        drop(service);
        assert_eq!(disk.writes, 6); // format, two payload sectors and three metadata writes
    }

    #[test]
    fn trusted_name_commit_rejects_blank_duplicate_stale_and_full_without_overwrite() {
        use sorveth_note::catalog_io::Volume;
        let mut disk = TestDisk {
            blocks: [[0; sorveth_note::SLOT_SIZE]; 32],
            writes: 0,
        };
        let mut volume = Volume::new(&mut disk);
        volume.format_blank().unwrap();
        let mut service = Service::new(volume).unwrap();
        assert_eq!(service.provision("ALPHA", b"ORIGINAL"), Ok(1));
        let first = service.inventory().unwrap();
        for name in [b"".as_slice(), b" ", b" BAD", b"BAD "] {
            assert_eq!(
                named(first, NameIntent::Create, name).commit(&mut service),
                Err("NAME REQUIRED")
            );
        }
        assert_eq!(
            named(first, NameIntent::Create, b"ALPHA").commit(&mut service),
            Err("NAME EXISTS")
        );
        assert_eq!(service.inventory().unwrap(), first);
        let stale = named(first, NameIntent::Rename(*first.find(1).unwrap()), b"STALE");
        assert_eq!(
            named(first, NameIntent::Create, b"PROJECT").commit(&mut service),
            Ok(NameOutcome::Created(2))
        );
        let second = service.inventory().unwrap();
        assert_eq!(second.find(2).unwrap().len(), 0);
        assert_eq!(stale.commit(&mut service), Err("STORAGE CHANGED"));
        assert_eq!(
            named(first, NameIntent::Create, b"OLD BASE").commit(&mut service),
            Err("STORAGE CHANGED")
        );
        let duplicate = named(
            second,
            NameIntent::Rename(*second.find(1).unwrap()),
            b"PROJECT",
        );
        // Every failed metadata operation retires the temporary grant.
        for _ in 0..40 {
            assert_eq!(duplicate.commit(&mut service), Err("NAME EXISTS"));
        }
        assert_eq!(service.inventory().unwrap(), second);
        let same = named(
            second,
            NameIntent::Rename(*second.find(1).unwrap()),
            b"ALPHA",
        );
        assert_eq!(same.commit(&mut service), Ok(NameOutcome::Unchanged));
        assert_eq!(service.inventory().unwrap(), second);
        assert_eq!(
            named(
                second,
                NameIntent::Rename(*second.find(1).unwrap()),
                b"RENAMED"
            )
            .commit(&mut service),
            Ok(NameOutcome::Renamed)
        );
        let third = service.inventory().unwrap();
        assert_eq!(third.find(1).unwrap().name(), "RENAMED");
        assert_eq!(third.find(1).unwrap().len(), 8);
        let read = service.grant(1, Rights::READ).unwrap();
        let snapshot = service.inspect(read).unwrap();
        let mut payload = [0; 8];
        service.read(read, snapshot, &mut payload).unwrap();
        assert_eq!(&payload, b"ORIGINAL");
        service.revoke(read).unwrap();
        for name in ["A", "B", "C", "D", "E", "F"] {
            service.provision(name, &[]).unwrap();
        }
        let full = service.inventory().unwrap();
        assert_eq!(
            named(full, NameIntent::Create, b"EXTRA").commit(&mut service),
            Err("CATALOG FULL")
        );
        assert_eq!(service.inventory().unwrap(), full);
        drop(service);
        assert_eq!(disk.writes, 11); // format, first file (data+metadata), two metadata ops, six empty files
    }
    #[test]
    fn trusted_delete_needs_exact_confirmation_and_current_identity() {
        use sorveth_note::catalog_io::Volume;
        let mut disk = TestDisk {
            blocks: [[0; sorveth_note::SLOT_SIZE]; 32],
            writes: 0,
        };
        let mut volume = Volume::new(&mut disk);
        volume.format_blank().unwrap();
        let mut service = Service::new(volume).unwrap();
        assert_eq!(service.provision("ALPHA", b"ORIGINAL"), Ok(1));
        assert_eq!(service.provision("BETA", b"UNCHANGED"), Ok(2));
        let base = service.inventory().unwrap();
        let target = *base.find(1).unwrap();
        for word in [b"".as_slice(), b"DEL", b"DELETE ", b" DELETE", b"DELETE2"] {
            assert_eq!(
                named(base, NameIntent::Delete(target), word).commit(&mut service),
                Err("TYPE DELETE")
            );
        }
        assert_eq!(service.inventory().unwrap(), base);
        assert_eq!(service.provision("EXTRA", &[]), Ok(3));
        assert_eq!(
            named(base, NameIntent::Delete(target), b"DELETE").commit(&mut service),
            Err("STORAGE CHANGED")
        );
        let newer = service.inventory().unwrap();
        let content = service.grant(1, Rights::READ | Rights::WRITE).unwrap();
        let snapshot = service.inspect(content).unwrap();
        assert_eq!(
            service.remove(content, snapshot),
            Err(ServiceError::Authority)
        );
        service.revoke(content).unwrap();
        // Give another observer read authority. Removing one exact File
        // invalidates that old witness, not any other identity.
        let observer = service.grant(1, Rights::READ).unwrap();
        assert_eq!(
            named(newer, NameIntent::Delete(target), b"DELETE").commit(&mut service),
            Ok(NameOutcome::Deleted)
        );
        let after = service.inventory().unwrap();
        assert!(after.find(1).is_none());
        assert_eq!(after.find(2), newer.find(2));
        assert_eq!(after.find(3), newer.find(3));
        assert_eq!(service.inspect(observer), Err(ServiceError::Missing));
        // Same name may be reused but an old ID cannot refer to the new file.
        assert_eq!(service.provision("ALPHA", &[]), Ok(4));
        assert_eq!(service.inspect(observer), Err(ServiceError::Missing));
        let fresh = service.inventory().unwrap();
        for _ in 0..40 {
            assert_eq!(
                named(fresh, NameIntent::Delete(target), b"DELETE").commit(&mut service),
                Err("STORAGE CHANGED")
            );
        }
        service.revoke(observer).unwrap();
        let mut all = [None; 16];
        for slot in &mut all {
            *slot = Some(service.grant(2, Rights::READ).unwrap());
        }
        for grant in all.into_iter().flatten() {
            service.revoke(grant).unwrap();
        }
        // The user did not overwrite the other note's bytes.
        let b = service.grant(2, Rights::READ).unwrap();
        let mut bytes = [0; 9];
        let snapshot = service.inspect(b).unwrap();
        service.read(b, snapshot, &mut bytes).unwrap();
        assert_eq!(&bytes, b"UNCHANGED");
        service.revoke(b).unwrap();
        drop(service);
        assert_eq!(disk.writes, 8); // format, two data+metadata, create, remove, new name
    }

    #[test]
    fn browser_byte_sizes_and_copy_bound_are_visible_even_at_minimum_width() {
        use sorveth_note::{catalog, SLOT_SIZE};
        struct Witness {
            label: bool,
            size: bool,
            bound: bool,
        }
        impl Surface for Witness {
            fn rect(&mut self, _: u32, _: u32, _: u32, _: u32, _: u32) {}
            fn text(&mut self, x: u32, _: u32, text: &str, scale: u32, _: u32) {
                // Browser occupies x=146..386 on a 480px surface. The
                // seven-digit capacity of the real fixture fits inside.
                assert!(x + text.len() as u32 * 6 * scale <= 386, "{text}");
                self.label |= text == "B" || text == "BYTES";
                self.size |= text == "65537";
                self.bound |= text == "TOO LARGE";
            }
        }
        let geometry = catalog::Geometry::new(*b"SORVETH-SPACE-01", 4096).unwrap();
        let mut slots = [[0; SLOT_SIZE]; 2];
        let plan = catalog::format(geometry, &slots).unwrap();
        slots[plan.index] = plan.metadata;
        let plan = catalog::put(geometry, &slots, None, "Large", &[0; MAX_REQUEST + 1]).unwrap();
        slots[plan.index] = plan.metadata;
        let catalog = catalog::open(geometry, &slots).unwrap();
        let mut witness = Witness {
            label: false,
            size: false,
            bound: false,
        };
        Browser::new(catalog, BrowserMode::Copy).draw(480, 320, &mut witness);
        assert!(witness.label && witness.size && witness.bound);
        let mut witness = Witness {
            label: false,
            size: false,
            bound: false,
        };
        NameDialog::new(catalog, NameIntent::Copy(*catalog.find(1).unwrap())).draw(
            480,
            320,
            &mut witness,
        );
        assert!(witness.label && witness.size);
    }

    #[test]
    fn trusted_copy_requires_exact_identity_and_new_name_without_grant_leaks() {
        use sorveth_note::catalog_io::Volume;
        let mut disk = TestDisk {
            blocks: [[0; sorveth_note::SLOT_SIZE]; 32],
            writes: 0,
        };
        let mut volume = Volume::new(&mut disk);
        volume.format_blank().unwrap();
        let mut service = Service::new(volume).unwrap();
        let bytes = [0x99; 513];
        assert_eq!(service.provision("ARCHIVE", &bytes), Ok(1));
        let base = service.inventory().unwrap();
        let source = *base.find(1).unwrap();
        let read = service.grant(1, Rights::READ).unwrap();
        let snapshot = service.inspect(read).unwrap();
        assert_eq!(
            service.duplicate(read, snapshot, "COPY"),
            Err(ServiceError::Authority)
        );
        service.revoke(read).unwrap();
        for _ in 0..40 {
            assert_eq!(
                named(base, NameIntent::Copy(source), b"ARCHIVE").commit(&mut service),
                Err("NAME EXISTS")
            );
            assert_eq!(
                named(base, NameIntent::Copy(source), b"").commit(&mut service),
                Err("NAME REQUIRED")
            );
        }
        assert_eq!(service.inventory().unwrap(), base);
        assert_eq!(
            named(base, NameIntent::Copy(source), b"COPY").commit(&mut service),
            Ok(NameOutcome::Copied)
        );
        let after = service.inventory().unwrap();
        assert_eq!(after.find(1), base.find(1));
        assert_ne!(after.find(2).unwrap().start(), source.start());
        assert_eq!(
            named(base, NameIntent::Copy(source), b"STALE").commit(&mut service),
            Err("STORAGE CHANGED")
        );
        let copy = service.grant(2, Rights::READ | Rights::WRITE).unwrap();
        let mut output = [0; 513];
        let witness = service.inspect(copy).unwrap();
        service.read(copy, witness, &mut output).unwrap();
        assert_eq!(output, bytes);
        service.replace(copy, witness, b"NEW").unwrap();
        service.revoke(copy).unwrap();
        let read = service.grant(1, Rights::READ).unwrap();
        let witness = service.inspect(read).unwrap();
        service.read(read, witness, &mut output).unwrap();
        assert_eq!(output, bytes);
        service.revoke(read).unwrap();
        for n in ["A", "B", "C", "D", "E", "F"] {
            service.provision(n, &[]).unwrap();
        }
        let full = service.inventory().unwrap();
        assert_eq!(
            named(full, NameIntent::Copy(source), b"OVERFLOW").commit(&mut service),
            Err("CATALOG FULL")
        );
        assert_eq!(service.inventory().unwrap(), full);
        let mut grants = [None; 16];
        for grant in &mut grants {
            *grant = Some(service.grant(1, Rights::READ).unwrap());
        }
        for grant in grants.into_iter().flatten() {
            service.revoke(grant).unwrap();
        }
    }

    #[test]
    fn modal_input_bound_and_pointer_cannot_forward_workspace_actions() {
        use sorveth_note::catalog_io::Volume;
        let mut disk = TestDisk {
            blocks: [[0; sorveth_note::SLOT_SIZE]; 32],
            writes: 0,
        };
        let mut volume = Volume::new(&mut disk);
        let baseline = volume.format_blank().unwrap();
        let mut dialog = named(baseline, NameIntent::Create, &[b'A'; MAX_NAME]);
        dialog.append(b'B');
        assert_eq!(dialog.text().len(), MAX_NAME);
        assert_eq!(dialog.status, "NAME FULL");
        dialog.backspace();
        dialog.append(b'/');
        assert_eq!(dialog.text().len(), MAX_NAME - 1);
        dialog.append(b'2');
        assert!(dialog.text().ends_with('2'));
        let mut scene = Scene::default();
        scene.catalog.name_dialog = Some(dialog);
        let active = scene.active;
        assert_eq!(
            scene.pointer_event(
                super::super::PointerEvent {
                    dx: 80,
                    dy: 60,
                    left: true
                },
                800,
                600
            ),
            None
        );
        assert_eq!(scene.active, active);
        assert!(scene.drag.is_none());
    }
    #[test]
    fn name_display_and_identity_are_bounded() {
        let (bytes, len) = display_name("Alpha é");
        assert_eq!(&bytes[..len], b"Alpha ?");
        let (num, start) = decimal(u32::MAX);
        assert_eq!(&num[start..], b"4294967295");
    }
}
