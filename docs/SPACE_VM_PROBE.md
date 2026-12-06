# Native Space VM probe

Run `bash scripts/smoke-space-qemu.sh` with QEMU, OVMF, Python 3 and Rust
with the x86_64-unknown-uefi target. `SORVETH_QEMU_ARTIFACT_DIR` optionally
keeps guest screenshots and the serial log. The ordinary build still
boots to the existing monitor; this scene is enabled by `qemu-space`.

After firmware exit, a Sorveth-owned scene paints two distinct activity
Spaces, each with two overlapping windows. The guest handles Tab to cycle
focus and raise a window, and Space to switch activities. Each remembers
its own focus. CI sends keyboard input through QEMU and checks framebuffer
pixels for selection, z-order and restored focus; it does not treat serial
messages alone as proof of display behavior.

This is an early kernel-hosted experiment on q35, not the finished
desktop: no pointer, client IPC, native app surface, accessibility or
persistence. No model, network, or firmware UI service participates.
Next, add a pointer path and a bounded presentation interface for an
independently loaded app, then move display and input out of the kernel.
