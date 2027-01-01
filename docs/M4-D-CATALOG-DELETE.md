# M4-D: explicit native file deletion

Studio adds F11 Delete File when no Notes window is live. It uses the
same actual catalog inventory as F6 Rename and F7 Open. A selected row
opens a trusted dialog identifying the exact file name and immutable
numeric identity, with a no-undo warning. Typing the exact uppercase
word DELETE and then Enter is required; partial words, extra characters
and empty input refuse. Escape cancels even after the complete word was
typed. No app mailbox carries metadata authority, and pointer events
during the modal cannot propagate to desktop actions. F11 refuses while
a native note (even a dirty draft) is open. F7/F8/F6 continue to work.

The dialog rechecks the complete observed catalog and exact immutable
selected descriptor before granting READ|MANAGE only to that identity.
WRITE alone cannot delete. On success the service retires its specific
grant; on error or uncertain publication the controller retires the grant
and the service retains its existing recovery quarantine behavior.
The selected identity is absent from the new catalog; other files keep
their identities and bytes. New files are assigned monotonic identities,
so using the same name cannot revive an older grant. There is deliberately
no Trash or Undo UI in this preview. Deletion is a logical catalog
operation, **not secure erasure**; alternate metadata and data extents
remain until ordinary validated catalog publications safely retire them.

Host tests cover missing and incorrect confirmation, stale selection,
content-only grant rejection, precise removal, original other-file bytes,
nonreused identity and full grant capacity after deletion. A separate
guarded 2 MiB VM fixture drives a dirty Beta draft (deletion refused),
cancelled deletion of Alpha after the complete typed word, empty row
refusal, rejected partial confirmation, explicit deletion of Beta and
the resulting compact visible inventory containing Alpha ID 1 and
Archive ID 3. It reopens unchanged Alpha. A fresh VM observes the same
remaining identities, refuses an empty row and opens exact Alpha again.
The independent byte oracle requires generation 5 containing only Alpha
and Archive, generation 4 retaining the pre-delete catalog, next ID 4,
and all original data/unused sectors unchanged, including the not-yet-
retired Beta bytes. The cold-boot hash must be unchanged.

The full existing M4-B/M4-C routes and previous native/storage tests
remain required. Host validation does not claim the new QEMU interaction
has run; the independent guest route is staged. No app-level deletion,
production filesystem, physical hardware, installer or recovery interface
is claimed.
