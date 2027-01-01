"""The sign of life of the hotkeys: /api/hotkeys/alive and /api/hotkeys/status."""

import json
import time
from pathlib import Path

import pytest
from fastapi.testclient import TestClient

import app as app_mod

ROOT = Path(__file__).resolve().parent.parent


@pytest.fixture
def client():
    with app_mod._hotkeys_lock:
        app_mod._hotkeys_beat.clear()
    yield TestClient(app_mod.app)
    with app_mod._hotkeys_lock:
        app_mod._hotkeys_beat.clear()


def _beat(**over):
    payload = {"pid": 4242, "interval": 10.0,
               "hotkeys": {"speak": "Ctrl+Alt+S", "stop": "Ctrl+Alt+X"},
               "missing": []}
    payload.update(over)
    return payload


# --------------------------------------------------------------------------
# the two routes
# --------------------------------------------------------------------------

def test_nothing_reported_is_not_the_same_as_dead(client):
    """"Never reported" and "stopped reporting" are different facts, and the
    reason has to say which - otherwise both read as "off" and neither tells
    the reader what to do about it."""
    body = client.get("/api/hotkeys/status").json()
    assert body["alive"] is False
    assert body["seconds_ago"] is None
    assert "has reported" in body["reason"]


def test_a_beat_lights_it_and_carries_the_keys(client):
    assert client.post("/api/hotkeys/alive", json=_beat()).status_code == 200
    body = client.get("/api/hotkeys/status").json()
    assert body["alive"] is True
    assert body["pid"] == 4242
    assert body["hotkeys"]["speak"] == "Ctrl+Alt+S"
    assert body["reason"] == "Running."


def test_a_partial_grab_is_its_own_state(client):
    """`speak` up while `summarize` is held by another program is exactly the
    case the reader cannot otherwise discover."""
    client.post("/api/hotkeys/alive", json=_beat(missing=["summarize"]))
    body = client.get("/api/hotkeys/status").json()
    assert body["alive"] is True
    assert body["missing"] == ["summarize"]
    assert "summarize" in body["reason"]


def test_one_missed_beat_is_not_a_death(client):
    client.post("/api/hotkeys/alive", json=_beat(interval=10.0))
    with app_mod._hotkeys_lock:                 # one interval late
        app_mod._hotkeys_beat["at"] = time.time() - 12
    assert client.get("/api/hotkeys/status").json()["alive"] is True


def test_silence_past_the_grace_reads_as_off(client):
    client.post("/api/hotkeys/alive", json=_beat(interval=10.0))
    with app_mod._hotkeys_lock:
        app_mod._hotkeys_beat["at"] = time.time() - 10 * app_mod.HOTKEY_BEAT_GRACE - 5
    body = client.get("/api/hotkeys/status").json()
    assert body["alive"] is False
    assert "No word from" in body["reason"]
    assert body["seconds_ago"] > 0


def test_leaving_turns_the_light_off_at_once(client):
    client.post("/api/hotkeys/alive", json=_beat())
    assert client.get("/api/hotkeys/status").json()["alive"] is True
    client.post("/api/hotkeys/alive", json=_beat(leaving=True))
    assert client.get("/api/hotkeys/status").json()["alive"] is False


def test_an_absurd_interval_cannot_keep_a_corpse_lit(client):
    """The interval is the grace period's unit, so it is clamped."""
    client.post("/api/hotkeys/alive", json=_beat(interval=10 ** 9))
    with app_mod._hotkeys_lock:
        assert app_mod._hotkeys_beat["interval"] == 120.0


def test_an_older_reader_that_only_says_hello_still_lights_it(client):
    assert client.post("/api/hotkeys/alive", json={}).status_code == 200
    body = client.get("/api/hotkeys/status").json()
    assert body["alive"] is True
    assert body["hotkeys"] == {}


def test_the_status_is_never_cached(client):
    client.post("/api/hotkeys/alive", json=_beat())
    r = client.get("/api/hotkeys/status")
    assert "no-store" in r.headers.get("cache-control", "")


def test_a_huge_payload_is_trimmed_not_stored(client):
    client.post("/api/hotkeys/alive", json=_beat(
        hotkeys={f"k{i}": "x" * 500 for i in range(50)},
        missing=["y" * 500] * 50))
    with app_mod._hotkeys_lock:
        assert len(app_mod._hotkeys_beat["hotkeys"]) <= 8
        assert len(app_mod._hotkeys_beat["missing"]) <= 8
        assert all(len(v) <= 32 for v in app_mod._hotkeys_beat["hotkeys"].values())


def test_the_beat_never_writes_user_state(client, tmp_path):
    """Memory only. A restarted server relearns the truth within one beat, and
    the first rule in CLAUDE.md is about what writes to user state."""
    watched = [ROOT / n for n in ("clipboard.json", "pronunciation.json",
                                  "history.jsonl")]
    before = {f: (f.stat().st_mtime_ns if f.exists() else None) for f in watched}
    client.post("/api/hotkeys/alive", json=_beat())
    client.get("/api/hotkeys/status")
    after = {f: (f.stat().st_mtime_ns if f.exists() else None) for f in watched}
    assert before == after


# --------------------------------------------------------------------------
# the sender
# --------------------------------------------------------------------------


# --------------------------------------------------------------------------
# the README tells a user what to look for, so it has to still be true
#
# Every string below is quoted in "When the hotkeys stop working". A log line
# renamed in the code and left alone in the README sends the reader hunting
# for text that no longer exists, which is worse than no documentation.
# --------------------------------------------------------------------------

README = (ROOT / "docs" / "python-program.md").read_text(encoding="utf-8")


# --------------------------------------------------------------------------
# the label the page draws, run for real by node
# --------------------------------------------------------------------------


