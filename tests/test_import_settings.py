"""tools/import_settings.py: nothing is lost, the old folder never changes."""
import hashlib
import json
import sys
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "tools"))
import import_settings as imp  # noqa: E402


def make(folder: Path, settings: dict, ids: dict) -> Path:
    (folder / "history").mkdir(parents=True)
    (folder / "app.py").write_text("")
    (folder / "clipboard.default.json").write_text("{}")
    (folder / "clipboard.json").write_text(json.dumps(settings), "utf-8")
    (folder / "history.jsonl").write_text("".join(json.dumps({"id": i, "ts": ts}) + "\n" for i, ts in ids.items()) + "{broken\n", "utf-8")
    for i in ids:
        (folder / "history" / f"{i}.txt").write_text(f"čaj {i} {folder.name}", "utf-8")
    return folder


def state(folder: Path) -> dict:
    return {str(f.relative_to(folder)): hashlib.sha256(f.read_bytes()).hexdigest() for f in folder.rglob("*") if f.is_file()}


@pytest.fixture
def two(tmp_path):
    old = make(tmp_path / "old", {"speed": 1.3, "server": "http://127.0.0.1:7860", "enabled": True, "google_api_key": "test-key", "nim_api_key": "", "hotkeys": {"speak": "ctrl+alt+s"}},
               {"a": "2026-12-01", "c": "2026-12-03"})
    new = make(tmp_path / "new", {"speed": 1.0, "server": "http://127.0.0.1:7861", "enabled": False, "google_api_key": "", "nim_api_key": "mine", "only_here": 5}, {"b": "2026-12-02", "c": "2026-12-03"})
    (old / "pronunciation.json").write_text('["old"]')
    (new / "pronunciation.json").write_text('["new"]')
    job = old / "jobs" / "j1"
    job.mkdir(parents=True)
    (job / "job.json").write_text("{}")
    return old, new


def test_all_parts_arrive_and_the_old_folder_stays(two):
    old, new = two
    before = state(old)
    imp.run(old, new)
    assert state(old) == before
    got = json.loads((new / "clipboard.json").read_text("utf-8"))
    assert got == {"speed": 1.3, "server": "http://127.0.0.1:7861", "enabled": False, "google_api_key": "test-key", "nim_api_key": "mine", "only_here": 5, "hotkeys": {"speak": "ctrl+alt+s"}}
    assert [r["id"] for r in imp.rows(new / "history.jsonl")] == ["a", "b", "c"]
    assert (new / "history" / "a.txt").read_text("utf-8") == "čaj a old"
    assert (new / "history" / "c.txt").read_text("utf-8") == "čaj c new"     # the text that is here wins
    assert (new / "pronunciation.json").read_text() == '["old"]'
    assert (new / "jobs" / "j1" / "job.json").is_file()
    backup = next(new.glob("import-backup-*"))
    assert (backup / "pronunciation.json").read_text() == '["new"]'
    assert json.loads((backup / "clipboard.json").read_text("utf-8"))["speed"] == 1.0


def test_only_history_and_a_second_run(two):
    old, new = two
    imp.run(old, new, ("history",))
    first = (new / "history.jsonl").read_bytes()
    imp.run(old, new, ("history",))
    assert (new / "history.jsonl").read_bytes() == first
    assert json.loads((new / "clipboard.json").read_text("utf-8"))["speed"] == 1.0


def test_a_wrong_folder_changes_nothing(two, tmp_path):
    _, new = two
    before = state(new)
    for bad in (tmp_path / "none", new):
        with pytest.raises(SystemExit):
            imp.run(bad, new)
    assert state(new) == before


def test_a_text_with_a_unicode_line_end_stays_one_row(two):
    """U+2028 comes from web pages. The app writes it as it is, so a row is only what ends with a newline."""
    old, new = two
    with (old / "history.jsonl").open("a", encoding="utf-8", newline="\n") as f:
        f.write(json.dumps({"id": "u", "ts": "2026-12-04", "title": "one\u2028two\u0085three"}, ensure_ascii=False) + "\n")
    (old / "history" / "u.txt").write_text("u", "utf-8")
    imp.run(old, new, ("history",))
    assert [r["id"] for r in imp.rows(new / "history.jsonl")] == ["a", "b", "c", "u"]
