"""Exercise the real shared search worker and Classic DLL, synthetic files only."""
import ctypes as c
import hashlib
import json
import os
import shutil
import subprocess
import time
from pathlib import Path
from zipfile import ZipFile, ZIP_DEFLATED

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
        for i, kind, part in items) + '</Relationships>'
def write(name, entries):
    # Supply normal OPC content types as well as relationships so the
    # fixtures are usable by the native Office preview handler, not just XML.
    prefix = "application/vnd.openxmlformats-officedocument."
    mapping = {
        "word/document.xml": prefix + "wordprocessingml.document.main+xml",
        "word/header1.xml": prefix + "wordprocessingml.header+xml",
        "xl/workbook.xml": prefix + "spreadsheetml.sheet.main+xml",
        "xl/sharedStrings.xml": prefix + "spreadsheetml.sharedStrings+xml",
        "xl/worksheets/sheet1.xml": prefix + "spreadsheetml.worksheet+xml",
        "xl/worksheets/sheet2.xml": prefix + "spreadsheetml.worksheet+xml",
    }
    types = '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">' \
        '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>' \
        '<Default Extension="xml" ContentType="application/xml"/>' + ''.join(
            f'<Override PartName="/{part}" ContentType="{kind}"/>'
            for part, kind in mapping.items() if part in entries) + '</Types>'
    entries = {"[Content_Types].xml": types, **entries}
    with ZipFile(root / name, "w", ZIP_DEFLATED) as z:
        for part, content in entries.items():
            z.writestr(part, content)

write("search.docx", {
    "_rels/.rels": rels(("rId1", "officeDocument", "word/document.xml")),
    "word/_rels/document.xml.rels": rels(("rId1", "header", "header1.xml")),
    "word/document.xml": f'<w:document xmlns:w="{WORD}"><w:body>'
        '<w:p><w:r><w:t>😀Alera </w:t></w:r><w:r><w:t>搜尋測</w:t></w:r><w:r><w:t>試 alera</w:t></w:r></w:p>'
        '<w:tbl><w:tr><w:tc><w:p><w:r><w:t>搜尋測試</w:t></w:r></w:p></w:tc></w:tr></w:tbl>'
        '<w:p><w:del><w:r><w:t>DeletedToken</w:t></w:r></w:del><w:r><w:t>Visible</w:t></w:r></w:p>'
        '<w:p><w:r><w:t>' + ('repeat ' * 350) + '</w:t></w:r></w:p></w:body></w:document>',
    "word/header1.xml": f'<w:hdr xmlns:w="{WORD}"><w:p><w:r><w:t>搜尋測試 Header</w:t></w:r></w:p></w:hdr>',
})
write("search.xlsx", {
    "_rels/.rels": rels(("rId1", "officeDocument", "xl/workbook.xml")),
    "xl/workbook.xml": f'<workbook xmlns="{SHEET}" xmlns:r="{REL}"><sheets>'
        '<sheet name="營收" sheetId="1" r:id="s1"/><sheet name="Summary" sheetId="2" r:id="s2"/>'
        '</sheets></workbook>',
    "xl/_rels/workbook.xml.rels": rels(("s1","worksheet","worksheets/sheet1.xml"),
        ("s2","worksheet","worksheets/sheet2.xml"),("strings","sharedStrings","sharedStrings.xml")),
    "xl/sharedStrings.xml": f'<sst xmlns="{SHEET}"><si><r><t>搜尋</t></r><r><t>測試</t></r>'
        '<rPh sb="0" eb="1"><t>PhoneticToken</t></rPh></si><si><t>UnusedToken</t></si></sst>',
    "xl/worksheets/sheet1.xml": f'<worksheet xmlns="{SHEET}"><sheetData><row r="1">'
        '<c r="A1" t="s"><v>0</v></c><c r="B1" t="inlineStr"><is><t>搜尋測試</t></is></c>'
        '<c r="C1"><f>1+2</f><v>3</v></c></row></sheetData></worksheet>',
    "xl/worksheets/sheet2.xml": f'<worksheet xmlns="{SHEET}"><sheetData><row r="8">'
        '<c r="B8" t="s"><v>0</v></c></row></sheetData></worksheet>',
})
write("blocked-dtd.docx", {
    "_rels/.rels": rels(("rId1", "officeDocument", "word/document.xml")),
    "word/document.xml": f'<!DOCTYPE w:document [<!ENTITY x SYSTEM "file:///C:/Windows/win.ini">]>'
        f'<w:document xmlns:w="{WORD}"><w:p><w:r><w:t>&x;</w:t></w:r></w:p></w:document>',
})
write("oversize-xml.docx", {
    "_rels/.rels": rels(("rId1", "officeDocument", "word/document.xml")),
    "word/document.xml": f'<w:document xmlns:w="{WORD}">' + (' ' * (32 * 1024 * 1024)) + '</w:document>',
})
(root / "invalid.docx").write_bytes(b"not a zip")
(root / ".hg").mkdir(exist_ok=True)
shutil.copyfile(root / "search.docx", root / ".hg" / "search.docx")
protected = root / "search-internet.docx"
shutil.copyfile(root / "search.docx", protected)
Path(str(protected) + ":Zone.Identifier").write_text("[ZoneTransfer]\nZoneId=3\n", encoding="ascii")

def request(query, case=False):
    return json.dumps({"query": query, "case_sensitive": case}, ensure_ascii=False).encode("utf-8")

def worker(name, query, case=False):
    started = time.monotonic()
    completed = subprocess.run([str(exe), "--native-document-search", str(root), name],
        input=request(query, case), stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=55,
        creationflags=subprocess.CREATE_NO_WINDOW, check=True)
    data = json.loads(completed.stdout)
    return data, (time.monotonic() - started) * 1000

def bind(name, result, *args):
    fn = getattr(dll, name)
    fn.restype = result
    fn.argtypes = args
    return fn
start = bind("alera_preview_search_start", c.c_uint64,
    c.c_wchar_p,c.c_size_t,c.c_wchar_p,c.c_size_t,c.c_wchar_p,c.c_size_t,c.c_char_p,c.c_size_t)
poll = bind("alera_preview_search_poll", c.c_int32,c.c_uint64,c.c_void_p,c.c_size_t)
cancel = bind("alera_preview_search_cancel", None,c.c_uint64)
sweep = bind("alera_preview_sweep", None)
def units(text): return len(text.encode("utf-16-le")) // 2
def begin(name, query, case=False):
    req = request(query,case)
    return start(str(exe),units(str(exe)),str(root),units(str(root)),name,units(name),req,len(req))
def bridge(name,query,case=False):
    token = begin(name,query,case)
    assert token
    deadline = time.monotonic()+55
    started = time.monotonic()
    try:
        while time.monotonic()<deadline:
            length=poll(token,None,0)
            assert 0 <= length <= 2*1024*1024, length
            if length:
                buf=c.create_string_buffer(length)
                assert poll(token,buf,length)==length
                assert poll(token,None,0)==-1
                return json.loads(buf.raw), (time.monotonic()-started)*1000
            time.sleep(.015)
        raise AssertionError("bridge deadline exceeded")
    finally:
        cancel(token)

def verify(call, name, query, expected, locations=None, case=False):
    data,elapsed=call(name,query,case)
    assert data["error"] is None,(name,data)
    result=data["result"]
    assert result["total"]==expected,(name,query,result)
    assert len(result["hits"])==min(expected,300)
    if locations is not None:
        assert [h["location"] for h in result["hits"]]==locations,result
    print(f"{call.__name__}: {name}, total={expected}, {elapsed:.1f}ms PASS",flush=True)
    return result
hashes={p.name:hashlib.sha256(p.read_bytes()).hexdigest() for p in [root/"search.docx",root/"search.xlsx"]}
for call in [worker,bridge]:
    word=verify(call,"search.docx","搜尋測試",3,
        ["Document · Paragraph 1","Document · Paragraph 2","Header (word/header1.xml) · Paragraph 1"])
    assert word["hits"][0]["matched"]=="搜尋測試"
    verify(call,"search.docx","alera",2)
    verify(call,"search.docx","alera",1,case=True)
    verify(call,"search.docx","DeletedToken",0)
    verify(call,"search.docx","repeat",350)
    excel=verify(call,"search.xlsx","搜尋測試",3,["營收!A1","營收!B1","Summary!B8"])
    first,second,third=[hit["cell_context"] for hit in excel["hits"]]
    assert first["sheet"]=="營收" and first["first_row"]==first["first_column"]==1
    assert (first["selected_row"],first["selected_column"])==(0,0)
    assert first["values"]==["搜尋測試","搜尋測試","3","","","","","",""]
    assert (second["selected_row"],second["selected_column"])==(0,1)
    assert second["values"]==first["values"]
    assert third["sheet"]=="Summary" and third["first_row"]==7 and third["first_column"]==1
    assert (third["selected_row"],third["selected_column"])==(1,1)
    assert third["values"]==["","","","","搜尋測試","","","",""]
    assert not any("cell_context" in hit for hit in word["hits"])
    print(f"{call.__name__}: CELL_CONTEXT_PASS multiple worksheets, cached formula, blanks and selected coordinates",flush=True)
    verify(call,"search.xlsx","UnusedToken",0)
    verify(call,"search.xlsx","PhoneticToken",0)
    verify(call,"search.xlsx","3",1,["營收!C1"])
    if (root/"large.docx").is_file():
        verify(call,"large.docx","Alera large",1,["Document · Paragraph 1"])
    for name,error in [("blocked-dtd.docx","invalid_document"),("invalid.docx","invalid_document"),
                       ("oversize-xml.docx","resource_limit"), ("missing.docx","invalid_source"),(".hg/search.docx","untrusted_source"),
                       ("search-internet.docx","untrusted_source"),("sample.pdf","unsupported_format")]:
        data,_=call(name,"needle")
        assert data["result"] is None and data["error"]==error,(name,data)
        print(f"{call.__name__}: {name}: {error} PASS",flush=True)
    assert hashes=={p.name:hashlib.sha256(p.read_bytes()).hexdigest() for p in [root/"search.docx",root/"search.xlsx"]}

token=begin("search.docx","repeat")
assert token
cancel(token)
assert poll(token,None,0)==-1
token=begin("search.xlsx","搜尋")
assert token
time.sleep(2.1)
sweep()
assert poll(token,None,0)==-1
print("PASS: worker + Classic native search ABI; cancel, lease expiration, unchanged source hashes",flush=True)
