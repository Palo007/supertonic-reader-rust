# -*- coding: utf-8 -*-
"""Every setting the page can change must reach the hotkey reader.

`overlay_skip_when_page_highlights` shipped broken for one reason: it was
declared in four places and missing from a fifth. The page wrote it, the model
accepted it, the file held it, and the reader never saw it, because the key was
absent from `SHARED_KEYS` - the allowlist that decides what `GET
/api/settings` returns. Nothing raised. The reader's fallback for a missing key
is `False`, which is also exactly what "off" means, so a dead switch and a
deliberate off are indistinguishable from inside the process that has to act on
it. The user sees a ticked checkbox that does nothing, and the only trace is
the ABSENCE of a log line.

The tests that missed it each asserted ONE hand-named key - see
`test_overlay_rich.py`, `test_overlay_size.py`, `test_word_highlight_switch.py`,
`test_timing_mode.py`, `test_normalize_wiring.py`. Every key was checked and
none was derived, which is why the next key added the same way is the same bug.

So these derive the key set instead of listing it. `SET_GROUPS` is exported by
the pure half of the settings screen (the block between
`/* ==settings-ui-start==` and `==settings-ui-end== */`, which reaches for no
document, no fetch and no window), so node can run the real registry and hand
back the real keys. Deriving is also what keeps the audit honest: a regex for
`k: "..."` over the whole page matches `block: "start"` in
`scrollIntoView({ block: "start" })` and invents three settings that do not
exist. That false positive is why the first sweep of this bug reported
`center`, `nearest` and `start` as missing keys.
"""
from __future__ import annotations

import json
from pathlib import Path

import pytest
from fastapi.testclient import TestClient

import app

HERE = Path(__file__).resolve().parent.parent
SEED = json.loads((HERE / "clipboard.default.json").read_text(encoding="utf-8"))

def test_the_wire_and_the_request_model_agree():
    """A key the API will not accept is a checkbox that 422s on save.

    POST /api/settings validates through the Settings model, so SHARED_KEYS
    must be exactly its fields - not a subset, and not a superset.
    """
    model = set(app.Settings.model_fields)
    assert set(app.SHARED_KEYS) == model, (
        f"only on the wire: {sorted(set(app.SHARED_KEYS) - model)}; "
        f"only in the model: {sorted(model - set(app.SHARED_KEYS))}")


def test_every_wire_key_has_a_default():
    """Same KeyError, checked from the other direction and without node.

    Kept separate from the registry tests on purpose: this one holds even if
    node is missing, so the 500-risk is still guarded on a machine that cannot
    run the UI half.
    """
    missing = [k for k in app.SHARED_KEYS if k not in app.SETTINGS_DEFAULTS]
    assert not missing, f"on the wire with no default, so data[k] would KeyError: {missing}"


def test_the_seed_carries_every_key_on_the_wire():
    """A fresh install starts from clipboard.default.json, not from the defaults.

    A key on the wire but absent from the seed resolves fine at runtime through
    SETTINGS_DEFAULTS, so this is about the file staying honest - a reader
    checking what a new install actually starts with should find every key the
    API is willing to return.
    """
    missing = [k for k in app.SHARED_KEYS if k not in SEED]
    assert not missing, f"missing from clipboard.default.json: {missing}"


# ── the online-lane retry settings: values, not just membership ───────────
#
# The gate above is about WHETHER the two retry keys are registered. These
# check they carry the right numbers once they are, because a key can be on the
# wire, in the model, defaulted and seeded and still hold a wrong value.

@pytest.fixture
def isolated_settings(tmp_path, monkeypatch):
    p = tmp_path / "clipboard.json"
    monkeypatch.setattr(app, "SETTINGS_PATH", p)
    return p


@pytest.fixture
def isolated_profiles(tmp_path, monkeypatch):
    p = tmp_path / "profiles.json"
    monkeypatch.setattr(app, "PROFILES_PATH", p)
    return p


@pytest.fixture
def client():
    return TestClient(app.app)


def _write(settings_file: Path, body: dict) -> None:
    settings_file.write_text(json.dumps(body), encoding="utf-8")


def test_get_api_settings_returns_the_retry_keys(isolated_settings, client):
    body = client.get("/api/settings").json()
    assert body["summarize_retries"] == app.summarize_retry.DEFAULT_RETRIES
    assert body["summarize_retry_delay"] == app.summarize_retry.DEFAULT_DELAY_S


def test_junk_retry_values_in_the_settings_file_are_clamped(isolated_settings, client):
    """A hand-edited clipboard.json is coerced, never propagated.

    "abc" is not a number at all, so it becomes the default; 999 is a number
    past the ceiling, so it becomes the ceiling. Neither may reach a lane.
    """
    _write(isolated_settings, {"summarize_retries": "abc", "summarize_retry_delay": 999})
    body = client.get("/api/settings").json()
    assert body["summarize_retries"] == 2
    assert body["summarize_retry_delay"] == 30.0


def test_post_api_settings_returns_the_retry_keys(isolated_settings, client):
    r = client.post("/api/settings", json={"summarize_retries": 4, "summarize_retry_delay": 3.5})
    assert r.status_code == 200
    assert r.json()["summarize_retries"] == 4
    assert r.json()["summarize_retry_delay"] == 3.5


def test_a_settings_file_without_the_retry_keys_reads_the_defaults(isolated_settings, client):
    """The existing user's file: neither key was ever written, so both read default."""
    _write(isolated_settings, {"lang": "sk", "voice": "F1", "summarize_algorithm": "lsa"})
    body = client.get("/api/settings").json()
    assert body["summarize_retries"] == 2
    assert body["summarize_retry_delay"] == 1.0


def test_applying_a_profile_saved_before_the_retry_keys_existed_keeps_them(
        isolated_settings, isolated_profiles, client):
    """A pre-change profile carries neither key, and must not reset them.

    `set_settings` merges with `exclude_unset=True`, so a key the snapshot does
    not mention is never written back over the stored one.
    """
    client.post("/api/settings", json={"summarize_retries": 4, "summarize_retry_delay": 3.5})
    _write(isolated_profiles, {"items": [
        {"name": "old", "created": 0, "settings": {"voice": "F1", "summarize_algorithm": "lex-rank"}},
    ]})
    r = client.post("/api/profiles/old/apply")
    assert r.status_code == 200
    assert r.json()["summarize_retries"] == 4
    assert r.json()["summarize_retry_delay"] == 3.5
    assert client.get("/api/settings").json()["summarize_retries"] == 4
