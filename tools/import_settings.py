"""Copy your settings, hotkeys, API keys, word list and history from another Supertonic folder into this one.

    python tools/import_settings.py "C:/path/to/old/Supertonic"
    python tools/import_settings.py "C:/path/to/old/Supertonic" --only history

Close this program first. The old folder is only read, never changed.
Files that are replaced here go to `import-backup-<time>` first. The history of both folders is put together.
Without a folder it looks for an installed Supertonic, and asks.
"""
import argparse, json, os, shutil, sys, time, urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent.parent
# Each is one whole file. The old one replaces the one here.
FILES = ["profiles.json", "mixes.json", "pronunciation.json", "pronunciation.bak.json", "cloud_usage.json", "gemini_usage.json", "google_voices.json"]
PARTS = ("settings", "files", "history", "jobs")


def is_app(folder: Path) -> bool:
    return (folder / "app.py").is_file() and (folder / "clipboard.default.json").is_file()


def put(path: Path, data: bytes) -> None:
    """A stop in the middle never leaves half a file."""
    half = path.with_name(path.name + ".tmp")
    half.write_bytes(data)
    os.replace(half, path)


def runs_here(here: Path) -> bool:
    """The server of this folder writes these files while it runs, so it must be closed."""
    for port in {7860, 7861, int(os.environ.get("SUPERTONIC_PORT") or 7860)}:
        try:
            with urllib.request.urlopen(f"http://127.0.0.1:{port}/api/config", timeout=3) as r:
                if Path(json.load(r).get("root") or "?").resolve() == here:
                    return True
        except (OSError, ValueError):
            pass
    return False


def rows(path: Path) -> list[dict]:
    """One row for each line. splitlines() also cuts at U+2028, which is normal inside a text."""
    out = []
    for line in path.read_text("utf-8").split("\n") if path.is_file() else []:
        try:
            row = json.loads(line)
        except ValueError:
            if line.strip():
                print(f"{path}: one broken line is left out", file=sys.stderr)
            continue
        if isinstance(row, dict) and row.get("id"):
            out.append(row)
    return out


def settings(old: Path, here: Path) -> str:
    if not (old / "clipboard.json").is_file():
        return "settings: the old folder has none"
    new = json.loads((old / "clipboard.json").read_text("utf-8"))
    path = here / "clipboard.json"
    now = json.loads(path.read_text("utf-8")) if path.is_file() else {}
    for key, value in now.items():
        # These two belong to the folder. An empty API key must not delete one that is here.
        if key in ("server", "enabled") or key not in new or (key.endswith(("_api_key", "_extra_keys")) and not new[key]):
            new[key] = value
    put(path, (json.dumps(new, ensure_ascii=False, indent=2) + "\n").encode())
    keys = sum(1 for k, v in new.items() if k.endswith("_api_key") and v)
    return f"settings: {len(new)} values, {keys} API keys, hotkeys {', '.join((new.get('hotkeys') or {}).values()) or 'as they were'}"


def history(old: Path, here: Path) -> str:
    mine, theirs = rows(here / "history.jsonl"), rows(old / "history.jsonl")
    have = {r["id"] for r in mine}
    fresh = [r for r in theirs if r["id"] not in have]
    (here / "history").mkdir(exist_ok=True)
    for r in fresh:
        for name in (f"{r['id']}.txt", f"{r['id']}.result.txt"):
            if (old / "history" / name).is_file():
                shutil.copy2(old / "history" / name, here / "history" / name)
    both = sorted(mine + fresh, key=lambda r: str(r.get("ts") or ""))
    put(here / "history.jsonl", "".join(json.dumps(r, ensure_ascii=False) + "\n" for r in both).encode())
    return f"history: {len(fresh)} new entries, {len(both)} in all"


def jobs(old: Path, here: Path) -> str:
    n = 0
    for job in (old / "jobs").iterdir() if (old / "jobs").is_dir() else []:
        to = here / "jobs" / job.name
        if (job / "job.json").is_file() and not to.exists():
            shutil.copytree(job, to)
            n += 1
    return f"long texts: {n} copied"


def run(old: Path, here: Path = HERE, only: tuple = PARTS) -> list[str]:
    old, here = old.resolve(), here.resolve()
    if not is_app(old):
        raise SystemExit(f"This is not a Supertonic folder: {old}")
    if old == here:
        raise SystemExit("The old folder and this folder are the same.")
    backup = here / f"import-backup-{time.strftime('%Y%m%d-%H%M%S')}"
    for name in ["clipboard.json", "history.jsonl", *FILES]:
        if (here / name).is_file():
            backup.mkdir(exist_ok=True)
            shutil.copy2(here / name, backup / name)
    said = []
    if "settings" in only:
        said.append(settings(old, here))
        model = json.loads((here / "clipboard.json").read_text("utf-8")).get("local_model_path") if (here / "clipboard.json").is_file() else ""
        if model and not Path(model).is_file():
            said.append(f"settings: the file of the local summary model is not there: {model}. Choose it again in Settings.")
    if "files" in only:
        found = [f for f in FILES if (old / f).is_file()]
        for f in found:
            put(here / f, (old / f).read_bytes())
        said.append(f"files: {', '.join(found) or 'none'}")
    if "history" in only:
        said.append(history(old, here))
    if "jobs" in only:
        said.append(jobs(old, here))
    return said + [f"backup: {backup.name}"] * backup.is_dir()


def main() -> None:
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("folder", nargs="?", help="the old Supertonic folder")
    p.add_argument("--only", choices=PARTS, action="append", help="copy only this part")
    a = p.parse_args()
    folder = a.folder
    if not folder:
        usual = Path(os.environ.get("LOCALAPPDATA", "")) / "Programs" / "Supertonic"
        hint = f" [{usual}]" if is_app(usual) and usual.resolve() != HERE else ""
        folder = input(f"Folder of the old Supertonic{hint}: ").strip().strip('"') or (hint and str(usual))
        if not folder:
            sys.exit("No folder, nothing is changed.")
    if runs_here(HERE):
        sys.exit("Supertonic runs from this folder now. Right click its icon near the clock, pick Quit, then try again.")
    print("\n".join(run(Path(folder), only=tuple(a.only or PARTS))))


if __name__ == "__main__":
    main()
