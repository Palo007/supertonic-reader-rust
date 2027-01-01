"""Shared test setup: import from the project root and never touch the real
`pronunciation.json`, `pronunciation.bak.json` or `clipboard.json`.
"""

from __future__ import annotations

import contextlib
import json
import sys
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parent.parent
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

DICT_PATH = ROOT / "pronunciation.json"
BAK_PATH = ROOT / "pronunciation.bak.json"

# Untracked user state: git is not the undo for these, so a test run must put
# every one of them back byte for byte. `pronunciation.bak.json` matters as
# much as the list itself — it is the only undo a bad bulk edit has.
HISTORY_PATH = ROOT / "history.jsonl"
HISTORY_DIR = ROOT / "history"

USER_STATE = (DICT_PATH, BAK_PATH, ROOT / "clipboard.json", HISTORY_PATH,
              ROOT / "mixes.json", ROOT / "profiles.json")


@contextlib.contextmanager
def preserve_tree(root):
    """Restore a whole directory of small files on the way out.

    `preserve` handles single files; the history bodies are a directory, and
    a test that POSTs history would otherwise leave one .txt per entry behind
    for good.
    """
    saved = None
    if root.is_dir():
        saved = {p.name: p.read_bytes() for p in root.iterdir() if p.is_file()}
    try:
        yield
    finally:
        if saved is None:
            if root.is_dir():
                for path in list(root.iterdir()):
                    if path.is_file():
                        path.unlink(missing_ok=True)
                try:
                    root.rmdir()
                except OSError:
                    pass
            return
        root.mkdir(exist_ok=True)
        for path in list(root.iterdir()):
            if path.is_file() and path.name not in saved:
                path.unlink(missing_ok=True)
        for name, data in saved.items():
            (root / name).write_bytes(data)


@contextlib.contextmanager
def preserve(paths):
    """Restore every path in `paths` on the way out, whatever happened inside.

    A file that did not exist beforehand is deleted again, so a save that
    creates `pronunciation.bak.json` for the first time does not leave one
    behind.
    """
    saved = {p: (p.read_bytes() if p.exists() else None) for p in paths}
    try:
        yield
    finally:
        for path, data in saved.items():
            if data is None:
                path.unlink(missing_ok=True)
            else:
                path.write_bytes(data)


def _entry_count(path: Path) -> int | None:
    try:
        return len(json.loads(path.read_text(encoding="utf-8"))["entries"])
    except Exception:
        return None


def warn_if_the_word_list_looks_damaged() -> str:
    """Say so when `pronunciation.json` looks like leftovers from a test.

    `preserve()` restores byte for byte, but only if it gets to run. A test
    run killed part-way - Ctrl+C, a crash, a closed terminal - skips the
    `finally`, and from then on the damage is *latched*: every later run
    faithfully snapshots the already-broken file and puts it back.

    This happened. The live list was left holding two test entries while the
    user's real twelve sat in `pronunciation.bak.json`, and six clean runs in
    a row preserved exactly that.

    So the smell is checked once per run rather than trusted: a live list
    smaller than its own backup usually means the backup is the real one.
    Returned rather than raised, because a legitimately shrinking list is the
    user's business - this only has to be impossible to *miss*.
    """
    live, bak = _entry_count(DICT_PATH), _entry_count(BAK_PATH)
    if live is None or bak is None or live >= bak:
        return ""
    bang = "!" * 72
    return "\n".join([
        "",
        bang,
        f"  pronunciation.json has {live} entries; "
        f"pronunciation.bak.json has {bak}.",
        "  That usually means a killed test run left test data in the live",
        "  list and pushed the real one into the backup.",
        f"  Check {BAK_PATH.name} - if it is your real list, restore it from",
        "  the Dictionary tab rather than editing the file by hand.",
        bang,
        "",
    ])


@pytest.fixture(scope="session", autouse=True)
def preserve_user_state():
    """Whole-run safety net for the untracked files, on every test.

    `isolated_dict` already restores the word list per test, but the tests in
    `test_pronunciation_api.py` drive a live server, and that server writes
    its own backup of whatever it is handed. Nothing in-process can stop it,
    so the files are snapshotted here instead.
    """
    warning = warn_if_the_word_list_looks_damaged()
    if warning:
        print(warning, flush=True)
    with preserve(USER_STATE), preserve_tree(HISTORY_DIR):
        yield
    if warning:
        print(warning, flush=True)      # again at the end, where it is seen


def entry(word: str, replacement: str, **kw) -> dict:
    row = {
        "id": kw.get("id", word),
        "word": word,
        "replacement": replacement,
        "case_sensitive": kw.get("case_sensitive", False),
        "lang": kw.get("lang", "sk"),
        "enabled": kw.get("enabled", True),
    }
    return row


def book(entries: list[dict], enabled: bool = True) -> dict:
    return {"enabled": enabled, "version": 1, "entries": entries}


@pytest.fixture
def isolated_jobs(tmp_path, monkeypatch):
    """Point jobs at an isolated dir FIRST; seeds afterwards never touch real jobs/.

    Patches `jobs.JOBS_DIR` (not `app.JOBS_DIR`: the `Job` properties read the
    `jobs.py` global, so patching only the app alias leaves a stale path).
    """
    import jobs

    d = tmp_path / "jobs"
    d.mkdir(parents=True, exist_ok=True)
    monkeypatch.setattr(jobs, "JOBS_DIR", d)
    assert "pytest" in str(jobs.JOBS_DIR).lower()
    return d


@pytest.fixture
def isolated_dict():
    """Swap the real word list for a temporary one, then put it back.

    Yields a `write(data)` callable so a test can change the file mid-run.
    The pattern cache is cleared on both sides, or a stale compile leaks
    between tests.
    """
    import respelling

    def write(data: dict) -> dict:
        DICT_PATH.write_text(json.dumps(data, indent=2, ensure_ascii=False),
                             encoding="utf-8")
        respelling._cache.clear()
        return data

    # the backup goes back too: a live server saving the throwaway list writes
    # its own copy over it, which used to survive the test and destroy the undo
    with preserve((DICT_PATH, BAK_PATH)):
        write(book([entry("atd.", "a tak ďalej")]))
        try:
            yield write
        finally:
            respelling._cache.clear()
    respelling._cache.clear()


# --------------------------------------------------------------------------
# a test may not assume a voice is on disk
# --------------------------------------------------------------------------
#
# Item 18 gave the Voices tab a Remove button, so which voices exist is now a
# thing the user decides between two runs. A test that hardcodes a voice name
# used to be safe and is not any more: removing `piper:en_US-lessac-medium`
# turned four unrelated tests red, and the red said "UnknownVoice", which
# reads like a bug in the code under test rather than an empty cache
# directory.
#
# Skipping is right here, not xfail: the voice is genuinely absent, so there
# is nothing to assert. `pytest -rs` names it, and re-installing the pack
# turns the tests back on with no edit.


def voice_is_installed(name: str) -> bool:
    try:
        import engines
        engines.resolve(name)
        return True
    except Exception:
        return False


def requires_voice(name: str):
    return pytest.mark.skipif(
        not voice_is_installed(name),
        reason=f"{name} is not installed - the Voices tab can remove its pack",
    )
