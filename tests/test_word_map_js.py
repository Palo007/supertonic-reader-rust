"""The word rows that /api/segments gives when the aligner hears another spelling."""

from __future__ import annotations

import shutil

import pytest

pytestmark = pytest.mark.skipif(shutil.which("node") is None,
                                reason="node is not installed")

def test_d5_aligner_hears_soft_page_is_served_plain(monkeypatch):
    """D5 trap pin: align on softened tokens, serve the plain token as `w`.

    RED before the fix: `_supertonic_word_timings` built rows from the
    softened list, so `w` came back "ďeťi" and `segWordMap` returned null.
    """
    np = pytest.importorskip("numpy")
    import app

    monkeypatch.setattr(app.slovak, "soften",
                        lambda t: t.replace("deti", "ďeťi"))
    seen = {}

    def fake_backend(wav, rate, toks, role="job"):
        seen["tokens"] = list(toks)
        return [(0.0, 0.5), (0.5, 1.0)]  # covers the 1 s silence anchor

    monkeypatch.setattr(app, "_run_supertonic_aligner_backend", fake_backend)
    wav = np.zeros(16000, dtype=np.float32)
    rows = app._supertonic_word_timings("deti sa", "F1", "sk",
                                        wav=wav, sample_rate=16000)
    assert seen["tokens"] == ["ďeťi", "sa"]  # the ear's form went to aligner
    assert [r["w"] for r in rows] == ["deti", "sa"]  # the page got plain w


def test_d5_soft_plain_length_mismatch_degrades_to_empty(monkeypatch):
    """D5 QA-failure: forced length mismatch -> [], never a partial map."""
    np = pytest.importorskip("numpy")
    import app

    monkeypatch.setattr(app.slovak, "soften", lambda t: "slovo")
    monkeypatch.setattr(app, "_run_supertonic_aligner_backend",
                        lambda wav, rate, toks: [(0.0, 0.05)])
    wav = np.zeros(16000, dtype=np.float32)
    assert app._supertonic_word_timings("deti sa", "F1", "sk",
                                        wav=wav, sample_rate=16000) == []
