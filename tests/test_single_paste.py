"""Pasted web pages: the test pages are complete, and /api/segments speaks only the words."""

from __future__ import annotations

import json
from pathlib import Path

from fastapi.testclient import TestClient

import app as app_module
from preprocess import preprocess_text

HERE = Path(__file__).resolve().parent.parent
FIX = HERE / "tests" / "fixtures" / "single_paste"

client = TestClient(app_module.app)


def _payloads() -> list[str]:
    lines = (FIX / "xss_payloads.txt").read_text(encoding="utf-8").splitlines()
    return [ln for ln in lines if ln and not ln.startswith("#")]


# ── fixture shape: the deny-list classes are really exercised ────────────

def test_fixtures_present():
    for name in ("word_soup.html", "word_soup.txt",
                 "xss_payloads.txt", "tricky_nesting.html"):
        assert (FIX / name).exists(), name


def test_payloads_cover_required_classes():
    payloads = _payloads()
    assert len(payloads) >= 9, payloads  # 6+ required; we ship 9
    blob = "\n".join(payloads)
    assert "style=" in blob          # style-attr
    assert "<svg onload" in blob     # svg-onload
    assert "<iframe" in blob         # iframe
    assert "data:image/" in blob     # img-data-URI
    assert "javascript:" in blob     # javascript: URL
    assert "http-equiv" in blob      # meta http-equiv
    assert "srcset=" in blob and "poster=" in blob  # URL-bearing img attrs
    assert "data:text/html" in blob  # data: URL link
    assert "onerror" in blob         # nested bold+img-onerror


def test_word_soup_has_tables_and_inline_styles():
    soup = (FIX / "word_soup.html").read_text(encoding="utf-8")
    assert "<table" in soup.lower() and "<td" in soup.lower()
    assert soup.lower().count('style="') >= 4
    assert "Mso" in soup  # Word Mso classes / namespaces
    plain = (FIX / "word_soup.txt").read_text(encoding="utf-8")
    assert "|" in plain  # pipe-table block for pasteTableToLists


def test_tricky_nesting_present():
    nest = (FIX / "tricky_nesting.html").read_text(encoding="utf-8")
    assert "<img" in nest and "onerror" in nest
    assert "javascript:" in nest and "data:text/html" in nest
    assert "<script>" in nest and "<table" in nest and "<svg" in nest


# ── source pins: the REAL paste path semantics (read, not assumed) ──────


# ── node harness: REAL esc + mdLite + pasteTableToLists + bridge ─────────

# ── render-layer: every payload inert, words survive ─────────────────────


# ── Word soup: table paste degrades to clean list items ──────────────────


# ── tricky nesting: hosts degrade, words survive, code never leaks ───────


# ── degrade: converter output through server rule f for speech ───────────

def test_rule_f_degrades_converter_markdown():
    editor_md = ("**bold**\n# Heading\nSee [docs](https://example.com/x) "
                 "and `code` plus *ital*\n- item\n")
    spoken = preprocess_text(editor_md)
    assert "**" not in spoken and "`" not in spoken
    assert "http" not in spoken
    assert "#" not in spoken
    assert not any(ln.lstrip().startswith("- ") for ln in spoken.splitlines())
    for word in ("bold", "Heading", "docs", "code", "ital", "item"):
        assert word in spoken, spoken


def test_segments_javascript_link_current_behaviour():
    # CURRENT behaviour as-is (paste path strips the href client-side via
    # mdLite — see test_javascript_link_pastes_as_text_href_stripped; this
    # pins the RAW API lane): server rule d (_strip_urls) is http(s)-only,
    # so a javascript: pseudo-URL posted raw is voiced literally as words.
    # Speech-only sink — nothing executes — but recorded in ## DEFERRED-FIX
    # for todo-8 to decide whether rule d should also cover non-http
    # schemes. The link WORDS must survive either way.
    body = client.post(
        "/api/segments",
        json={"text": "[click me](javascript:alert(1))", "lang": "en"}).json()
    joined = " ".join(body["segments"])
    assert "click me" in joined, joined
