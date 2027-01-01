"""Look for private data of the build PC in all files of a folder, programs too.

    python installer/scan_private.py <folder or file>...

It looks for the folders of this PC, its name, the e-mail of git, and real API keys,
as normal text and as UTF-16. Exit code 1 = something was found. It never prints a key.
"""
import os, re, subprocess, sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
KEYS = re.compile(rb"AIza[0-9A-Za-z_\-]{35}|sk-or-v1-[0-9a-f]{32,}|sk-ant-[A-Za-z0-9_\-]{20,}|nvapi-[A-Za-z0-9_\-]{60,}|gh[pousr]_[A-Za-z0-9]{36}|-----BEGIN (?:RSA |EC |OPENSSH )?PRIVATE KEY-----\s+[A-Za-z0-9+/=]{20}")
# The app writes these. They are never part of a package.
NEVER = {"clipboard.json", "profiles.json", "mixes.json", "pronunciation.json", "pronunciation.bak.json", "history.jsonl", "cloud_usage.json", "gemini_usage.json", "google_voices.json", "CLAUDE.md", "AGENTS.md"}

PUBLIC_MAIL = {"gmail.com", "outlook.com", "hotmail.com", "users.noreply.github.com"}   # in hundreds of packages
# The help text of this package has an example path that is the real one on a PC whose user is called "user".
SAME_BY_CHANCE = {("watchfiles/filters.py", "home folder")}


def words() -> dict[bytes, str]:
    git = lambda k: subprocess.run(["git", "config", k], cwd=ROOT, capture_output=True, text=True).stdout.strip()
    home, mail = str(Path.home()), git("user.email")
    domain = mail.split("@")[-1]
    out = {home: "home folder", str(ROOT.parent): "project folder", os.environ.get("COMPUTERNAME", ""): "PC name", mail: "e-mail", domain if domain not in PUBLIC_MAIL else "": "e-mail domain"}
    out.pop("", None)
    found = {}
    for w, why in out.items():
        if len(w) > 5:
            for v in {w, w.replace("\\", "/"), w.replace("\\", "\\\\"), re.sub(r"^(\w):", r"/\1", w.replace("\\", "/"))}:
                v = v.lower()
                found[v.encode()] = found[v.encode("utf-16-le")] = why
    return found


def main() -> int:
    look = words()
    files = [f for a in sys.argv[1:] for f in ([Path(a)] if Path(a).is_file() else Path(a).rglob("*")) if f.is_file() and ".git" not in f.parts]

    def one(f: Path) -> list[str]:
        data = f.read_bytes()
        low = data.lower()
        hits = [f"{f}: {why}" for w, why in look.items() if w in low and ("/".join(f.parts[-2:]), why) not in SAME_BY_CHANCE]
        if KEYS.search(data):
            hits.append(f"{f}: looks like a key")
        if f.name in NEVER:
            hits.append(f"{f}: user file")
        return hits

    with ThreadPoolExecutor(4) as pool:
        hits = [h for r in pool.map(one, files) for h in r]
    print(f"{len(files)} files, {len(hits)} private things", *sorted(set(hits)), sep="\n  ")
    return 1 if hits or not files else 0


if __name__ == "__main__":
    sys.exit(main())
