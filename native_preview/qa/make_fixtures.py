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
    ]),
    "_rels/.rels": relation("xl/workbook.xml", "officeDocument"),
    "xl/workbook.xml": '<workbook xmlns="' + sheet + '" xmlns:r="' + office + '"><sheets><sheet name="Preview" sheetId="1" r:id="rId1"/></sheets></workbook>',
    "xl/_rels/workbook.xml.rels": relation("worksheets/sheet1.xml", "worksheet"),
    "xl/worksheets/sheet1.xml": '<worksheet xmlns="' + sheet + '"><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Alera</t></is></c><c r="B1"><v>123</v></c></row></sheetData></worksheet>',
})
(root / "sample.alera-no-preview-20261206").write_text("Unknown file type", encoding="utf-8")
if os.name == "nt":
    shutil.copyfile(root / "sample.docx", root / "internet.docx")
    # Add a mark only to this synthetic test fixture. Never modify real files.
    Path(str(root / "internet.docx") + ":Zone.Identifier").write_text("[ZoneTransfer]\nZoneId=3\n", encoding="ascii")
print(root)
