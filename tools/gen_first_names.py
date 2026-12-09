#!/usr/bin/env python3
"""Packs first names of other countries into data/names/first-CC.bin for Limoniter's name maker, in the same line
format as first.bin (see gen_names.py): the decade, F or M, the name, the number of babies given it that decade.

Usage: gen_first_names.py SOURCE_FOLDER OUT_FOLDER

SOURCE_FOLDER holds what was downloaded (nothing here fetches anything):
  fr/nat2021.csv            INSEE, Fichier des prenoms (https://www.insee.fr/fr/statistiques/2540004), Licence Ouverte 2.0
  ie/boys.csv, ie/girls.csv Central Statistics Office Ireland, tables VSA50 and VSA60 (CSV from
                            https://ws.cso.ie/public/api.restful/PxStat.Data.Cube_API.ReadDataset/VSA50/CSV/1.0/en), CC BY 4.0
  no/F.csv, no/M.csv        Statistics Norway, table 10467 (https://data.ssb.no/api/v0/en/table/10467), CC BY 4.0;
                            the girls' names (codes starting 1) and the boys' (2), one CSV each, in Latin-1
  gb/boys-N.xlsx, girls-N.xlsx   Office for National Statistics, "Baby names in England and Wales", the top 100 (the top 50 for
                            2019 and 2020) of the years 2019 to 2025 (Table_1), Open Government Licence v3.0
"""
import sys, os, re, zlib, csv, io, collections, glob

TOP_FIRST = 300


def deflate(data):
    c = zlib.compressobj(9, zlib.DEFLATED, -15)
    return c.compress(data) + c.flush()


def titled(name):
    """AMÉLIE-ROSE becomes Amélie-Rose; Mc and O' are cased as people write them."""
    out = []
    for part in name.strip().lower().split("-"):
        w = " ".join(p[:1].upper() + p[1:] for p in part.split(" "))
        if "'" in w:
            w = "'".join(p[:1].upper() + p[1:] for p in w.split("'"))
        if len(w) > 3 and w.startswith("Mc") and w[2].isalpha():
            w = "Mc" + w[2].upper() + w[3:]
        out.append(w)
    return "-".join(out)


def usable(name):
    """A name of letters (with accents), hyphens, apostrophes: no spaces, initials, numbers or dots."""
    return len(name) >= 2 and name.replace("'", "").replace("-", "").isalpha()


def write(out, code, totals):
    lines = []
    for (decade, sex) in sorted(totals):
        for name, count in totals[(decade, sex)].most_common(TOP_FIRST):
            lines.append("%d %s %s %d\n" % (decade, sex, name, count))
    text = "".join(lines)
    open(os.path.join(out, "first-%s.bin" % code), "wb").write(deflate(text.encode()))
    print(code, len(lines), "lines, raw", len(text))


def new():
    return collections.defaultdict(collections.Counter)


def france(src, out):
    totals = new()
    with open(os.path.join(src, "fr", "nat2021.csv"), encoding="utf-8") as f:
        for row in csv.DictReader(f, delimiter=";"):
            name = row["preusuel"]
            if name.startswith("_") or not row["annais"].isdigit():
                continue
            name = titled(name)
            if usable(name):
                totals[(int(row["annais"]) // 10 * 10, "M" if row["sexe"] == "1" else "F")][name] += int(row["nombre"])
    write(out, "fr", totals)


def ireland(src, out):
    totals = new()
    for file, sex in (("boys.csv", "M"), ("girls.csv", "F")):
        with open(os.path.join(src, "ie", file), encoding="utf-8-sig") as f:
            for row in csv.reader(f):
                # The count rows end in "Occurrences" (the others are ranks).
                if not row[1].endswith("Occurrences") or not row[7]:
                    continue
                name = titled(row[5])
                if usable(name):
                    totals[(int(row[3]) // 10 * 10, sex)][name] += int(row[7])
    write(out, "ie", totals)


def norway(src, out):
    totals = new()
    for sex in "FM":
        with open(os.path.join(src, "no", sex + ".csv"), encoding="latin-1") as f:
            rows = csv.reader(f)
            years = [int(h.split()[-1]) for h in next(rows)[1:]]
            for row in rows:
                name = titled(row[0])
                if not usable(name):
                    continue
                for year, cell in zip(years, row[1:]):
                    if cell.isdigit():  # "." and ".." stand for too few, or none
                        totals[(year // 10 * 10, sex)][name] += int(cell)
    write(out, "no", totals)


def britain(src, out):
    import openpyxl
    totals = new()
    for sex, prefix in (("F", "girls"), ("M", "boys")):
        # The files are numbered from the newest: 1 is 2025, 7 is 2019. The sheet for England and Wales as a whole
        # is called Table_1, Table 1 or 1, depending on the year.
        for n in range(1, 8):
            year = 2026 - n
            wb = openpyxl.load_workbook(os.path.join(src, "gb", "%s-%d.xlsx" % (prefix, n)), read_only=True)
            sheet = [name for name in wb.sheetnames if name in ("Table_1", "Table 1", "1")][0]
            for row in wb[sheet].iter_rows(values_only=True):
                if len(row) > 2 and isinstance(row[0], int) and isinstance(row[2], int):
                    name = titled(str(row[1]))
                    if usable(name):
                        totals[(year // 10 * 10, sex)][name] += row[2]
    write(out, "gb", totals)


if len(sys.argv) < 3:
    print(__doc__)
    sys.exit(1)
os.makedirs(sys.argv[2], exist_ok=True)
for step in (france, ireland, norway, britain):
    step(sys.argv[1], sys.argv[2])
