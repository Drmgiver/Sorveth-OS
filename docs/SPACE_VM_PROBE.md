# Native Space VM probe

Run `bash scripts/smoke-space-qemu.sh` with QEMU, OVMF, Python 3 and Rust
with the x86_64-unknown-uefi target. `SORVETH_QEMU_ARTIFACT_DIR` optionally
keeps guest screenshots and the serial log. The ordinary build still
boots to the existing monitor; this scene is enabled by `qemu-space`.

After firmware exit, a Sorveth-owned scene paints two distinct activity
Spaces, each with two overlapping windows. The guest handles Tab to cycle
focus and raise a window, and Space to switch activities. Each remembers
its own focus and window positions. On the q35 test controller, the
relative PS/2 pointer can raise an exposed window by clicking it and
drag it by its title bar. A drag stays within the active Space's work
area; switching Spaces ends the drag.

CI drives real QEMU keyboard and mouse events. Guest framebuffer checks
cover selection, z-order and focus, the title bar moving to a new location,
and the changed position remaining local to its Space. Serial events only
synchronize captures; the framebuffer pixels decide the result.

Studio's Notes window now displays the Study Board, an independently linked
native app that draws a small chart from its own data at CPL3. The compositor
copies a tightly bounded versioned frame from the app's audited data page
before reclaiming its root. The app cannot map the framebuffer. The VM test
checks every chart cell in real guest pixels before and after dragging and
switching Spaces. Press Enter with Studio Notes focused to highlight the
next bar. The compositor delivers a bounded event packet to a fresh app
root, and the app chooses the next selection and draws the next frame.
The kernel carries only the validated returned selection and pixels across
these invocations. The guest test checks all four selections, wraparound,
and rejection when another window or Space has focus. No model or network
participates.

Escape closes the focused window; holding it does not close the next window.
Press B in Studio to open a fresh Study Board or focus it if already open.
CI closes all windows in both Spaces and checks every work-area pixel before
exporting the actual bare Studio screenshot. It then reopens Study Board
and checks first-frame and input pixels again.

This is a kernel-hosted compositor and a run-to-completion app experiment,
not a public ABI or finished desktop. Long-lived app tasks, launching other
apps, writable resources, and persistence remain next.
