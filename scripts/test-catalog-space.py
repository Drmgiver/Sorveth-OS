#!/usr/bin/env python3
"""Real native browser keyboard/pointer and exact rendered glyph witnesses."""
import importlib.util
from qmp_client import QMPClient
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
          "8": [14,17,17,14,17,17,14], "J": [7,2,2,2,18,18,12],
          "Q": [14,17,17,17,21,18,13], "Z": [31,1,2,4,8,16,31],
          "0": [14,17,19,21,25,17,14], "9": [14,17,17,15,1,1,14]}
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


def management_browser(frame, title, names):
    w, h, _ = frame
    x, y = w//4+26, h//4
    glyphs(frame, title, x+8, y+8, 2, MINT)
    for row, name in enumerate(names + ["EMPTY"]*(8-len(names))):
        top=y+26+22*row
        glyphs(frame, str(row+1), x+8, top, 1, MINT)
        glyphs(frame, name, x+20, top, 1, TEXT)
        if name!="EMPTY":
            glyphs(frame, str(row+1), x+38, top+9, 1, TEXT)
            hint = "RENAME FILE" if title=="RENAME FILES" else ("TOO LARGE" if row==2 else "OPEN NOTE")
            glyphs(frame, hint, x+112, top+9, 1, MINT)


def check_name_dialog(frame, title, typed, status, chosen=None):
    w,h,_=frame
    x,y=w//4+26,h//4
    glyphs(frame,title,x+8,y+8,2,MINT)
    if chosen:
        name,identity=chosen
        glyphs(frame,name,x+8,y+32,1,TEXT)
        glyphs(frame,"ID",x+8,y+43,1,MINT)
        glyphs(frame,str(identity),x+26,y+43,1,TEXT)
    glyphs(frame,typed.ljust(32),x+8,y+61,1,TEXT)
    glyphs(frame,status.ljust(20),x+8,y+78,1,MINT)
    glyphs(frame,"ENTER CONFIRM  ESC CANCEL",x+8,y+107,1,TEXT)


def management(mode,key,capture,output,cmd):
    def letters(value):
        for ch in value.lower():
            key(ch,"name edited")
    def dialog(name,title,typed,status,chosen=None):
        capture(name,lambda frame: check_name_dialog(frame,title,typed,status,chosen))
    def browse(name,title,names):
        capture(name,lambda frame: management_browser(frame,title,names))
    names=["Alpha","Beta","Archive"]
    if mode=="management-first":
        # Explicit blank and cancelled creates cannot allocate an identity.
        key("f8","create dialog opened")
        dialog("new-empty","NEW NOTE","","TYPE A NAME")
        key("ret","name refused")
        dialog("new-blank-refused","NEW NOTE","","NAME REQUIRED")
        letters("CANCEL")
        dialog("new-cancel","NEW NOTE","CANCEL","ENTER TO CONFIRM")
        key("esc","name cancelled")
        # A cancelled rename carries exact source ID but does not publish.
        key("f6","rename browser opened")
        browse("rename-browser","RENAME FILES",names)
        key("2","rename dialog opened")
        dialog("rename-beta","RENAME FILE","","TYPE A NAME",("Beta",2))
        letters("CANCEL")
        key("esc","name cancelled")
        # Real keyboard entry, backspace, confirm, native Open of new ID 4.
        key("f8","create dialog opened")
        letters("PROJECTX")
        key("backspace","name edited")
        dialog("new-confirm","NEW NOTE","PROJECT","ENTER TO CONFIRM")
        key("ret","native note opened")
        capture("created-empty",lambda f: check_note(f,"PROJECT","","LOADED FROM DISK"))
        for ch in "hello":
            key(ch,"native edit")
        key("f2","saved")
        capture("created-saved",lambda f: check_note(f,"PROJECT","HELLO","SAVED TO DISK"))
        key("esc","note closed")
        # Same name must not overwrite. Modal remains for correction.
        key("f8","create dialog opened")
        letters("PROJECT")
        key("ret","name refused")
        dialog("duplicate-create","NEW NOTE","PROJECT","NAME EXISTS")
        key("esc","name cancelled")
        names.append("PROJECT")
        key("f6","rename browser opened")
        browse("rename-project-browser","RENAME FILES",names)
        key("4","rename dialog opened")
        letters("PROJECT2")
        dialog("rename-project-confirm","RENAME FILE","PROJECT2","ENTER TO CONFIRM",("PROJECT",4))
        key("ret","file renamed")
        names[-1]="PROJECT2"
        # A same-name confirmation is explicitly a no-op.
        key("f6","rename browser opened")
        key("4","rename dialog opened")
        letters("PROJECT2")
        key("ret","unchanged name")
    else:
        names.append("PROJECT2")
        # Duplicate rename must preserve both source identity and data.
        key("f6","rename browser opened")
        browse("restart-rename-browser","RENAME FILES",names)
        key("1","rename dialog opened")
        letters("PROJECT2")
        key("ret","name refused")
        dialog("restart-duplicate-rename","RENAME FILE","PROJECT2","NAME EXISTS",("Alpha",1))
        key("esc","name cancelled")
    key("f7","browser opened")
    browse("managed-files","SAVED FILES",names)
    key("4","native note opened")
    capture("managed-open",lambda f: check_note(f,"PROJECT2","HELLO","LOADED FROM DISK"))
    key("x","native edit")
    # F6 cannot rewrite metadata or discard a live draft.
    key("f6","browse refused active note")
    capture("rename-active-refused",lambda f: check_note(f,"PROJECT2","HELLOX","CLOSE NOTE FIRST"))
    key("f3","reloaded")
    capture("managed-reloaded",lambda f: check_note(f,"PROJECT2","HELLO","LOADED FROM DISK"))
    key("esc","note closed")
    data=output()
    expected=2 if mode=="management-first" else 1
    assert data.count("SORVETH NOTE SESSION: created")==expected
    assert data.count("SORVETH NOTE SESSION: retired")==expected
    assert data.count(MARK+"native root reclaimed")==expected
    assert data.count("SORVETH NOTE SERVICE: save authorized")==int(mode=="management-first")
    assert data.count(MARK+"file created")==int(mode=="management-first")
    assert data.count(MARK+"file renamed")==int(mode=="management-first")
    cmd("quit")


def deletion_browser(frame,title,files):
    w,h,_=frame
    x,y=w//4+26,h//4
    glyphs(frame,title,x+8,y+8,2,MINT)
    for row in range(8):
        top=y+26+22*row
        glyphs(frame,str(row+1),x+8,top,1,MINT)
        if row>=len(files):
            glyphs(frame,"EMPTY",x+20,top,1,TEXT)
            continue
        name,identity=files[row]
        glyphs(frame,name,x+20,top,1,TEXT)
        glyphs(frame,"ID",x+20,top+9,1,MINT)
        glyphs(frame,str(identity),x+38,top+9,1,TEXT)
        hint="DELETE FILE" if title=="DELETE FILES" else ("TOO LARGE" if identity==3 else "OPEN NOTE")
        glyphs(frame,hint,x+112,top+9,1,MINT)


def deletion_dialog(frame,typed,status,chosen):
    check_name_dialog(frame,"DELETE FILE",typed,status,chosen)
    w,h,_=frame
    x,y=w//4+26,h//4
    glyphs(frame,"REMOVE FILE  NO UNDO",x+8,y+94,1,TEXT)


def deletion(mode,key,capture,output,cmd):
    original=[("Alpha",1),("Beta",2),("Archive",3)]
    remaining=[("Alpha",1),("Archive",3)]
    def browser(name,title,files):
        capture(name,lambda f: deletion_browser(f,title,files))
    def dialog(name,typed,status,chosen):
        capture(name,lambda f: deletion_dialog(f,typed,status,chosen))
    if mode=="deletion-first":
        # Active note (including a live unsaved draft) cannot be deleted.
        key("f7","browser opened")
        key("2","native note opened")
        capture("beta-original",lambda f: check_note(f,"Beta","BETA","LOADED FROM DISK"))
        key("x","native edit")
        key("f11","browse refused active note")
        capture("delete-active-refused",lambda f: check_note(f,"Beta","BETAX","CLOSE NOTE FIRST"))
        key("f3","reloaded")
        key("esc","note closed")
        # Empty rows do not select a destructive target. Escape after
        # even the exact typed confirmation must not publish anything.
        key("f11","delete browser opened")
        browser("delete-choose","DELETE FILES",original)
        key("8","empty row refused")
        key("1","delete dialog opened")
        dialog("delete-alpha","", "TYPE DELETE",("Alpha",1))
        for c in "delete":
            key(c,"name edited")
        dialog("delete-alpha-cancel","DELETE","ENTER TO CONFIRM",("Alpha",1))
        key("esc","name cancelled")
        key("f11","delete browser opened")
        browser("delete-original-intact","DELETE FILES",original)
        key("2","delete dialog opened")
        dialog("delete-beta","", "TYPE DELETE",("Beta",2))
        for c in "del":
            key(c,"name edited")
        key("ret","name refused")
        dialog("delete-partial-refused","DEL","TYPE DELETE",("Beta",2))
        for c in "ete":
            key(c,"name edited")
        dialog("delete-beta-confirm","DELETE","ENTER TO CONFIRM",("Beta",2))
        key("ret","file deleted")
    # Cold boot must see the deleted identity absent, not merely the
    # presentation row removed. Archive still has identity 3 in row 2.
    key("f7","browser opened")
    browser("after-delete","SAVED FILES",remaining)
    key("3","empty row refused")
    key("1","native note opened")
    capture("alpha-retained",lambda f: check_note(f,"Alpha","ALPHA","LOADED FROM DISK"))
    key("esc","note closed")
    key("f11","delete browser opened")
    browser("remaining-identities","DELETE FILES",remaining)
    key("esc","browser cancelled")
    data=output()
    assert data.count(MARK+"file deleted")==int(mode=="deletion-first")
    expected=2 if mode=="deletion-first" else 1
    for mark in ("SORVETH NOTE SESSION: created","SORVETH NOTE SESSION: retired",MARK+"native root reclaimed"):
        assert data.count(mark)==expected,(mark,data.count(mark))
    assert "SORVETH NOTE SERVICE: save authorized" not in data
    cmd("quit")


def copy_browser(frame,title,files):
    w,h,_=frame
    x,y=w//4+26,h//4
    glyphs(frame,title,x+8,y+8,2,MINT)
    for row in range(8):
        top=y+26+22*row
        glyphs(frame,str(row+1),x+8,top,1,MINT)
        if row>=len(files):
            glyphs(frame,"EMPTY",x+20,top,1,TEXT)
            continue
        name,identity,size=files[row]
        glyphs(frame,name,x+20,top,1,TEXT)
        glyphs(frame,"ID",x+20,top+9,1,MINT)
        glyphs(frame,str(identity),x+38,top+9,1,TEXT)
        hint="INSPECT" if title=="FILE INFO" else ("COPY FILE" if title=="COPY FILES" else ("TOO LARGE" if identity in (3,5) else "OPEN NOTE"))
        glyphs(frame,hint,x+112,top+9,1,MINT)
        glyphs(frame,"B",x+184,top+9,1,MINT)
        glyphs(frame,str(size),x+196,top+9,1,TEXT)


def check_file_info(frame, name, identity, size, integrity="CHECKSUM OK"):
    w,h,_=frame
    x,y=w//4+26,h//4
    glyphs(frame,"FILE DETAILS",x+8,y+8,2,MINT)
    glyphs(frame,name.ljust(32),x+8,y+32,1,TEXT)
    glyphs(frame,"ID",x+8,y+43,1,MINT)
    glyphs(frame,str(identity).ljust(10),x+62,y+43,1,TEXT)
    glyphs(frame,"BYTES",x+8,y+56,1,MINT)
    glyphs(frame,str(size).ljust(10),x+62,y+56,1,TEXT)
    glyphs(frame,integrity.ljust(20),x+8,y+72,1,MINT)
    glyphs(frame,"READ ONLY",x+8,y+90,1,TEXT)
    glyphs(frame,"ESC CLOSE",x+8,y+107,1,TEXT)


def check_storage(frame, files, live, previous, free, largest, slots=2, recovery=False, generations=(7,6), active=0):
    w,h,_=frame
    x,y=w//4+26,h//4
    glyphs(frame,"STORAGE",x+8,y+8,2,MINT)
    for row,(label,value) in enumerate([
        ("FILES",files),("DATA SECTORS",4094),("LIVE SECTORS",live),
        ("PREVIOUS ONLY",previous),("FREE SECTORS",free),
        ("LARGEST RUN",largest),("VALID SLOTS",slots)]):
        top=y+29+row*13
        glyphs(frame,label,x+8,top,1,MINT)
        glyphs(frame,str(value),x+112,top,1,TEXT)
    glyphs(frame,"OF 8",x+130,y+29,1,TEXT)
    glyphs(frame,"METADATA GENERATIONS",x+8,y+121,1,MINT)
    for slot,generation in enumerate(generations):
        top=y+134+slot*13
        glyphs(frame,"SLOT "+str(slot)+(" ACTIVE" if slot==active else ""),x+8,top,1,MINT)
        glyphs(frame,str(generation),x+112,top,1,TEXT)
    glyphs(frame,"RECOVERY READ ONLY" if recovery else "512 BYTES PER SECTOR",x+8,y+161,1,TEXT)
    glyphs(frame,"ESC CLOSE",x+8,y+175,1,TEXT)


def check_file_scan(frame, good, damaged, skipped, recovery=False):
    w,h,_=frame
    x,y=w//4+26,h//4
    glyphs(frame,"FILE CHECK",x+8,y+8,2,MINT)
    for row,(label,value) in enumerate([("CHECKSUM OK",good),("DATA DAMAGED",damaged),("TOO LARGE",skipped)]):
        top=y+32+row*17
        glyphs(frame,label,x+8,top,1,MINT)
        glyphs(frame,str(value),x+112,top,1,TEXT)
    glyphs(frame,"LIVE FILES ONLY",x+8,y+93,1,TEXT)
    glyphs(frame,"NO REPAIR PERFORMED",x+8,y+106,1,TEXT)
    if recovery:
        glyphs(frame,"RECOVERY READ ONLY",x+8,y+119,1,TEXT)
    glyphs(frame,"ESC CLOSE",x+8,y+175,1,TEXT)


def copying(mode,key,capture,output,cmd):
    original=[("Alpha",1,5),("Beta",2,4),("Archive",3,513)]
    def browser(name,title,files):
        capture(name,lambda f: copy_browser(f,title,files))
    def dialog(name,typed,status,chosen):
        def witness(f):
            check_name_dialog(f,"COPY FILE",typed,status,chosen)
            w,h,_=f
            x,y=w//4+26,h//4
            size=next(size for label,identity,size in original if (label,identity)==chosen)
            glyphs(f,"BYTES",x+104,y+43,1,MINT)
            glyphs(f,str(size),x+140,y+43,1,TEXT)
        capture(name,witness)
    def letters(word):
        for ch in word.lower():
            key(ch,"name edited")
    if mode=="copy-first":
        key("f10","storage opened")
        capture("storage-original",lambda f: check_storage(f,3,4,0,4090,4090,generations=(3,4),active=1))
        key("f4","storage input ignored")
        key("f12","storage input ignored")
        capture("storage-modal-unchanged",lambda f: check_storage(f,3,4,0,4090,4090,generations=(3,4),active=1))
        key("esc","storage closed")
        key("f9","info browser opened")
        browser("info-original-list","FILE INFO",original)
        key("8","empty row refused")
        key("3","info opened")
        capture("info-archive",lambda f: check_file_info(f,"Archive",3,513))
        key("f12","info input ignored")
        key("f4","info input ignored")
        capture("info-modal-unchanged",lambda f: check_file_info(f,"Archive",3,513))
        key("esc","info closed")
        key("f7","browser opened")
        key("1","native note opened")
        key("x","native edit")
        key("f10","browse refused active note")
        capture("storage-active-refused",lambda f: check_note(f,"Alpha","ALPHAX","CLOSE NOTE FIRST"))
        key("f9","browse refused active note")
        capture("info-active-refused",lambda f: check_note(f,"Alpha","ALPHAX","CLOSE NOTE FIRST"))
        key("f12","browse refused active note")
        capture("copy-active-refused",lambda f: check_note(f,"Alpha","ALPHAX","CLOSE NOTE FIRST"))
        key("f3","reloaded")
        key("esc","note closed")
        key("f12","copy browser opened")
        browser("copy-choose","COPY FILES",original)
        key("8","empty row refused")
        key("1","copy dialog opened")
        dialog("copy-empty","","TYPE A NAME",("Alpha",1))
        key("ret","name refused")
        dialog("copy-blank-refused","","NAME REQUIRED",("Alpha",1))
        letters("CANCEL")
        dialog("copy-cancel","CANCEL","ENTER TO CONFIRM",("Alpha",1))
        key("esc","name cancelled")
        key("f12","copy browser opened")
        browser("copy-original","COPY FILES",original)
        key("1","copy dialog opened")
        letters("BACKUP")
        dialog("copy-confirm","BACKUP","ENTER TO CONFIRM",("Alpha",1))
        key("ret","file copied")
        key("f12","copy browser opened")
        browser("copy-backup-listed","COPY FILES",original+[("BACKUP",4,5)])
        key("2","copy dialog opened")
        letters("BACKUP")
        key("ret","name refused")
        dialog("copy-duplicate-refused","BACKUP","NAME EXISTS",("Beta",2))
        key("esc","name cancelled")
        key("f7","browser opened")
        browser("copied-files","SAVED FILES",original+[("BACKUP",4,5)])
        key("4","native note opened")
        capture("copied-note",lambda f: check_note(f,"BACKUP","ALPHA","LOADED FROM DISK"))
        key("x","native edit")
        key("f2","saved")
        capture("copy-independently-saved",lambda f: check_note(f,"BACKUP","ALPHAX","SAVED TO DISK"))
        key("esc","note closed")
        key("f10","storage opened")
        capture("storage-reserved",lambda f: check_storage(f,4,5,1,4088,4088,generations=(5,6),active=1))
        key("esc","storage closed")
        key("f12","copy browser opened")
        key("3","copy dialog opened")
        letters("ARCHIVE2")
        dialog("copy-binary-confirm","ARCHIVE2","ENTER TO CONFIRM",("Archive",3))
        key("ret","file copied")
    files=original+[("BACKUP",4,6),("ARCHIVE2",5,513)]
    key("f10","storage opened")
    capture("storage-fragmented",lambda f: check_storage(f,5,7,0,4087,4086))
    key("v","file check finished")
    capture("storage-fragmented-check",lambda f: check_file_scan(f,5,0,0))
    key("f12","storage input ignored")
    key("v","storage input ignored")
    capture("storage-check-unchanged",lambda f: check_file_scan(f,5,0,0))
    key("esc","storage closed")
    key("f9","info browser opened")
    browser("info-copied-list","FILE INFO",files)
    key("5","info opened")
    capture("info-copied-archive",lambda f: check_file_info(f,"ARCHIVE2",5,513))
    key("esc","info closed")
    key("f9","info browser opened")
    key("4","info opened")
    capture("info-copied-note",lambda f: check_file_info(f,"BACKUP",4,6))
    key("esc","info closed")
    key("f7","browser opened")
    browser("all-copy-identities","SAVED FILES",files)
    key("1","native note opened")
    capture("original-unchanged",lambda f: check_note(f,"Alpha","ALPHA","LOADED FROM DISK"))
    key("esc","note closed")
    key("f7","browser opened")
    key("4","native note opened")
    capture("copy-persistent",lambda f: check_note(f,"BACKUP","ALPHAX","LOADED FROM DISK"))
    key("esc","note closed")
    data=output()
    expected=4 if mode=="copy-first" else 2
    for mark in ("SORVETH NOTE SESSION: created","SORVETH NOTE SESSION: retired",MARK+"native root reclaimed"):
        assert data.count(mark)==expected,(mark,data.count(mark))
    assert data.count(MARK+"file copied")==2*int(mode=="copy-first")
    assert data.count(MARK+"storage opened")==1+2*int(mode=="copy-first")
    assert data.count(MARK+"storage closed")==1+2*int(mode=="copy-first")
    assert data.count(MARK+"info opened")==2+int(mode=="copy-first")
    assert data.count(MARK+"info closed")==2+int(mode=="copy-first")
    assert data.count("SORVETH NOTE SERVICE: save authorized")==int(mode=="copy-first")
    cmd("quit")


def corrupt_info(key,capture,output,cmd):
    files=[("Alpha",1,5),("Beta",2,4),("Archive",3,513),("BACKUP",4,6),("ARCHIVE2",5,513)]
    # Capacity is metadata-only even when file payloads are damaged.
    key("f10","storage opened")
    capture("storage-corrupt-payload",lambda f: check_storage(f,5,7,0,4087,4086))
    key("v","file check finished")
    capture("storage-corrupt-payload-check",lambda f: check_file_scan(f,3,2,0))
    key("esc","storage closed")
    for row,name,identity,size,status in [
        (3,"Archive",3,513,"DATA CHECK FAILED"),
        (5,"ARCHIVE2",5,513,"DATA CHECK FAILED"),
        (4,"BACKUP",4,6,"CHECKSUM OK"),
    ]:
        key("f9","info browser opened")
        capture("corrupt-list-"+str(row),lambda f: copy_browser(f,"FILE INFO",files))
        key(str(row),"info opened")
        capture("corrupt-info-"+str(row),
                lambda f: check_file_info(f,name,identity,size,status))
        key("esc","info closed")
    data=output()
    assert data.count(MARK+"info opened")==3
    assert data.count(MARK+"info closed")==3
    for mark in ("SORVETH NOTE SESSION: created","SORVETH NOTE SERVICE: save authorized",
                 MARK+"file copied",MARK+"file deleted",MARK+"file renamed"):
        assert mark not in data
    cmd("quit")


def degraded_metadata(key,capture,output,cmd):
    # Latest metadata (generation 7) was damaged. The older generation
    # retains four files; the newest copy's sectors must not be reused.
    files=[("Alpha",1,5),("Beta",2,4),("Archive",3,513),("BACKUP",4,6)]
    key("f10","storage opened")
    capture("recovery-read-only",lambda f: check_storage(f,4,5,"UNKNOWN","UNKNOWN","UNKNOWN",1,True,("INVALID",6),1))
    key("v","file check finished")
    capture("recovery-read-only-check",lambda f: check_file_scan(f,4,0,0,True))
    key("esc","storage closed")
    key("f9","info browser opened")
    capture("recovery-files",lambda f: copy_browser(f,"FILE INFO",files))
    key("4","info opened")
    capture("recovery-backup-info",lambda f: check_file_info(f,"BACKUP",4,6))
    key("esc","info closed")
    # Each explicit mutation is refused by the planner, not merely hidden.
    for shortcut,opened,select,dialog,title,typed,chosen in [
      ("f8","create dialog opened",None,None,"NEW NOTE","NEW",None),
      ("f6","rename browser opened","1","rename dialog opened","RENAME FILE","OTHER",("Alpha",1)),
      ("f11","delete browser opened","1","delete dialog opened","DELETE FILE","DELETE",("Alpha",1)),
      ("f12","copy browser opened","1","copy dialog opened","COPY FILE","COPY",("Alpha",1)),
    ]:
        key(shortcut,opened)
        if select: key(select,dialog)
        for ch in typed.lower(): key(ch,"name edited")
        key("ret","name refused")
        capture("recovery-refused-"+shortcut,
                lambda f: check_name_dialog(f,title,typed,"RECOVERY REQUIRED",chosen))
        key("esc","name cancelled")
    key("f7","browser opened")
    capture("recovery-unchanged-list",lambda f: copy_browser(f,"SAVED FILES",files))
    key("4","native note opened")
    capture("recovery-note",lambda f: check_note(f,"BACKUP","ALPHAX","LOADED FROM DISK"))
    key("x","native edit")
    key("f2","save refused")
    capture("recovery-save-refused",lambda f: check_note(f,"BACKUP","ALPHAXX","RECOVERY REQUIRED"))
    key("esc","close refused")
    key("f3","reloaded")
    capture("recovery-reload",lambda f: check_note(f,"BACKUP","ALPHAX","LOADED FROM DISK"))
    key("esc","note closed")
    data=output()
    assert data.count(MARK+"name refused")==4
    assert data.count(MARK+"save refused")==1
    assert data.count(MARK+"save failure reason=RECOVERY REQUIRED")==1
    for mark in ("file copied","file deleted","file renamed","file created","saved"):
        assert MARK+mark+"\n" not in data
    cmd("quit")


def blank_metadata(key,capture,output,cmd):
    files=[("Alpha",1,5),("Beta",2,4),("Archive",3,513),("BACKUP",4,6),("ARCHIVE2",5,513)]
    key("f10","storage opened")
    capture("blank-alternate",lambda f: check_storage(f,5,7,"UNKNOWN","UNKNOWN","UNKNOWN",1,True,(7,"BLANK"),0))
    key("v","file check finished")
    capture("blank-alternate-check",lambda f: check_file_scan(f,5,0,0,True))
    key("esc","storage closed")
    key("f9","info browser opened")
    capture("blank-files",lambda f: copy_browser(f,"FILE INFO",files))
    key("5","info opened")
    capture("blank-archive-info",lambda f: check_file_info(f,"ARCHIVE2",5,513))
    key("esc","info closed")
    key("f8","create dialog opened")
    for ch in "new": key(ch,"name edited")
    key("ret","name refused")
    capture("blank-create-refused",lambda f: check_name_dialog(f,"NEW NOTE","NEW","RECOVERY REQUIRED",None))
    key("esc","name cancelled")
    data=output()
    assert data.count(MARK+"name refused")==1
    assert MARK+"file created" not in data
    cmd("quit")


def startup_ready(serial_text):
    # A fatal mount refusal is not a generic readiness timeout. Report the
    # last exact phase and reason without waiting for input on an exited VM.
    lines=serial_text.splitlines()
    failed=[line for line in lines if line.startswith(MARK+("startup failed")) or
            line in (MARK+"refused wrong device",MARK+"refused invalid or nonblank volume")]
    if failed:
        phases=[line for line in lines if line.startswith(MARK+"failed phase=")]
        ata=[line for line in lines if line.startswith("SORVETH NOTE ATA: ")]
        detail="; ".join(phases[-1:]+ata[-2:]+failed[-1:])
        raise RuntimeError("Catalog guest startup refused: "+detail)
    return ("SORVETH SPACE PROBE: ready" in lines and MARK+"volume ready" in lines)


# Only successful mutation expectations use refusal detection. Explicit
# negative probes still require their exact expected event and pixels.
SUCCESS_MUTATIONS = {"saved": "save refused", "file created": "name refused",
                     "file renamed": "name refused", "file copied": "name refused",
                     "file deleted": "name refused", "storage opened": "storage refused"}


def action_ready(serial_text, expected):
    lines = serial_text.splitlines()
    name = expected.removeprefix(MARK)
    if name in SUCCESS_MUTATIONS:
        refused = MARK + SUCCESS_MUTATIONS[name]
        if refused in lines:
            details = [line for line in lines if line.startswith(
                ("SORVETH NOTE ATA: ", MARK+"save failure reason="))]
            raise RuntimeError("Catalog mutation refused while waiting for "+
                name+": "+"; ".join(details[-3:]+[refused]))
    return expected in lines


def main(folder, mode):
    log = folder/"serial.log"
    sock = folder/"qmp.sock"
    space.until(sock.exists, 60)
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as conn:
        conn.settimeout(8)
        conn.connect(str(sock))
        with conn.makefile("rwb") as wire:
            cmd = QMPClient(wire).command

            def output():
                return log.read_text(errors="replace") if log.exists() else ""
            def wait(mark, offset=0):
                try:
                    space.until(lambda: action_ready(output()[offset:], mark), 60)
                except RuntimeError:
                    # Preserve the live failure frame when possible; do not
                    # inject any more guest input or mask the original error.
                    try:
                        path = folder/"last-failed-action.ppm"
                        cmd("screendump", {"filename": str(path)})
                        space.save_png(path, folder/"last-failed-action.png")
                    except (OSError, RuntimeError, ValueError):
                        pass
                    raise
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
            space.until(lambda: startup_ready(output()), 60)
            if mode.startswith("management-"):
                management(mode,key,capture,output,cmd)
                return
            if mode.startswith("deletion-"):
                deletion(mode,key,capture,output,cmd)
                return
            if mode=="metadata-blank":
                blank_metadata(key,capture,output,cmd)
                return
            if mode=="metadata-degraded":
                degraded_metadata(key,capture,output,cmd)
                return
            if mode=="info-corrupt":
                corrupt_info(key,capture,output,cmd)
                return
            if mode.startswith("copy-"):
                copying(mode,key,capture,output,cmd)
                return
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


def test_startup_ready():
    ready="SORVETH SPACE PROBE: ready\n"+MARK+"volume ready\n"
    assert startup_ready(ready)
    assert not startup_ready("SORVETH SPACE PROBE: ready\n")
    for refusal in ("refused wrong device","refused invalid or nonblank volume",
                    "startup failed device IO","startup failed recovery required",
                    "startup failed catalog refused","startup failed device binding"):
        try:
            startup_ready(MARK+"failed phase=seed Alpha\n"+
                "SORVETH NOTE ATA: flush completion timeout expected idle status=0xc0\n"+
                MARK+refusal+"\n")
        except RuntimeError as error:
            assert refusal in str(error) and "seed Alpha" in str(error) and "0xc0" in str(error)
        else:
            raise AssertionError("Fatal fixture startup was not rejected")
    print("Catalog startup classification replay: PASS")
    refusal=MARK+"save refused\n"
    ata="SORVETH NOTE ATA: flush completion timeout expected idle status=0xc0\n"
    assert action_ready(MARK+"saved\n",MARK+"saved")
    assert not action_ready(MARK+"saved partially\n",MARK+"saved")
    assert action_ready(refusal,MARK+"save refused")
    assert action_ready(MARK+"name refused\n",MARK+"name refused")
    for transcript, expected in ((ata+refusal, "saved"),
            (MARK+"name refused\n", "file copied"),
            (MARK+"save failure reason=RECOVERY REQUIRED\n"+refusal, "saved"),
            (refusal+MARK+"saved\n", "saved")):
        try:
            action_ready(transcript,MARK+expected)
        except RuntimeError as error:
            assert "Catalog mutation refused" in str(error) and expected in str(error)
        else:
            raise AssertionError("Refusal unexpectedly accepted")
    print("Catalog action refusal classification replay: PASS")


if __name__ == "__main__":
    if sys.argv[1:]==["--test-startup-ready"]:
        test_startup_ready()
    else:
        main(Path(sys.argv[1]),sys.argv[2])
