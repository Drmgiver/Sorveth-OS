#!/usr/bin/env python3
"""Exercise a native guest with QMP keyboard events and verify VGA pixels."""
import json
from pathlib import Path
import socket
import sys
import time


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
    x = w // 4 + 20 + w // 8 + 4
    y = h // 8 + 24 + h // 8 + 4
    assert pixel(x, y) == (mint if focus else 0x121E2F), "window z-order did not change"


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

            command("qmp_capabilities")
            wait_for("SORVETH SPACE PROBE: ready")
            capture("space-studio", 0, 0)
            key("tab", "SORVETH SPACE PROBE: studio resources")
            capture("space-studio-focus", 0, 1)
            key("spc", "SORVETH SPACE PROBE: research reading")
            capture("space-research", 1, 0)
            key("spc", "SORVETH SPACE PROBE: studio resources")
            capture("space-studio-return", 0, 1)
            print("Space VM: keyboard, z-order, Space switching and focus restoration passed")


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve())
