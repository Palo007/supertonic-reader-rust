# -*- coding: utf-8 -*-
"""The word rows in the now-playing events and the aligner session."""

from __future__ import annotations

import json
import shutil
import subprocess
from pathlib import Path

import pytest

import aligner

HERE = Path(__file__).resolve().parent.parent

def _rows(words):
    return [{"w": w, "start": 0.1 * k, "end": 0.1 * k + 0.09}
            for k, w in enumerate(words)]


# ------------------------------------------------------------------ the gate


# ----------------------------------------------------------------- the rows


# ------------------------------------------------- through the whole reader


class _NoThread:
    def __init__(self, target=None, args=(), kwargs=None, daemon=None, name=None):
        self._target, self._args = target, args
        self._kwargs = kwargs or {}

    def start(self):
        if self._target:
            self._target(*self._args, **self._kwargs)


# ------------------------------------------------------------ align thread


# ------------------------------------------------------- the other pieces


def test_the_session_uses_two_intra_op_threads(monkeypatch, tmp_path):
    import onnxruntime as ort
    (tmp_path / aligner.MODEL_FILE).write_bytes(b"x")
    seen = {}

    class FakeSession:
        def __init__(self, path, opts, providers=None):
            seen["threads"] = opts.intra_op_num_threads
            seen["providers"] = providers

    monkeypatch.setattr(ort, "InferenceSession", FakeSession)
    monkeypatch.setattr(aligner, "_sess", None)
    aligner._session(tmp_path)
    assert seen == {"threads": 2, "providers": ["CPUExecutionProvider"]}
    monkeypatch.setattr(aligner, "_sess", None)


def test_app_attr_prefers_the_module_already_loaded(monkeypatch):
    import sys
    import types
    fake = types.ModuleType("app")
    fake._resolve_ffmpeg = lambda: "ffmpeg-from-loaded-app"
    monkeypatch.setitem(sys.modules, "app", fake)
    assert aligner._app_attr("_resolve_ffmpeg")() == "ffmpeg-from-loaded-app"


def test_now_playing_accepts_rows_and_old_clients_still_work():
    from fastapi.testclient import TestClient
    import app as app_mod
    client = TestClient(app_mod.app)
    with app_mod._now_lock:
        app_mod._now_playing.clear()
    client.post("/api/now-playing", json={"event": "start", "session": "s9",
                                          "segments": ["Hi there."]})
    rows = _rows(["Hi", "there."])
    r = client.post("/api/now-playing", json={
        "event": "segment", "session": "s9", "index": 0, "duration": 1.0,
        "words": ["Hi", "there."], "rows": rows, "at": 1.0})
    assert r.status_code == 200
    with app_mod._now_lock:
        assert app_mod._now_playing["segment"]["rows"] == rows
    r = client.post("/api/now-playing", json={
        "event": "segment", "session": "s9", "index": 1, "duration": 1.0,
        "words": ["Hi"], "at": 2.0})
    assert r.status_code == 200
    with app_mod._now_lock:
        assert app_mod._now_playing["segment"]["rows"] == []
        app_mod._now_playing.clear()


# ------------------------------------------------------------------ paint.js

requires_node = pytest.mark.skipif(shutil.which("node") is None,
                                   reason="node is not installed")

HARNESS = r"""
const fs = require("fs");
const src = fs.readFileSync(process.argv[2], "utf8").replace(/\r\n/g, "\n");
const start = src.indexOf("function segmentRows(");
if (start < 0) { console.log("__RESULT__" + JSON.stringify({ error: "not found" })); process.exit(0); }
const end = src.indexOf("\n  }\n", start) + 5;
const fn = src.slice(start, end);
const estimate = function (words, d) {
  return words.map(function (w, i) { return { w: w, start: i, end: i + 1, est: true }; });
};
const api = new Function("wordEstimateRows", "window", fn + "return segmentRows;")(estimate, {});
const words = ["a", "b"];
const good = [{ w: "a", start: 0.1, end: 0.4 }, { w: "b", start: 0.5, end: 0.9 }];
const cases = {
  match: api({ rows: good }, words, 1),
  short: api({ rows: good.slice(0, 1) }, words, 1),
  none: api({}, words, 1),
  empty: api({ rows: [] }, words, 1),
  junk: api({ rows: [{ w: "a" }, { w: "b" }] }, words, 1),
  notarray: api({ rows: "x" }, words, 1),
};
const out = {};
for (const k of Object.keys(cases)) out[k] = cases[k].map(function (r) { return !!r.est; });
console.log("__RESULT__" + JSON.stringify(out));
"""


@requires_node
def test_paint_uses_rows_only_when_their_length_matches(tmp_path):
    harness = tmp_path / "rows.js"
    harness.write_text(HARNESS, encoding="utf-8")
    done = subprocess.run(
        [shutil.which("node"), str(harness),
         str(HERE / "extension" / "paint.js")],
        capture_output=True, text=True, timeout=30)
    line = [l for l in done.stdout.splitlines() if l.startswith("__RESULT__")]
    assert line, done.stderr
    got = json.loads(line[0][len("__RESULT__"):])
    assert "error" not in got, got
    assert got["match"] == [False, False]            # the aligner's rows
    for k in ("short", "none", "empty", "junk", "notarray"):
        assert got[k] == [True, True], k             # the estimate


# ------------------------------------------------------- review follow-ups


def test_app_attr_finds_the_server_when_it_is_main(monkeypatch):
    import sys
    import types
    main = types.ModuleType("__main__")
    main._resolve_ffmpeg = lambda: "ffmpeg-from-main"
    monkeypatch.delitem(sys.modules, "app", raising=False)
    monkeypatch.setitem(sys.modules, "__main__", main)
    assert aligner._app_attr("_resolve_ffmpeg")() == "ffmpeg-from-main"
    assert "app" not in sys.modules                    # no second import
