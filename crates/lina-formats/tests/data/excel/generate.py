"""Builds the Excel test fixture with openpyxl, and prints a workbook Lina wrote."""

import datetime
import os
import sys

import openpyxl

out = sys.argv[1]
os.makedirs(out, exist_ok=True)

book = openpyxl.Workbook()
sheet = book.active
sheet.title = "People"
sheet.append(["name", "age", "score", "member", "joined", "seen"])
sheet.append(["Ann", 34, 1.5, True, datetime.date(2020, 5, 17), datetime.datetime(2024, 3, 5, 10, 30, 15)])
sheet.append(["Bo", None, -2, False, None, None])
sheet.append([])
sheet.append(["Cy", 7, 1e20, None, datetime.date(1999, 12, 31), datetime.datetime(1900, 3, 1, 0, 0, 0)])

other = book.create_sheet("Offset")
other["C3"] = "code"
other["D3"] = "qty"
other["C4"] = "x-1"
other["D4"] = 3
other["C5"] = "x-2"
other["E5"] = "extra"

book.create_sheet("Blank")
book.save(os.path.join(out, "people.xlsx"))

if len(sys.argv) > 2:
    written = openpyxl.load_workbook(sys.argv[2])
    for ws in written.worksheets:
        print(ws.title, ws.dimensions)
        for row in ws.iter_rows(values_only=True):
            print(row)
