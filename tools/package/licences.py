#!/usr/bin/env python3
"""Writes the licence texts of the Rust libraries built into the app.

    tools/package/licences.py OUT.txt [cargo tree options, such as --features e2e]

The libraries are those `cargo tree` lists for this computer's kind of
system. Each one's texts are the files its own package carries (LICENSE,
COPYING, NOTICE and the like). A package that carries none gets the common
text of the licence it names, with the authors it names, and says so. The
same text is written once, under the names of all the libraries it is for.

No network: the packages are the ones cargo already has. Fails when a
library has no text and names no licence known here.
"""

import json
import re
import subprocess
import sys
from pathlib import Path

NAMES = ("licen", "copying", "notice", "unlicense", "copyright")

MIT = """MIT License

Copyright (c) {authors}

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE."""


def cargo(*args):
    return subprocess.run(
        ["cargo", *args], check=True, capture_output=True, text=True
    ).stdout


def files_of(folder):
    """The licence files of a package, at its top and in a licence folder."""
    found = []
    for path in sorted(folder.iterdir()):
        if not path.name.lower().startswith(NAMES):
            continue
        if path.is_file():
            found.append(path)
        elif path.is_dir():
            found.extend(sorted(p for p in path.iterdir() if p.is_file()))
    return [p for p in found if p.suffix.lower() not in (".rs", ".toml", ".py")]


def main():
    out, options = Path(sys.argv[1]), sys.argv[2:]
    tree = cargo("tree", "--locked", "-p", "naturae-app", *options,
                 "-e", "normal", "--prefix", "none", "--format", "{p}")
    built_in = {tuple(line.split()[:2]) for line in tree.splitlines() if line.strip()}
    packages = {
        (p["name"], "v" + p["version"]): p
        for p in json.loads(cargo("metadata", "--locked", "--format-version", "1"))["packages"]
    }
    texts, bare = {}, []
    for key in sorted(built_in):
        package = packages[key]
        if package["source"] is None:
            continue  # this project's own: its licence is beside this file
        name = " ".join(key)
        files = files_of(Path(package["manifest_path"]).parent)
        for path in files:
            text = path.read_text(encoding="utf-8", errors="replace").strip()
            texts.setdefault(text, []).append(f"{name} ({path.name})")
        if not files:
            bare.append((name, package))

    apache = next(
        (t for t in texts if re.match(r"\s*Apache License\s+Version 2\.0", t)
         and "END OF TERMS AND CONDITIONS" in t), None)
    cc0 = "https://creativecommons.org/publicdomain/zero/1.0/legalcode"
    for name, package in bare:
        licence = package["license"] or ""
        authors = ", ".join(re.sub(r"\s*<[^>]*>", "", a) for a in package["authors"])
        said = f"{name} (its package carries no licence file; it names: {licence})"
        if "MIT" in licence:
            text = MIT.format(authors=authors or f"the authors of {package['name']}")
        elif "Apache-2.0" in licence and apache:
            text = apache
        elif licence == "CC0-1.0":
            text = f"CC0 1.0 Universal: dedicated to the public domain.\n{cc0}"
        else:
            sys.exit(f"error: no licence text for {name} ({licence or 'no licence named'})")
        texts.setdefault(text, []).append(said)

    with out.open("w", encoding="utf-8") as file:
        file.write("The licences of the Rust libraries built into this program.\n")
        for text, names in sorted(texts.items(), key=lambda item: item[1][0]):
            file.write("\n" + "=" * 78 + "\n" + "\n".join(names) + "\n" + "-" * 78 + "\n\n")
            file.write(text + "\n")
    print(f"{len(built_in)} packages, {len(texts)} texts, {len(bare)} without a file of their own")


if __name__ == "__main__":
    main()
