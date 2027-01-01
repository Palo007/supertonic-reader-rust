"""Markdown from the editor goes through /api/segments and no mark is spoken."""

from __future__ import annotations

import json

import pytest
from fastapi.testclient import TestClient

import app as app_module
from preprocess import preprocess_text

# ── paste-layer: plain-text capture pinned by JS-source asserts ──────────


# ── node harness: the REAL esc + mdLite + pasteTableToLists ──────────────


# ── render-layer: zero survivors across 6+ payloads ──────────────────────


# ── table converter pinned on fixtures ──────────────────────────────────


# ── round-trip: semantic stability per the documented rule ───────────────

# ── esc()-first handling not weakened for any sink ──────────────────────


# ── degrade: editor markdown through preprocess rule f ──────────────────

def test_rule_f_degrades_toolbar_markdown():
    editor_md = "**bold**\n# Heading\n[x](http://y) and `code` plus *ital*\n- item\n"
    spoken = preprocess_text(editor_md)
    assert "**" not in spoken and "`" not in spoken
    assert "http" not in spoken
    assert "#" not in spoken
    assert not any(ln.lstrip().startswith("- ") for ln in spoken.splitlines())
    for word in ("bold", "Heading", "code", "ital", "item"):
        assert word in spoken, spoken


@pytest.fixture
def isolated_settings(tmp_path, monkeypatch):
    p = tmp_path / "clipboard.json"
    monkeypatch.setattr(app_module, "SETTINGS_PATH", p)
    return p


@pytest.fixture
def client():
    return TestClient(app_module.app)


def test_segments_degrade_editor_markdown_end_to_end(isolated_settings, client):
    editor_md = "**bold**\n# Heading\nSee [docs](https://example.com/x).\n`code`\n"
    body = client.post("/api/segments", json={"text": editor_md, "lang": "en"}).json()
    joined = " ".join(body["segments"])
    for word in ("bold", "Heading", "docs", "code"):
        assert word in joined, joined
    for s in body["segments"]:
        assert "**" not in s and "`" not in s and "http" not in s


# ──────────────────────────────────────────────────────────────────────────
# Paste duplication (aligner-review-fixes todo 4)
#
# `ed()` mounts the real TipTap Editor INTO `#text`, so the ProseMirror
# contenteditable div is a CHILD of `#text`. The page's paste listener sits on
# the PARENT in the BUBBLE phase, so prosemirror-view — the event target —
# handles the paste FIRST and inserts the rich slice. Only then does the event
# bubble up, where `e.preventDefault()` is already too late: ProseMirror
# applied a transaction, not the browser default. `insertText(plain)` then adds
# the same words a second time. Result: rich text, plain text underneath.
#
# Confirmed PRE-EXISTING: identical code is present at d440f40, before the
# aligner range. Not caused by the aligner work.
#
# The fix is phase, not content: register in the CAPTURE phase and
# stopPropagation, so the page handler runs BEFORE ProseMirror ever sees it.
# ──────────────────────────────────────────────────────────────────────────

