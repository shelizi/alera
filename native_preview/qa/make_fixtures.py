"""Create only synthetic Office documents in this crate's ignored target tree."""
from pathlib import Path
from zipfile import ZipFile, ZIP_DEFLATED
import os
import shutil

root = Path(__file__).resolve().parents[1] / "target" / "native-preview-smoke"
root.mkdir(parents=True, exist_ok=True)

def write_zip(name, files):
    with ZipFile(root / name, "w", ZIP_DEFLATED) as z:
        for path, data in files.items():
            z.writestr(path, data)

types = 'http://schemas.openxmlformats.org/package/2006/content-types'
rels = 'http://schemas.openxmlformats.org/package/2006/relationships'
office = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships'
word = 'http://schemas.openxmlformats.org/wordprocessingml/2006/main'
sheet = 'http://schemas.openxmlformats.org/spreadsheetml/2006/main'

def content_types(overrides):
    return ('<Types xmlns="' + types + '"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
            '<Default Extension="xml" ContentType="application/xml"/>' +
            ''.join('<Override PartName="/' + p + '" ContentType="' + t + '"/>' for p,t in overrides) + '</Types>')

def relation(target, kind):
    return '<Relationships xmlns="' + rels + '"><Relationship Id="rId1" Type="' + office + '/' + kind + '" Target="' + target + '"/></Relationships>'

write_zip("sample.docx", {
    "[Content_Types].xml": content_types([("word/document.xml", "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml")]),
    "_rels/.rels": relation("word/document.xml", "officeDocument"),
    "word/document.xml": '<w:document xmlns:w="' + word + '"><w:body><w:p><w:r><w:t>Alera native preview fixture</w:t></w:r></w:p><w:sectPr/></w:body></w:document>',
})
write_zip("sample.xlsx", {
    "[Content_Types].xml": content_types([
        ("xl/workbook.xml", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"),
        ("xl/worksheets/sheet1.xml", "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"),
        ("xl/worksheets/sheet2.xml", "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"),
    ]),
    "_rels/.rels": relation("xl/workbook.xml", "officeDocument"),
    "xl/workbook.xml": '<workbook xmlns="' + sheet + '" xmlns:r="' + office + '"><sheets><sheet name="Preview" sheetId="1" r:id="rId1"/><sheet name="O&apos;Brien 2026" sheetId="2" state="hidden" r:id="rId2"/></sheets></workbook>',
    "xl/_rels/workbook.xml.rels": '<Relationships xmlns="' + rels + '"><Relationship Id="rId1" Type="' + office + '/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="' + office + '/worksheet" Target="worksheets/sheet2.xml"/></Relationships>',
    "xl/worksheets/sheet1.xml": '<worksheet xmlns="' + sheet + '"><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Alera</t></is></c><c r="B1"><v>123</v></c></row></sheetData></worksheet>',
    "xl/worksheets/sheet2.xml": '<worksheet xmlns="' + sheet + '"><sheetData><row r="8"><c r="C8" t="inlineStr"><is><t>Neighbor</t></is></c><c r="D8"><v>123</v></c></row></sheetData></worksheet>',
})
(root / "sample.alera-no-preview-20261206").write_text("Unknown file type", encoding="utf-8")
if os.name == "nt":
    shutil.copyfile(root / "sample.docx", root / "internet.docx")
    # Add a mark only to this synthetic test fixture. Never modify real files.
    Path(str(root / "internet.docx") + ":Zone.Identifier").write_text("[ZoneTransfer]\nZoneId=3\n", encoding="ascii")
# Protected directories must remain unavailable even when Office skips the
# text reader. This is only a synthetic fixture below the ignored target.
(root / ".hg").mkdir(exist_ok=True)
shutil.copyfile(root / "sample.docx", root / ".hg" / "protected.docx")
# The large fixture is opt-in: normal smoke tests stay small and fast.
if "--large" in __import__("sys").argv:
    import random
    import struct
    import zlib

    def png_chunk(kind, data):
        return (struct.pack(">I", len(data)) + kind + data +
                struct.pack(">I", zlib.crc32(kind + data) & 0xffffffff))

    # 3500 x 3500 RGB image, deliberately hard to compress, about 35 MiB.
    # It is generated noise, never copied from a user's document.
    width = height = 3500
    rng = random.Random(20261207)
    compressor = zlib.compressobj(level=1)
    pieces = [compressor.compress(b"\x00" + rng.randbytes(width * 3))
              for _ in range(height)]
    pieces.append(compressor.flush())
    png = (b"\x89PNG\r\n\x1a\n" +
           png_chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)) +
           png_chunk(b"IDAT", b"".join(pieces)) + png_chunk(b"IEND", b""))
    wp = "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"
    draw = "http://schemas.openxmlformats.org/drawingml/2006/main"
    pic = "http://schemas.openxmlformats.org/drawingml/2006/picture"
    xml = f"""<w:document xmlns:w="{word}" xmlns:r="{office}" xmlns:wp="{wp}" xmlns:a="{draw}" xmlns:pic="{pic}">
    <w:body><w:p><w:r><w:t>Alera large native preview fixture</w:t></w:r></w:p>
    <w:p><w:r><w:drawing><wp:inline distT="0" distB="0" distL="0" distR="0">
    <wp:extent cx="3657600" cy="3657600"/><wp:docPr id="1" name="Synthetic image"/>
    <a:graphic><a:graphicData uri="{pic}"><pic:pic><pic:nvPicPr>
    <pic:cNvPr id="0" name="noise.png"/><pic:cNvPicPr/></pic:nvPicPr>
    <pic:blipFill><a:blip r:embed="rId1"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill>
    <pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="3657600" cy="3657600"/></a:xfrm>
    <a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic>
    </wp:inline></w:drawing></w:r></w:p><w:sectPr/></w:body></w:document>"""
    write_zip("large.docx", {
        "[Content_Types].xml": content_types([
            ("word/document.xml", "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"),
        ]).replace("</Types>", '<Default Extension="png" ContentType="image/png"/></Types>'),
        "_rels/.rels": relation("word/document.xml", "officeDocument"),
        "word/_rels/document.xml.rels": relation("media/noise.png", "image"),
        "word/document.xml": xml,
        "word/media/noise.png": png,
    })
    length = (root / "large.docx").stat().st_size
    assert length > 32 * 1024 * 1024, length
    print(f"large.docx: {length} bytes")
print(root)
