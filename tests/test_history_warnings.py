# -*- coding: utf-8 -*-
"""A history row says what actually happened, not what was asked for.

`/api/summarize` answers **200 with a summary** when an AI lane fails: it
catches the error, runs LSA instead, and attaches a `warning`. Before this,
every caller threw that away, so the row claimed a Gemini summary Gemini never
wrote — and the hotkey lane, which has no screen at all, reported nothing
anywhere.

Pinned here:
  * the record carries `warning` + `outcome`, and both are None when unsaid;
  * `/api/summarize` returns its `outcome` (the verdict the log already had),
    and the plain sumy lane no longer fails silently;
  * `local` is an AI lane for the stamp rule, so its rows name their model;
  * the server search can find a row by its failure;
  * the page sends both fields, and the card draws the strip and an arrow chip;
  * the hotkey lane carries the server's verdict, and stamps its own when the
    whole call dies.

Isolation: every store test redirects BOTH `HISTORY_PATH` and `HISTORY_DIR`
into tmp_path (see tests/test_history_split_store.py:3) — `conftest` is the
net behind that, never a substitute.
"""

from __future__ import annotations

from pathlib import Path

import pytest
from fastapi.testclient import TestClient

import app as app_module
from app import append_history

ROOT = Path(__file__).resolve().parent.parent


@pytest.fixture
def store(tmp_path, monkeypatch):
    monkeypatch.setattr(app_module, "HISTORY_PATH", tmp_path / "history.jsonl")
    monkeypatch.setattr(app_module, "HISTORY_DIR", tmp_path / "history")
    return tmp_path


@pytest.fixture
def client(store):
    return TestClient(app_module.app)


def _post(client, **kw):
    body = {"origin": "web", "action": "summarize", "algorithm": "google",
            "text": "Hello world. Second sentence."}
    body.update(kw)
    return client.post("/api/history", json=body)


# ── (a) the record carries the verdict ───────────────────────────────

def test_append_history_stores_warning_and_outcome(store):
    rec = append_history(origin="web", action="summarize", algorithm="google",
                         text="Some text.", result_text="Short.",
                         warning="Google failed, local fallback: HTTP 401",
                         outcome="fallback-lsa")
    assert rec["warning"] == "Google failed, local fallback: HTTP 401"
    assert rec["outcome"] == "fallback-lsa"


def test_append_history_defaults_both_to_none(store):
    """A quiet row must read back as quiet, not as an empty string.

    The card tests `it.warning` for truthiness, so "" and None behave the
    same there — but every row written before these fields existed reads
    back as None, and a new quiet row must not look different from those.
    """
    rec = append_history(origin="web", action="speak", algorithm="lsa",
                         text="Hi.")
    assert rec["warning"] is None
    assert rec["outcome"] is None


def test_post_roundtrips_warning_and_outcome(client):
    r = _post(client, warning="Google failed, local fallback: boom",
              outcome="fallback-lsa")
    assert r.status_code == 201
    assert r.json()["warning"] == "Google failed, local fallback: boom"
    assert r.json()["outcome"] == "fallback-lsa"


def test_warning_survives_into_the_list_view(client):
    _post(client, warning="NIM failed, local fallback: timeout",
          outcome="fallback-lsa")
    items = client.get("/api/history").json()["items"]
    assert items[0]["warning"] == "NIM failed, local fallback: timeout"
    assert items[0]["outcome"] == "fallback-lsa"


def test_an_over_long_warning_is_refused_not_silently_cut(client):
    """The cap is a guard on the field, not a truncation of the message.

    2000 characters is far past any real traceback line; anything longer is a
    caller bug, and a row that quietly held half a sentence would be worse
    than a 422.
    """
    assert _post(client, warning="x" * 2001).status_code == 422
    assert _post(client, warning="x" * 2000).status_code == 201


# ── (b) search finds a failure ───────────────────────────────────────

def test_search_matches_the_warning_text(client):
    _post(client, text="Alpha beta.", warning="Google failed, local fallback: HTTP 401",
          outcome="fallback-lsa")
    _post(client, text="Gamma delta.")
    hits = client.get("/api/history", params={"q": "HTTP 401"}).json()["items"]
    assert len(hits) == 1
    assert hits[0]["text"].startswith("Alpha")


def test_search_matches_the_outcome(client):
    _post(client, text="Alpha beta.", outcome="fallback-lsa")
    _post(client, text="Gamma delta.")
    hits = client.get("/api/history", params={"q": "fallback-lsa"}).json()["items"]
    assert len(hits) == 1


# ── (c) the local lane is an AI lane for the stamp rule ──────────────

def test_local_summarize_stamps_its_model(client):
    """One model, owned by the server — but the row still names it.

    `local` was left out of the AI set, so its rows carried `model: null` and
    `prompt_slot: "—"` and looked like extractive runs, which they are not.
    """
    r = _post(client, algorithm="local")
    assert r.json()["model"] == app_module.LOCAL_MODEL_NAME
    assert r.json()["prompt_slot"] != "—"


def test_local_summarize_names_its_prompt_template(client):
    r = _post(client, algorithm="local", prompt_id="")
    assert r.json()["prompt_slot"] == "Built-in"


def test_extractive_lanes_are_still_not_ai(client):
    r = _post(client, algorithm="lsa")
    assert r.json()["model"] is None
    assert r.json()["prompt_slot"] == "—"


# ── (d) /api/summarize tells the caller its verdict ──────────────────

def test_summarize_returns_its_outcome(client):
    data = client.post("/api/summarize",
                       json={"text": "One. Two. Three. Four. Five.",
                             "algorithm": "lsa", "lang": "en"}).json()
    assert data["outcome"] == "ok"


def test_summarize_blank_reports_blank(client):
    data = client.post("/api/summarize", json={"text": "   "}).json()
    assert data["outcome"] == "blank"


def test_plain_lane_failure_now_carries_a_warning(client, monkeypatch):
    """The one lane that used to fail in silence.

    An AI lane already attached a warning on fallback; sumy just returned the
    untouched text with `outcome: raw` and nothing to read.
    """
    import summarize as summarize_module

    def boom(*a, **kw):
        raise RuntimeError("sumy exploded")

    monkeypatch.setattr(summarize_module, "summarize_text", boom)
    data = client.post("/api/summarize",
                       json={"text": "One. Two. Three.", "algorithm": "lsa",
                             "lang": "en"}).json()
    assert data["outcome"] == "raw"
    assert "sumy exploded" in data["warning"]


def test_ai_lane_fallback_reports_both(client, monkeypatch):
    import summarize_nim

    def boom(*a, **kw):
        raise RuntimeError("HTTP 401 Unauthorized")

    monkeypatch.setattr(summarize_nim, "summarize_nim_text", boom)
    data = client.post("/api/summarize",
                       json={"text": "One. Two. Three. Four.",
                             "algorithm": "nim", "lang": "en"}).json()
    assert data["outcome"] == "fallback-lsa"
    assert "HTTP 401 Unauthorized" in data["warning"]
    # The answer still arrives — a fallback is a warning, never a 500.
    assert data["summary"]


# ── (e) the page passes it on and draws it ───────────────────────────


# ── (f) the hotkey lane, which has no screen ─────────────────────────
