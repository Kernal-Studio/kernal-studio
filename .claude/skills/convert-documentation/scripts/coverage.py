#!/usr/bin/env python3
"""Lists the pages of a document whose text is missing from converted sources.

    coverage.py <text of the document> <folder of .md and .toml files> [threshold]

The text has a form feed between pages, as written by `pdftotext`. The score of a page is
the share of its groups of three words found in the sources; pages under the threshold
(80 by default, in percent) are listed with the first words that are missing.
"""

import re
import sys
from pathlib import Path


def words(text):
    text = re.sub(r"(\w)-\n\s*(\w)", r"\1\2", text)  # words cut at line ends
    return re.findall(r"\w+", text.lower().replace("_", " "))


def groups(items):
    return [tuple(items[i : i + 3]) for i in range(len(items) - 2)]


def main():
    if len(sys.argv) not in (3, 4):
        sys.exit(__doc__)
    threshold = float(sys.argv[3]) if len(sys.argv) == 4 else 80.0
    folder = Path(sys.argv[2])
    sources = sorted(p for p in folder.rglob("*") if p.suffix in (".md", ".toml"))
    if not sources:
        sys.exit(f"no .md or .toml file in {folder}")
    known = set()
    for path in sources:
        text = path.read_text(encoding="utf-8")
        text = re.sub(r"\{#[^}]*\}|\]\([^)]*\)|\\(?=\W)", " ", text)  # anchors, links
        known.update(groups(words(text)))

    pages = Path(sys.argv[1]).read_text(encoding="utf-8", errors="replace").split("\f")
    total = found = low = 0
    for number, page in enumerate(pages, 1):
        wanted = groups(words(page))
        if not wanted:
            continue
        missing = [g for g in wanted if g not in known]
        total += len(wanted)
        found += len(wanted) - len(missing)
        score = 100 * (1 - len(missing) / len(wanted))
        if score < threshold:
            low += 1
            print(f"page {number}: {score:.0f}% - missing: {' / '.join(' '.join(g) for g in missing[:4])}")
    if not total:
        sys.exit("the document has no text: is it a scan?")
    print(f"{100 * found / total:.1f}% of the text found, {low} page(s) under {threshold:.0f}%")


if __name__ == "__main__":
    main()
