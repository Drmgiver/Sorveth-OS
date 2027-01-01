//! A single privileged Notes window session on a supervisor-selected
//! catalog file grant. The native CPL3 client sees only its bounded draft
//! and exact operation mailbox, never a capability, id, path, or revision.
use crate::{
    catalog_service::{Error as ServiceError, Service, Snapshot},
    note_editor::{Draft, EditResult, Event, StorageIntent, CAPACITY},
    process_roots::NoteClient,
};
use sorveth_cap::Handle;
use sorveth_note::catalog_io::BlockDevice;

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Error<E> {
    Client,
    Unsupported,
    Storage(ServiceError<E>),
    WrongBinding,
}
impl<E> From<ServiceError<E>> for Error<E> {
    fn from(value: ServiceError<E>) -> Self {
        Self::Storage(value)
    }
}

pub(crate) struct CatalogNote {
    grant: Handle,
    saved: Snapshot,
    draft: Draft,
    client: NoteClient,
}

fn read_draft<B: BlockDevice>(
    service: &mut Service<'_, B>,
    grant: Handle,
    snapshot: Snapshot,
) -> Result<Draft, Error<B::Error>> {
    if snapshot.len() as usize > CAPACITY {
        return Err(Error::Unsupported);
    }
    let mut bytes = [0; CAPACITY];
    let contents = &mut bytes[..snapshot.len() as usize];
    service.read(grant, snapshot, contents)?;
    Draft::from_text(contents).map_err(|_| Error::Unsupported)
}

impl CatalogNote {
    /// Only supervisor code selects a file grant. An actual isolated native
    /// Open acknowledgment is required before reading its existing contents.
    pub(crate) fn open<B: BlockDevice>(
        service: &mut Service<'_, B>,
        grant: Handle,
    ) -> Result<Self, Error<B::Error>> {
        let mut client = NoteClient::start().ok_or(Error::Client)?;
        let result = (|| {
            client
                .request(StorageIntent::Open)
                .map_err(|_| Error::Client)?;
            let snapshot = service.inspect(grant)?;
            let draft = read_draft(service, grant, snapshot)?;
            client.load_draft(&draft).map_err(|_| Error::Client)?;
            Ok((snapshot, draft))
        })();
        match result {
            Ok((saved, draft)) => Ok(Self {
                grant,
                saved,
                draft,
                client,
            }),
            Err(err) => {
                // The supervisor still owns the grant on failed Open.
                if client.retire().is_none() {
                    crate::halt_forever();
                }
                Err(err)
            }
        }
    }

    pub(crate) fn id(&self) -> u32 {
        self.saved.id()
    }

    pub(crate) fn name(&self) -> &str {
        self.saved.name()
    }

    pub(crate) fn text(&self) -> &str {
        self.draft.text()
    }

    pub(crate) fn dirty(&self) -> bool {
        self.draft.dirty()
    }

    pub(crate) fn edit(&mut self, event: Event) -> Result<EditResult, ()> {
        // Bad trusted input must not alter the client draft. A malformed
        // native reply or failed callback cannot safely reconcile the two
        // snapshots; halt instead of letting a divergent draft be saved.
        if !event.valid() {
            return Err(());
        }
        let Some(frame) = self.client.dispatch(&event.mailbox()) else {
            crate::halt_forever();
        };
        match self.draft.accept(event, &frame) {
            Ok(result) => Ok(result),
            Err(()) => crate::halt_forever(),
        }
    }

    pub(crate) fn save<B: BlockDevice>(
        &mut self,
        service: &mut Service<'_, B>,
    ) -> Result<bool, Error<B::Error>> {
        if !self.dirty() {
            return Ok(false);
        }
        // Exact native acknowledgment alone conveys no authority. The
        // selected service enforces the original grant and fresh snapshot;
        // only the kernel-validated draft bytes can be written.
        self.client
            .request(StorageIntent::Save)
            .map_err(|_| Error::Client)?;
        let snapshot = service.replace(self.grant, self.saved, self.draft.text().as_bytes())?;
        if !self.saved.same_grant(snapshot) {
            crate::halt_forever();
        }
        self.saved = snapshot;
        self.draft.mark_saved();
        Ok(true)
    }

    pub(crate) fn reload<B: BlockDevice>(
        &mut self,
        service: &mut Service<'_, B>,
    ) -> Result<(), Error<B::Error>> {
        self.client
            .request(StorageIntent::Reload)
            .map_err(|_| Error::Client)?;
        let snapshot = service.inspect_bound(self.saved)?;
        if !self.saved.same_grant(snapshot) {
            return Err(Error::WrongBinding);
        }
        let draft = read_draft(service, self.grant, snapshot)?;
        if self.client.load_draft(&draft).is_err() {
            // An invalid load reply could leave two divergent drafts.
            crate::halt_forever();
        }
        self.saved = snapshot;
        self.draft = draft;
        Ok(())
    }

    /// Dirty data is never discarded by closing a window. Revocation must
    /// refer to this original service and grant, not a recycled numeric slot.
    pub(crate) fn close<B: BlockDevice>(self, service: &mut Service<'_, B>) -> Result<(), Self> {
        if self.dirty() || service.revoke_snapshot(self.saved).is_err() {
            return Err(self);
        }
        if self.client.retire().is_none() {
            crate::halt_forever();
        }
        Ok(())
    }
}
