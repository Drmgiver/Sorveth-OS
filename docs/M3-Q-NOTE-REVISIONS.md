# M3-Q: distinct second-generation saves

Extend the guarded native Notes VM acceptance after the M3-P two-document
round trip. Keep the prior blank, wrong-device, single-document and selection
controls. With both original generation-one records committed, use separate
QEMU boots to revise document 1 and then document 2.

For each selected document, type an unsaved change, use F3 to discard it,
make a distinct edit and save with F2. A redundant save must not invoke
storage or change the revision. Reload the new saved value, close, open the
other document and verify its content is unchanged, then reopen the edited
document. The native screenshot oracle checks exact text and identity before
and after the edits, and the serial oracle checks session creation/retirement,
authorization, draft loads and the exact dispatch sequence. The independent
host disk oracle expects only the alternate sector of the selected pair to
change, preserving generation one, document identity, CRC, zero padding,
the other pair and the entire untouched remainder. On a final new QEMU
process, both generation-two values must recover without writes.

The acceptance uses the existing bounded fixture, not a new storage API,
general filesystem or additional client authority. These are test changes;
do not interpret a published test as a passed guest run.
