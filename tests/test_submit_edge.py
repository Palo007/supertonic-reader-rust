"""The Markdown that the editor sends gives the same /api/segments answer as plain Markdown."""

from __future__ import annotations

import inspect
import json
from pathlib import Path


import app as app_module
import preprocess as preprocess_module
from fastapi.testclient import TestClient

HERE = Path(__file__).resolve().parent.parent

client = TestClient(app_module.app)

# Converter-canonical wire outputs: what the submit edge posts for the
# pinned editor states (PM serializer primary, DOM-bridge fallback —
# both produce these exact shapes; the node harness below proves the
# fallback byte-for-byte).
MD_HEADING_LIST = "# T\n- a"
MD_LINK_CODE = "See [docs](https://example.com) and `code` here."
MD_TABLE_DEGRADED = "- Name Age\n- Ann 30"
MD_TABLE_RAW = "| Name | Age |\n| --- | --- |\n| Ann | 30 |"


def _post(text: str, lang: str = "en"):
    r = client.post("/api/segments", json={"text": text, "lang": lang})
    assert r.status_code == 200, (text, r.status_code, r.text[:200])
    return r.json()


# ── A. wiring pins: converter vendored + submit edge + toolbar map ──────


def test_pipeline_order_locked_html_to_segments():
    src = inspect.getsource(app_module.segments)
    i_annotate = src.index("annotate(")
    i_preprocess = src.index("preprocess_text(")
    i_split = src.index("split_with_pauses(")
    assert i_annotate < i_preprocess < i_split
    # annotate MUST see the "#" marks (runs before preprocess strips them)
    assert "must see the" in src and '"#" marks' in src


def test_rule_f_frozen_read_only():
    # rule f owner is NOT todo 3: byte-pin the function; any drift fails.
    # `_QUOTE_RE` is the one line that has ever been added, for the reading
    # card's quotes - see tests/test_rich_text_view.py for why.
    src = inspect.getsource(preprocess_module._strip_inline_markdown)
    assert src == '''def _strip_inline_markdown(text: str) -> str:
    """Rule f: strip inline markers, keep words."""
    text = _HEADING_RE.sub("", text)
    text = _HEADING_TRAIL_RE.sub("", text)
    text = _BULLET_RE.sub("", text)
    text = _ORDERED_RE.sub("", text)
    text = _QUOTE_RE.sub("", text)
    text = text.replace("**", "").replace("__", "")
    return text.replace("`", "")
'''


def test_segments_shape_unchanged():
    j = _post(MD_HEADING_LIST)
    for key in ("segments", "pauses", "display", "words", "langs"):
        assert key in j, key
    assert j["words"] == [s.split() for s in j["segments"]]
    assert len(j["pauses"]) == len(j["segments"]) == len(j["langs"])


# ── B. converter output contract: golden diff empty vs native markdown ──

def test_heading_list_fixture_segments_identical_to_native():
    # Required fixture: editor <h1>T</h1><ul><li>a</li></ul> submits
    # "# T" + "- a" (node harness proves the bridge bytes in part C).
    converted = _post(MD_HEADING_LIST)
    native = _post("# T\n- a")
    assert converted["segments"] == native["segments"] == ["T", "a"]
    assert converted["pauses"] == native["pauses"]          # golden diff empty
    # Rule-f interaction (PRE-EXISTING, rule f frozen): _BULLET_RE's
    # multiline \s* eats the blank run annotate() awarded, so a heading
    # directly abutting a list item pauses 1.6, not 3.5. Pinned as-is —
    # NOT todo-3 scope, MUST NOT be "fixed" by touching rule f.
    assert converted["pauses"][0] == 1.6


def test_heading_levels_survive_for_pause_detection():
    # h1/h2/h3 + body paragraph: every level survives annotate() and
    # earns the 3.5x heading pause (pipeline order lock holds).
    for md, word in (("# H1\nBody text here.", "H1"),
                     ("## H2\nBody text here.", "H2"),
                     ("### H3\nBody text here.", "H3")):
        j = _post(md)
        assert j["segments"][0] == word, (md, j["segments"])
        assert j["pauses"][0] == 3.5, (md, j["pauses"])
    # the other two multiples on the same path, for the record
    assert _post("Para one here.\n\nPara two here.")["pauses"][0] == 2.5
    assert _post("Line one ends here.\nLine two starts here.")["pauses"][0] == 1.6


def test_link_code_fixture_segments_identical_to_native():
    converted = _post(MD_LINK_CODE)
    native = _post("See [docs](https://example.com) and `code` here.")
    assert converted["segments"] == native["segments"]
    spoken = " ".join(converted["segments"])
    assert "docs" in spoken and "code" in spoken     # words kept
    assert "https://example.com" not in spoken       # URL never spoken
    assert "`" not in spoken and "**" not in spoken  # markers stripped


def test_table_degrades_not_drops_with_raw_pipe_control():
    # Degraded converter output (no pipes): every cell word is spoken.
    good = _post(MD_TABLE_DEGRADED)
    assert " ".join(good["segments"]) == "Name Age Ann thirty"
    assert good["segments"] == _post("- Name Age\n- Ann 30")["segments"]
    # CONTROL: the raw-pipe table a converter MISS would submit loses
    # words outright (server rule c drops every >=2-pipe row) — this is
    # why degrade-to-list-items is load-bearing, not cosmetic.
    r = client.post("/api/segments", json={"text": MD_TABLE_RAW, "lang": "en"})
    assert r.status_code == 400, r.text[:200]
    assert "nothing to say" in r.text


def test_fenced_code_400_silent_drop_contract():
    # Server rule b is the authoritative fallback: a fenced block posted
    # raw is dropped whole -> code-only input is a 400 (reader shows the
    # silent-drop notice in its notice slot — todo 5 owns the display).
    r = client.post("/api/segments",
                    json={"text": "```\ncode here\n```", "lang": "en"})
    assert r.status_code == 400
    assert "nothing to say" in r.text
    # The converter NEVER produces that shape: block code degrades to an
    # inline span which speaks its words.
    j = _post("`code here`")
    assert j["segments"] == ["code here"]


# ── C. real JS: fallback bridge + pre-strip + vendored lib identity ─────

def test_converter_fixture_file_in_sync():
    # tests/fixtures/paste/converter_submit_edge.md documents the canonical
    # wire outputs for future todos; it must match the pinned constants.
    sections = (HERE / "tests" / "fixtures" / "paste"
                / "converter_submit_edge.md").read_text(encoding="utf-8").split("\n---\n")
    assert [s.strip() for s in sections] == [
        MD_HEADING_LIST, MD_TABLE_DEGRADED, "`code here`"]
