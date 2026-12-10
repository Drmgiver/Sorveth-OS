#!/usr/bin/env python3
"""Exercise a native guest with QMP keyboard and pointer events and verify VGA pixels."""
import json
from pathlib import Path
import socket
import struct
import sys
import time
import zlib


def until(predicate, seconds=30):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        if predicate():
            return
        time.sleep(0.05)
    raise RuntimeError("timed out waiting for Space probe")


def read_ppm(path):
    with path.open("rb") as image:
        if image.readline().strip() != b"P6":
            raise RuntimeError("QEMU did not capture a raw PPM")
        w, h = map(int, image.readline().split())
        if image.readline().strip() != b"255":
            raise RuntimeError("unexpected QEMU PPM depth")
        data = image.read()
    if len(data) != w * h * 3:
        raise RuntimeError("incomplete QEMU PPM")
    return w, h, data


def save_png(source, target):
    w, h, data = read_ppm(source)
    row = w * 3
    scanlines = b"".join(b"\0" + data[i:i + row] for i in range(0, len(data), row))

    def chunk(kind, payload):
        return (struct.pack(">I", len(payload)) + kind + payload
                + struct.pack(">I", zlib.crc32(kind + payload)))

    target.write_bytes(b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(scanlines))
        + chunk(b"IEND", b""))


def check_scene(path, active, focus):
    w, h, data = read_ppm(path)
    assert w >= 480 and h >= 320

    def pixel(x, y):
        base = (y * w + x) * 3
        return int.from_bytes(data[base:base + 3], "big")

    mint = 0x49DFC2
    for row in range(2):
        assert pixel(13, 94 + row * 40) == (mint if row == active else 0x101827), (
            f"Space selection did not match at row {row}"
        )
    # This point is in the second header when it is in front. The first
    # window's client area completely covers it when that window is raised.
    x = w // 4 + 20 + w // 8 + w // 16 + 4
    y = h // 8 + 24 + h // 8 + 4
    assert pixel(x, y) == (mint if focus else 0x121E2F), "window z-order did not change"


def check_empty_desktop(path, active):
    w, h, data = read_ppm(path)
    first_column = w // 4
    expected = bytes.fromhex("101827") * (w - first_column)
    assert all(data[(y * w + first_column) * 3:(y + 1) * w * 3] == expected
               for y in range(h)), "a window, cursor or shadow remains outside the rail"
    for row in range(2):
        offset = ((94 + row * 40) * w + 13) * 3
        assert int.from_bytes(data[offset:offset + 3], "big") == (
            0x49DFC2 if row == active else 0x101827), "missing native Space selection"


def check_drag(path, moved):
    w, h, data = read_ppm(path)

    def pixel(x, y):
        base = (y * w + x) * 3
        return int.from_bytes(data[base:base + 3], "big")

    x, y = w // 4 + 20, h // 8 + 24
    assert pixel(x + 4, y + 4) == (0x101827 if moved else 0x49DFC2), (
        "original window title did not match the drag state"
    )
    if moved:
        assert pixel(x + 52 + 4, y + 34 + 4) == 0x49DFC2, (
            "dragged window title did not move with the pointer"
        )


def check_board(path, dx=0, dy=0, selected=0):
    w, h, data = read_ppm(path)
    origin_x, origin_y = w // 4 + 34 + dx, h // 8 + 109 + dy
    colors = [0x121E2F, 0x49DFC2, 0xF8BE72, 0x9D9BF4]
    # Independent behavioral oracle: the ELF computes these cells from
    # four input tallies. Verify actual output, not a serial marker.
    for row in range(8):
        for col in range(16):
            group = col // 4
            expected = ((group + 1) & 3 or 1) if (
                col % 2 == 0 and row + [2, 6, 4, 7][group] >= 8) else 0
            if selected and expected:
                if group + 1 == selected:
                    expected = 3
                elif expected == 3:
                    expected = 1
            x, y = origin_x + col * 4 + 1, origin_y + row * 4 + 1
            offset = (y * w + x) * 3
            assert int.from_bytes(data[offset:offset + 3], "big") == colors[expected], (
                f"native Board output mismatch at cell {row},{col}"
            )


def main(directory):
    serial = directory / "space-serial.log"
    qmp = directory / "qmp.sock"
    until(qmp.exists)
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as connection:
        connection.settimeout(6)
        connection.connect(str(qmp))
        with connection.makefile("rwb") as wire:
            if "QMP" not in json.loads(wire.readline()):
                raise RuntimeError("missing QMP greeting")

            def command(name, args=None):
                request = {"execute": name}
                if args is not None:
                    request["arguments"] = args
                wire.write(json.dumps(request).encode() + b"\n")
                wire.flush()
                while True:
                    response = json.loads(wire.readline())
                    if "error" in response:
                        raise RuntimeError(response["error"])
                    if "return" in response:
                        return response["return"]

            def wait_for(mark, start=0):
                until(lambda: serial.exists() and mark in
                      serial.read_text(errors="replace")[start:])

            def capture(name, selection, focus):
                path = directory / f"{name}.ppm"
                command("screendump", {"filename": str(path)})
                check_scene(path, selection, focus)

            def key(name, mark):
                offset = len(serial.read_text(errors="replace"))
                command("human-monitor-command", {"command-line": f"sendkey {name} 100"})
                wait_for(mark, offset)
                # Allow the injected key to break before another press.
                time.sleep(0.13)

            command("qmp_capabilities")
            wait_for("SORVETH SPACE PROBE: ready")
            wait_for("SORVETH SPACE PROBE: linked Board client frame accepted")
            capture("space-studio", 0, 0)
            check_board(directory / "space-studio.ppm")
            key("tab", "SORVETH SPACE PROBE: studio resources")
            capture("space-studio-focus", 0, 1)
            key("ret", "SORVETH SPACE PROBE: Board input not focused")
            key("spc", "SORVETH SPACE PROBE: research reading")
            capture("space-research", 1, 0)
            key("ret", "SORVETH SPACE PROBE: Board input not focused")
            key("spc", "SORVETH SPACE PROBE: studio resources")
            capture("space-studio-return", 0, 1)
            def pointer(events, mark):
                offset = len(serial.read_text(errors="replace"))
                command("input-send-event", {"events": events})
                wait_for(f"SORVETH SPACE PROBE: pointer {mark}", offset)

            def move(x, y):
                pointer([{"type": "rel", "data": {"axis": a, "value": v}}
                         for a, v in (("x", x), ("y", y)) if v], "move")

            def left(down):
                pointer([{"type": "btn", "data": {"button": "left", "down": down}}],
                        "press" if down else "release")

            def capture_drag(name, moved):
                path = directory / f"space-{name}.ppm"
                command("screendump", {"filename": str(path)})
                check_drag(path, moved)

            _, h, _ = read_ppm(directory / "space-studio-return.ppm")
            # The cursor starts at the rail edge, y=0. Move in small packets
            # to the exposed Notes title while Resources is still in front.
            move(30, 0)
            remaining = h // 8 + 34
            while remaining:
                step = min(80, remaining)
                move(0, step)
                remaining -= step
            left(True)
            capture_drag("pointer-raised", False)
            move(52, 34)
            left(False)
            capture_drag("pointer-dragged", True)
            key("spc", "SORVETH SPACE PROBE: research reading")
            capture_drag("pointer-other-space", False)
            key("spc", "SORVETH SPACE PROBE: studio notes")
            capture_drag("pointer-restored", True)
            check_board(directory / "space-pointer-restored.ppm", 52, 34)
            # Re-entering the ELF for every event must carry its returned
            # selection forward through fresh process roots, then wrap.
            for attempt, selected in enumerate((1, 2, 3, 4, 1)):
                key("ret", "SORVETH SPACE PROBE: linked Board event frame accepted")
                name = f"board-input-{attempt}"
                capture_drag(name, True)
                check_board(directory / f"space-{name}.ppm", 52, 34, selected)
            save_png(directory / "space-board-input-1.ppm",
                     directory / "space-board-interactive.png")
            save_png(directory / "space-studio.ppm", directory / "space-studio.png")
            save_png(directory / "space-pointer-restored.ppm",
                     directory / "space-pointer-restored.png")
            key("esc", "SORVETH SPACE PROBE: studio resources")
            key("esc", "SORVETH SPACE PROBE: studio empty")
            key("spc", "SORVETH SPACE PROBE: research reading")
            key("esc", "SORVETH SPACE PROBE: research references")
            key("esc", "SORVETH SPACE PROBE: research empty")
            key("b", "SORVETH SPACE PROBE: Board launch outside Studio")
            # Park the cursor in the rail, then check the entire work area.
            move(-80, 0)
            move(-80, 0)
            for active, name in ((1, "space-research-empty"), (0, "space-desktop")):
                if active == 0:
                    key("spc", "SORVETH SPACE PROBE: studio empty")
                path = directory / f"{name}.ppm"
                command("screendump", {"filename": str(path)})
                check_empty_desktop(path, active)
            key("b", "SORVETH SPACE PROBE: linked Board reopened")
            reopened = directory / "space-board-reopened.ppm"
            command("screendump", {"filename": str(reopened)})
            check_board(reopened)
            key("ret", "SORVETH SPACE PROBE: linked Board event frame accepted")
            command("screendump", {"filename": str(reopened)})
            check_board(reopened, selected=1)
            key("esc", "SORVETH SPACE PROBE: studio empty")
            save_png(directory / "space-desktop.ppm", directory / "space-desktop.png")
            print("Space VM: keyboard, z-order, Space switching, pointer drag, repeated Board input, empty Spaces and relaunch passed")


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
