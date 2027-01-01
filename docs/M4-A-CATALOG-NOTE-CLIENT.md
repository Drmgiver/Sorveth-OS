# M4-A: an actual native Notes client on a catalog file grant

M3-Z's exact run 53138447984 passed the independent root, original native
Space/Notes workflows, and scoped catalog boot/byte-oracle gate. The
SHA-verified diagnostic artifact 18400478657 (digest
8d59f3a7a7874d8f2d9822778c9dea967c1594a2b6894cd6dea2764a666dc5c9)
reports file scope, read-only and revoked grant enforcement, stale request
refusals, exact data and named-file recovery on a fresh boot.

This step connects the catalog service to the same separately linked
CPL3 Notes ELF used by Space. Its private mailbox and exact reply
validation remain unchanged. The kernel's reusable Draft model validates
the entire returned edit or load, keeps the last verified saved baseline,
and rejects unsupported persisted text rather than loading an empty
buffer. The legacy fixed-slot document keeps its original identity,
generation and name logic; it now uses that same Draft model and
NoteClient. No change to the ELF input/output protocol.

A privileged controller creates or selects an existing file, issues an
individual scoped grant, creates a CatalogNote session, and sends only
the selected storage operation to its native process. Open is authorized
by the exact native callback before reading the grant's bounded content.
Save uses the kernel-validated draft and the original grant/snapshot;
the client never supplies a handle, volume, file ID, path, generation,
or replacement bytes through a storage request. Read-only Save is
refused even if the native app returns a valid Save response. An explicit
reload can accept a new revision only on the original session's grant.
Both reload and close check the original service epoch and identity
before accessing or revoking a numeric grant; a recycled foreign
handle is not sufficient. Dirty close returns the still-open session.
Successful close revokes its grant and retires the isolated process;
malformed client edits/load acknowledgments fail closed. Successful
publication alone updates the committed draft baseline.

The separate qemu-catalog-note-client feature uses the audited kernel
stack/process roots, a distinct 2 MiB secondary fixture (serial
SVNOTE-CATALOG-ONLY, volume SORVETH-NOTE-V01), and the normal
separately linked Notes program. In the first guest, the privileged
controller creates Alpha, Beta and a larger unrelated binary Archive.
Actual native Open/Append/Save of Alpha is followed by dirty close
refusal, changed draft, reload and clean close. A new read-only
Beta session makes a valid native edit and Save request but is denied,
retains its draft, then reloads the prior bytes. Unsupported Archive
open is refused without data loss. Reopen Alpha on a new client and
grant; verify all native frames/claims reclaimed. A host Python
oracle independently checks the entire raw disk, including old and
new metadata generations, the saved bytes, unchanged Beta and Archive,
zero padding, and all unrelated sectors. A new guest independently
reopens and verifies both names and bodies; its raw disk must be
unchanged. Old note/catalog serials, foreign volume header and dirty
tail must be refused without writes. The original M3-Z gate and all
legacy interactive Notes tests remain required.

This is a native app-callback integration gate, not yet the interactive
catalog-backed Space browser or app-callable syscall. The ASCII draft
limit is still 72 bytes; arbitrary-sized files remain in the catalog
without being truncated by Notes. No hardware or install/migration
claim. Next route the user's actual Space select/create/open, save,
reload, close and rename controls to these file-bound sessions.
