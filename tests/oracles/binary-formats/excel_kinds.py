"""Excel (formats.md 5.14) against workbooks built here from the Office Open
XML SpreadsheetML specification (ECMA-376) with zipfile and xml.etree:
shared and inline strings, numbers, booleans, errors, formulas, number
formats that make dates, times and elapsed times, both date systems, table
offsets and headers; and the workbooks Lina writes, unzipped and checked."""

import base64
import io
import re
import xml.etree.ElementTree as ET
import zipfile
from datetime import date, datetime, timedelta
from decimal import Decimal
from xml.sax.saxutils import escape, quoteattr

from harness import COUNT, F64, Err, Kind, Obj, R, T, diff, eq, expect_value, fraction, get, lina, props, read_expr, show

MIME = "application/xlsx"
MAIN = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
RELS = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
PKG = "http://schemas.openxmlformats.org/package/2006/relationships"
NS = {"m": MAIN, "r": RELS, "p": PKG}
TEXT = "abcXYZ019 _-.,\"'<>&\t\n\xe9€中\U0001F600"
CONTROL = "\x01\x08\x0b\x1f\r"

# Number formats: id -> (code or None for a built-in, what a number in it reads as).
BUILTIN = {14: "date", 15: "date", 16: "date", 17: "date", 22: "datetime", 18: "time", 19: "time", 20: "time", 21: "time",
           45: "time", 46: "elapsed", 47: "time", 0: "number", 1: "number", 2: "number", 4: "number", 49: "number"}
CUSTOM = [("yyyy-mm-dd", "date"), ("dd/mm/yyyy", "date"), ("yyyy-mm-dd hh:mm:ss", "datetime"), ("d-mmm-yy h:mm", "datetime"),
          ("hh:mm:ss", "time"), ("h:mm AM/PM", "time"), ("[h]:mm:ss", "elapsed"), ("[mm]:ss", "elapsed"), ("0.000", "number"),
          ("#,##0", "number"), ('"Total: "0', "number"), ("@", "number")]


def column(index):
    """The letters of a 0-based column."""
    name = ""
    index += 1
    while index:
        index, rest = divmod(index - 1, 26)
        name = chr(65 + rest) + name
    return name


def cell_ref(row, col):
    return f"{column(col)}{row + 1}"


def excel_escape(s):
    """`_xHHHH_` for characters XML cannot hold, `_x005F_` for an underscore that starts such text."""
    out = []
    for i, c in enumerate(s):
        if c == "_" and re.match(r"_x[0-9A-Fa-f]{4}_", s[i:]):
            out.append("_x005F_")
        elif (ord(c) < 0x20 and c not in "\t\n") or c in "￾￿" or c == "\r":
            out.append(f"_x{ord(c):04X}_")
        else:
            out.append(c)
    return "".join(out)


def excel_unescape(s):
    return re.sub(r"_x([0-9A-Fa-f]{4})_", lambda m: chr(int(m.group(1), 16)), s)


# Dates ------------------------------------------------------------------------------

BASE_1900 = date(1899, 12, 30)
BASE_1904 = date(1904, 1, 1)


def time_text(seconds, micros=0):
    return f"{seconds // 3600:02d}:{seconds // 60 % 60:02d}:{seconds % 60:02d}{fraction(f'{micros:06d}')}"


def gen_temporal(category, date1904):
    """(serial text, expected value) for a number in a date, time or elapsed format."""
    base = BASE_1904 if date1904 else BASE_1900
    low = 0 if date1904 else 61
    if category == "elapsed":
        seconds = R.choice([0, 59, 3600, R.randint(0, 400000)])
        h, rest = divmod(seconds, 3600)
        m, s = divmod(rest, 60)
        text = "PT" + (f"{h}H" if h else "") + (f"{m}M" if m else "") + (f"{s}S" if s or not (h or m) else "")
        return repr(seconds / 86400), T("Period", text)
    seconds = R.randrange(86400)
    if category == "time" and R.random() < 0.6:
        return repr(seconds / 86400), T("LocalTime", time_text(seconds))
    days = R.randint(low, 2958465 - (BASE_1904 - BASE_1900).days * date1904)
    day = base + timedelta(days=days)
    if category == "date" and R.random() < 0.6:
        return str(days), T("Date", day.isoformat())
    serial = days + seconds / 86400
    text = repr(serial)
    # The serial must stand for whole seconds, which a double does at these magnitudes.
    return text, T("LocalDateTime", f"{day.isoformat()}T{time_text(seconds)}")


# Building workbooks ---------------------------------------------------------------------


class Book:
    def __init__(self):
        self.date1904 = R.random() < 0.3
        self.strings = []
        self.formats = [0]  # cellXfs: numFmtId per style index
        self.custom = {}  # numFmtId -> code
        self.sheets = []  # (name, xml)

    def style(self, category):
        if R.random() < 0.5:
            ids = [i for i, c in BUILTIN.items() if c == category]
            if ids:
                fmt = R.choice(ids)
                self.formats.append(fmt)
                return len(self.formats) - 1
        code = R.choice([c for c, cat in CUSTOM if cat == category])
        fmt = next((i for i, c in self.custom.items() if c == code), None)
        if fmt is None:
            fmt = 164 + len(self.custom)
            self.custom[fmt] = code
        self.formats.append(fmt)
        return len(self.formats) - 1

    def shared(self, s):
        self.strings.append(s)
        return len(self.strings) - 1

    def zip(self):
        order = list(range(len(self.sheets)))
        R.shuffle(order)  # part names need not follow the workbook's order
        rid = {i: f"rId{10 + order[i]}" for i in range(len(self.sheets))}
        files = {}
        files["[Content_Types].xml"] = (
            '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n'
            '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
            '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
            '<Default Extension="xml" ContentType="application/xml"/>'
            '<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>'
            + "".join(f'<Override PartName="/xl/worksheets/s{order[i]}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>'
                      for i in range(len(self.sheets)))
            + '<Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>'
            '<Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/>'
            "</Types>")
        files["_rels/.rels"] = (f'<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="{PKG}">'
                                f'<Relationship Id="rId1" Type="{RELS}/officeDocument" Target="xl/workbook.xml"/></Relationships>')
        files["xl/workbook.xml"] = (
            f'<?xml version="1.0" encoding="UTF-8"?><workbook xmlns="{MAIN}" xmlns:r="{RELS}">'
            + ('<workbookPr date1904="1"/>' if self.date1904 else '<workbookPr/>' if R.random() < 0.5 else "")
            + "<sheets>" + "".join(f'<sheet name={quoteattr(name)} sheetId="{i + 1}" r:id="{rid[i]}"/>' for i, (name, _) in enumerate(self.sheets))
            + "</sheets></workbook>")
        files["xl/_rels/workbook.xml.rels"] = (
            f'<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="{PKG}">'
            + "".join(f'<Relationship Id="{rid[i]}" Type="{RELS}/worksheet" Target="{R.choice(["", "/xl/"])}worksheets/s{order[i]}.xml"/>'
                      .replace('Target="/xl/', 'Target="/xl/') for i in range(len(self.sheets)))
            + f'<Relationship Id="rId2" Type="{RELS}/styles" Target="styles.xml"/>'
            + f'<Relationship Id="rId3" Type="{RELS}/sharedStrings" Target="sharedStrings.xml"/></Relationships>')
        for i, (_, xml) in enumerate(self.sheets):
            files[f"xl/worksheets/s{order[i]}.xml"] = xml
        files["xl/styles.xml"] = (
            f'<?xml version="1.0" encoding="UTF-8"?><styleSheet xmlns="{MAIN}">'
            + (f'<numFmts count="{len(self.custom)}">' + "".join(f'<numFmt numFmtId="{i}" formatCode={quoteattr(c)}/>' for i, c in self.custom.items()) + "</numFmts>" if self.custom else "")
            + '<fonts count="1"><font/></fonts><fills count="1"><fill/></fills><borders count="1"><border/></borders>'
            + '<cellStyleXfs count="1"><xf numFmtId="0"/></cellStyleXfs>'
            + f'<cellXfs count="{len(self.formats)}">' + "".join(f'<xf numFmtId="{f}" xfId="0"' + (' applyNumberFormat="1"' if f else "") + "/>" for f in self.formats)
            + "</cellXfs></styleSheet>")
        files["xl/sharedStrings.xml"] = (
            f'<?xml version="1.0" encoding="UTF-8"?><sst xmlns="{MAIN}" count="{len(self.strings)}" uniqueCount="{len(self.strings)}">'
            + "".join(shared_item(s) for s in self.strings) + "</sst>")
        out = io.BytesIO()
        names = list(files)
        R.shuffle(names)  # entry order in the archive does not matter
        with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
            for name in names:
                z.writestr(name, files[name])
        return out.getvalue()


def text_xml(s):
    escaped = escape(excel_escape(s))
    space = ' xml:space="preserve"' if s != s.strip() or "\n" in s else ""
    return f"<t{space}>{escaped}</t>"


def shared_item(s):
    if len(s) > 1 and R.random() < 0.3:
        cut = R.randint(1, len(s) - 1)
        if not re.search(r"_x[0-9A-Fa-f]{0,4}$", excel_escape(s[:cut])):
            return f"<si><r><t>{''}</t></r><r><rPr><b/></rPr>{text_xml(s[:cut])}</r><r>{text_xml(s[cut:])}</r></si>"
    return f"<si>{text_xml(s)}</si>"


def gen_text():
    s = "".join(R.choice(TEXT) for _ in range(R.randint(1, 6)))
    if R.random() < 0.15:
        s += R.choice(CONTROL)
    if R.random() < 0.1:
        s += "_x0041_"  # text that looks like an escape is written with _x005F_
    return s


def gen_cell(book):
    """(cell XML attributes and body, expected value); body None for an empty cell."""
    roll = R.random()
    if roll < 0.3:
        s = gen_text()
        if R.random() < 0.7:
            return ' t="s"', f"<v>{book.shared(s)}</v>", s
        return ' t="inlineStr"', f"<is>{text_xml(s)}</is>", s
    if roll < 0.55:
        value = R.choice([str(R.randint(-10 ** 6, 10 ** 6)), repr(round(R.uniform(-1e4, 1e4), R.randint(1, 6))), "0", "1E-3", "-2.5E+20"])
        style = book.style("number") if R.random() < 0.3 else 0
        t = ' t="n"' if R.random() < 0.3 else ""
        return t + (f' s="{style}"' if style else ""), f"<v>{value}</v>", F64(float(value))
    if roll < 0.65:
        b = R.random() < 0.5
        return ' t="b"', f"<v>{int(b)}</v>", b
    if roll < 0.7:
        e = R.choice(["#DIV/0!", "#N/A", "#VALUE!", "#REF!"])
        return ' t="e"', f"<v>{e}</v>", e
    if roll < 0.78:
        if R.random() < 0.5:
            s = gen_text()
            return ' t="str"', f"<f>CONCAT(\"a\",\"b\")</f><v>{escape(excel_escape(s))}</v>", s
        return "", f"<f>1+2</f><v>3</v>", F64(3.0)
    category = R.choice(["date", "datetime", "time", "elapsed"])
    serial, value = gen_temporal(category, book.date1904)
    return f' s="{book.style(category)}"', f"<v>{serial}</v>", value


def gen_sheet(book, name, options, allow_offset):
    """A sheet's XML and the rows Lina must read from it with `options`."""
    header = options.get("header", True)
    ignore_empty = options.get("ignoreEmptyLine", True)
    top, left = R.randint(0, 3), R.randint(0, 3)
    width = R.randint(1, 5)
    rows = R.randint(0, 5)
    grid = {}  # (row, col) -> (attrs, body, value)
    if header:
        for c in range(width):
            if R.random() < 0.85 or c == 0:
                title = f"h{c}{R.choice(['', ' x', '_y', '€'])}"
                grid[(top, left + c)] = (' t="inlineStr"', f"<is>{text_xml(title)}</is>", title)
        # The header's last cell bounds the table.
        grid.setdefault((top, left + width - 1), (' t="inlineStr"', "<is><t>last</t></is>", "last"))
    for r in range(rows):
        row = top + (1 if header else 0) + r
        if R.random() < 0.2:
            continue  # an empty row
        for c in range(width):
            if R.random() < 0.7:
                grid[(row, left + c)] = gen_cell(book)
    if not header:
        # The table's first row and first column, without an offset, are those that hold a value.
        pass
    offset = None
    if grid and allow_offset and R.random() < 0.5:
        min_row = min(r for r, _ in grid)
        min_col = min(c for _, c in grid)
        offset = (R.randint(max(0, min_row - 1), min_row), R.randint(max(0, min_col - 1), min_col))
        options["tableOffset"] = cell_ref(*offset)
    # Cells above or left of an offset are noise the reader skips.
    noise = {}
    if offset:
        if offset[0] > 0 and R.random() < 0.5:
            noise[(offset[0] - 1, offset[1])] = (' t="inlineStr"', "<is><t>noise</t></is>", "noise")
        if offset[1] > 0 and R.random() < 0.5:
            noise[(offset[0], offset[1] - 1)] = (' t="inlineStr"', "<is><t>left</t></is>", "left")
    cells = {**grid, **noise}
    xml = sheet_xml(cells)
    return xml, expected_rows(grid, header, ignore_empty, offset)


def sheet_xml(cells):
    out = [f'<?xml version="1.0" encoding="UTF-8"?><worksheet xmlns="{MAIN}">']
    if cells and R.random() < 0.5:
        rows = [r for r, _ in cells]
        cols = [c for _, c in cells]
        out.append(f'<dimension ref="{cell_ref(min(rows), min(cols))}:{cell_ref(max(rows), max(cols))}"/>')
    out.append("<sheetData>")
    by_row = {}
    for (r, c), cell in sorted(cells.items()):
        by_row.setdefault(r, []).append((c, cell))
    for r, items in sorted(by_row.items()):
        out.append(f'<row r="{r + 1}">')
        previous = None
        for c, (attrs, body, _) in items:
            # A cell may leave out its reference when it follows the previous one.
            ref = "" if previous is not None and c == previous + 1 and R.random() < 0.3 else f' r="{cell_ref(r, c)}"'
            out.append(f"<c{ref}{attrs}>{body}</c>")
            previous = c
        out.append("</row>")
        if R.random() < 0.1:
            out.append(f'<row r="{r + 2}" spans="1:3"/>' if (r + 1, 0) not in cells and not any(k[0] == r + 1 for k in cells) else "")
    out.append("</sheetData></worksheet>")
    return "".join(out)


def expected_rows(grid, header, ignore_empty, offset):
    if not grid:
        return []
    top = offset[0] if offset else min(r for r, _ in grid)
    left = offset[1] if offset else min(c for _, c in grid)
    cells = {(r, c): v for (r, c), (_, _, v) in grid.items() if r >= top and c >= left}
    if not cells:
        return []
    last_row = max(r for r, _ in cells)
    last_col = max(c for _, c in cells)
    if header:
        names = [cells[(top, c)] if (top, c) in cells else column(c) for c in range(left, last_col + 1)]
        first = top + 1
    else:
        names = [column(c) for c in range(left, last_col + 1)]
        first = top
    rows = []
    for r in range(first, last_row + 1):
        values = [cells.get((r, c)) for c in range(left, last_col + 1)]
        if all(v is None for v in values) and ignore_empty:
            continue
        rows.append(Obj(zip(names, values)))  # every row has every column of the table
    return rows


# Reading what Lina writes ------------------------------------------------------------------------


def parse_ref(ref):
    m = re.fullmatch(r"([A-Z]+)(\d+)", ref)
    col = 0
    for ch in m.group(1):
        col = col * 26 + ord(ch) - 64
    return int(m.group(2)) - 1, col - 1


def classify(code):
    """What a number in a format code reads as, by the ECMA-376 rules: elapsed
    time with [h], [m] or [s], else date and time parts outside quotes."""
    bare = re.sub(r'"[^"]*"|\\.|\[\$[^\]]*\]', "", code).lower()
    if re.search(r"\[(h+|m+|s+)\]", bare):
        return "elapsed"
    has_date = bool(re.search(r"[yd]", bare)) or bool(re.search(r"(^|[^h:])m{3,}", bare))
    has_time = bool(re.search(r"[hs]", bare))
    if has_date and has_time:
        return "datetime"
    if has_date:
        return "date"
    if has_time:
        return "time"
    return "number"


def read_workbook(data):
    """{sheet name: {(row, col): (kind, value, format code)}} of a workbook Lina wrote."""
    z = zipfile.ZipFile(io.BytesIO(data))
    rels = ET.fromstring(z.read("xl/_rels/workbook.xml.rels"))
    targets = {r.get("Id"): r.get("Target") for r in rels.findall("p:Relationship", NS)}
    wb = ET.fromstring(z.read("xl/workbook.xml"))
    pr = wb.find("m:workbookPr", NS)
    if pr is not None and pr.get("date1904") in ("1", "true"):
        raise ValueError("the writer uses the 1904 date system")
    strings = []
    if "xl/sharedStrings.xml" in z.namelist():
        for si in ET.fromstring(z.read("xl/sharedStrings.xml")).findall("m:si", NS):
            strings.append(excel_unescape("".join(t.text or "" for t in si.iter(f"{{{MAIN}}}t"))))
    formats = {}
    xfs = []
    if "xl/styles.xml" in z.namelist():
        styles = ET.fromstring(z.read("xl/styles.xml"))
        for f in styles.iterfind("m:numFmts/m:numFmt", NS):
            formats[int(f.get("numFmtId"))] = f.get("formatCode")
        xfs = [int(x.get("numFmtId", "0")) for x in styles.iterfind("m:cellXfs/m:xf", NS)]
    book = {}
    for sheet in wb.iterfind("m:sheets/m:sheet", NS):
        target = targets[sheet.get(f"{{{RELS}}}id")]
        path = target.lstrip("/") if target.startswith("/") else "xl/" + target
        cells = {}
        for c in ET.fromstring(z.read(path)).iter(f"{{{MAIN}}}c"):
            ref = parse_ref(c.get("r"))
            t = c.get("t", "n")
            v = c.find("m:v", NS)
            style = int(c.get("s", "0"))
            fmt_id = xfs[style] if style < len(xfs) else 0
            code = formats.get(fmt_id, str(fmt_id))
            if t == "s":
                cells[ref] = ("string", strings[int(v.text)], code)
            elif t == "inlineStr":
                cells[ref] = ("string", excel_unescape("".join(x.text or "" for x in c.iter(f"{{{MAIN}}}t"))), code)
            elif t == "b":
                cells[ref] = ("bool", v.text == "1", code)
            elif t == "n":
                cells[ref] = ("number", v.text, code)
            else:
                cells[ref] = (t, v.text if v is not None else None, code)
        book[sheet.get("name")] = cells
    return book


def serial_of(value):
    """The serial number and format category of a temporal written to a cell."""
    if value.kind == "Date":
        d = date.fromisoformat(value.text)
        return Decimal((d - BASE_1900).days), "date"
    if value.kind == "LocalTime":
        t = datetime.strptime(value.text.split(".")[0], "%H:%M:%S")
        micros = int((value.text.split(".") + [""])[1].ljust(6, "0") or 0)
        return (Decimal(t.hour * 3600 + t.minute * 60 + t.second) + Decimal(micros) / 10 ** 6) / 86400, "time"
    d, t = value.text.split("T")
    serial_day, seconds = serial_of(T("Date", d))[0], serial_of(T("LocalTime", t))[0]
    return serial_day + seconds, "datetime"


def check_sheet(name, rows, cells, header):
    """Whether the cells of a written sheet hold `rows` by 5.14.3; '' or what is wrong."""
    columns = []
    for row in rows:
        for k, _ in row:
            if k not in columns:
                columns.append(k)
    want = {}
    r0 = 0
    if header and rows:
        for c, k in enumerate(columns):
            want[(0, c)] = ("string", k)
        r0 = 1
    for i, row in enumerate(rows):
        for k, v in row:
            if v is not None:
                want[(r0 + i, columns.index(k))] = v
    for ref in cells:
        if ref not in want:
            return f"sheet {name!r}: an unexpected cell {cell_ref(*ref)} = {cells[ref]}"
    for ref, v in want.items():
        got = cells.get(ref)
        where = f"sheet {name!r} cell {cell_ref(*ref)}"
        if got is None:
            return f"{where}: missing, expected {show(v)}"
        kind, value, code = got
        if isinstance(v, tuple):
            if (kind, value) != v:
                return f"{where}: {got}, expected the header {v[1]!r}"
        elif isinstance(v, str):
            if (kind, value) != ("string", v):
                return f"{where}: {got}, expected the string {v!r}"
        elif isinstance(v, bool):
            if (kind, value) != ("bool", v):
                return f"{where}: {got}, expected {v}"
        elif isinstance(v, T):
            if v.kind == "Date" and v.text < "1900-03-01" or v.kind == "LocalDateTime" and v.text < "1900-03-01":
                if (kind, value) != ("string", v.text):
                    return f"{where}: {got}, expected the text {v.text} (dates before 1900-03-01, 5.14.3)"
                continue
            serial, category = serial_of(v)
            want_code = {"date": "yyyy-mm-dd", "datetime": "yyyy-mm-dd hh:mm:ss", "time": "hh:mm:ss"}[category]
            if kind != "number" or code.replace("\\", "") != want_code:  # `\-` is a literal `-`
                return f"{where}: {got}, expected a number formatted {want_code!r} for {v!r}"
            if float(value) != float(serial):
                return f"{where}: the serial {value}, expected {serial} for {v!r}"
        else:
            if kind != "number" or code != "0" or float(value) != float(v):
                return f"{where}: {got}, expected the number {v} in the General format"
    return ""


# Kinds --------------------------------------------------------------------------------------------

SHEET_NAME = "abcXYZ019 _-.()€中"


def excel_kinds():
    read = Kind("excel-read")
    for _ in range(COUNT):
        book = Book()
        options = {}
        if R.random() < 0.3:
            options["header"] = False
        if R.random() < 0.3:
            options["ignoreEmptyLine"] = False
        names, expected = [], Obj()
        count = R.randint(1, 3)
        for i in range(count):
            name = "".join(R.choice(SHEET_NAME) for _ in range(R.randint(1, 8))).strip("'") or f"S{i}"
            if name.lower() in (n.lower() for n in names):
                continue
            names.append(name)
            # `tableOffset` applies to every sheet; offsets are tried with one sheet.
            xml, rows = gen_sheet(book, name, options, allow_offset=count == 1)
            book.sheets.append((name, xml))
            expected.append((name, rows))
        data = book.zip()
        read.add(read_expr(data, MIME, options), expect_value(f"read of a workbook ({'1904' if book.date1904 else '1900'}, {options}) with {show(book.sheets, 400)}", expected))
    read.run()
    write_kinds()


def gen_write_value():
    roll = R.random()
    if roll < 0.3:
        return gen_text()
    if roll < 0.5:
        return R.choice([R.randint(-10 ** 9, 10 ** 9), Decimal(repr(round(R.uniform(-1e5, 1e5), R.randint(0, 5)))), Decimal("1E+20"), Decimal("0.1")])
    if roll < 0.6:
        return R.random() < 0.5
    if roll < 0.7:
        return None
    if roll < 0.8:
        d = date(1900, 1, 1) + timedelta(days=R.randint(0, 2_900_000))
        return T("Date", d.isoformat())
    if roll < 0.9:
        d = date(1900, 3, 1) + timedelta(days=R.randint(0, 100_000))
        return T("LocalDateTime", f"{d.isoformat()}T{time_text(R.randrange(86400), R.choice([0, 0, R.randrange(1000) * 1000]))}")
    return T("LocalTime", time_text(R.randrange(86400), R.choice([0, R.randrange(1000) * 1000])))


def write_kinds():
    write = Kind("excel-write")
    for _ in range(COUNT):
        sheets = Obj()
        for i in range(R.randint(1, 3)):
            name = "".join(R.choice(SHEET_NAME) for _ in range(R.randint(1, 10))).strip("'") or f"S{i}"
            if name.lower() in (n.lower() for n, _ in sheets):
                continue
            keys = [f"k{j}{R.choice(['', '_', ' x'])}" for j in range(R.randint(1, 5))]
            rows = []
            for _ in range(R.randint(0, 4)):
                row = Obj((k, gen_write_value()) for k in keys if R.random() < 0.8)
                R.shuffle(row)
                rows.append(row)
            sheets.append((name, rows))
        header = R.random() < 0.7
        value = sheets
        if len(sheets) == 1 and R.random() < 0.3:
            value = sheets[0][1]  # an array of rows is the sheet Sheet1
            sheets = Obj([("Sheet1", value)])
        call = f'write({lina(value)}, "{MIME}", {props({"header": header})})'
        expr = f"{{data: Binaries::toBase64({call}), same: {call} == {call}}}"

        def check(ok, got, sheets=sheets, header=header, value=value):
            what = f"write({show(value)}, header={header})"
            if not ok:
                return False, f"{what} failed: {got}"
            if get(got, "same") is not True:
                return False, f"{what} gave different bytes the second time (5.14.3)"
            try:
                book = read_workbook(base64.b64decode(get(got, "data")))
            except Exception as error:
                return False, f"{what} gave a workbook that does not read: {error!r}"
            if list(book) != [n for n, _ in sheets]:
                return False, f"{what} has the sheets {list(book)}, expected {[n for n, _ in sheets]}"
            for name, rows in sheets:
                problem = check_sheet(name, rows, book[name], header)
                if problem:
                    return False, f"{what}: {problem}"
            return True, ""

        write.add(expr, check)
    write.run()

    reject = Kind("excel-write-reject")
    for value in (Obj([("bad[name", [Obj([("a", 1)])])]), Obj([("x" * 32, [])]), Obj([("'q", [])]), Obj([("A", []), ("a", [])]),
                  [Obj([("a", 1), ("a", 2)])], [Obj([("a", [1])])], [Obj([("a", Obj())])], [Obj([("a", 9007199254740993)])],
                  [Obj([("a", Decimal("0.12345678901234567"))])], [Obj([("a", T("DateTime", "2020-01-01T00:00:00Z"))])],
                  [Obj([("a", T("Time", "10:00:00+01:00"))])], Obj([("", [])]), Obj([("a\u0001", [])])):
        reject.add(f'write({lina(value)}, "{MIME}")', expect_value(f"write({show(value)}) as Excel", Err("")))
    reject.run()

    # What Lina writes, Lina reads back unchanged: text with escapes, numbers and dates (5.14.3).
    back = Kind("excel-write-read")
    for _ in range(COUNT):
        rows = [Obj((f"c{j}", gen_write_value()) for j in range(R.randint(1, 4))) for _ in range(R.randint(1, 4))]
        columns = list(dict.fromkeys(k for row in rows for k, _ in row))
        want = []
        for row in rows:
            values = dict(row)
            want.append(Obj((k, read_back(values.get(k))) for k in columns))
        want = [w for w in want if any(v is not None for _, v in w)]
        expr = f'read(write({lina(rows)}, "{MIME}"), "{MIME}")'
        back.add(expr, expect_value(f"read(write({show(rows)}))", Obj([("Sheet1", want)])))
    back.run()


def read_back(v):
    if isinstance(v, T) and v.kind in ("Date", "LocalDateTime") and v.text < "1900-03-01":
        return v.text
    if isinstance(v, int) and not isinstance(v, bool):
        return v
    if isinstance(v, Decimal):
        return F64(float(v))
    return v
