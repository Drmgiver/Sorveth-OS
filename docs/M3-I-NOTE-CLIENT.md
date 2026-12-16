# M3-I: independently linked Notes edit client

The experimental `qemu-note-editor` Space desktop now dispatches each typed
character and Backspace to a separately assembled and linked Sorveth ELF
(`tests/native-app/space-note.S`). The existing Study Board and legacy ELF
fixtures retain their contracts. The note editor's actual window, keyboard,
draft and disk workflow remain the same.

The kernel copies a fixed versioned 76-byte mailbox containing an edit
operation and the last accepted 72-byte uppercase ASCII draft into the
client's private RW/NX page. It enters the client at CPL3 in a fresh,
scheduler-selected, audited root with independent RX code, RW/NX stack and
RW/NX data frames. The client computes the new draft without any framebuffer
or storage mapping. Completion uses the existing fixture-only return trap.
The supervisor reclaims the task/root and checks exact frame-ledger balance
before it accepts the returned 133-byte frame. An invalid frame, unexpected
operation, unknown status, nonzero tail, or unsupported character cannot
alter the kernel's last accepted draft. Failed execution halts this probe
rather than continuing on an uncertain allocator.

There is no stable userspace API or persistent process yet. This is a
separate short-lived client for edit events, not an independently managed
full desktop application. Space retains document generation and dirty state,
and performs guarded I/O after an explicit F2 save; the client receives no
storage capability. Next, establish a bounded document-service request
contract tied to a kernel-selected task and separate save/reload authority.

Host tests check frame validation, atomic refusals, capacity, empty
Backspace, and save generation. The guest harness requires the accepted
linked event serial marker for every edit, types NOTE 2X, verifies the
rendered glyphs, presses Backspace and verifies NOTE 2, then types 7.
The existing save, dirty-close refusal, reopen, fresh guest boot and
blank/wrong-device controls must still pass, including exact raw disk
record and CRC verification. The host checks and guest results should
be reported separately; a build alone is not evidence of CPL3 execution.
