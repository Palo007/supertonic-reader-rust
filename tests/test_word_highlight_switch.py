# -*- coding: utf-8 -*-
"""The setting `word_highlight`: off means that the server makes no word rows."""

from __future__ import annotations

import json
import uuid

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


@pytest.fixture
def fake_settings(monkeypatch):
    """Force the two switches without ever writing clipboard.json."""
    real = app_module.read_settings

    def _set(**over):
        monkeypatch.setattr(app_module, "read_settings",
                            lambda: {**real(), **over})

    return _set


# --------------------------------------------------------------------------
# settings plumbing
# --------------------------------------------------------------------------

def test_flag_is_in_the_shared_keys():
    """SHARED_KEYS drives the GET/POST shape; miss it and nothing persists."""
    assert "word_highlight" in app_module.SHARED_KEYS
    assert app_module.SETTINGS_DEFAULTS["word_highlight"] is True


def test_default_is_on(isolated_settings, client):
    """A settings file that never heard of the key still highlights.

    This is the whole compatibility promise: the switch changes nothing at
    all until the reader turns it off.
    """
    assert client.get("/api/settings").json()["word_highlight"] is True


def test_round_trips(isolated_settings, client):
    assert client.post("/api/settings",
                       json={"word_highlight": False}).status_code == 200
    assert client.get("/api/settings").json()["word_highlight"] is False
    assert json.loads(isolated_settings.read_text(
        encoding="utf-8"))["word_highlight"] is False
    client.post("/api/settings", json={"word_highlight": True})
    assert client.get("/api/settings").json()["word_highlight"] is True


def test_the_two_switches_are_independent(isolated_settings, client):
    """Turning the highlight off must not rewrite the mode the reader picked.

    The page greys the accurate box out instead, so turning the highlight
    back on restores their own choice rather than a default.
    """
    client.post("/api/settings",
                json={"word_timing_accurate": True, "word_highlight": False})
    st = client.get("/api/settings").json()
    assert st["word_timing_accurate"] is True
    assert st["word_highlight"] is False


# --------------------------------------------------------------------------
# server lanes go quiet
# --------------------------------------------------------------------------

def test_segment_timings_short_circuits(fake_settings, monkeypatch):
    """Highlight off -> all-[], no backend touched, even in accurate mode."""
    def _boom(*a, **k):                       # pragma: no cover - must not run
        raise AssertionError("a timing backend ran with the highlight off")

    monkeypatch.setattr(app_module, "_piper_word_timings", _boom)
    monkeypatch.setattr(app_module, "_supertonic_word_timings", _boom)
    monkeypatch.setattr(app_module, "_read_timing_rows", _boom)
    fake_settings(word_highlight=False, word_timing_accurate=True)
    parts = ["Hello there.", "Second one."]
    assert app_module._segment_timings(parts, "supertonic:F1", 0,
                                       ["en", "en"], True) == [[], []]


def test_segment_timings_still_validates_the_voice(fake_settings):
    """A bad request stays a bad request: the 400 fires before the gate."""
    fake_settings(word_highlight=False)
    with pytest.raises(Exception) as exc:
        app_module._segment_timings(["Hi."], "F1", 0, ["en"], True)
    assert "engine:voice" in str(exc.value)


def test_timings_route_answers_empty(client, fake_settings, monkeypatch):
    """POST /api/timings -> {"timings": []} before it opens the audio cache.

    Aligning is the most expensive thing this server does per clip, so the
    switch has to stop it, not just hide the result.
    """
    def _boom(*a, **k):                       # pragma: no cover - must not run
        raise AssertionError("the cache was read with the highlight off")

    monkeypatch.setattr(app_module.audio_cache, "get", _boom)
    fake_settings(word_highlight=False, word_timing_accurate=True)
    r = client.post("/api/timings", json={"text": "Hello there.",
                                          "voice": "supertonic:F1",
                                          "lang": "en", "speed": 1.0})
    assert r.status_code == 200, r.text
    assert r.json() == {"timings": []}


def test_timings_route_still_400s_on_a_bad_voice(client, fake_settings):
    """The gate sits AFTER validation, so the old 400s are unchanged."""
    fake_settings(word_highlight=False)
    r = client.post("/api/timings", json={"text": "Hello there.",
                                          "voice": "F1",
                                          "lang": "en", "speed": 1.0})
    assert r.status_code == 400


def test_wants_word_rows_is_the_and_of_both(fake_settings):
    """One helper, so no server lane can read half the answer."""
    assert app_module._wants_word_rows(
        {"word_highlight": True, "word_timing_accurate": True}) is True
    assert app_module._wants_word_rows(
        {"word_highlight": False, "word_timing_accurate": True}) is False
    assert app_module._wants_word_rows(
        {"word_highlight": True, "word_timing_accurate": False}) is False
    # A settings file written before this key existed still means "on".
    assert app_module._wants_word_rows(
        {"word_timing_accurate": True}) is True


# --------------------------------------------------------------------------
# the Kokoro timed run, and the job that paid for rows it could not show
# --------------------------------------------------------------------------

@pytest.fixture
def timed_counter(monkeypatch):
    """Count `synthesize_timed` calls on the ENGINE INSTANCE.

    Instance, not class: an earlier instance patch elsewhere would otherwise
    shadow a class-level one (see tests/test_timing_hotkey.py).
    """
    import numpy as np
    from engines.base import Synth

    n = {"timed": 0}

    def _timed(self, text, voice, lang, **kw):
        n["timed"] += 1
        return (Synth(wav=np.zeros(2400, dtype=np.float32), duration=0.1,
                      sample_rate=24000, backend="CPU", elapsed=0.01), [])

    def _plain(self, text, voice, lang, **kw):
        return Synth(wav=np.zeros(2400, dtype=np.float32), duration=0.1,
                     sample_rate=24000, backend="CPU", elapsed=0.01)

    eng = app_module.engine_for("kokoro:af_heart")
    monkeypatch.setattr(eng, "synthesize_timed", _timed.__get__(eng))
    monkeypatch.setattr(eng, "synthesize", _plain.__get__(eng))
    return n


def _speak(client, counter, tag, **extra):
    """Unique text every run: the audio cache is a real directory on disk."""
    before = counter["timed"]
    body = {"text": f"Highlight probe {tag} {uuid.uuid4().hex} sentence.",
            "voice": "kokoro:af_heart", "lang": "en", **extra}
    assert client.post("/api/speak", json=body).status_code == 200
    return counter["timed"] - before


def test_speak_skips_the_timed_run(client, timed_counter, fake_settings):
    """Highlight off -> no timed synthesis, even with accurate mode on."""
    fake_settings(word_highlight=False, word_timing_accurate=True)
    assert _speak(client, timed_counter, "off") == 0


def test_speak_still_takes_it_with_the_highlight_on(client, timed_counter,
                                                    fake_settings):
    """The gate must not simply kill the feature: this fails if it did."""
    fake_settings(word_highlight=True, word_timing_accurate=True)
    assert _speak(client, timed_counter, "on") > 0


def test_a_job_never_pays_for_word_rows(monkeypatch):
    """`_synth_for_job` must post `timings=False`.

    A job is a file to keep, never a highlighted read, so the timed run — a
    second phonemize per segment plus a rows JSON write — bought nothing.
    It defaulted to True, so accurate mode paid it on every job segment.
    """
    import numpy as np

    seen = {}

    def _fake_synth(text, voice, lang, total_steps, speed, role=None,
                    timings=True):
        seen["timings"] = timings
        return np.zeros(10, dtype="float32"), 0.1, 0.01, "CPU"

    monkeypatch.setattr(app_module, "synthesize", _fake_synth)
    monkeypatch.setattr(app_module, "warm_cpu_engine", lambda: None)
    app_module._synth_for_job("Hello there.", "kokoro:af_heart", "en", 8, 1.0)
    assert seen["timings"] is False


# --------------------------------------------------------------------------
# the page
# --------------------------------------------------------------------------


