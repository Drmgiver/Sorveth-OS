#!/usr/bin/env python3
"""Real native browser keyboard/pointer and exact rendered glyph witnesses."""
import importlib.util
import json
from pathlib import Path
import socket
import sys
import time

spec = importlib.util.spec_from_file_location("note_test", Path(__file__).with_name("test-note-editor.py"))
note = importlib.util.module_from_spec(spec)
spec.loader.exec_module(note)
space = note.space
GLYPHS = {**note.GLYPHS, "l": [12,4,4,4,4,4,14], "p": [0,0,30,17,30,16,16],
          "h": [16,16,30,17,17,17,17], "a": [0,0,14,1,15,17,15],
          "e": [0,0,14,17,31,16,14], "t": [8,8,28,8,8,9,6],
          "r": [0,0,22,25,16,16,16], "c": [0,0,15,16,16,16,15],
          "i": [4,0,12,4,4,4,14], "v": [0,0,17,17,17,10,4],
          "5": [31,16,16,30,1,1,30], "6": [14,16,16,30,17,17,14],
          "8": [14,17,17,14,17,17,14]}
MINT = 0x49dfc2
INK = 0x121e2f
TEXT = 0xeaf3fc
MARK = "SORVETH CATALOG SPACE: "


def glyphs(frame, text, x, y, scale, fg):
    w, h, data = frame
    for i, ch in enumerate(text):
        for r, mask in enumerate(GLYPHS[ch]):
            for col in range(6):
                expected = fg if col < 5 and mask & (1 << (4-col)) else INK
                for dy in range(scale):
                    for dx in range(scale):
                        a = ((y+r*scale+dy)*w+x+i*6*scale+col*scale+dx)*3
                        assert int.from_bytes(data[a:a+3], "big") == expected, (text, ch, i, r, col)


def check_browser(frame):
    w, h, _ = frame
    x, y = w//4+26, h//4
    glyphs(frame, "SAVED FILES", x+8, y+8, 2, MINT)
    for row, title in enumerate(("Alpha", "Beta", "Archive", "EMPTY", "EMPTY", "EMPTY", "EMPTY", "EMPTY")):
        top = y+26+22*row
        glyphs(frame, str(row+1), x+8, top, 1, MINT)
        glyphs(frame, title, x+20, top, 1, TEXT)
        if row < 3:
            glyphs(frame, str(row+1), x+38, top+9, 1, TEXT)
            glyphs(frame, "TOO LARGE" if row == 2 else "OPEN NOTE", x+112, top+9, 1, MINT)


def check_note(frame, label, body, status):
    w, h, _ = frame
    x, y = w//4+34, h//8+24
    glyphs(frame, label.ljust(18), x, y+36, 2, MINT)
    glyphs(frame, body.ljust(18), x, y+57, 2, TEXT)
    glyphs(frame, status.ljust(18), x, y+h//2-16, 1, MINT)


def main(folder, mode):
    log = folder/"serial.log"
    sock = folder/"qmp.sock"
    space.until(sock.exists, 60)
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as conn:
        conn.settimeout(8)
        conn.connect(str(sock))
        with conn.makefile("rwb") as wire:
            assert "QMP" in json.loads(wire.readline())
            def cmd(name, args=None):
                req = {"execute": name}
                if args is not None:
                    req["arguments"] = args
                wire.write(json.dumps(req).encode()+b"\n")
                wire.flush()
                while True:
                    r = json.loads(wire.readline())
                    if "error" in r:
                        raise RuntimeError(r["error"])
                    if "return" in r:
                        return r["return"]
            def output():
                return log.read_text(errors="replace") if log.exists() else ""
            def wait(mark, offset=0):
                space.until(lambda: mark in output()[offset:], 60)
            def key(name, mark):
                offset = len(output())
                cmd("human-monitor-command", {"command-line": f"sendkey {name} 100"})
                wait(MARK+mark, offset)
                time.sleep(.2)
            def capture(name, witness):
                path = folder/(name+".ppm")
                cmd("screendump", {"filename": str(path)})
                frame = space.read_ppm(path)
                witness(frame)
                space.save_png(path, folder/(name+".png"))
                return frame
            cmd("qmp_capabilities")
            wait("SORVETH SPACE PROBE: ready")
            wait(MARK+"volume ready")
            key("f7", "browser opened")
            w,h,_ = capture("catalog-browser", check_browser)
            key("8", "empty row refused")
            key("1", "native note opened")
            body = "ALPHA" if mode == "first" else "ALPHAX"
            capture("alpha-open", lambda f: check_note(f, "Alpha", body, "LOADED FROM DISK"))
            if mode == "first":
                key("x", "native edit")
                capture("alpha-dirty", lambda f: check_note(f, "Alpha", "ALPHAX", "UNSAVED"))
                key("esc", "close refused")
                capture("alpha-close-refused", lambda f: check_note(f, "Alpha", "ALPHAX", "SAVE OR F3 DISCARD"))
                key("f2", "saved")
                capture("alpha-saved", lambda f: check_note(f, "Alpha", "ALPHAX", "SAVED TO DISK"))
                key("f2", "unchanged save skipped")
                key("y", "native edit")
                key("f3", "reloaded")
                capture("alpha-reloaded", lambda f: check_note(f, "Alpha", "ALPHAX", "LOADED FROM DISK"))
            key("esc", "note closed")
            key("f7", "browser opened")
            capture("catalog-reopened", check_browser)
            # Pointer selection of the second named file, using real PS/2
            # relative movement. Start from the rail-edge pointer location.
            px,py = w//4,0
            def pointer(events, mark):
                offset = len(output())
                cmd("input-send-event", {"events": events})
                wait("SORVETH SPACE PROBE: pointer "+mark, offset)
            def move_to(x,y):
                nonlocal px,py
                while (px,py)!=(x,y):
                    dx=max(-80,min(80,x-px))
                    dy=max(-80,min(80,y-py))
                    pointer([{"type":"rel","data":{"axis":a,"value":v}}
                             for a,v in (("x",dx),("y",dy)) if v],"move")
                    px+=dx
                    py+=dy
            def left(down):
                pointer([{"type":"btn","data":{"button":"left","down":down}}],
                        "press" if down else "release")
            move_to(w*3//4-20,h//4+26+22+2)
            offset = len(output())
            left(True)
            # Moving across a row invalidates a press. Release must not open.
            move_to(w*3//4-20,h//4+26+44+2)
            left(False)
            time.sleep(.2)
            assert MARK+"native note opened" not in output()[offset:]
            move_to(w*3//4-20,h//4+26+22+2)
            offset = len(output())
            left(True)
            left(False)
            wait(MARK+"native note opened",offset)
            move_to(w//4,0)
            time.sleep(.2)
            capture("beta-open", lambda f: check_note(f,"Beta","BETA","LOADED FROM DISK"))
            key("z","native edit")
            key("f3","reloaded")
            capture("beta-discarded", lambda f: check_note(f,"Beta","BETA","LOADED FROM DISK"))
            key("esc","note closed")
            key("f7","browser opened")
            key("3","unsupported file refused")
            key("f7","browser opened")
            key("1","native note opened")
            capture("alpha-reopened", lambda f: check_note(f,"Alpha","ALPHAX","LOADED FROM DISK"))
            key("esc","note closed")
            assert output().count("SORVETH NOTE SESSION: created")==4
            assert output().count("SORVETH NOTE SESSION: retired")==4
            assert output().count(MARK+"native root reclaimed")==4
            assert output().count("SORVETH NOTE SERVICE: save authorized")==int(mode=="first")
            cmd("quit")


if __name__ == "__main__":
    main(Path(sys.argv[1]),sys.argv[2])
