# -*- coding: utf-8 -*-
"""The word guess of the browser extension, run for real by node.

The block between `==word-estimate-start==` and `==word-estimate-end==` in
`extension/word-estimate.js` is pure: words and a duration in, rows out.
The window has the same rules in `rust/src/words.rs`.
"""

from __future__ import annotations

import json
import shutil
import subprocess
from pathlib import Path

import pytest


HERE = Path(__file__).resolve().parent.parent
PAGE = (HERE / "extension" / "word-estimate.js").read_text(encoding="utf-8")

requires_node = pytest.mark.skipif(shutil.which("node") is None,
                                   reason="node is not installed")

def _block() -> str:
    start = PAGE.index("/* ==word-estimate-start== */")
    end = PAGE.index("/* ==word-estimate-end== */")
    return PAGE[start:end]


def _run(body: str, tmp_path: Path):
    harness = tmp_path / "word_estimate_harness.js"
    harness.write_text(_block() + "\n" + body, encoding="utf-8")
    return subprocess.run([shutil.which("node"), str(harness)],
                          capture_output=True, text=True)


def test_the_block_is_marked_for_extraction():
    block = _block()
    for fn in ("wordShare", "wordEstimateRows"):
        assert f"function {fn}(" in block
    for name in ("WORD_HEAD_TRIM", "WORD_TAIL_TRIM", "WORD_BASE"):
        assert name in block


@requires_node
def test_the_rows_keep_the_shape_the_clock_map_needs(tmp_path):
    """Monotonic, gapless, first start 0, last end exactly the duration.

    `segWordMap` and the global clock read these rows as if the server had
    written them. A gap between two rows is a moment with no word, and a last
    `end` short of the clip would stop the highlight before the sentence does.
    """
    body = """
const cases = [["one two three four".split(" "), 2.5],
               [["single"], 0.8],
               [["a","b","c"], 10]];
const out = cases.map(([w, d]) => wordEstimateRows(w, d));
console.log(JSON.stringify(out));
"""
    proc = _run(body, tmp_path)
    assert proc.returncode == 0, proc.stderr
    for rows, dur in zip(json.loads(proc.stdout), (2.5, 0.8, 10)):
        assert rows[0]["start"] == 0
        assert rows[-1]["end"] == dur
        for a, b in zip(rows, rows[1:]):
            assert a["end"] == b["start"]
            assert a["end"] > a["start"]


@requires_node
def test_a_long_word_gets_more_of_the_clip_than_a_short_one(tmp_path):
    # The whole point. Under the old equal split these two were the same.
    body = """
const rows = wordEstimateRows(["a", "extraordinarily"], 4);
console.log(JSON.stringify(rows.map(r => r.end - r.start)));
"""
    proc = _run(body, tmp_path)
    assert proc.returncode == 0, proc.stderr
    short, long_ = json.loads(proc.stdout)
    assert long_ > short * 3


@requires_node
def test_nothing_to_measure_gives_no_rows_and_no_throw(tmp_path):
    # An unknown duration is the normal state before a clip has loaded, and
    # the caller reads [] as "seg-only", exactly as it read a zero step.
    body = """
const bad = [[[], 3], [["a"], 0], [["a"], -1], [["a"], NaN],
             [["a"], "x"], [null, 3], [undefined, 3]];
console.log(JSON.stringify(bad.map(([w, d]) => wordEstimateRows(w, d).length)));
"""
    proc = _run(body, tmp_path)
    assert proc.returncode == 0, proc.stderr
    assert json.loads(proc.stdout) == [0] * 7


@requires_node
def test_a_comma_adds_pause_weight(tmp_path):
    body = """
const plain = wordShare("word"), comma = wordShare("word,");
process.stdout.write(JSON.stringify({plain, comma}));
"""
    ext = (Path(__file__).resolve().parent.parent / "extension" / "word-estimate.js").read_text(encoding="utf-8")
    harness = tmp_path / "ext_harness.js"
    # Only the pinned block: the file wraps it in a scope outside the markers.
    block = ext[ext.index("/* ==word-estimate-start== */"):ext.index("/* ==word-estimate-end== */")]
    harness.write_text(block + "\n" + body, encoding="utf-8")
    done = subprocess.run([shutil.which("node"), str(harness)], capture_output=True, text=True)
    assert done.returncode == 0, done.stderr
    r = json.loads(done.stdout)
    assert r["comma"] - r["plain"] == pytest.approx(4.0)   # 1 char + 3 pause
    # two equal one-char words: the first ends at the midpoint of the un-padded part
