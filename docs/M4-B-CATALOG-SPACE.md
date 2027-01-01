# M4-B: the interactive Space file browser

M4-A's exact native run 53153212019 passed all three jobs. The
SHA-verified diagnostic archive 18406289290 (digest
dae8eb30987924532c49f73731bafb847035fc14c52cd6cd7c2b46fbc5818c8e)
shows actual native Save, exact scoped read-only refusal, intact
unsupported-file refusal, reclaimed roots and fresh-boot recovery.

The new feature `qemu-catalog-space` connects that same CPL3 Notes
client and scoped service to the existing interactive Studio Space.
F7 opens a trusted catalog browser. Up to eight existing entries are
listed with their names, stable numeric identities and a size hint.
Use keys 1–8 or click a row; the browser requires matching pointer
press/release and cancels a dragged selection. An empty or stale row
cannot resolve a new file through its ordinal. The supervisor verifies
the same selected inventory record, grants a single file with READ and
WRITE rights (not MANAGE), and opens the separate native client. The
client still receives only a bounded draft and exact callback mailbox.
The display copy holds no grant; the controller owns the only live
session. All client edit frames are validated in the kernel. The
actual Space note window exposes its content and current status.

F2 commits only a dirty draft through the original grant/revision;
F3 explicitly reloads/discards from that same grant. Escape refuses
dirty closes and clean close revokes the exact grant and retires the
process. Each retired native root is checked against its pre-open
available-page and frame-claim ledger. Moving focus or switching
Spaces leaves the live note alone. The browser is modal; unrelated
keyboard and pointer events cannot reach the native editor.
Reopening selects a new grant/root. Long or unsupported body content
is refused intact. Case-preserving ASCII name glyphs are supported;
unrenderable name characters show a question mark, and stable numeric
IDs disambiguate presentation. This is not yet Unicode text editing.
No create/rename/delete UI yet; fixed-slot shortcuts are not used for
catalog-backed identities.

This is a dedicated QEMU-only 2 MiB secondary-drive fixture, serial
SVSPACE-CATALOG-ONLY and volume SORVETH-SPACE-01. On a genuinely blank
matching fixture only, format explicitly and provision Alpha, Beta and
a binary Archive. An existing valid catalog mounts unchanged; no
legacy disk mounting, arbitrary media initialization or hardware claim.
The previous Space and fixed-slot Notes acceptance paths remain intact.

New independent host tests cover bounded file selection, pointer
activation/drag cancellation, deletion/non-reused IDs and name/ID
display. The new QEMU test drives F7 and keyboard selection, native
edit/dirty-close refusal/Save/unchanged Save/reload/clean close, real
pointer selection (including a cancelled dragged row), unrelated Beta
discard, unsupported Archive Open refusal, and same-boot reopen.
An independent pixel oracle verifies actual catalog rows, mixed-case
names, draft text and status. A full-image byte oracle verifies both
catalogs, exact Alpha persistence, unchanged Beta and Archive, and all
unallocated bytes. A new VM boots the exact data image, repeats read and
discard with no Save and must preserve the disk hash. Wrong serial,
foreign metadata and nonblank tail fixtures are rejected unchanged.
All earlier gates remain required. The new guest gate is staged, not
yet verified; the next step after it passes is interactive creation and
renaming using trusted catalog supervisor intents.


**Verified January 1:** exact push 53166004516, head
6119c28ccb008c1e58cb7893f04abaf12e851888, all three CI jobs green.
SHA-verified QEMU diagnostics artifact 18412427972 (SHA-256
4961eb36451b94af69f9f2135ac63ccee1d9de1e735941880ed2edd8409e0b95)
contains the native browser, original and saved Alpha, pointer-opened
Beta, fresh boot and refused media evidence. This establishes actual
interactive catalog-backed Space, not merely a host-side parser.
