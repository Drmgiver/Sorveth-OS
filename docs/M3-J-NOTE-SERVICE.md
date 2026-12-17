# M3-J: bounded Notes document requests

The Notes preview uses the already isolated, separately linked CPL3 client for
Open, Save and Reload as well as editing. A focused Space UI action names one
allowed operation. The scheduler-selected bundled image returns that operation
in its private fixed mailbox. It cannot choose a device, path, physical address,
document payload, disk generation, or another task identity.

The 76-byte input is version 1, operation (3 open, 4 save, 5 reload), and
74 zero bytes; the 133-byte reply is version 1, the matching operation, and
131 zero bytes. The kernel compares the entire reply, then creates a typed,
non-copyable permit only after the process root and frames have been reclaimed.
The kernel's single-document fixture consumes the permit before touching its
guarded disk. Save still checks the generation, flushes, and rereads the exact
record; it uses the kernel-owned draft. There is no storage syscall, reusable
token, general filesystem, or independent long-lived Notes process yet.

Host tests reject every one-byte corruption and all wrong operations. The VM
test requires one authorization for Save and Reload, and exactly one Open per
actual opening. It adds an unsaved character after Save and proves F3 discards
it, then runs the existing close/reopen, fresh-boot persistence, blank and
wrong-device controls. This is a QEMU fixture, not hardware validation.
