# M3-S: trusted native note rename
With a persisted note focused, F6 opens a Space-owned rename dialog.
Type a replacement label (one to eighteen uppercase letters, digits and
internal spaces); Enter confirms, Escape cancels. Other shortcuts and
pointer focus changes are suppressed during the modal. A blank or invalid
name is refused. A note without a saved body or with invalid metadata must
first be saved or recovered before it can be renamed.

The trusted desktop dialog captures the document ID and exact name
revision. Explicit confirmation consumes the dialog into a one-use
rename permit; the untrusted Notes client receives neither the name
keystrokes nor any new storage mailbox operation. The disk service
revalidates both the committed body and the exact name revision before
updating one alternate metadata sector, flushes and rereads it, and
preserves the dirty in-memory body and its committed baseline. No-op
renames make no disk write. The normal editor continues to display the
authoritative label after close/reopen or a fresh boot.

The VM acceptance exercises cancel, invalid input, ignored shortcuts,
dirty body preservation, independent first and second names, no-op and
reboot readback. Whole-image checks verify exact sectors (first generation
two, second generation one); both committed note pairs and every other
byte must remain unchanged. Damaged and foreign metadata are refused.
This remains a QEMU fixture, not a general filesystem or hardware driver.
