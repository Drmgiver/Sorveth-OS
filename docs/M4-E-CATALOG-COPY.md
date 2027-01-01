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
