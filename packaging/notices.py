#!/usr/bin/env python3
"""Writes the licences and copyright notices of the Rust code linked into the program.

    packaging/notices.py [--target TRIPLE] FOLDER

Run by the packaging scripts (decision 0003). It writes in FOLDER:

- RustCrates.txt: the crates linked for this target (default: this machine) and their texts;
- RustStandardLibrary.html: the notices of the standard library, delivered with Rust.

It fails when the texts found do not cover the licence a crate declares. Look then for them
where the crate is developed, and add them to packaging/notices/ and to SUPPLEMENTS.
Needs cargo and Python 3.9 (the one of the AppImage container), and nothing else.
"""

import argparse
import html
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TEXTS = ROOT / "packaging" / "notices"

# Crates published without their licence: start of their repository -> folder of TEXTS. The
# files come from that repository; `dispatch` and `openh264`, which have none there either,
# say so.
SUPPLEMENTS = {
    "https://github.com/AccessKit/accesskit": "accesskit",
    "https://github.com/DoumanAsh/clipboard-win": "clipboard-win",
    "https://github.com/rustaudio/sample": "dasp_sample",
    "http://github.com/SSheldon/rust-dispatch": "dispatch",
    "https://github.com/emilk/egui": "egui",
    "https://gitlab.com/gilrs-project/gilrs": "gilrs",
    "https://github.com/madsmtm/objc2": "objc2",
    "https://github.com/ralfbiedert/openh264-rs": "openh264",
    "https://github.com/aclysma/profiling": "profiling",
    "https://github.com/gfx-rs/rspirv": "spirv",
}

# Files to add that their name does not reveal: patterns in the crate, or in TEXTS.
EXTRAS = {
    "epaint_default_fonts": [
        (TEXTS, "epaint_default_fonts/COPYRIGHT"),
        (None, "fonts/Hack-Regular.txt"),
        (None, "fonts/UFL.txt"),
    ],
    # The only protocol of this crate that winit uses. It is under the LGPL, unlike the crate.
    "wayland-protocols-plasma": [(None, "plasma-wayland-protocols/src/protocols/blur.xml")],
}

# Crates of the standard library for other systems, without a licence file.
FOREIGN_CRATES = ("fortanix-sgx-abi-", "r-efi-", "vex-sdk-", "wasip1-")

LICENCE_FILE = re.compile(r"(un)?licen[cs]e|copying|copyright|notice|ofl\.txt|.*-license\.txt", re.I)
# Not in the program.
SKIPPED_FOLDERS = {"assets", "benches", "examples", "tests"}

# What proves that a file has the text of a licence, and not only its name.
PROOFS = {
    "0BSD": "Permission to use, copy, modify, and/or distribute this software for any purpose",
    "Apache-2.0": "TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION",
    "Apache-2.0 WITH LLVM-exception": "LLVM Exceptions to the Apache 2.0 License",
    "BSD-2-Clause": "Redistributions in binary form must reproduce the above copyright notice",
    "BSD-3-Clause": "endorse or promote products derived from this software",
    "BSL-1.0": "Boost Software License - Version 1.0",
    "CC0-1.0": "CC0 1.0 Universal",
    "CDLA-Permissive-2.0": "Community Data License Agreement - Permissive - Version 2.0",
    "ISC": "the above copyright notice and this permission notice appear in all copies",
    "MIT": "Permission is hereby granted, free of charge, to any person obtaining a copy",
    "MIT-0": "Permission is hereby granted, free of charge, to any person obtaining a copy",
    "OFL-1.1": "SIL OPEN FONT LICENSE Version 1.1",
    "Ubuntu-font-1.0": "UBUNTU FONT LICENCE Version 1.0",
    "Unicode-3.0": "UNICODE LICENSE V3",
    "Unlicense": "This is free and unencumbered software released into the public domain",
    "Zlib": "This software is provided 'as-is', without any express or implied warranty",
}


def run(*command):
    result = subprocess.run(command, cwd=ROOT, stdout=subprocess.PIPE, encoding="utf-8")
    if result.returncode != 0:
        sys.exit(f"Failed: {' '.join(command)}")
    return result.stdout


def linked_crates(target):
    """The packages of other authors linked into the program, sorted."""
    tree = run("cargo", "tree", "--locked", "-p", "c64-ide", "--target", target,
               "-e", "normal,no-proc-macro", "--prefix", "none", "--format", "{p}")
    linked = {tuple(line.split()[:2]) for line in tree.splitlines() if line.strip()}
    metadata = json.loads(run("cargo", "metadata", "--locked", "--format-version", "1",
                              "--filter-platform", target))
    crates = [package for package in metadata["packages"]
              if (package["name"], f"v{package['version']}") in linked]
    if len(crates) != len(linked):
        sys.exit(f"cargo tree lists {len(linked)} crates, cargo metadata has {len(crates)} of them.")
    members = set(metadata["workspace_members"])
    return sorted((c for c in crates if c["id"] not in members),
                  key=lambda c: (c["name"], c["version"]))


def licence_files(crate):
    """(name to show, path) of the texts of a crate."""
    folder = Path(crate["manifest_path"]).parent
    found = set()
    if crate["license_file"]:
        found.add(folder / crate["license_file"])
    for path in folder.rglob("*"):
        inside = path.relative_to(folder)
        if (LICENCE_FILE.match(path.name) and path.suffix != ".rs" and path.is_file()
                and inside.parts[0] not in SKIPPED_FOLDERS):
            found.add(path)
    at_top = any(path.parent == folder for path in found)
    # Sorted as text: Windows does not order paths like the others.
    files = sorted((path.relative_to(folder).as_posix(), path) for path in found)
    if not at_top:
        for repository, name in SUPPLEMENTS.items():
            if (crate["repository"] or "").startswith(repository):
                files += [(path.name, path) for path in sorted((TEXTS / name).iterdir())]
    for base, name in EXTRAS.get(crate["name"], []):
        files.append((name, (base or folder) / name))
    return files


def flat(text):
    """The text without what varies between copies: line breaks, spaces, comment marks, quotes."""
    text = re.sub(r"[“”‘’`\"]", "'", text)
    return " ".join(re.sub(r"[#*]|//", " ", text).split())


def is_covered(expression, texts):
    """Whether `texts` (flat, lower case) have the licences an SPDX expression asks for."""
    tokens = re.findall(r"[()]|[^\s()]+", expression.replace("/", " OR "))

    def any_of():
        covered = all_of()
        while tokens and tokens[0] == "OR":
            tokens.pop(0)
            covered = all_of() or covered
        return covered

    def all_of():
        covered = one()
        while tokens and tokens[0] == "AND":
            tokens.pop(0)
            covered = one() and covered
        return covered

    def one():
        token = tokens.pop(0)
        if token == "(":
            covered = any_of()
            tokens.pop(0)
            return covered
        if tokens and tokens[0] == "WITH":
            token = f"{token} WITH {tokens[1]}"
            del tokens[:2]
        proof = PROOFS.get(token)
        return proof is not None and any(flat(proof).lower() in text for text in texts)

    covered = any_of()
    return covered and not tokens


def notices(crates, target):
    """The content of RustCrates.txt."""
    numbers = {}  # flat text -> number
    texts = []  # (text, crates using it)
    summary = []
    missing = []
    for crate in crates:
        label = f"{crate['name']} {crate['version']}"
        licence = crate["license"]
        used = {}
        for name, path in licence_files(crate):
            text = path.read_text(encoding="utf-8", errors="replace").strip()
            key = flat(text)
            # Of a choice of licences, never the GPL: is_covered checks that another one is there.
            if not key or key.startswith("GNU GENERAL PUBLIC LICENSE"):
                continue
            if key not in numbers:
                numbers[key] = len(texts) + 1
                texts.append((text, []))
            number = numbers[key]
            if number not in used:
                used[number] = name
                texts[number - 1][1].append(f"{label} ({name})")
        if not licence or not is_covered(licence, [key.lower() for key, n in numbers.items() if n in used]):
            missing.append(f"  {label}: {licence or 'no licence declared'}, {crate['repository']}, "
                           f"found: {', '.join(used.values()) or 'nothing'}")
            continue
        source = crate["repository"] or f"https://crates.io/crates/{crate['name']}"
        summary.append(f"{label}\n    {licence}\n    {source}\n"
                       f"    Texts: {', '.join(str(number) for number in sorted(used))}\n")
    if missing:
        sys.exit("Crates without the text of their licence (see packaging/notices.py):\n" + "\n".join(missing))

    line = "=" * 80
    parts = [
        f"Kernal Studio contains the {len(summary)} Rust crates below ({target}), fonts included.\n"
        "Each one is followed by its licence and by the numbers of its texts, which come after\n"
        "the list. \"OR\" leaves the choice of the licence.\n",
        "\n".join(summary),
    ]
    for number, (text, users) in enumerate(texts, 1):
        parts.append(f"{line}\nText {number}, for:\n" + "\n".join(f"  {user}" for user in users)
                     + f"\n{line}\n\n{text}\n")
    return "\n".join(parts)


def standard_library_notices():
    """The content of RustStandardLibrary.html."""
    sysroot = Path(run("rustc", "--print", "sysroot").strip())
    page = sysroot / "share/doc/rust/COPYRIGHT-library.html"
    if not page.is_file():
        sys.exit(f"Notices of the Rust standard library not found: {page}")
    text = page.read_text(encoding="utf-8")
    if "https://crates.io/crates/" in text:
        return text
    # The Rust of Linux distributions: its page leaves out the crates in the standard library,
    # which come with its sources.
    vendor = sysroot / "lib/rustlib/src/rust/library/vendor"
    crates = sorted(path for path in vendor.glob("*") if path.is_dir())
    if not crates:
        sys.exit(f"No crates in the notices of the Rust standard library, nor in {vendor}: install rust-src.")
    parts = []
    for crate in crates:
        files = sorted(path for path in crate.iterdir() if LICENCE_FILE.match(path.name))
        if not files and not crate.name.startswith(FOREIGN_CRATES):
            sys.exit(f"Crate of the Rust standard library without its licence: {crate}")
        if files:
            parts.append(f"<h3>{html.escape(crate.name)}</h3>")
        for path in files:
            content = html.escape(path.read_text(encoding="utf-8", errors="replace"))
            parts.append(f"<p><b>{html.escape(path.name)}</b></p>\n<pre>\n{content}</pre>")
    if text.count("</body>") != 1:
        sys.exit(f"Unexpected content: {page}")
    return text.replace("</body>", "\n".join(parts) + "\n</body>")


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--target", help="target triple of the program (default: this machine)")
    parser.add_argument("folder", type=Path)
    arguments = parser.parse_args()
    target = arguments.target or re.search(r"^host: (.+)$", run("rustc", "-vV"), re.M).group(1)

    text = notices(linked_crates(target), target)
    standard_library = standard_library_notices()
    arguments.folder.mkdir(parents=True, exist_ok=True)
    (arguments.folder / "RustCrates.txt").write_bytes(text.encode("utf-8"))
    (arguments.folder / "RustStandardLibrary.html").write_bytes(standard_library.encode("utf-8"))


if __name__ == "__main__":
    main()
