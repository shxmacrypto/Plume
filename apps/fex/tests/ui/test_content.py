import os, sys, time, zipfile
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from fex import *

# Search inside files: the `content:` syntax, and the "Search inside files" option of the filter button.
d = fixture("fixture-content")
with open(os.path.join(d, "Alpha", "rdv.txt"), "w", encoding="utf-8") as f:
    f.write("Rendez-vous à la Gare du Nord à midi.")
with open(os.path.join(d, "readme.md"), "w", encoding="utf-8") as f:
    f.write("Nothing about trains here.")


def zipped(name, parts):
    with zipfile.ZipFile(os.path.join(d, name), "w", zipfile.ZIP_DEFLATED) as z:
        for part, xml in parts.items():
            z.writestr(part, xml)


def pdf(name, words):
    """The smallest PDF that shows some words."""
    ink = b"BT /F1 24 Tf 72 700 Td (" + words + b") Tj ET"
    objects = [b"<</Type/Catalog/Pages 2 0 R>>", b"<</Type/Pages/Kids[3 0 R]/Count 1>>",
               b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Resources<</Font<</F1 5 0 R>>>>/Contents 4 0 R>>",
               b"<</Length %d>>stream\n" % len(ink) + ink + b"\nendstream", b"<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>"]
    out, places = b"%PDF-1.4\n", []
    for i, o in enumerate(objects):
        places.append(len(out))
        out += b"%d 0 obj\n" % (i + 1) + o + b"\nendobj\n"
    end = len(out)
    out += b"xref\n0 6\n0000000000 65535 f \n" + b"".join(b"%010d 00000 n \n" % at for at in places)
    with open(os.path.join(d, name), "wb") as f:
        f.write(out + b"trailer<</Size 6/Root 1 0 R>>\nstartxref\n%d\n%%%%EOF" % end)


# documents: the word is cut in two pieces in the first one, as Word does
zipped("letter.docx", {"word/document.xml": "<w:document><w:p><w:r><w:t>Our quota</w:t></w:r><w:r><w:t>tion for the caf&#233;</w:t></w:r></w:p></w:document>"})
zipped("sums.xlsx", {"xl/sharedStrings.xml": "<sst><si><t>Quotation 2026</t></si></sst>", "xl/worksheets/sheet1.xml": '<worksheet><c r="A1" t="s"><v>0</v></c><c r="B1"><v>7431.25</v></c></worksheet>'})
zipped("talk.pptx", {"ppt/slides/slide1.xml": "<p:sld><a:p><a:t>The quotation, explained</a:t></a:p></p:sld>"})
zipped("free.odt", {"content.xml": "<office:document-content><text:p>A quotation in LibreOffice</text:p></office:document-content>"})
pdf("scan.pdf", b"Quotation signed in Lille")
with open(os.path.join(d, "broken.pdf"), "wb") as f:
    f.write(b"%PDF-1.7 quotation")
with open(os.path.join(d, "broken.docx"), "wb") as f:
    f.write(b"PK\x03\x04 quotation")
x = Fex(d, port=47826, index=d)
check = Checks()


def search(text):
    if x.state()["edit"] != "Search":
        x.click("Search")
    x.edit(text)
    return x.wait(lambda s: s["load"] == "ready" and not s["stale"] and s["filter"] == text, what="results for " + text)


try:
    x.wait()
    x.wait(lambda s: s["index_ready"], timeout=15, what="index ready")
    s = search("content:gare")
    check("content: finds the file that contains the word, accents and case aside", s["visible"] == ["rdv.txt"], s["visible"])
    s = search("content:quotation")
    check("Word, Excel, PowerPoint, LibreOffice and PDF files are read, damaged ones are passed over", sorted(s["visible"]) == ["free.odt", "letter.docx", "scan.pdf", "sums.xlsx", "talk.pptx"], s["visible"])
    x.shot("content-documents")
    s = search('content:"signed in lille"')
    check("a phrase of a PDF", s["visible"] == ["scan.pdf"], s["visible"])
    s = search("content:7431")
    check("a number of a sheet", s["visible"] == ["sums.xlsx"], s["visible"])
    s = search("*.docx content:cafe")
    check("a word written with an accent, among the .docx only", s["visible"] == ["letter.docx"], s["visible"])
    # nothing keeps these files: they can be renamed and deleted at once
    os.rename(os.path.join(d, "scan.pdf"), os.path.join(d, "scan2.pdf"))
    os.remove(os.path.join(d, "scan2.pdf"))
    s = search("gare")
    check("without it, only names are searched", s["rows"] == 0, s["visible"])
    x.cmd("menu", choose="Search inside files (slower)")
    x.click("Filter")
    s = x.wait(lambda s: s["search_match"]["content"] and s["load"] == "ready" and not s["stale"], what="option on")
    check("the option searches the typed text inside files", s["visible"] == ["rdv.txt"], s["visible"])
    s = search("gare du nord")
    check("the whole text is one phrase", s["visible"] == ["rdv.txt"], s["visible"])
    x.shot("content-search")
    x.cmd("menu", choose="Search inside files (slower)")
    x.click("Filter")
    s = x.wait(lambda s: not s["search_match"]["content"] and s["load"] == "ready" and not s["stale"], what="option off")
    check("turned off, names again", s["rows"] == 0, s["visible"])
finally:
    x.close()
check.done()
