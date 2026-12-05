#!/usr/bin/env python3
"""Packs surnames (US Census Bureau) and, if given, first names (US Social Security Administration) into
data/names/*.bin for Limoniter's name maker.

Usage: gen_names.py CENSUS_NAMES_ZIP OUT_FOLDER [SSA_NAMES_ZIP]

CENSUS_NAMES_ZIP is https://www2.census.gov/topics/genealogy/2010surnames/names.zip (Names_2010Census.csv in it).
SSA_NAMES_ZIP is https://www.ssa.gov/oact/babynames/names.zip (yobYYYY.txt files of "Name,Sex,Count"). The SSA's site
refuses automated downloads; the same data (1880-2017, CC0) is in the R package babynames on CRAN: load
data/babynames.rda in R, write each year's rows as yobYYYY.txt ("Name,Sex,Count") into a zip, and give that.
Both are works of the US government and in the public domain; nothing here fetches anything. Both files are
raw-deflated (miniz_oxide's decompress_to_vec reads them), and are UTF-8 text:

surnames.bin: one surname a line, most common first: name, a space, the number of people with it in 2010.
first.bin:    one line a name: the decade (1880 ... 2020), a space, F or M, a space, the name, a space, the number of
              babies given it in that decade (years added together). The most given TOP_FIRST for each decade and sex.
              If no SSA file is given first.bin is left empty, and the name maker says first names aren't packed.
"""
import sys, zlib, os, zipfile, csv, io, collections

TOP_SURNAMES = 5000
TOP_FIRST = 300


def deflate(data):
    c = zlib.compressobj(9, zlib.DEFLATED, -15)
    return c.compress(data) + c.flush()


def titled(name):
    """The Census writes SMITH; 'Smith', and 'McDonald' and 'O'Brien' where that's plainly what's meant."""
    out = []
    for part in name.lower().split("-"):
        w = part.capitalize()
        if len(w) > 3 and w.startswith("Mc") and w[2].isalpha():
            w = "Mc" + w[2].upper() + w[3:]
        if "'" in w:
            w = "'".join(p.capitalize() for p in w.split("'"))
        out.append(w)
    return "-".join(out)


def surnames(zip_path, out):
    z = zipfile.ZipFile(zip_path)
    member = [n for n in z.namelist() if n.lower().endswith(".csv")][0]
    rows = []
    for row in csv.DictReader(io.TextIOWrapper(z.open(member), encoding="utf-8")):
        try:
            count = int(row["count"])
        except ValueError:
            continue  # the Census hides small counts as (S)
        name = row["name"]
        if name.replace("'", "").replace("-", "").isalpha() and name.isascii() and len(name) >= 2:
            rows.append((count, titled(name)))
    rows.sort(key=lambda r: (-r[0], r[1]))
    rows = rows[:TOP_SURNAMES]
    text = "".join("%s %d\n" % (name, count) for count, name in rows)
    open(os.path.join(out, "surnames.bin"), "wb").write(deflate(text.encode()))
    print("surnames", len(rows), "raw", len(text))


def first_names(zip_path, out):
    z = zipfile.ZipFile(zip_path)
    totals = collections.defaultdict(collections.Counter)  # (decade, sex) -> name -> babies
    for member in z.namelist():
        base = os.path.basename(member)
        if not (base.startswith("yob") and base.endswith(".txt")):
            continue
        decade = int(base[3:7]) // 10 * 10
        for line in io.TextIOWrapper(z.open(member), encoding="utf-8"):
            name, sex, count = line.strip().split(",")
            totals[(decade, sex)][name] += int(count)
    lines = []
    for (decade, sex) in sorted(totals):
        for name, count in totals[(decade, sex)].most_common(TOP_FIRST):
            lines.append("%d %s %s %d\n" % (decade, sex, name, count))
    text = "".join(lines)
    open(os.path.join(out, "first.bin"), "wb").write(deflate(text.encode()))
    print("first names", len(lines), "raw", len(text))


def main():
    if len(sys.argv) < 3:
        print(__doc__)
        sys.exit(1)
    census, out = sys.argv[1], sys.argv[2]
    os.makedirs(out, exist_ok=True)
    surnames(census, out)
    if len(sys.argv) > 3:
        first_names(sys.argv[3], out)
    elif not os.path.exists(os.path.join(out, "first.bin")):
        open(os.path.join(out, "first.bin"), "wb").close()
        print("no SSA file given: first.bin left empty")


main()
