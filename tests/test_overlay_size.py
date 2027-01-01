# -*- coding: utf-8 -*-
"""The size settings of the reading card: saved, and refused when out of range."""

from __future__ import annotations

import queue

import pytest

import app

try:
    import tkinter  # noqa: F401
    _HAS_TK = True
except Exception:                             # pragma: no cover - build guard
    _HAS_TK = False

# --- the clamps ------------------------------------------------------------


# --- the height arithmetic -------------------------------------------------


# --- the queue door --------------------------------------------------------


# --- the settings model ----------------------------------------------------


def test_the_two_settings_ride_every_shared_save():
    """SHARED_KEYS is what puts a setting on the wire at all.

    A field in the model but not in this tuple is a setting the reader can
    change and the hotkey lane never hears about - which is the whole failure
    this feature is fixing, one level down.
    """
    assert "overlay_font_size" in app.SHARED_KEYS
    assert "overlay_width" in app.SHARED_KEYS


@pytest.mark.parametrize("key, bad", [
    ("overlay_font_size", 8), ("overlay_font_size", 29),
    ("overlay_width", 399), ("overlay_width", 1601),
])
def test_a_value_outside_the_range_is_refused_not_clamped(key, bad):
    """422, with a sentence. A silently clamped save is a lie on the screen:
    the box would keep showing the number the reader typed."""
    body = dict(app.SETTINGS_DEFAULTS)
    body[key] = bad
    with pytest.raises(Exception):
        app.Settings(**body)


# --- the hotkey lane -------------------------------------------------------


# --- the test card ---------------------------------------------------------

# --- the page --------------------------------------------------------------


# --- the measurement the preview trusts ------------------------------------


# --- the endpoint the page calls -------------------------------------------


# --- the page's half -------------------------------------------------------
