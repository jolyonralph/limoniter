"""Checks Limoniter's languages (lang/, see its README.md) and puts them on the site, where Limoniter fetches them.

    python3 web/tools/make-lang.py check             checks every file
    python3 web/tools/make-lang.py make SITE/lang    checks them, and writes them there with languages.json
    python3 web/tools/make-lang.py missing FOLDER    the catalogue's English each language hasn't got, in FOLDER/CODE.txt

languages.json is what src/lang_files.rs reads: each language's code, name and file's SHA-256.
"""
import hashlib
import json
import re
import sys
from pathlib import Path

LANG = Path(__file__).resolve().parents[2] / "lang"


def languages():
    lines = (LANG / "languages.txt").read_text(encoding="utf-8").splitlines()
    return [tuple(line.split("\t", 1)) for line in lines if line.strip()]


def placeholders(text):
    """What's in braces, as written; {{ and }} are only braces."""
    return re.findall(r"\{[^{}]*\}", text.replace("{{", "").replace("}}", ""))


def table(code):
    """Each line's number, English and translation. Lines starting # with no tab in them are notes."""
    text = (LANG / f"{code}.tsv").read_bytes().decode("utf-8")
    for number, line in enumerate(text.split("\n"), 1):
        if line.strip() and not (line.startswith("#") and "\t" not in line):
            english, tab, translated = line.partition("\t")
            yield number, english, translated if tab else None


def check():
    wrong = []
    for code, name in languages():
        if not re.fullmatch(r"[a-z0-9]+(-[a-z0-9]+)*", code) or not 2 <= len(code) <= 12 or code == "en" or not 1 <= len(name.strip()) <= 40:
            wrong.append(f"languages.txt: {code!r} {name!r}")
            continue
        seen = {}
        for number, english, translated in table(code):
            where = f"{code}.tsv:{number}"
            if translated is None:
                wrong.append(f"{where}: no tab")
            elif "\t" in translated or "\r" in translated:
                wrong.append(f"{where}: a tab or a carriage return in the translation")
            elif translated:
                want, got = placeholders(english), placeholders(translated)
                if sorted(want) != sorted(got):
                    wrong.append(f"{where}: {want} in the English, {got} in the translation")
                if seen.setdefault(english, translated) != translated:
                    wrong.append(f"{where}: {english!r} is there twice, translated differently")
        print(f"{code}: {len(seen)} translated")
    if wrong:
        sys.exit("\n".join(wrong))


def make(out):
    check()
    out.mkdir(parents=True, exist_ok=True)
    listed = []
    for code, name in languages():
        data = (LANG / f"{code}.tsv").read_bytes()
        (out / f"{code}.tsv").write_bytes(data)
        listed.append({"code": code, "name": name.strip(), "sha256": hashlib.sha256(data).hexdigest()})
    (out / "languages.json").write_text(json.dumps({"languages": listed}, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")


def missing(out):
    out.mkdir(parents=True, exist_ok=True)
    wanted = (LANG / "catalogue.txt").read_text(encoding="utf-8").split("\n")
    for code, _ in languages():
        have = {english for _, english, translated in table(code) if translated}
        short = [w for w in wanted if w and w not in have]
        (out / f"{code}.txt").write_text("\n".join(short) + "\n", encoding="utf-8")
        print(f"{code}: {len(short)} missing")


if __name__ == "__main__":
    if sys.argv[1:] == ["check"]:
        check()
    elif len(sys.argv) == 3 and sys.argv[1] in ("make", "missing"):
        {"make": make, "missing": missing}[sys.argv[1]](Path(sys.argv[2]))
    else:
        sys.exit(__doc__)
