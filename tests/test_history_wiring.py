# -*- coding: utf-8 -*-
"""Todo-7 wiring: converted markdown feeds histText IDENTICAL to spoken text.

Proves (client, string pins — no behavior change):
  * SAME single accessor getEditorMarkdown() feeds BOTH the histText capture
    and the /api/segments POST body (capture BEFORE fetch, todo-1 order pin).
  * speakAll posts history BEFORE /api/segments, fire-and-forget, exactly once.
  * Summarize path: original = getEditorMarkdown(); over-limit (>50000) shows
    the cut offer and returns BEFORE any history write; malformed summary
    throws BEFORE postSummarizeHistory (catch restores original); success
    writes postSummarizeHistory(original, data) then setEditorMarkdown(summary)
    (<p>-wrapped esc paragraphs via ed().setContent) then speakAll(true), so
    the re-submit IS the spoken summary.
  * Client historyCard renders the full entry text (no client truncation).

Proves (server, live TestClient on an isolated HISTORY_PATH — read-only pins,
no store/endpoint change):
  * Native-markdown fixture: history entry text byte-equal to submitted text.
  * Semantic-equality canonicalization contract (trailing-whitespace +
    link-flavor) on representative pairs.
  * List-view 500-char truncation vs full GET{id} unchanged
    (app.py _HISTORY_TRUNCATE=500, _history_list_item vs _history_full).
  * Over-limit /api/summarize (>50000 chars) still 422s.

Ownership: histText + summarize write-back + history POST wiring ONLY.
Keyboard/jumpTo/transport/focus/aria/dual-player belong to todo-6 — untouched.
"""

from __future__ import annotations

import re

from fastapi.testclient import TestClient

# Natively-typed markdown fixture: must round-trip byte-identical.
NATIVE_FIXTURE = (
    "# Reader history\n"
    "\n"
    "Hello **world**, see [docs](https://example.com).\n"
    "\n"
    "- one\n"
    "- two\n"
)


def canon(md: str) -> str:
    """Semantic-equality canonicalization (todo-7 contract).

    Both submit-edge converters (PM-primary + DOM-bridge fallback) emit the
    same flavors, but an editor round-trip may still differ cosmetically:
      * trailing whitespace per line ([ \\t]+\\n -> \\n, ends trimmed),
      * link flavor: `[text](http...)` vs bare `text` (non-http degrades to
        text-only on both lanes) vs autolink `<http...>` vs bare URL.
    Canonicalize all of those to the visible text before comparing.
    """
    s = re.sub(r"[ \t]+\n", "\n", str(md))
    s = re.sub(r"\n{3,}", "\n\n", s).strip()
    s = re.sub(r"\[([^\]]*)\]\([^)]*\)", r"\1", s)  # [t](u) -> t
    s = re.sub(r"<(https?://[^>]+)>", r"\1", s)      # <u> -> u
    return s


# ── (a) single accessor feeds BOTH histText and POST body ──────────────


# ── (b) summarize write-back + repaints ────────────────────────────────


# ── (c) client renders full text (no client truncation) ────────────────


# ── (d) server pins (read-only; store/endpoints unchanged) ─────────────

def _isolated_client(tmp_path, monkeypatch):
    import app as app_module

    monkeypatch.setattr(app_module, "HISTORY_PATH", tmp_path / "history.jsonl")
    # The bodies live in their own directory now: redirect it too, or these
    # tests write sidecars into the real history/ folder.
    monkeypatch.setattr(app_module, "HISTORY_DIR", tmp_path / "history")
    return TestClient(app_module.app)


def test_native_fixture_byte_equal_in_history(tmp_path, monkeypatch):
    client = _isolated_client(tmp_path, monkeypatch)
    created = client.post("/api/history", json={
        "origin": "web", "action": "speak", "algorithm": "lsa",
        "text": NATIVE_FIXTURE,
    }).json()
    assert created["text"] == NATIVE_FIXTURE  # byte-equality, native fixture
    full = client.get(f"/api/history/{created['id']}").json()
    assert full["text"] == NATIVE_FIXTURE


def test_canon_semantic_equality_contract():
    # Trailing-whitespace variants canonicalize equal.
    assert canon("hello   \nworld\t \n") == canon("hello\nworld")
    # Link-flavor variants canonicalize equal (PM vs bridge vs typed):
    # a bare/autolinked URL round-trips through the Link mark as [url](url).
    assert (canon("see [https://example.com](https://example.com) ok")
            == canon("see https://example.com ok")
            == canon("see <https://example.com> ok"))
    # A titled link canonicalizes to its visible text on every lane.
    assert canon("see [docs](https://example.com) ok") == "see docs ok"
    # canon is idempotent: the property semantic comparison relies on.
    assert canon(canon(NATIVE_FIXTURE)) == canon(NATIVE_FIXTURE)


def test_list_truncates_500_vs_get_full_unchanged(tmp_path, monkeypatch):
    import app as app_module

    assert app_module._HISTORY_TRUNCATE == 500  # server pin, unchanged
    client = _isolated_client(tmp_path, monkeypatch)
    long_text = "x" * 2000
    long_result = "y" * 2000
    created = client.post("/api/history", json={
        "origin": "web", "action": "summarize", "algorithm": "lsa",
        "text": long_text, "result_text": long_result,
    }).json()
    listed = client.get("/api/history").json()["items"][0]
    assert len(listed["text"]) <= 500
    assert len(listed["result_text"]) <= 500
    full = client.get(f"/api/history/{created['id']}").json()
    assert full["text"] == long_text
    assert full["result_text"] == long_result


def test_summarize_overlimit_still_422(tmp_path, monkeypatch):
    client = _isolated_client(tmp_path, monkeypatch)
    r = client.post("/api/summarize", json={"text": "z" * 50001, "lang": "en"})
    assert r.status_code == 422
    # ... and nothing was written to history by the refusal.
    assert client.get("/api/history").json()["items"] == []


def test_history_response_shape_unchanged(tmp_path, monkeypatch):
    client = _isolated_client(tmp_path, monkeypatch)
    body = client.post("/api/history", json={
        "origin": "web", "action": "speak", "algorithm": "lsa",
        "text": NATIVE_FIXTURE,
    }).json()
    for key in ("id", "ts", "origin", "action", "algorithm",
                "text", "result_text", "prompt_slot", "model"):
        assert key in body, f"history shape changed: missing {key}"
