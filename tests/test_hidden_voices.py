"""`hidden_voices`: the voices kept out of the Voice menus.

The list rides /api/settings as its own PATCH, so a full slider save that does
not send it must leave it alone, and junk in it must be cleaned, not stored.
"""
from __future__ import annotations

import json

from fastapi.testclient import TestClient

import app as app_module


def _client(tmp_path, monkeypatch):
    monkeypatch.setattr(app_module, "SETTINGS_PATH", tmp_path / "clipboard.json")
    return TestClient(app_module.app)


def test_default_hides_only_the_gemini_voices(tmp_path, monkeypatch):
    # Each Gemini read spends a free request, so those 30 start hidden.
    client = _client(tmp_path, monkeypatch)
    hv = client.get("/api/settings").json()["hidden_voices"]
    assert len(hv) == 30 and all(n.startswith("gemini:") for n in hv)


def test_round_trip_and_other_saves_keep_it(tmp_path, monkeypatch):
    client = _client(tmp_path, monkeypatch)
    names = ["kokoro:jf_alpha", "kokoro:zf_xiaobei"]
    assert client.post("/api/settings", json={"hidden_voices": names}).status_code == 200
    assert client.post("/api/settings", json={"speed": 1.4}).status_code == 200
    got = client.get("/api/settings").json()
    assert got["hidden_voices"] == names
    assert got["speed"] == 1.4


def test_duplicates_and_blanks_are_dropped(tmp_path, monkeypatch):
    client = _client(tmp_path, monkeypatch)
    sent = ["kokoro:jf_alpha", " ", "kokoro:jf_alpha", "piper:x"]
    r = client.post("/api/settings", json={"hidden_voices": sent})
    assert r.status_code == 200
    assert r.json()["hidden_voices"] == ["kokoro:jf_alpha", "piper:x"]


# --- the page half, run for real by node ----------------------------------
# Same arrangement as tests/test_voice_mix_js.py: the block between the
# ==hidden-voices== markers is extracted and its pure helpers are called.

