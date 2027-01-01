# -*- coding: utf-8 -*-
"""A saved voice whose pack was removed must not block the other settings."""
import json

import pytest
from fastapi.testclient import TestClient

import app as app_module


@pytest.fixture
def client(tmp_path, monkeypatch):
    p = tmp_path / "clipboard.json"
    p.write_text(json.dumps({"voices": {"de": "piper:gone_voice"}}), encoding="utf-8")
    monkeypatch.setattr(app_module, "SETTINGS_PATH", p)
    return TestClient(app_module.app)


def test_lost_voice_stays_and_the_rest_is_saved(client):
    r = client.post("/api/settings", json={"voices": {"de": "piper:gone_voice", "en": "M1"}, "speed": 1.5})
    assert r.status_code == 200, r.text
    now = client.get("/api/settings").json()
    assert now["voices"] == {"de": "piper:gone_voice", "en": "M1"} and now["speed"] == 1.5


def test_a_new_bad_voice_is_refused(client):
    assert client.post("/api/settings", json={"voices": {"en": "piper:gone_voice"}}).status_code >= 400
