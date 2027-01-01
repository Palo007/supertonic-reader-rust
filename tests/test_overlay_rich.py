"""The row count and the formatting setting of the reading card, in the server."""

from __future__ import annotations

import json
import sys
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))


# --------------------------------------------------------- the pure renderer


# ---------------------------------------------------------------- the clamp


# ------------------------------------------------------- the settings, twice


def test_the_server_refuses_a_row_count_outside_the_bounds():
    from fastapi.testclient import TestClient
    import app

    with TestClient(app.app) as client:
        before = client.get("/api/settings").json()
        for bad in (0, 21, -1):
            body = dict(before)
            body["overlay_rows"] = bad
            assert client.post("/api/settings", json=body).status_code == 422


def test_the_server_keeps_a_row_count_inside_the_bounds():
    from fastapi.testclient import TestClient
    import app

    with TestClient(app.app) as client:
        before = client.get("/api/settings").json()
        try:
            body = dict(before)
            body["overlay_rows"] = 12
            body["overlay_rich"] = True
            assert client.post("/api/settings", json=body).status_code == 200
            after = client.get("/api/settings").json()
            assert after["overlay_rows"] == 12 and after["overlay_rich"] is True
        finally:
            client.post("/api/settings", json=before)


def test_both_keys_are_shared_with_the_hotkey_lane():
    """`SHARED_KEYS` is how a page setting reaches `clipboard.json` at all.

    Leave one out and the switch works in the browser and does nothing to the
    card, which is the only place it means anything.
    """
    import app
    assert "overlay_rich" in app.SHARED_KEYS
    assert "overlay_rows" in app.SHARED_KEYS


# -------------------------------------------------------- what the card gets


# ------------------------------------------------- the server still gets none


# ------------------------------------------- the layout the markers need


# ------------------------------------------------------------- the page half
