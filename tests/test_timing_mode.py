# -*- coding: utf-8 -*-
"""The setting `word_timing_accurate`: default, save and load."""

from __future__ import annotations

import json

import pytest
from fastapi.testclient import TestClient

import app as app_module

@pytest.fixture
def isolated_settings(tmp_path, monkeypatch):
    p = tmp_path / "clipboard.json"
    monkeypatch.setattr(app_module, "SETTINGS_PATH", p)
    return p


@pytest.fixture
def client():
    return TestClient(app_module.app)


def test_flag_is_in_the_shared_keys():
    """SHARED_KEYS drives GET/POST shape; miss it and the toggle persists nowhere."""
    assert "word_timing_accurate" in app_module.SHARED_KEYS
    assert app_module.SETTINGS_DEFAULTS["word_timing_accurate"] is False


def test_settings_default_is_fast_off(isolated_settings, client):
    """Fresh settings file -> GET reports word_timing_accurate False (fast)."""
    r = client.get("/api/settings")
    assert r.status_code == 200, r.text
    assert r.json()["word_timing_accurate"] is False


def test_settings_round_trip_persist_true(isolated_settings, client):
    r = client.post("/api/settings", json={"word_timing_accurate": True})
    assert r.status_code == 200, r.text
    assert r.json()["word_timing_accurate"] is True

    r = client.get("/api/settings")
    assert r.json()["word_timing_accurate"] is True
    assert json.loads(isolated_settings.read_text(encoding="utf-8"))[
        "word_timing_accurate"
    ] is True

    r = client.post("/api/settings", json={"word_timing_accurate": False})
    assert r.status_code == 200, r.text
    assert r.json()["word_timing_accurate"] is False
    assert client.get("/api/settings").json()["word_timing_accurate"] is False


def test_unknown_field_does_not_break_settings(isolated_settings, client):
    """A POST carrying an unknown field stays 200 and still persists the flag."""
    r = client.post(
        "/api/settings",
        json={"word_timing_accurate": True, "no_such_flag_xyz": 1},
    )
    assert r.status_code == 200, r.text
    assert client.get("/api/settings").json()["word_timing_accurate"] is True


# --- fast estimate, run by node against the REAL page functions -------------
#
# The harness slices `timingMode`/`isAccurateTiming`/`pipeEstimateTimings` +
# `displayWordsOf`, `measuredSegDur`, `pipeSplice` and `pipeFetchTimings` out
# of static/index.html (pattern from tests/test_word_map_js.py) and drives
# them with stubbed $, AUD, GlobalClock and fetch.


