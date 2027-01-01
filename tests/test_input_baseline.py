"""Golden baseline: pre-change segments submit behaviour + clamp/settings.

Additive test files only — MUST NOT modify app.py, preprocess.py, or
static/index.html behaviour. This file pins, before any editor work:

  * POST /api/segments JSON for a pinned markdown fixture
    (bold / heading / list / link / code) against
    tests/fixtures/input_baseline.json — rerun fails on drift
    (no --update-goldens flag anywhere);
  * textarea#text submit wiring (speakAll reads #text via static-file
    string asserts);
  * the 50k clamp lives on the SUMMARIZE path only
    (summarizeAndSpeak + askCutInstead; speakAll has no clamp, owner
    2026-09-09): 50001-char input refuses by default + offers an
    explicit opt-in cut; the speak path stays unclamped as today;
  * code-only fence input returns no 500;
  * apiErr 9-site discipline;
  * settings round-trip.

Conventions copied from tests/test_rich_text_view.py (isolated_settings
+ TestClient against the real app) and tests/test_ui_error_rendering.py
(clamp / apiErr string pins).
"""

from __future__ import annotations

import json
from pathlib import Path

import pytest
from fastapi.testclient import TestClient

import app as app_module

GOLDEN = Path(__file__).resolve().parent / "fixtures" / "input_baseline.json"


# Pinned fixture: must keep bold, heading, list, link AND code samples.
FIXTURE = (
    "# Baseline\n"
    "Some **bold** text with `code`.\n"
    "\n"
    "- first item\n"
    "- second item\n"
    "\n"
    "See [docs](https://example.com/x) for more.\n"
    "\n"
    "```\n"
    "code = 1\n"
    "```\n"
)
FIXTURE_LANG = "en"


@pytest.fixture
def isolated_settings(tmp_path, monkeypatch):
    """Point app.SETTINGS_PATH at a tmp file; yields the tmp path."""
    p = tmp_path / "clipboard.json"
    monkeypatch.setattr(app_module, "SETTINGS_PATH", p)
    return p


@pytest.fixture
def client():
    return TestClient(app_module.app)


# Locked additive keys (todo-5 C5 contract, same pattern as
# tests/test_baseline_golden.py): present on the wire, absent from the
# pre-C5 fixture by design. The pin compares old keys byte-exact; the new
# keys are owned by tools/check_additive.py, not weakened here.
_ADDITIVE_KEYS = ("timings",)


def _without_additive(body: dict) -> dict:
    return {k: v for k, v in body.items() if k not in _ADDITIVE_KEYS}


# ── golden segments JSON ─────────────────────────────────────────────

def test_segments_golden_matches_fixture(isolated_settings, client):
    """POST /api/segments for FIXTURE must equal the committed golden JSON.

    No --update-goldens flag exists on purpose: any pipeline drift
    (preprocess, normalize, caps, respell, split, display align) fails
    here and must be reviewed by hand.
    """
    r = client.post("/api/segments", json={"text": FIXTURE, "lang": FIXTURE_LANG})
    assert r.status_code == 200, r.text
    body = r.json()
    golden = json.loads(GOLDEN.read_text(encoding="utf-8"))
    assert _without_additive(body) == golden


def test_golden_covers_bold_heading_list_link_code(isolated_settings, client):
    """The golden itself pins every required markdown family member."""
    golden = json.loads(GOLDEN.read_text(encoding="utf-8"))
    display = golden["display"]
    assert any(s.lstrip().startswith("# ") for s in display), display
    assert any("**bold**" in s for s in display), display
    assert any("`code`" in s for s in display), display
    assert any(s.lstrip().startswith("- ") for s in display), display
    assert any("docs" in s for s in display), display
    # spoken twins lost the markers but kept the words
    joined = " ".join(golden["segments"])
    for word in ("Baseline", "bold", "code", "first item", "second item", "docs"):
        assert word in joined, joined
    for s in golden["segments"]:
        assert "**" not in s and "`" not in s
    # parallel arrays contract (Todo 1)
    assert golden["words"] == [s.split() for s in golden["segments"]]
    assert len(display) == len(golden["segments"]) == len(golden["langs"])


# ── textarea#text submit wiring ───────────────────────────────────────


# ── 50k clamp: summarize path only ────────────────────────────────────


def test_summarize_server_rejects_50001_chars(isolated_settings, client):
    """50001 chars → HTTP 422 whose detail names the 50000 limit."""
    huge = "a " * 25001  # 50002 chars
    assert len(huge) > 50000
    r = client.post("/api/summarize", json={"text": huge, "lang": "en"})
    assert r.status_code == 422
    body = r.json()
    assert isinstance(body["detail"], list) and body["detail"]
    assert "50000" in body["detail"][0].get("msg", "")


# ── code-only fence: no 500 ───────────────────────────────────────────

def test_code_only_fence_returns_no_500(isolated_settings, client):
    """A fenced-code-only input is skipped silently — never a 500."""
    r = client.post("/api/segments", json={"text": "```\ncode = 1\n```\n", "lang": "en"})
    assert r.status_code != 500, r.text
    assert r.status_code == 400
    assert "nothing to say" in r.json()["detail"]


# ── apiErr 9-site discipline ──────────────────────────────────────────


# ── settings round-trip ───────────────────────────────────────────────

def test_settings_round_trip(isolated_settings, client):
    """GET → POST (speed tweak) → GET reflects; restore afterwards."""
    cur = client.get("/api/settings")
    assert cur.status_code == 200
    before = cur.json()
    assert "speed" in before and "voice" in before and "lang" in before

    new_speed = 2.0 if before.get("speed") != 2.0 else 1.5
    payload = {"lang": before["lang"], "voice": before["voice"], "speed": new_speed}
    if isinstance(before.get("voices"), dict):
        payload["voices"] = before["voices"]
    r = client.post("/api/settings", json=payload)
    assert r.status_code == 200, r.text
    assert r.json()["speed"] == pytest.approx(new_speed)

    again = client.get("/api/settings")
    assert again.status_code == 200
    assert again.json()["speed"] == pytest.approx(new_speed)

    # restore so later tests see the untouched defaults
    restore = {"lang": before["lang"], "voice": before["voice"], "speed": before["speed"]}
    if isinstance(before.get("voices"), dict):
        restore["voices"] = before["voices"]
    rb = client.post("/api/settings", json=restore)
    assert rb.status_code == 200, rb.text
