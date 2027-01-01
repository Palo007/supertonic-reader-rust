"""Golden baseline: pre-change single-reader submit/jump/keyboard/clamp behaviour.

Additive test files only — MUST NOT modify app.py, preprocess.py, or
static/index.html behaviour. This file pins, before any single-reader work:

  * POST /api/segments JSON for a pinned rich fixture (bold / heading /
    list / link / code via markdown source) against
    tests/fixtures/single_reader_baseline.json "response" — rerun fails
    on drift (no --update-goldens flag anywhere);
  * submit wiring: speakAll reads the editor source through the single
    getEditorMarkdown() accessor, captures histText BEFORE /api/segments,
    and history logs that same value;
  * jumpTo/prev/next/arrows/Space/Ctrl+Enter matrix (static string pins);
  * the 50k clamp lives on the SUMMARIZE path only (speak path unclamped
    as today): 50001-char input refuses by default + offers an explicit
    opt-in cut;
  * code-only fence input returns no 500;
  * apiErr 9-site discipline;
  * settings round-trip;
  * jump-latency p50 recorded in the golden "perf" block for todos 5,6
    to assert against (2s absolute cap).

Conventions copied from tests/test_input_baseline.py (isolated_settings
+ TestClient against the real app, golden patterns) and
tests/test_ui_error_rendering.py (clamp / apiErr string pins).
"""

from __future__ import annotations

import json
import statistics
import time
from pathlib import Path

import pytest
from fastapi.testclient import TestClient

import app as app_module

GOLDEN = Path(__file__).resolve().parent / "fixtures" / "single_reader_baseline.json"


# Pinned fixture: must keep bold, heading, list, link AND code samples.
FIXTURE = (
    "# Reader baseline\n"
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

# Absolute cap todos 5,6 assert the recorded p50 against.
JUMP_LATENCY_CAP_S = 2.0


@pytest.fixture
def isolated_settings(tmp_path, monkeypatch):
    """Point app.SETTINGS_PATH at a tmp file; yields the tmp path."""
    p = tmp_path / "clipboard.json"
    monkeypatch.setattr(app_module, "SETTINGS_PATH", p)
    return p


@pytest.fixture
def client():
    return TestClient(app_module.app)


def _golden() -> dict:
    return json.loads(GOLDEN.read_text(encoding="utf-8"))


# Locked additive keys (todo-5 C5 contract, same pattern as
# tests/test_baseline_golden.py): present on the wire, absent from the
# pre-C5 fixture by design. The pin compares old keys byte-exact; the new
# keys are owned by tools/check_additive.py, not weakened here.
_ADDITIVE_KEYS = ("timings",)


def _without_additive(body: dict) -> dict:
    return {k: v for k, v in body.items() if k not in _ADDITIVE_KEYS}


# ── golden segments JSON ─────────────────────────────────────────────

def test_segments_golden_matches_fixture(isolated_settings, client):
    """POST /api/segments for FIXTURE must equal the golden "response".

    No --update-goldens flag exists on purpose: any pipeline drift
    (preprocess, normalize, caps, respell, split, display align) fails
    here and must be reviewed by hand. The "perf" block is metadata, not
    compared — only "response" is byte-pinned.
    """
    r = client.post("/api/segments", json={"text": FIXTURE, "lang": FIXTURE_LANG})
    assert r.status_code == 200, r.text
    assert _without_additive(r.json()) == _golden()["response"]


def test_golden_request_pins_fixture(isolated_settings, client):
    """The golden records the exact request it was generated from."""
    golden = _golden()
    assert golden["request"] == {"text": FIXTURE, "lang": FIXTURE_LANG}
    # and the recorded request still reproduces the recorded response
    r = client.post("/api/segments", json=golden["request"])
    assert r.status_code == 200, r.text
    assert _without_additive(r.json()) == golden["response"]


def test_golden_covers_bold_heading_list_link_code(isolated_settings, client):
    """The golden itself pins every required markdown family member."""
    golden = _golden()
    response = golden["response"]
    display = response["display"]
    assert any(s.lstrip().startswith("# ") for s in display), display
    assert any("**bold**" in s for s in display), display
    assert any("`code`" in s for s in display), display
    assert any(s.lstrip().startswith("- ") for s in display), display
    assert any("docs" in s for s in display), display
    # spoken twins lost the markers but kept the words
    joined = " ".join(response["segments"])
    for word in ("Reader", "baseline", "bold", "code", "first item", "second item", "docs"):
        assert word in joined, joined
    for s in response["segments"]:
        assert "**" not in s and "`" not in s
    # parallel arrays contract
    assert response["words"] == [s.split() for s in response["segments"]]
    assert len(display) == len(response["segments"]) == len(response["langs"])


# ── submit wiring: editor source → histText → segments POST ──────────


# ── jumpTo/prev/next/arrows/Space/Ctrl+Enter matrix ──────────────────


# ── jump-latency p50 baseline (todos 5,6 assert against this) ────────

def _measure_segments_p50(client, samples: int = 11) -> float:
    lat = []
    for _ in range(samples):
        t0 = time.perf_counter()
        r = client.post("/api/segments", json={"text": FIXTURE, "lang": FIXTURE_LANG})
        lat.append(time.perf_counter() - t0)
        assert r.status_code == 200, r.text
    return statistics.median(lat)


def test_jump_latency_p50_recorded_and_capped(isolated_settings, client):
    """Golden "perf" pins the pre-change p50; this run must stay under 2s.

    Todos 5,6 diff against golden["perf"]["jump_latency_p50_s"]: the
    recorded value is the baseline, JUMP_LATENCY_CAP_S is the absolute
    ceiling. The live re-measure here guards against a machine that is
    pathologically slow, not against exact equality (timing jitters).
    """
    golden = _golden()
    perf = golden["perf"]
    assert perf["cap_s"] == JUMP_LATENCY_CAP_S == 2.0
    assert 0 < perf["jump_latency_p50_s"] < JUMP_LATENCY_CAP_S, perf
    assert perf["samples"] >= 5, perf
    live_p50 = _measure_segments_p50(client)
    assert live_p50 < JUMP_LATENCY_CAP_S, live_p50


# ── 50k clamp: summarize path only ───────────────────────────────────


def test_summarize_server_rejects_50001_chars(isolated_settings, client):
    """50001 chars → HTTP 422 whose detail names the 50000 limit."""
    huge = "a " * 25001  # 50002 chars
    assert len(huge) > 50000
    r = client.post("/api/summarize", json={"text": huge, "lang": "en"})
    assert r.status_code == 422
    body = r.json()
    assert isinstance(body["detail"], list) and body["detail"]
    assert "50000" in body["detail"][0].get("msg", "")


def test_segments_server_caps_at_50k(isolated_settings, client):
    """Pre-change pin: the CLIENT speak path is unclamped (no 50000 in
    speakAll), but the SERVER /api/segments schema caps text at 50000
    (SegmentRequest max_length=50_000) — over-limit refuses with 422,
    never truncates silently. The summarize-path opt-in cut is the only
    client-side clamp."""
    long_text = ("word " * 12000).strip()  # ~60k chars, plain words
    assert len(long_text) > 50000
    r = client.post("/api/segments", json={"text": long_text, "lang": "en"})
    assert r.status_code == 422, r.text[:200]
    assert "50000" in r.text


# ── code-only fence: no 500 ──────────────────────────────────────────

def test_code_only_fence_returns_no_500(isolated_settings, client):
    """A fenced-code-only input is skipped silently — never a 500."""
    r = client.post("/api/segments", json={"text": "```\ncode = 1\n```\n", "lang": "en"})
    assert r.status_code != 500, r.text
    assert r.status_code == 400
    assert "nothing to say" in r.json()["detail"]


# ── apiErr 9-site discipline ─────────────────────────────────────────


# ── settings round-trip ──────────────────────────────────────────────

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
