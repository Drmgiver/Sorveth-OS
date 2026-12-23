# M3-O: bounded document pairs

The disposable note fixture now reserves four sectors as two independent
two-copy journals. Document First retains the original V1 wire format and
sectors 0/1 unchanged; Second uses its own eight-byte magic and sectors 2/3
with the same V1 layout, checksum, generation and UTF-8 validation.
The two identities are deliberately fixed, not a filesystem or app-visible
identifier. No arbitrary sector or document number is accepted. The legacy
editor continues to authorize and operate on First only. The second pair
is exercised exclusively by the privileged test-only disk probe.

The probe commits a primary record and two successive secondary revisions,
flushes and rereads them, verifies the primary pair is unchanged during
secondary writes, and rejects the other pair's records as incompatible.
The independent host harness checks the actual bytes and CRCs of all four
sectors, unchanged remaining geometry, fresh-process recovery with no
writes, a separate blank disk, foreign-document refusal and wrong-device refusal. Host tests also
exercise mixed-record refusal, recovery from a damaged secondary revision,
pair bounds and backwards compatibility.

Next: bind an explicit document identity into the editor's single-use
storage authorization and the selected app session, then expose selection
in the native interface with a separate save/reopen/reboot acceptance
test. This milestone does not expose multiple documents to applications,
grant additional client authority, or implement generic storage. Never
use the fixture on real hardware.
