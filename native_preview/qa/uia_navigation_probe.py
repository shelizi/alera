"""Experimental UI Automation capability probe for isolated synthetic previews.

Uses only synthetic DOCX/XLSX documents and the preview HWND belonging to this
test. It never searches the desktop, sends global keyboard/mouse events,
opens a full Office application, or changes the document.
"""
import ctypes as c
from ctypes import wintypes as w
import hashlib
import json
import os
import sys
import subprocess
import time
from pathlib import Path
from zipfile import ZipFile, ZIP_DEFLATED

sys.stdout.reconfigure(encoding='utf-8',errors='backslashreplace')
sys.stderr.reconfigure(encoding='utf-8',errors='backslashreplace')
target = Path(__file__).resolve().parents[1] / "target"
root = (target / "native-preview-smoke").resolve()
root.mkdir(parents=True, exist_ok=True)
binary = Path(os.environ.get("ALERA_NATIVE_PREVIEW_BINARY_DIR", str(target / "debug"))).resolve()
exe = (binary / "alera-native-preview-worker.exe").resolve()
dll = c.CDLL(str(binary / "alera_native_preview.dll"))
WORD = "http://schemas.openxmlformats.org/wordprocessingml/2006/main"
SHEET = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
REL = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
PKG = "http://schemas.openxmlformats.org/package/2006/relationships"
def rels(*items):
    return '<Relationships xmlns="' + PKG + '">' + ''.join(
        f'<Relationship Id="{i}" Type="{REL}/{kind}" Target="{part}"/>'
        for i,kind,part in items) + '</Relationships>'
def write(name, entries, types):
    with ZipFile(root / name, "w", ZIP_DEFLATED) as z:
        z.writestr("[Content_Types].xml", '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
            '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
            '<Default Extension="xml" ContentType="application/xml"/>' + ''.join(
                f'<Override PartName="/{part}" ContentType="application/vnd.openxmlformats-officedocument.{kind}+xml"/>'
                for part,kind in types) + '</Types>')
        for part,data in entries.items(): z.writestr(part,data)
# A distinct target below three explicit page breaks.
body = "".join(
    f'<w:p><w:r><w:t>Fixture paragraph {i:03d}: '
    + ('AleraNavigationTarget03' if i in (110, 160) else 'ordinary preview text')
    + '</w:t></w:r></w:p>'
    for i in range(1,181))
write("uia-navigation.docx", {
    "_rels/.rels": rels(("r1","officeDocument","word/document.xml")),
    "word/document.xml": f'<w:document xmlns:w="{WORD}"><w:body>{body}'
        '<w:sectPr><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440"/></w:sectPr></w:body></w:document>'
}, [("word/document.xml","wordprocessingml.document.main")])
rows = "".join(f'<row r="{i}"><c r="A{i}"><v>{i}</v></c><c r="B{i}" t="inlineStr"><is>'
    f'<t>{"AleraNavigationTarget03" if i == 200 else "Fixture row " + str(i)}</t></is></c></row>'
    for i in range(1,301))
write("uia-navigation.xlsx", {
    "_rels/.rels": rels(("r1","officeDocument","xl/workbook.xml")),
    "xl/workbook.xml": f'<workbook xmlns="{SHEET}" xmlns:r="{REL}"><sheets><sheet name="Navigation" sheetId="1" r:id="s1"/></sheets></workbook>',
    "xl/_rels/workbook.xml.rels": rels(("s1","worksheet","worksheets/sheet1.xml")),
    "xl/worksheets/sheet1.xml": f'<worksheet xmlns="{SHEET}"><dimension ref="A1:B300"/><sheetData>{rows}</sheetData></worksheet>',
}, [("xl/workbook.xml","spreadsheetml.sheet.main"),("xl/worksheets/sheet1.xml","spreadsheetml.worksheet")])

u = c.WinDLL("user32", use_last_error=True)
def bind(lib,name,result,*args):
    f=getattr(lib,name); f.restype=result; f.argtypes=args; return f
create=bind(u,"CreateWindowExW",w.HWND,w.DWORD,w.LPCWSTR,w.LPCWSTR,w.DWORD,c.c_int,c.c_int,c.c_int,c.c_int,w.HWND,w.HMENU,w.HINSTANCE,w.LPVOID)
destroy=bind(u,"DestroyWindow",w.BOOL,w.HWND)
show=bind(u,"ShowWindow",w.BOOL,w.HWND,c.c_int)
child=bind(u,"GetWindow",w.HWND,w.HWND,c.c_uint)
peek=bind(u,"PeekMessageW",w.BOOL,c.POINTER(w.MSG),w.HWND,c.c_uint,c.c_uint,c.c_uint)
translate=bind(u,"TranslateMessage",w.BOOL,c.POINTER(w.MSG))
dispatch=bind(u,"DispatchMessageW",c.c_ssize_t,c.POINTER(w.MSG))
getclass=bind(u,"GetClassNameW",c.c_int,w.HWND,w.LPWSTR,c.c_int)
pid=bind(u,"GetWindowThreadProcessId",w.DWORD,w.HWND,c.POINTER(w.DWORD))
enum=bind(u,"EnumChildWindows",w.BOOL,w.HWND,c.WINFUNCTYPE(w.BOOL,w.HWND,w.LPARAM),w.LPARAM)
dpi=bind(u,"SetProcessDpiAwarenessContext",w.BOOL,c.c_void_p)
open_preview=bind(dll,"alera_preview_open",c.c_uint64,c.c_size_t,w.LPCWSTR,c.c_size_t,w.LPCWSTR,c.c_size_t,w.LPCWSTR,c.c_size_t,*([c.c_int32]*4))
update=bind(dll,"alera_preview_update",c.c_int32,c.c_uint64,*([c.c_int32]*5))
close=bind(dll,"alera_preview_close",None,c.c_uint64)
sweep=bind(dll,"alera_preview_sweep",None)
close_all=bind(dll,"alera_preview_close_all",None)
native_mode='--native' in sys.argv
highlight_mode='--highlight' in sys.argv
verify_pixels='--verify-pixels' in sys.argv
get_rect=bind(u,"GetWindowRect",w.BOOL,w.HWND,c.POINTER(w.RECT))
get_parent=bind(u,"GetParent",w.HWND,w.HWND)
is_visible=bind(u,"IsWindowVisible",w.BOOL,w.HWND)
is_child=bind(u,"IsChild",w.BOOL,w.HWND,w.HWND)
get_style=bind(u,"GetWindowLongW",w.LONG,w.HWND,c.c_int)
window_at=bind(u,"WindowFromPoint",w.HWND,w.POINT)
get_alpha=bind(u,"GetLayeredWindowAttributes",w.BOOL,w.HWND,c.POINTER(w.DWORD),c.POINTER(c.c_ubyte),c.POINTER(w.DWORD))
get_dc=bind(u,"GetDC",w.HDC,w.HWND)
release_dc=bind(u,"ReleaseDC",c.c_int,w.HWND,w.HDC)
gdi=c.WinDLL("gdi32",use_last_error=True)
get_pixel=bind(gdi,"GetPixel",w.DWORD,w.HDC,c.c_int,c.c_int)
if native_mode:
    navigate=bind(dll,'alera_preview_navigate',c.c_int32,c.c_uint64,c.c_char_p,c.c_size_t)
    nav_status=bind(dll,'alera_preview_navigation_status',c.c_int32,c.c_uint64)
    nav_cancel=bind(dll,'alera_preview_navigation_cancel',None,c.c_uint64)
dpi(c.c_void_p(-4 & ((1<<(c.sizeof(c.c_void_p)*8))-1)))
# Small nonactivating, non-topmost tool window; no real app state is touched.
parent=create(0x08000000|0x00000080,"STATIC","Alera synthetic UIA fixture",
    0x80000000|0x02000000,40,40,800,600,None,None,None,None)
assert parent
bounds=(10,10,790,590)
show(parent,4)
def pump():
    msg=w.MSG()
    while peek(c.byref(msg),None,0,0,1):
        translate(c.byref(msg));dispatch(c.byref(msg))
    sweep()
def units(text):return len(text.encode("utf-16-le"))//2
def wait_ready(token):
    end=time.monotonic()+50
    while time.monotonic()<end:
        pump()
        status=update(token,*bounds,1)
        assert status>=0,status
        if status==1:return
        time.sleep(.03)
    raise AssertionError("preview not ready")
def descendants(host):
    results=[]
    @c.WINFUNCTYPE(w.BOOL,w.HWND,w.LPARAM)
    def callback(hwnd,_):
        name=c.create_unicode_buffer(256);getclass(hwnd,name,256)
        owner=w.DWORD();pid(hwnd,c.byref(owner))
        results.append((hwnd,name.value,owner.value))
        return len(results)<100
    enum(host,callback,0)
    return results
try:
    for kind in ("docx","xlsx"):
        name="uia-navigation."+kind
        before=hashlib.sha256((root/name).read_bytes()).hexdigest()
        paths=[str(exe),str(root),name]
        token=open_preview(parent,paths[0],units(paths[0]),paths[1],units(paths[1]),paths[2],units(paths[2]),*bounds)
        assert token
        try:
            wait_ready(token)
            settle=time.monotonic()+1.5
            while time.monotonic()<settle:
                pump();update(token,*bounds,1);time.sleep(.03)
            anchor=child(parent,5)
            host=child(anchor,5)
            assert host
            print("PROBE",kind,"owned_host",host,"descendants",descendants(host),flush=True)
            if native_mode:
                request=json.dumps({'query':'AleraNavigationTarget03','case_sensitive':True}).encode()
                result=subprocess.run([str(exe),'--native-document-search',str(root),name],
                    input=request,stdout=subprocess.PIPE,stderr=subprocess.PIPE,timeout=55,check=True,
                    creationflags=subprocess.CREATE_NO_WINDOW)
                hits=json.loads(result.stdout)['result']['hits']
                assert len(hits)==(2 if kind=='docx' else 1)
                def submit(hit):
                    req=json.dumps(hit,ensure_ascii=False).encode('utf-8')
                    return navigate(token,req,len(req))
                def maintain(seconds):
                    end=time.monotonic()+seconds
                    while time.monotonic()<end:
                        pump();assert update(token,*bounds,1)>=0
                        time.sleep(.02)
                def rect_of(hwnd):
                    rect=w.RECT()
                    assert get_rect(hwnd,c.byref(rect))
                    return rect.left,rect.top,rect.right,rect.bottom
                def owned_point(x,y):
                    hwnd=window_at(w.POINT(x,y))
                    return hwnd and (hwnd==host or is_child(host,hwnd))
                def pixel_at(x,y):
                    # Never sample another application's window or desktop.
                    if not owned_point(x,y):return None
                    dc=get_dc(None)
                    if not dc:return None
                    try:
                        color=get_pixel(dc,x,y)
                        if color==0xffffffff:return None
                        return tuple((color>>shift)&255 for shift in (0,8,16))
                    finally:release_dc(None,dc)
                def marks():
                    return [(hwnd,owner) for hwnd,cls,owner in descendants(host)
                            if cls=='AleraWordSearchHighlight' and is_visible(hwnd)]
                def wait_for_mark():
                    deadline=time.monotonic()+6
                    while not marks() and time.monotonic()<deadline and nav_status(token)==1:
                        maintain(.025)
                    assert marks(), 'no active highlight'
                def inspect_marks():
                    found=[]
                    for hwnd,owner in marks():
                        assert get_parent(hwnd)==host
                        assert owner not in (os.getpid(), *(p for _,cl,p in descendants(host) if cl=='_WwG'))
                        assert get_style(hwnd,-20)&0x08080020==0x08080020
                        key=w.DWORD();alpha=c.c_ubyte();flags=w.DWORD()
                        assert get_alpha(hwnd,c.byref(key),c.byref(alpha),c.byref(flags))
                        assert alpha.value==85 and flags.value&2
                        left,top,right,bottom=rect_of(hwnd)
                        hl,ht,hr,hb=rect_of(host)
                        assert hl<=left<right<=hr and ht<=top<bottom<=hb
                        assert bottom-top<=160
                        for x,y in ((left+(right-left)//2,top+(bottom-top)//2),
                                    (left+min(3,(right-left)//2),top+min(3,(bottom-top)//2))):
                            assert window_at(w.POINT(x,y))!=hwnd, 'marker intercepts input'
                            if verify_pixels:
                                color=pixel_at(x,y)
                                if color is not None:found.append((x,y,color))
                    return found
                def await_location(state,expected):
                    began=time.monotonic()
                    saw_mark=False
                    samples={}
                    while state==1 and time.monotonic()-began<12:
                        pump();assert update(token,*bounds,1)>=0
                        if highlight_mode and marks():
                            assert expected==2, 'unverified result displayed a mark'
                            saw_mark=True
                            for x,y,color in inspect_marks():samples.setdefault((x,y),set()).add(color)
                        state=nav_status(token);time.sleep(.02)
                    assert state==expected,(state,expected)
                    if highlight_mode and expected==2:
                        assert saw_mark, 'verified Word match did not display a mark'
                        maintain(.10)
                        assert not marks(), 'temporary mark was not removed'
                        if verify_pixels:
                            verified=False
                            observed=[]
                            for (x,y),colors in samples.items():
                                plain=pixel_at(x,y)
                                if plain is None:continue
                                expected_rgb=tuple(round(p*2/3+m/3) for p,m in zip(plain,(255,205,73)))
                                observed.append((plain,sorted(colors)))
                                for tinted in colors:
                                    if sum(abs(a-b) for a,b in zip(tinted,plain))>=20 and all(abs(a-b)<=22 for a,b in zip(tinted,expected_rgb)):
                                        verified=True
                            if not verified:print("HIGHLIGHT_PIXEL_DIAGNOSTIC",len(samples),observed,flush=True)
                            assert verified, 'no visible alpha-blended pixel verified inside the owned preview'
                        print("NATIVE_HIGHLIGHT_PASS", "pixels" if verify_pixels else "geometry",flush=True)
                    return state,round((time.monotonic()-began)*1000)
                def locate(hit,expected):
                    state,elapsed=await_location(submit(hit),expected)
                    print("NATIVE_LOCATE",kind,hit['location'],"status",state,
                        "elapsed_ms",elapsed,flush=True)
                if kind=='docx':
                    locate(hits[0],2);locate(hits[1],2);locate(hits[0],2)
                    ambiguous=dict(hits[0],before='',after='')
                    locate(ambiguous,4)
                    wrong=dict(hits[0],matched='NotPresentAnywhere')
                    locate(wrong,3)
                    # Replace an old request after it has had an opportunity
                    # to launch. Its ambiguous result must not win over a
                    # newer uniquely verifiable paragraph.
                    assert submit(ambiguous)==1
                    maintain(.36)
                    await_location(submit(hits[1]),2)
                    print("NATIVE_LATEST_WINS",kind,flush=True)
                    # Cancel a pending or running job and keep the same
                    # preview alive; no late result may change Idle.
                    assert submit(hits[0])==1
                    if highlight_mode:
                        wait_for_mark()
                    else:maintain(.36)
                    nav_cancel(token)
                    maintain(.7)
                    assert nav_status(token)==0
                    if highlight_mode:
                        assert not marks()
                        print("NATIVE_HIGHLIGHT_CANCEL_PASS",flush=True)
                        assert submit(hits[0])==1
                        wait_for_mark()
                        old_marks={hwnd for hwnd,_ in marks()}
                        await_location(submit(hits[1]),2)
                        assert not marks()
                        assert old_marks
                        print("NATIVE_HIGHLIGHT_REPLACEMENT_PASS",flush=True)
                        assert submit(hits[0])==1
                        wait_for_mark()
                        pump();assert update(token,*bounds,0)>=0
                        assert not marks() and nav_status(token)==0
                        wait_ready(token)
                        assert child(anchor,5)==host
                        print("NATIVE_HIGHLIGHT_HIDE_PASS",flush=True)
                    assert submit(hits[0])==1
                    pump();assert update(token,*bounds,0)>=0
                    assert nav_status(token)==0
                    wait_ready(token)
                    locate(hits[0],2)
                    print("NATIVE_CANCEL_HIDE_RESUME",kind,flush=True)
                else:
                    locate(hits[0],3)
                assert before==hashlib.sha256((root/name).read_bytes()).hexdigest()
                print("NATIVE_HASH_UNCHANGED",kind,flush=True)
                continue
            # UIA must run independently while the preview's UI thread pumps.
            stdout=target/("uia-"+kind+".jsonl")
            stderr=target/("uia-"+kind+".stderr")
            with stdout.open("wb") as out,stderr.open("wb") as err:
                proc=subprocess.Popen(["powershell.exe","-NoProfile","-NonInteractive","-MTA","-File",
                    str(Path(__file__).with_name("uia_navigation_probe.ps1")),"-Handle",str(host),"-Kind",kind],
                    stdout=out,stderr=err,creationflags=subprocess.CREATE_NO_WINDOW)
                try:
                    end=time.monotonic()+25
                    while proc.poll() is None and time.monotonic()<end:
                        pump()
                        assert update(token,*bounds,1)>=0
                        time.sleep(.03)
                    if proc.poll() is None:
                        proc.kill();print("PROBE_DEADLINE",kind,flush=True)
                finally:
                    if proc.poll() is None:proc.kill()
                    proc.wait(timeout=5)
            # Escape non-ASCII in tool output independently of host codepage.
            for line in stdout.read_text(encoding="utf-8",errors="replace").splitlines():
                try:print(json.dumps(json.loads(line),ensure_ascii=True),flush=True)
                except ValueError:print(ascii(line),flush=True)
            errors=stderr.read_text(encoding="utf-8",errors="replace")
            if errors:print("PROBE_ERRORS",errors,flush=True)
            print("HASH_UNCHANGED",kind,before==hashlib.sha256((root/name).read_bytes()).hexdigest(),flush=True)
        finally:
            close(token)
            end=time.monotonic()+5
            while child(parent,5) and time.monotonic()<end:
                pump();time.sleep(.03)
    print("UIA_PROBE_COMPLETE",flush=True)
finally:
    close_all();destroy(parent)
