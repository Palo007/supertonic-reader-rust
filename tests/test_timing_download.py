# -*- coding: utf-8 -*-
"""The aligner model is fetched only when somebody asks for it."""

from __future__ import annotations

import hashlib
import json
from pathlib import Path

import pytest
from fastapi.testclient import TestClient

import aligner
import app as app_module
import audio_cache
import downloads
from downloads import Asset, DownloadError, Downloads, fetch

@pytest.fixture
def client():
    return TestClient(app_module.app)


@pytest.fixture
def cache(tmp_path, monkeypatch):
    """Throwaway audio cache (pattern from test_timings_api.py).

    NOTE (todo-8 collision lesson): SUPERTONIC_CACHE_DIR also diverts the
    supertonic WEIGHTS dir, so never touch /api/segments or synthesize()
    under this fixture — miss-path /api/timings + /api/models/* only.
    """
    monkeypatch.setenv("SUPERTONIC_CACHE_DIR", str(tmp_path / "audio"))
    monkeypatch.delenv("SUPERTONIC_NO_CACHE", raising=False)
    monkeypatch.delenv("SUPERTONIC_OFFLINE", raising=False)
    monkeypatch.setenv("SUPERTONIC_CACHE_MB", "512")
    monkeypatch.setattr(audio_cache, "_bytes_since_sweep", 0)
    assert "pytest" in str(audio_cache.cache_dir()).lower()
    return audio_cache.cache_dir()


@pytest.fixture
def no_fetch_spy(monkeypatch):
    """Fail loudly if any code path touches the network fetch."""
    calls = {"n": 0}

    def boom(asset, *a, **k):
        calls["n"] += 1
        raise AssertionError(f"fetch attempted for {asset.name} without consent")

    monkeypatch.setattr(downloads, "fetch", boom)
    return calls


# ---- the queue entry exists and refuses OFFLINE ----------------------------

def test_aligner_asset_registered_beside_the_engines():
    """Manual fetch + consent-Yes share one queue entry: engine 'aligner'."""
    names = [a.name for a in app_module._downloads.assets("aligner")]
    assert names == [aligner.MODEL_FILE]


def test_offline_consent_refused_nothing_queued(client, cache, monkeypatch,
                                               no_fetch_spy):
    """Consent Yes + SUPERTONIC_OFFLINE=1 -> 409 refused, nothing fetched."""
    monkeypatch.setenv(downloads.OFFLINE_ENV, "1")
    # Explicit names (not the engine filter): the model may already be on
    # disk here, and the engine filter only queues MISSING files — naming
    # the file reaches the OFFLINE gate either way, which is what this pins.
    r = client.post("/api/models/download",
                    json={"names": [aligner.MODEL_FILE]})
    assert r.status_code == 409, r.text
    assert "OFFLINE" in r.text
    assert app_module._downloads.busy() is False
    assert no_fetch_spy["n"] == 0


def test_manual_queue_entry_starts_without_network(client, cache, monkeypatch):
    """The manual assets-list path queues the pinned asset (spy, no bytes)."""
    started = {}

    def spy(names, on_finish=None):
        started["names"] = list(names)
        return None

    monkeypatch.setattr(app_module._downloads, "start", spy)
    r = client.post("/api/models/download", json={"engine": "aligner"})
    # Model present on this machine -> "nothing to download" 400 is fine;
    # the assertion that matters is what got queued when there IS missing.
    if aligner.is_ready():
        assert r.status_code in (200, 400)
    else:
        assert r.status_code == 200, r.text
        assert started["names"] == [aligner.MODEL_FILE]


def test_models_status_lists_aligner_for_manual_fetch(client, cache):
    """Declined toggle still leaves a manual fetch: aligner row present."""
    r = client.get("/api/models")
    assert r.status_code == 200
    rows = [a for a in r.json()["assets"] if a["engine"] == "aligner"]
    assert [a["name"] for a in rows] == [aligner.MODEL_FILE]


# ---- no code path fetches without consent -----------------------------------

def test_timings_miss_fetches_zero_bytes(client, cache, no_fetch_spy):
    """POST /api/timings for uncached text -> 200 [], zero fetch attempts."""
    r = client.post("/api/timings", json={
        "text": "never synthesized consent probe words",
        "lang": "en", "voice": "supertonic:F1", "speed": 1.0})
    assert r.status_code == 200
    assert r.json() == {"timings": []}
    assert no_fetch_spy["n"] == 0


# ---- cancel mid-download resumes (todo-2 machinery, aligner lane) -----------

class _Resp:
    def __init__(self, body: bytes, status: int = 200):
        self._body = body
        self.status = status
        self.headers = {"Content-Length": str(len(body))}
        self._pos = 0

    def read(self, n: int = -1):
        if self._pos >= len(self._body):
            return b""
        chunk = self._body[self._pos:self._pos + downloads.CHUNK]
        self._pos += len(chunk)
        return chunk

    def __enter__(self):
        return self

    def __exit__(self, *a):
        return False


def _aligner_like_asset(tmp_path: Path, body: bytes, name: str = "aligner-test.bin"):
    digest = hashlib.sha256(body).hexdigest()
    return Asset(name, "https://example.invalid/" + name,
                 tmp_path / "aligner" / name, digest, len(body),
                 min_size=len(body), engine="aligner",
                 notes="consent-gated lane probe (not the pinned weights)")


def test_cancel_mid_download_keeps_part_then_resumes(tmp_path, monkeypatch):
    """QA-failure path: cancel keeps .part, the next fetch resumes to done."""
    body = b"q" * (downloads.CHUNK + 10)
    a = _aligner_like_asset(tmp_path, body)
    monkeypatch.setattr(downloads, "_open",
                        lambda url, offset=0, timeout=60.0: _Resp(body))
    calls = {"n": 0}

    def cancel():
        calls["n"] += 1
        return calls["n"] > 1

    with pytest.raises(DownloadError) as exc_info:
        fetch(a, cancel=cancel)
    assert "cancelled" in str(exc_info.value)
    assert not a.target.exists()
    assert a.part.exists()  # kept for resume

    have = a.part.stat().st_size
    assert have > 0

    def resume_open(url, offset=0, timeout=60.0):
        assert offset == have
        return _Resp(body[have:], status=206)

    monkeypatch.setattr(downloads, "_open", resume_open)
    p = fetch(a)
    assert p.state == "done"
    assert p.resumed_from == have
    assert a.target.read_bytes() == body
    assert not a.part.exists()


def test_background_queue_cancel_resume_via_registry(tmp_path, monkeypatch):
    """Downloads.start runs the lane in background; cancel keeps resume state."""
    body = b"z" * 300
    a = _aligner_like_asset(tmp_path, body, name="aligner-bg.bin")
    monkeypatch.setattr(downloads, "_open",
                        lambda url, offset=0, timeout=60.0: _Resp(body))
    dl = Downloads()
    dl.register(a)
    finished = {}
    dl.start([a.name], on_finish=lambda touched: finished.update(touched=touched))
    dl._thread.join(timeout=30)
    assert not dl.busy()
    assert a.target.read_bytes() == body
    assert finished.get("touched") == {"aligner"}


# ---- consent / toggle / fast logic against the REAL page functions ----------


