# M4-E: trusted copy to an independent file

Studio adds F12 Copy File while no Notes client is active. The same
catalog browser shows each source name and immutable ID. Select a source,
type a distinct new name, and explicitly confirm with Enter. Escape and
blank names create nothing; an existing exact name is refused, never
overwritten. An active Notes draft remains protected. A copied document
can be edited independently; a binary larger than the Notes editor limit
can be copied without interpreting it as text.

The trusted controller rechecks the complete observed catalog and exact
source descriptor. It issues a transient READ|MANAGE grant for that
source and retires it whether the operation succeeds or fails. No
source or destination grant is passed to an app. The supervisor
service bounds copying at 64 KiB; the first experimental volume has
eight entries. The new file takes a fresh monotonic ID and separate
extents, with neither current nor previous catalog's extents reused.

The volume executor plans from the exact observed catalog, checks the
source checksum and zero padding before writes, streams sectors with
bounded scratch, flushes, then compares full original and destination
sectors and verifies the checksum again. It rechecks the previous
metadata before publishing the new one with the existing uncertain
publication protocol. There is no partial file publication or in-place
source edit; pre-publication failures may leave unreferenced staged
bytes. This is an independent same-volume copy, not an off-device backup,
filesystem export, secure erase or general recovery interface.

Host tests cover corrupt source data and padding (no writes), corrupt
destination readback (no metadata publication), failures at every I/O
boundary, empty files, stale snapshots, insufficient authority, duplicate
names, full/free-space refusal, grant retirement and independent edits.
The staged separate guest route opens a dirty note (copy refused), tests
cancellation and empty/duplicate names, copies Alpha to BACKUP, edits
only BACKUP, copies 513-byte binary Archive to ARCHIVE2, verifies all
five exact visible identities and reads original and copy. A fresh boot
must reopen both unchanged. A separate complete-media oracle checks both
generations, distinct extents, byte-for-byte binary contents, all previous
and unused sectors and unchanged post-restart disk digest. Existing
acceptance routes remain mandatory. Host validation is not native guest
validation; no physical hardware or production filesystem is claimed.

## Follow-up: mount diagnostics and exact file size

On run 53209550349 the new copy-first fixture refused during startup,
before any copy input. Its serial showed ATA flush completion timing
out while BUSY (status 0xc0); earlier native save, create/rename and
deletion fixtures passed. That does not establish a copy-path bug or
whether the flush had completed. Re-running the exact failed job is a
separate experiment. No ATA polling budget, command, readiness predicate,
flush or persistence acceptance is changed here.

The Space fixture now logs the exact mount phase: inspection,
formatting, each seed provision, and successful initialization. It
classifies true invalid/nonblank media separately from device I/O,
uncertain publication requiring recovery, and other catalog refusals.
Neither formatting nor seeding silently retries after failure.
A fail-fast readiness witness reports the actual fatal marker and last
ATA diagnostic rather than waiting for a generic 60-second timeout.
Mock disk tests cover nonblank/foreign media without writes, read I/O
failure, metadata flush uncertainty, seed data and metadata failures
without retry, and existing-volume initialization with no changes.
The original wrong-device and invalid-media exit codes remain unchanged.

Each browser row now shows its exact byte length alongside its immutable
ID. The copy confirmation shows the source byte count, including binary
files that Notes cannot open. Files exceeding the 64 KiB service bound
are marked TOO LARGE and denied by the trusted dialog before receiving
a transient grant. The native copy test requires the actual displayed
lengths of the source, 513-byte binary copy, five-byte initial note
copy and six-byte independently edited note copy after reboot.

CI now runs the copy-first/restart oracle on its own fresh runner
(`--copy-only`), so the fixture starts independently of the older
native GUI suite. The older suite runs the unchanged first/restart,
foreign/refused-media, management and deletion routes
(`--without-copy`). Default local invocation still runs everything.
The aggregate `qemu-acceptance` job requires the source checks, both
native guest suites and independent-root job to succeed. No test is
removed or marked optional. This separates a copy fixture startup
stall from another guest's test and reduces time to a useful result.
