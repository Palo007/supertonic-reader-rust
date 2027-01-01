"""Write the licence notice of the Rust crates that are in supertonic-window.exe.

    python installer/collect_crates.py <out-dir>

It asks cargo which crates are linked for Windows, copies the licence files of each
crate into <out-dir>/rust-crates/<name>/ and writes <out-dir>/RUST-CRATES.md.
A crate without a licence file gets a note with its authors and licence name, plus the
standard text. It stops when a crate has a licence that is not on the OK list.
"""
import json, re, shutil, subprocess, sys
from pathlib import Path

RUST = Path(__file__).resolve().parent.parent / "rust"
OK = {"MIT", "MIT-0", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "0BSD", "ISC", "Zlib", "Unicode-3.0", "Unlicense", "CC0-1.0", "BSL-1.0"}
NAMES = ("LICEN", "COPY", "UNLIC", "NOTICE")
MIT = """Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
"""


def linked() -> list[dict]:
    r = subprocess.run(["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", "x86_64-pc-windows-gnu"],
                       cwd=RUST, check=True, capture_output=True)
    m = json.loads(r.stdout)
    nodes = {n["id"]: n for n in m["resolve"]["nodes"]}
    packages = {p["id"]: p for p in m["packages"]}
    root, seen, todo = m["resolve"]["root"], set(), [m["resolve"]["root"]]
    while todo:
        i = todo.pop()
        if i not in seen:
            seen.add(i)
            todo += [d["pkg"] for d in nodes[i]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
    return sorted((packages[i] for i in seen - {root}), key=lambda p: (p["name"], p["version"]))


def main() -> int:
    out = Path(sys.argv[1])
    rows, bad = [], []
    for p in linked():
        name, lic = f"{p['name']}-{p['version']}", p["license"] or "see its licence file"
        src, dst = Path(p["manifest_path"]).parent, out / "rust-crates" / f"{p['name']}-{p['version']}"
        dst.mkdir(parents=True, exist_ok=True)
        files = [f for f in src.iterdir() if f.is_file() and f.name.upper().startswith(NAMES)]
        for f in files:
            shutil.copyfile(f, dst / f.name)
        if not files:
            who = ", ".join(re.sub(r"\s*<[^>]*>", "", a) for a in p["authors"]) or f"the {p['name']} authors"
            text = MIT if "MIT" in lic else "The full text is in ../../Apache-2.0.txt\n"
            (dst / "LICENSE-NOTE.txt").write_text(f"{name}\nCopyright (c) {who}\nLicence: {lic}\nSource: {p['repository']}\n\n{text}", "utf-8")
        known = set(re.findall(r"[A-Za-z0-9.-]+", lic)) - {"OR", "AND", "WITH", "LLVM-exception"} if p["license"] else set()
        if (p["license"] and not known & OK) or not (p["license"] or files):
            bad.append(f"{name}: {lic}")
        rows.append(f"| {name} | {lic} | {p['repository'] or ''} |")
    (out / "RUST-CRATES.md").write_text("# Rust crates in supertonic-window.exe\n\nMade by `installer/collect_crates.py`. The licence files are in `rust-crates`.\n\n| Crate | Licence | Source |\n|---|---|---|\n" + "\n".join(rows) + "\n", "utf-8")
    print(f"{len(rows)} Rust crates")
    if bad:
        print("Look at these licences first:", *bad, sep="\n  ", file=sys.stderr)
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
