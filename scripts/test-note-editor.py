#!/usr/bin/env python3
"""Actual Space editor keyboard input, screenshot pixels and fresh boot."""
import importlib.util
import json
import re
from pathlib import Path
import socket
import sys
import time

spec=importlib.util.spec_from_file_location("space_test",Path(__file__).with_name("test-space.py"))
space=importlib.util.module_from_spec(spec);spec.loader.exec_module(space)
EXPECTED="NOTE 27"
GLYPHS={
    "W":[17,17,17,21,21,21,10],"K":[17,18,20,24,20,18,17],
    "I":[31,4,4,4,4,4,31],"R":[30,17,17,30,20,18,17],"M":[17,27,21,21,17,17,17],
    "L":[16,16,16,16,16,16,31],"1":[4,12,4,4,4,4,14],
    "N":[17,25,21,19,17,17,17],"O":[14,17,17,17,17,17,14],
    "T":[31,4,4,4,4,4,4],"E":[31,16,16,30,16,16,31],
    "A":[14,17,17,31,17,17,17],"C":[14,17,16,16,16,17,14],
    "D":[30,17,17,17,17,17,30],"G":[14,17,16,23,17,17,15],
    "H":[17,17,17,31,17,17,17],"S":[15,16,16,14,1,1,30],
    "U":[17,17,17,17,17,17,14],"V":[17,17,17,17,17,10,4],
    "X":[17,17,10,4,10,17,17],"P":[30,17,17,30,16,16,16],"Y":[17,17,10,4,4,4,4],"B":[30,17,17,30,17,17,30],"F":[31,16,16,30,16,16,16],"3":[30,1,1,14,1,1,30]," ":[0]*7,"2":[14,17,1,2,4,8,31],"7":[31,1,2,4,8,8,8],"4":[2,6,10,18,31,2,2],
}
def check_text(path,expected):
    w,h,data=space.read_ppm(path)
    x,y=w//4+34,h//8+24+57
    for i,ch in enumerate(expected.ljust(18)):
        for row,mask in enumerate(GLYPHS[ch]):
            for col in range(6):
                color=0xeaf3fc if col<5 and mask & (1<<(4-col)) else 0x121e2f
                for dy in range(2):
                    for dx in range(2):
                        at=((y+row*2+dy)*w+x+i*12+col*2+dx)*3
                        assert int.from_bytes(data[at:at+3],"big")==color,(i,ch,row,col)
def check_document(path,identity,label=None):
    w,h,data=space.read_ppm(path)
    x,y=w//4+34,h//8+24+36
    for i,ch in enumerate(label.ljust(18) if label is not None else "LOCAL NOTE "+str(identity)):
        for row,mask in enumerate(GLYPHS[ch]):
            for col in range(6):
                color=0x49dfc2 if col<5 and mask & (1<<(4-col)) else 0x121e2f
                for dy in range(2):
                    for dx in range(2):
                        at=((y+row*2+dy)*w+x+i*12+col*2+dx)*3
                        assert int.from_bytes(data[at:at+3],"big")==color,(identity,i,ch,row,col)

def check_status(path,expected):
    w,h,data=space.read_ppm(path)
    x,y=w//4+34,h//8+24+h//2-16
    for i,ch in enumerate(expected.ljust(18)):
        for row,mask in enumerate(GLYPHS[ch]):
            for col in range(6):
                color=0x49dfc2 if col<5 and mask & (1<<(4-col)) else 0x121e2f
                at=((y+row)*w+x+i*6+col)*3
                assert int.from_bytes(data[at:at+3],"big")==color,(i,ch,row,col)
def check_rename_dialog(path,expected):
    w,h,data=space.read_ppm(path)
    for text,x,y,fg in [("RENAME DOCUMENT",w//4+38,h//4+12,0x49dfc2),
                         (expected.ljust(18),w//4+38,h//4+34,0xeaf3fc)]:
        for i,ch in enumerate(text):
            for row,mask in enumerate(GLYPHS[ch]):
                for col in range(6):
                    color=fg if col<5 and mask & (1<<(4-col)) else 0x121e2f
                    for dy in range(2):
                        for dx in range(2):
                            at=((y+row*2+dy)*w+x+i*12+col*2+dx)*3
                            assert int.from_bytes(data[at:at+3],"big")==color,(text,i,ch,row,col)

def check_browser(path,labels,states,title=None):
    w,h,data=space.read_ppm(path)
    if title is not None:
        x,y=w//4+38,h//4+12
        for i,ch in enumerate(title):
            for r,mask in enumerate(GLYPHS[ch]):
                for col in range(6):
                    color=0x49dfc2 if col<5 and mask & (1<<(4-col)) else 0x121e2f
                    for dy in range(2):
                        for dx in range(2):
                            at=((y+r*2+dy)*w+x+i*12+col*2+dx)*3
                            assert int.from_bytes(data[at:at+3],"big")==color,(title,i,ch,r,col)
    if len(labels)==2:
        extra=("UNAVAILABLE",)*2 if all(x=="UNAVAILABLE" for x in labels) else ("EMPTY SLOT",)*2
        extra_states=("STORAGE REFUSED",)*2 if extra[0]=="UNAVAILABLE" else ("NOT SAVED",)*2
        labels=tuple(labels)+extra
        states=tuple(states)+extra_states
    assert len(labels)==len(states)==4
    for row,label in enumerate(labels):
        x,y=w//4+38,h//4+35+row*41
        for i,ch in enumerate(label.ljust(18)):
            for r,mask in enumerate(GLYPHS[ch]):
                for col in range(6):
                    color=0xeaf3fc if col<5 and mask & (1<<(4-col)) else 0x121e2f
                    for dy in range(2):
                        for dx in range(2):
                            at=((y+r*2+dy)*w+x+i*12+col*2+dx)*3
                            assert int.from_bytes(data[at:at+3],"big")==color,(row,i,ch,r,col)
        for i,ch in enumerate(states[row]):
            for r,mask in enumerate(GLYPHS[ch]):
                for col in range(6):
                    color=0xeaf3fc if col<5 and mask & (1<<(4-col)) else 0x121e2f
                    at=((y+17+r)*w+x+80+i*6+col)*3
                    assert int.from_bytes(data[at:at+3],"big")==color,(row,"state",i,ch,r,col)

def main(folder,mode):
    log=folder/"serial.log";sock=folder/"qmp.sock"
    space.until(sock.exists)
    with socket.socket(socket.AF_UNIX,socket.SOCK_STREAM) as conn:
        conn.settimeout(8);conn.connect(str(sock))
        with conn.makefile("rwb") as wire:
            assert "QMP" in json.loads(wire.readline())
            def cmd(name,args=None):
                request={"execute":name}
                if args is not None:request["arguments"]=args
                wire.write(json.dumps(request).encode()+b"\n");wire.flush()
                while True:
                    result=json.loads(wire.readline())
                    if "error" in result:raise RuntimeError(result["error"])
                    if "return" in result:return result["return"]
            def wait(mark,offset=0):
                space.until(lambda:log.exists() and mark in log.read_text(errors="replace")[offset:],60)
            def key(name,mark=None):
                offset=len(log.read_text(errors="replace"))
                cmd("human-monitor-command",{"command-line":f"sendkey {name} 100"})
                if mark:wait(mark,offset)
                time.sleep(.20)
            def capture(name,text,status=None,identity=1,label=None):
                path=folder/(name+".ppm")
                cmd("screendump",{"filename":str(path)})
                check_text(path,text)
                check_document(path,identity,label)
                if status is not None:check_status(path,status)
                space.save_png(path,folder/(name+".png"))
            cmd("qmp_capabilities")
            wait("SORVETH SPACE PROBE: ready")
            if mode.startswith("expand-"):
                opened="SORVETH NOTE BROWSER: opened"
                refused="SORVETH NOTE BROWSER: selection refused"
                close="SORVETH SPACE PROBE: studio resources"
                blank="SORVETH NOTE EDITOR: blank"
                edit="SORVETH NOTE CLIENT: linked edit accepted"
                recovered="SORVETH NOTE EDITOR: recovered"
                def listing(name,labels,states,title):
                    path=folder/(name+".ppm")
                    cmd("screendump",{"filename":str(path)})
                    check_browser(path,labels,states,title)
                    space.save_png(path,folder/(name+".png"))
                first_two=("ACTIVE NOTES","LOCAL DATA")
                if mode=="expand-save":
                    key("f8",opened)
                    listing("four-slots",first_two+("EMPTY SLOT","EMPTY SLOT"),
                            ("SAVED","SAVED","NOT SAVED","NOT SAVED"),"NEW NOTE")
                    key("f1",refused);key("f5",refused)
                    key("f9",blank)
                    capture("third-blank","",status="NEW NOTE",identity=3)
                    for ch in "NOTE 3":key("spc" if ch==" " else ch.lower(),edit)
                    key("f2","SORVETH NOTE EDITOR: saved and verified")
                    key("f6","SORVETH NOTE RENAME: dialog opened")
                    for ch in "THIRD NOTE":key("spc" if ch==" " else ch.lower())
                    key("ret","SORVETH NOTE RENAME: saved and verified")
                    capture("third-saved","NOTE 3","NAME SAVED",3,"THIRD NOTE")
                    key("esc",close)
                    key("f8",opened)
                    listing("third-occupied",first_two+("THIRD NOTE","EMPTY SLOT"),
                            ("SAVED","SAVED","SAVED","NOT SAVED"),"NEW NOTE")
                    key("f9",refused);key("f10",blank)
                    capture("fourth-blank","",status="NEW NOTE",identity=4)
                    for ch in "NOTE 4":key("spc" if ch==" " else ch.lower(),edit)
                    key("f2","SORVETH NOTE EDITOR: saved and verified")
                    key("f6","SORVETH NOTE RENAME: dialog opened")
                    for ch in "FOURTH NOTE":key("spc" if ch==" " else ch.lower())
                    key("ret","SORVETH NOTE RENAME: saved and verified")
                    capture("fourth-saved","NOTE 4","NAME SAVED",4,"FOURTH NOTE")
                    key("esc",close)
                    key("f8",opened)
                    listing("all-occupied",first_two+("THIRD NOTE","FOURTH NOTE"),
                            ("SAVED",)*4,"NEW NOTE")
                    key("f10",refused);key("esc","SORVETH NOTE BROWSER: cancelled")
                    opens=saves=creates=2
                elif mode=="expand-restart":
                    for row,(identity,hotkey,label,body) in enumerate((
                        (1,"f1","ACTIVE NOTES","NOTE 27A"),
                        (2,"f5","LOCAL DATA","NOTE 2D"),
                        (3,"f9","THIRD NOTE","NOTE 3"),
                        (4,"f10","FOURTH NOTE","NOTE 4"))):
                        key("f7",opened)
                        listing(f"saved-list-{identity}",first_two+("THIRD NOTE","FOURTH NOTE"),
                                ("SAVED",)*4,"SAVED NOTES")
                        if identity==4:
                            # Native pointer selects the fourth row; first
                            # three entries exercised independent keyboard paths.
                            w,h,_=space.read_ppm(folder/f"saved-list-{identity}.ppm")
                            px,py=w//4,0
                            while (px,py)!=(w*3//4-20,h//4+167):
                                dx=max(-80,min(80,w*3//4-20-px));dy=max(-80,min(80,h//4+167-py))
                                offset=len(log.read_text(errors="replace"))
                                cmd("input-send-event",{"events":[{"type":"rel","data":{"axis":a,"value":v}}
                                    for a,v in (("x",dx),("y",dy)) if v]})
                                wait("SORVETH SPACE PROBE: pointer move",offset)
                                px+=dx;py+=dy
                            for down in (True,False):
                                offset=len(log.read_text(errors="replace"))
                                cmd("input-send-event",{"events":[{"type":"btn","data":{"button":"left","down":down}}]})
                                wait("SORVETH SPACE PROBE: pointer "+("press" if down else "release"),offset)
                            wait(recovered,offset);time.sleep(.20)
                        else:
                            key(hotkey,recovered)
                        capture(f"recovered-{identity}",body,"LOADED FROM DISK",identity,label)
                        key("esc",close)
                    opens=4;saves=creates=0
                else:
                    raise AssertionError(mode)
                markers=log.read_text(errors="replace")
                assert markers.count("SORVETH NOTE SERVICE: open authorized")==opens
                assert markers.count("SORVETH NOTE SERVICE: save authorized")==saves
                assert markers.count("SORVETH NOTE SERVICE: reload authorized")==0
                assert markers.count("SORVETH NOTE CREATE: blank draft opened")==creates
                assert markers.count("SORVETH NOTE RENAME: saved and verified")==creates
                assert markers.count(edit)==12*int(mode=="expand-save")
                assert re.findall(r"SORVETH NOTE SESSION: (created|retired)",markers)==["created","retired"]*opens
                expected=["third","fourth"] if mode=="expand-save" else ["first","second","third","fourth"]
                assert re.findall(r"SORVETH NOTE EDITOR: selected (\w+)",markers)==expected
                cmd("quit")
                return
            if mode.startswith("create-"):
                opened="SORVETH NOTE BROWSER: opened"
                refused="SORVETH NOTE BROWSER: selection refused"
                cancel="SORVETH NOTE BROWSER: cancelled"
                close="SORVETH SPACE PROBE: studio resources"
                blank="SORVETH NOTE EDITOR: blank"
                edit="SORVETH NOTE CLIENT: linked edit accepted"
                def listing(name,labels,states,title="NEW NOTE"):
                    path=folder/(name+".ppm")
                    cmd("screendump",{"filename":str(path)})
                    check_browser(path,labels,states,title)
                    space.save_png(path,folder/(name+".png"))
                empty=("EMPTY SLOT","EMPTY SLOT")
                unsaved=("NOT SAVED","NOT SAVED")
                mixed=("EMPTY SLOT","LOCAL NOTE 2")
                mixed_states=("NOT SAVED","LEGACY NAME")
                opens=saves=reloads=edits=creates=0
                key("f8",opened)
                if mode=="create-wrong":
                    listing("wrong-device",("UNAVAILABLE","UNAVAILABLE"),("STORAGE REFUSED","STORAGE REFUSED"))
                    key("f1",refused);key("f5",refused);key("esc",cancel)
                elif mode=="create-orphan":
                    listing("orphan-metadata",("UNAVAILABLE","EMPTY SLOT"),("STORAGE REFUSED","NOT SAVED"))
                    key("f1",refused);key("esc",cancel)
                elif mode=="create-cancel":
                    listing("blank-picker",empty,unsaved)
                    key("esc",cancel)
                    key("f8",opened)
                    key("f1",blank)
                    capture("blank-first","",status="NEW NOTE")
                    key("esc",close)
                    opens=creates=1
                elif mode=="create-save":
                    listing("blank-picker",empty,unsaved)
                    # A matched mouse click creates the second identity.
                    w,h,_=space.read_ppm(folder/"blank-picker.ppm")
                    px,py=w//4,0
                    while (px,py)!=(w*3//4-20,h//4+85):
                        dx=max(-80,min(80,w*3//4-20-px));dy=max(-80,min(80,h//4+85-py))
                        offset=len(log.read_text(errors="replace"))
                        cmd("input-send-event",{"events":[{"type":"rel","data":{"axis":a,"value":v}}
                            for a,v in (("x",dx),("y",dy)) if v]})
                        wait("SORVETH SPACE PROBE: pointer move",offset)
                        px+=dx;py+=dy
                    for down in (True,False):
                        offset=len(log.read_text(errors="replace"))
                        cmd("input-send-event",{"events":[{"type":"btn","data":{"button":"left","down":down}}]})
                        wait("SORVETH SPACE PROBE: pointer "+("press" if down else "release"),offset)
                    wait(blank,offset);time.sleep(.20)
                    capture("blank-second","",status="NEW NOTE",identity=2)
                    for ch in "NOTE 2":key("spc" if ch==" " else ch.lower(),edit)
                    key("f8",opened)
                    key("f1","SORVETH NOTE EDITOR: document switch refused")
                    capture("dirty-create-refused","NOTE 2","SAVE OR F3 DISCARD",2)
                    key("f2","SORVETH NOTE EDITOR: saved and verified")
                    capture("created-saved","NOTE 2","SAVED TO DISK",2)
                    key("esc",close)
                    key("f8",opened)
                    listing("occupied-slot",mixed,mixed_states)
                    key("f5",refused);key("esc",cancel)
                    opens=creates=saves=1;edits=6
                elif mode=="create-restart":
                    listing("occupied-after-reboot",mixed,mixed_states)
                    key("f5",refused);key("esc",cancel)
                    key("f7",opened)
                    listing("saved-after-reboot",mixed,mixed_states,"SAVED NOTES")
                    key("f5","SORVETH NOTE EDITOR: recovered")
                    capture("recovered-second","NOTE 2","LOADED FROM DISK",2)
                    key("esc",close)
                    opens=1
                else:
                    raise AssertionError(mode)
                markers=log.read_text(errors="replace")
                for intent,count in (("open",opens),("save",saves),("reload",reloads)):
                    assert markers.count(f"SORVETH NOTE SERVICE: {intent} authorized")==count
                assert markers.count("SORVETH NOTE CREATE: blank draft opened")==creates
                assert markers.count(edit)==edits
                assert re.findall(r"SORVETH NOTE SESSION: (created|retired)",markers)==["created","retired"]*opens
                cmd("quit")
                return
            if mode.startswith("browse-"):
                opened="SORVETH NOTE BROWSER: opened"
                refused="SORVETH NOTE BROWSER: selection refused"
                cancel="SORVETH NOTE BROWSER: cancelled"
                close="SORVETH SPACE PROBE: studio resources"
                edit="SORVETH NOTE CLIENT: linked edit accepted"
                def browser_capture(name,labels):
                    path=folder/(name+".ppm")
                    cmd("screendump",{"filename":str(path)})
                    check_browser(path,labels,states)
                    space.save_png(path,folder/(name+".png"))
                labels={
                    "browse-saved":("ACTIVE NOTES","LOCAL DATA"),
                    "browse-invalid":("LOCAL NOTE 1","LOCAL NOTE 2"),
                    "browse-foreign":("DATA NOTES","LOCAL NOTE 2"),
                    "browse-empty":("EMPTY SLOT","EMPTY SLOT"),
                    "browse-wrong":("UNAVAILABLE","UNAVAILABLE"),
                }[mode]
                states={
                    "browse-saved":("SAVED","SAVED"),
                    "browse-invalid":("NAME INVALID","LEGACY NAME"),
                    "browse-foreign":("SAVED","NAME INVALID"),
                    "browse-empty":("NOT SAVED","NOT SAVED"),
                    "browse-wrong":("STORAGE REFUSED","STORAGE REFUSED"),
                }[mode]
                key("f7",opened)
                browser_capture("listing",labels)
                w,h,_=space.read_ppm(folder/"listing.ppm")
                px,py=w//4,0
                def pointer(events,mark):
                    offset=len(log.read_text(errors="replace"))
                    cmd("input-send-event",{"events":events})
                    wait("SORVETH SPACE PROBE: pointer "+mark,offset)
                def move_to(x,y):
                    nonlocal px,py
                    while (px,py)!=(x,y):
                        dx=max(-80,min(80,x-px))
                        dy=max(-80,min(80,y-py))
                        pointer([{"type":"rel","data":{"axis":a,"value":v}}
                                 for a,v in (("x",dx),("y",dy)) if v],"move")
                        px+=dx;py+=dy
                def left(down):
                    pointer([{"type":"btn","data":{"button":"left","down":down}}],
                            "press" if down else "release")
                # Stay away from the independently sampled text pixels.
                def row(row):
                    move_to(w*3//4-20,h//4+(44,85,126,167,210)[row])
                def click_row(index,mark):
                    row(index)
                    offset=len(log.read_text(errors="replace"))
                    left(True);left(False)
                    wait(mark,offset)
                    time.sleep(.20)
                if mode in ("browse-empty","browse-wrong"):
                    click_row(0,refused); key("f5",refused)
                    if mode=="browse-wrong":
                        key("esc",cancel)
                    else:
                        click_row(4,cancel)
                    opens=0
                else:
                    if mode=="browse-saved":
                        # Pressing outside, crossing rows while held and
                        # releasing cannot activate a different document.
                        row(0);left(True);row(1);left(False)
                        browser_capture("drag-cancelled",labels)
                        move_to(w//4-20,h//4+85);left(True);row(1);left(False)
                        browser_capture("outside-press-ignored",labels)
                        click_row(1,"SORVETH NOTE EDITOR: recovered")
                    else:
                        key("f5","SORVETH NOTE EDITOR: recovered")
                    capture("second-selected","NOTE 2D",identity=2,label=labels[1])
                    if mode=="browse-saved":
                        # Browse while a dirty draft is open: the browser's
                        # keys neither edit nor save it. Switching is refused.
                        key("x",edit)
                        key("f7",opened)
                        browser_capture("dirty-listing",labels)
                        key("f2");key("f4");key("n")
                        click_row(4,cancel)
                        capture("draft-unchanged","NOTE 2DX","UNSAVED",2,labels[1])
                        key("f7",opened)
                        click_row(0,"SORVETH NOTE EDITOR: document switch refused")
                        capture("dirty-switch-refused","NOTE 2DX","SAVE OR F3 DISCARD",2,labels[1])
                        key("backspace",edit)
                        capture("draft-restored","NOTE 2D","NO CHANGES",2,labels[1])
                    key("esc",close)
                    key("f7",opened)
                    if mode=="browse-saved":
                        click_row(0,"SORVETH NOTE EDITOR: recovered")
                    else:
                        key("f1","SORVETH NOTE EDITOR: recovered")
                    capture("first-selected","NOTE 27A",identity=1,label=labels[0])
                    key("esc",close)
                    opens=2
                markers=log.read_text(errors="replace")
                assert markers.count("SORVETH NOTE SERVICE: open authorized")==opens
                assert markers.count("SORVETH NOTE SERVICE: save authorized")==0
                assert markers.count("SORVETH NOTE SERVICE: reload authorized")==0
                assert markers.count(edit)==2*int(mode=="browse-saved")
                assert re.findall(r"SORVETH NOTE SESSION: (created|retired)",markers)==["created","retired"]*opens
                cmd("quit")
                return
            if mode in ("multi","multi-restart"):
                close="SORVETH SPACE PROBE: studio resources"
                mark="SORVETH NOTE CLIENT: linked edit accepted"
                def open_note(keyname,identity,recovered,name,text):
                    key(keyname,"SORVETH NOTE EDITOR: recovered" if recovered else "SORVETH NOTE EDITOR: blank")
                    capture(name,text,identity=identity)
                open_note("n",1,True,"primary-original",EXPECTED)
                if mode=="multi":
                    key("f5","SORVETH NOTE EDITOR: document switch refused")
                    capture("primary-clean-switch-refused",EXPECTED)
                    key("x",mark)
                    key("f5","SORVETH NOTE EDITOR: document switch refused")
                    capture("primary-dirty-switch-refused",EXPECTED+"X")
                    key("backspace",mark)
                    capture("primary-restored",EXPECTED,"NO CHANGES")
                key("esc",close)
                second="NOTE 2"
                open_note("f5",2,mode=="multi-restart","secondary-opened",second if mode=="multi-restart" else "")
                if mode=="multi":
                    for ch in second:key("spc" if ch==" " else ch.lower(),mark)
                    capture("secondary-typed",second,"UNSAVED",2)
                    key("f2","SORVETH NOTE EDITOR: saved and verified")
                    capture("secondary-saved",second,identity=2)
                key("esc",close)
                open_note("n",1,True,"primary-after-secondary",EXPECTED)
                key("esc",close)
                open_note("f5",2,True,"secondary-reopened",second)
                key("esc",close)
                markers=log.read_text(errors="replace")
                assert re.findall(r"SORVETH NOTE EDITOR: selected (first|second)",markers)==["first","second","first","second"]
                assert markers.count("SORVETH NOTE SERVICE: open authorized")==4
                assert markers.count("SORVETH NOTE SERVICE: save authorized")==int(mode=="multi")
                assert markers.count("SORVETH NOTE SERVICE: reload authorized")==0
                assert markers.count("SORVETH NOTE EDITOR: document switch refused")==2*int(mode=="multi")
                assert markers.count("SORVETH NOTE CLIENT: draft loaded")==4
                events=re.findall(r"SORVETH NOTE SESSION: event (?:0x)?([0-9a-fA-F]+)",markers)
                expected=[1,2,3,4]+list(range(1,10))+[1,2,1,2] if mode=="multi" else [1,2]*4
                assert [int(event,16) for event in events]==expected,events
                assert re.findall(r"SORVETH NOTE SESSION: (created|retired)",markers)==["created","retired"]*4
                cmd("quit")
                return
            if mode in ("revise-first","revise-second","revisions-restart"):
                close="SORVETH SPACE PROBE: studio resources"
                mark="SORVETH NOTE CLIENT: linked edit accepted"

                def reopen(identity,name,text):
                    key("n" if identity==1 else "f5","SORVETH NOTE EDITOR: recovered")
                    capture(name,text,identity=identity)

                original={1:EXPECTED,2:"NOTE 2"}
                revised={1:EXPECTED+"A",2:"NOTE 2D"}
                if mode=="revisions-restart":
                    selections=[1,2]
                    for identity in selections:
                        reopen(identity,f"recovered-{identity}",revised[identity])
                        key("esc",close)
                    saves=reloads=0
                    events_expected=[1,2]*2
                else:
                    identity=1 if mode=="revise-first" else 2
                    other=3-identity
                    selections=[identity,other,identity]
                    other_text=original[other] if identity==1 else revised[other]
                    reopen(identity,"before-edit",original[identity])
                    key("x",mark)
                    capture("dirty-before-reload",original[identity]+"X","UNSAVED",identity)
                    key("f3","SORVETH NOTE CLIENT: draft loaded")
                    capture("discarded-draft",original[identity],identity=identity)
                    key("a" if identity==1 else "d",mark)
                    capture("typed-revision",revised[identity],"UNSAVED",identity)
                    key("f2","SORVETH NOTE EDITOR: saved and verified")
                    capture("saved-revision",revised[identity],identity=identity)
                    key("f2","SORVETH NOTE EDITOR: unchanged save skipped")
                    capture("unchanged-save",revised[identity],"NO CHANGES",identity)
                    # Reload the newly committed generation before closing.
                    key("f3","SORVETH NOTE CLIENT: draft loaded")
                    capture("reloaded-revision",revised[identity],identity=identity)
                    key("esc",close)
                    reopen(other,"other-unchanged",other_text)
                    key("esc",close)
                    reopen(identity,"reopened-revision",revised[identity])
                    key("esc",close)
                    saves,reloads=1,2
                    events_expected=list(range(1,10))+[1,2]*2
                markers=log.read_text(errors="replace")
                identities={1:"first",2:"second"}
                assert re.findall(r"SORVETH NOTE EDITOR: selected (first|second)",markers)==[identities[i] for i in selections]
                for intent,count in (("open",len(selections)),("save",saves),("reload",reloads)):
                    assert markers.count(f"SORVETH NOTE SERVICE: {intent} authorized")==count
                assert markers.count("SORVETH NOTE EDITOR: saved and verified")==saves
                assert markers.count("SORVETH NOTE EDITOR: unchanged save skipped")==saves
                assert markers.count("SORVETH NOTE CLIENT: draft loaded")==len(selections)+reloads
                assert markers.count(mark)==2*saves
                assert "SORVETH NOTE EDITOR: document switch refused" not in markers
                events=re.findall(r"SORVETH NOTE SESSION: event (?:0x)?([0-9a-fA-F]+)",markers)
                assert [int(event,16) for event in events]==events_expected,events
                assert re.findall(r"SORVETH NOTE SESSION: (created|retired)",markers)==["created","retired"]*len(selections)
                cmd("quit")
                return
            if mode in ("rename-first","rename-second","rename-restart","rename-invalid","rename-foreign"):
                close="SORVETH SPACE PROBE: studio resources"
                edit="SORVETH NOTE CLIENT: linked edit accepted"
                opened="SORVETH NOTE RENAME: dialog opened"
                saved="SORVETH NOTE RENAME: saved and verified"
                labels={1:"ACTIVE NOTES",2:"LOCAL DATA"}
                bodies={1:"NOTE 27A",2:"NOTE 2D"}
                prior={1:"DATA NOTES",2:"LOCAL NOTE 2"}
                def type_name(text):
                    for ch in text:key("spc" if ch==" " else ch.lower())
                def open_note(identity):
                    key("n" if identity==1 else "f5","SORVETH NOTE EDITOR: recovered")
                def modal_capture(name,text):
                    path=folder/(name+".ppm")
                    cmd("screendump",{"filename":str(path)})
                    check_rename_dialog(path,text)
                    space.save_png(path,folder/(name+".png"))
                if mode=="rename-restart":
                    for identity in (1,2):
                        open_note(identity)
                        capture(f"renamed-{identity}",bodies[identity],identity=identity,label=labels[identity])
                        key("esc",close)
                    expected_events=[1,2]*2
                    opens=2
                    writes=0
                elif mode in ("rename-invalid","rename-foreign"):
                    identity=1 if mode=="rename-invalid" else 2
                    open_note(identity)
                    label="LOCAL NOTE "+str(identity)
                    key("f6","SORVETH NOTE RENAME: refused")
                    capture("invalid-refused",bodies[identity],identity=identity,label=label)
                    key("esc",close)
                    opens=1; writes=0; expected_events=[1,2]
                else:
                    identity=1 if mode=="rename-first" else 2
                    open_note(identity)
                    capture("before-rename",bodies[identity],identity=identity,label=prior[identity])
                    # Keep an unsaved body while renaming. Modal typing and
                    # unrelated shortcuts must never change body/focus or save.
                    key("x",edit)
                    key("f6",opened)
                    type_name("CANCEL")
                    modal_capture("cancel-dialog","CANCEL")
                    key("f2"); key("f4"); key("f5"); key("tab")
                    key("esc","SORVETH NOTE RENAME: cancelled")
                    capture("after-cancel",bodies[identity]+"X","UNSAVED",identity,prior[identity])
                    key("f6",opened)
                    key("ret","SORVETH NOTE RENAME: refused")
                    capture("empty-name-refused",bodies[identity]+"X",identity=identity,label=prior[identity])
                    key("f6",opened)
                    type_name(labels[identity]+"X"); key("backspace")
                    modal_capture("confirm-dialog",labels[identity])
                    key("ret",saved)
                    capture("after-rename",bodies[identity]+"X","UNSAVED",identity,labels[identity])
                    key("f6",opened); type_name(labels[identity])
                    key("ret","SORVETH NOTE RENAME: unchanged")
                    key("backspace",edit)
                    capture("restored-body",bodies[identity],"NO CHANGES",identity,labels[identity])
                    key("esc",close)
                    open_note(identity)
                    capture("reopened-name",bodies[identity],identity=identity,label=labels[identity])
                    key("esc",close)
                    opens=2; writes=1; expected_events=[1,2,3,4,1,2]
                markers=log.read_text(errors="replace")
                assert markers.count(saved)==writes
                assert markers.count("SORVETH NOTE SERVICE: open authorized")==opens
                assert markers.count("SORVETH NOTE SERVICE: save authorized")==0
                assert markers.count("SORVETH NOTE SERVICE: reload authorized")==0
                assert markers.count("SORVETH NOTE CLIENT: draft loaded")==opens
                assert markers.count(edit)==2*writes
                assert markers.count("SORVETH NOTE RENAME: cancelled")==writes
                assert markers.count("SORVETH NOTE RENAME: unchanged")==writes
                events=re.findall(r"SORVETH NOTE SESSION: event (?:0x)?([0-9a-fA-F]+)",markers)
                assert [int(event,16) for event in events]==expected_events,events
                assert re.findall(r"SORVETH NOTE SESSION: (created|retired)",markers)==["created","retired"]*opens
                cmd("quit")
                return
            if mode in ("named-restart","named-invalid","named-foreign"):
                close="SORVETH SPACE PROBE: studio resources"
                first_label="DATA NOTES" if mode!="named-invalid" else "LOCAL NOTE 1"
                for identity,keyname,body,label in [(1,"n","NOTE 27A",first_label),(2,"f5","NOTE 2D","LOCAL NOTE 2")]:
                    key(keyname,"SORVETH NOTE EDITOR: recovered")
                    capture(f"named-{identity}",body,identity=identity,label=label)
                    key("esc",close)
                markers=log.read_text(errors="replace")
                assert re.findall(r"SORVETH NOTE EDITOR: selected (first|second)",markers)==["first","second"]
                assert markers.count("SORVETH NOTE NAME: authoritative label")==int(mode!="named-invalid")
                assert markers.count("SORVETH NOTE NAME: invalid metadata, fallback")==int(mode!="named-restart")
                for intent,count in (("open",2),("save",0),("reload",0)):
                    assert markers.count(f"SORVETH NOTE SERVICE: {intent} authorized")==count
                assert markers.count("SORVETH NOTE CLIENT: draft loaded")==2
                events=re.findall(r"SORVETH NOTE SESSION: event (?:0x)?([0-9a-fA-F]+)",markers)
                assert [int(event,16) for event in events]==[1,2]*2
                assert re.findall(r"SORVETH NOTE SESSION: (created|retired)",markers)==["created","retired"]*2
                cmd("quit")
                return
            if mode=="wrong":
                key("n","SORVETH NOTE EDITOR: storage refused")
            else:
                restored=mode=="restart"
                key("n","SORVETH NOTE EDITOR: recovered" if restored else "SORVETH NOTE EDITOR: blank")
                capture("opened",EXPECTED if restored else "")
                if mode=="first":
                    mark="SORVETH NOTE CLIENT: linked edit accepted"
                    for ch in "NOTE 2X":key("spc" if ch==" " else ch.lower(),mark)
                    capture("before-backspace","NOTE 2X")
                    key("backspace",mark)
                    capture("after-backspace","NOTE 2")
                    key("7",mark)
                    capture("typed",EXPECTED)
                    assert log.read_text(errors="replace").count(mark)==9
                    key("esc","SORVETH SPACE PROBE: studio notes")
                    capture("dirty-close-refused",EXPECTED)
                    key("f2","SORVETH NOTE EDITOR: saved and verified")
                    capture("saved",EXPECTED)
                    # F4 works independently of Notes focus in both Spaces.
                    key("f4","SORVETH SPACE PROBE: research reading")
                    key("f4","SORVETH SPACE PROBE: studio notes")
                    capture("returned-from-research",EXPECTED)
                    key("x",mark)
                    capture("before-reload",EXPECTED+"X")
                    key("f3","SORVETH NOTE CLIENT: draft loaded")
                    capture("reloaded",EXPECTED)
                    # Edit again without resending the text: a stale draft would
                    # append to NOTE 27X, not the explicitly reloaded NOTE 27.
                    key("x",mark)
                    capture("edited-after-reload",EXPECTED+"X","UNSAVED")
                    key("backspace",mark)
                    capture("restored-after-reload-edit",EXPECTED,"NO CHANGES")
                    # The exact saved text is restored by editing, not reloading.
                    # A no-op save cannot bump the generation or invoke storage.
                    key("f2","SORVETH NOTE EDITOR: unchanged save skipped")
                    capture("unchanged-save",EXPECTED,"NO CHANGES")
                    key("esc","SORVETH SPACE PROBE: studio resources")
                    key("n","SORVETH NOTE EDITOR: recovered")
                    capture("reopened",EXPECTED)
                if mode=="control":
                    key("x","SORVETH NOTE CLIENT: linked edit accepted")
                    capture("blank-edited","X","UNSAVED")
                    key("backspace","SORVETH NOTE CLIENT: linked edit accepted")
                    capture("blank-restored","","NO CHANGES")
                key("esc","SORVETH SPACE PROBE: studio resources")
            markers=log.read_text(errors="replace")
            for intent,count in (("open",2 if mode=="first" else 1),
                                 ("save",int(mode=="first")),
                                 ("reload",1 if mode=="first" else 0)):
                assert markers.count(f"SORVETH NOTE SERVICE: {intent} authorized")==count
            events=re.findall(r"SORVETH NOTE SESSION: event (?:0x)?([0-9a-fA-F]+)",markers)
            expected=list(range(1,18))+[1,2] if mode=="first" else ([1] if mode=="wrong" else ([1,2,3,4] if mode=="control" else [1,2]))
            loads=3 if mode=="first" else (0 if mode=="wrong" else 1)
            assert markers.count("SORVETH NOTE CLIENT: draft loaded")==loads
            assert [int(event,16) for event in events]==expected,events
            lifetimes=re.findall(r"SORVETH NOTE SESSION: (created|retired)",markers)
            assert lifetimes==["created","retired"]*(2 if mode=="first" else 1),lifetimes
            # Explicitly close the saved editor and exit QEMU gracefully after
            # the guest's verified flush; not a full native shutdown service.
            cmd("quit")

if __name__=="__main__":main(Path(sys.argv[1]),sys.argv[2])
