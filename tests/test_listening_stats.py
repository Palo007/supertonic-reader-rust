# -*- coding: utf-8 -*-
"""Reading speed, measured during playback and read back as a trend.

A history row is written BEFORE the first sound — it has to be, because the
text is the thing being logged and playback may never start at all. So the
listening numbers arrive afterwards, by PATCH, and everything here follows
from that one fact:

  * a patch may touch `playback` and nothing else;
  * a patch never SHRINKS a read, because the page reports at every stopping
    point and those reports can arrive late or out of order;
  * words-per-minute is derived on the server, once, so two callers cannot
    reach two numbers for the same read;
  * a trend is **null with a reason** until there is enough to fit one.

Isolation: every test redirects BOTH `HISTORY_PATH` and `HISTORY_DIR` into
tmp_path (see tests/test_history_split_store.py:3).
"""

from __future__ import annotations

import datetime
import json

import pytest
from fastapi.testclient import TestClient

import app as app_module

@pytest.fixture
def store(tmp_path, monkeypatch):
    monkeypatch.setattr(app_module, "HISTORY_PATH", tmp_path / "history.jsonl")
    monkeypatch.setattr(app_module, "HISTORY_DIR", tmp_path / "history")
    return tmp_path


@pytest.fixture
def client(store):
    return TestClient(app_module.app)


def _row(client, text="word " * 300):
    return client.post("/api/history", json={
        "origin": "web", "action": "speak", "algorithm": "lsa", "text": text,
    }).json()["id"]


def _play(**kw):
    body = {"speed": 1.75, "heard_seconds": 300.0, "words_heard": 1500,
            "segments_played": 20, "segments_total": 20, "finished": True}
    body.update(kw)
    return {"playback": body}


def _backdate(store, days_apart=1.5, start_days_ago=30):
    """Spread the rows in the file over real days, oldest first.

    A trend needs a span, and every row a test writes lands in the same
    second. Rewritten in place because the store has no way to set a ts.
    """
    path = app_module.HISTORY_PATH
    rows = [json.loads(l) for l in path.read_text(encoding="utf-8").splitlines() if l.strip()]
    base = (datetime.datetime.now(datetime.timezone.utc)
            - datetime.timedelta(days=start_days_ago))
    # read_history is newest-first, so the FILE is oldest-first.
    for i, rec in enumerate(rows):
        rec["ts"] = (base + datetime.timedelta(days=i * days_apart)).isoformat()
    path.write_text("\n".join(json.dumps(r, ensure_ascii=False) for r in rows) + "\n",
                    encoding="utf-8")


# ── (a) the patch ────────────────────────────────────────────────────

def test_patch_stores_playback_and_derives_wpm(client):
    rid = _row(client)
    r = client.patch(f"/api/history/{rid}", json=_play())
    assert r.status_code == 200
    pb = r.json()["playback"]
    assert pb["speed"] == 1.75
    assert pb["heard_seconds"] == 300.0
    # 1500 words in 5 minutes. Derived here, never sent by the caller.
    assert pb["wpm"] == 300.0


def test_wpm_is_not_taken_from_the_client(client):
    """A caller can send whatever it likes; the server still does the sum."""
    rid = _row(client)
    body = _play()
    body["playback"]["wpm"] = 9999
    pb = client.patch(f"/api/history/{rid}", json=body).json()["playback"]
    assert pb["wpm"] == 300.0


def test_a_patch_never_shrinks_a_read(client):
    """The page reports on end, Stop, Pause and page-hide.

    Those can arrive late or out of order — a `pagehide` beacon from a tab
    that was already reported on could otherwise erase a longer session.
    """
    rid = _row(client)
    client.patch(f"/api/history/{rid}", json=_play(heard_seconds=300.0, words_heard=1500))
    client.patch(f"/api/history/{rid}", json=_play(heard_seconds=12.0, words_heard=40))
    pb = client.get(f"/api/history/{rid}").json()["playback"]
    assert pb["heard_seconds"] == 300.0
    assert pb["words_heard"] == 1500


def test_a_longer_report_does_replace_a_shorter_one(client):
    rid = _row(client)
    client.patch(f"/api/history/{rid}", json=_play(heard_seconds=30.0, words_heard=100))
    client.patch(f"/api/history/{rid}", json=_play(heard_seconds=300.0, words_heard=1500))
    pb = client.get(f"/api/history/{rid}").json()["playback"]
    assert pb["heard_seconds"] == 300.0


def test_a_patch_touches_nothing_but_playback(client):
    """A history row records what happened. It is written once."""
    rid = _row(client, text="The original words.")
    before = client.get(f"/api/history/{rid}").json()
    client.patch(f"/api/history/{rid}", json=_play())
    after = client.get(f"/api/history/{rid}").json()
    for field in ("text", "ts", "origin", "action", "algorithm", "id",
                  "result_text", "text_len"):
        assert after[field] == before[field], field


def test_patch_404_on_an_unknown_id(client):
    assert client.patch("/api/history/nope", json=_play()).status_code == 404


@pytest.mark.parametrize("bad", [
    {"speed": 0},            # a speed of zero is not a reading
    {"speed": 99},
    {"heard_seconds": -1},
    {"words_heard": -5},
])
def test_patch_refuses_impossible_numbers(client, bad):
    """One absurd row poisons a trend for good; rejecting is cheap."""
    rid = _row(client)
    assert client.patch(f"/api/history/{rid}", json=_play(**bad)).status_code == 422


def test_wpm_floor_under_three_seconds(client):
    """Two words heard for one second measures nothing, and one such row
    drags a daily mean. It is recorded as zero, not as 120 wpm."""
    rid = _row(client)
    pb = client.patch(f"/api/history/{rid}",
                      json=_play(heard_seconds=2.0, words_heard=4)).json()["playback"]
    assert pb["wpm"] == 0.0


# ── (b) the stats endpoint ───────────────────────────────────────────

def test_stats_is_not_swallowed_by_the_by_id_route(client):
    """`/api/history/stats` must be declared BEFORE `/api/history/{id}`.

    FastAPI matches in definition order, so the wrong order turns this into
    a 404 for an entry named "stats".
    """
    r = client.get("/api/history/stats")
    assert r.status_code == 200
    assert "totals" in r.json()


def test_stats_empty_says_so_and_offers_no_trend(client):
    data = client.get("/api/history/stats").json()
    assert data["totals"]["reads"] == 0
    assert data["trend"] is None
    assert data["reason"]


def test_a_row_that_never_played_is_not_a_zero(client):
    """Rows with no playback are absent, not averaged in as nothing."""
    _row(client)
    _row(client)
    assert client.get("/api/history/stats").json()["totals"]["reads"] == 0


def test_short_reads_are_below_the_floor(client):
    rid = _row(client)
    client.patch(f"/api/history/{rid}", json=_play(heard_seconds=8.0, words_heard=40))
    assert client.get("/api/history/stats").json()["totals"]["reads"] == 0


def test_trend_is_null_until_there_is_enough(client, store):
    """Four reads in one afternoon say nothing about how the ear changed."""
    for _ in range(4):
        client.patch(f"/api/history/{_row(client)}", json=_play())
    data = client.get("/api/history/stats").json()
    assert data["totals"]["reads"] == 4
    assert data["trend"] is None
    assert "at least" in data["reason"]


def test_trend_appears_once_there_are_enough_reads_over_enough_days(client, store):
    ids = [_row(client) for _ in range(12)]
    _backdate(store)
    for i, rid in enumerate(ids):
        client.patch(f"/api/history/{rid}",
                     json=_play(speed=round(1.3 + i * 0.04, 2),
                                heard_seconds=300.0,
                                words_heard=int(5 * (250 + i * 6))))
    data = client.get("/api/history/stats?days=90").json()
    assert data["trend"] is not None
    t = data["trend"]
    assert t["wpm_late"] > t["wpm_early"]
    assert t["speed_late"] > t["speed_early"]
    assert t["wpm_per_day"] > 0
    assert data["reason"] == ""


def test_a_falling_trend_is_reported_as_falling(client, store):
    """The fit is not wired to say "better"."""
    ids = [_row(client) for _ in range(12)]
    _backdate(store)
    for i, rid in enumerate(ids):
        client.patch(f"/api/history/{rid}",
                     json=_play(heard_seconds=300.0,
                                words_heard=int(5 * (350 - i * 6))))
    t = client.get("/api/history/stats?days=90").json()["trend"]
    assert t["wpm_late"] < t["wpm_early"]
    assert t["wpm_per_day"] < 0


def test_daily_wpm_is_pooled_not_a_mean_of_means(client, store):
    """A 20-minute read and a 20-second one must not weigh the same.

    600 words in 300 s (120 wpm) and 20 words in 20 s (60 wpm) on one day:
    pooled is 620/320 s = 116.3 wpm, while a mean of the two rates is 90.
    """
    a, b = _row(client), _row(client)
    client.patch(f"/api/history/{a}", json=_play(heard_seconds=300.0, words_heard=600))
    client.patch(f"/api/history/{b}", json=_play(heard_seconds=20.0, words_heard=20))
    daily = client.get("/api/history/stats").json()["daily"]
    assert len(daily) == 1
    assert daily[0]["wpm"] == pytest.approx(116.3, abs=0.2)


def test_reads_come_back_oldest_first(client, store):
    """The chart draws them in order and does no sorting of its own."""
    ids = [_row(client) for _ in range(8)]
    _backdate(store)
    for rid in ids:
        client.patch(f"/api/history/{rid}", json=_play())
    reads = client.get("/api/history/stats?days=90").json()["reads"]
    assert [r["ts"] for r in reads] == sorted(r["ts"] for r in reads)


def test_days_window_excludes_older_rows(client, store):
    ids = [_row(client) for _ in range(8)]
    _backdate(store, days_apart=1.0, start_days_ago=60)
    for rid in ids:
        client.patch(f"/api/history/{rid}", json=_play())
    assert client.get("/api/history/stats?days=365").json()["totals"]["reads"] == 8
    assert client.get("/api/history/stats?days=7").json()["totals"]["reads"] == 0


def test_totals_count_finished_reads(client):
    a, b = _row(client), _row(client)
    client.patch(f"/api/history/{a}", json=_play(finished=True))
    client.patch(f"/api/history/{b}", json=_play(finished=False))
    assert client.get("/api/history/stats").json()["totals"]["finish_rate"] == 0.5


# ── (c) the page measures it ─────────────────────────────────────────


# ── (d) the panel draws it ───────────────────────────────────────────


def test_the_refusal_reads_like_a_sentence(client, store):
    """A reason a person reads should read like one. It used to say
    "1 measured read(s) over 0 day(s)", which is machine noise."""
    rid = _row(client)
    client.patch(f"/api/history/{rid}", json=_play())
    reason = client.get("/api/history/stats?days=90").json()["reason"]
    assert "(s)" not in reason
    assert reason.startswith("1 measured read on one day.")

    rid2 = _row(client)
    client.patch(f"/api/history/{rid2}", json=_play())
    _backdate(store, days_apart=1.0, start_days_ago=5)
    reason = client.get("/api/history/stats?days=90").json()["reason"]
    assert reason.startswith("2 measured reads over 2 days.")
