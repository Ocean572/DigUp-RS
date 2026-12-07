"""The Calendar filter (round thirteen, 2026-12-01, `docs/implementation/METADATA.md`): capture
dates on the store, the `after`/`before` window on the two search routes, and the edge rules the
API answers as 422s.

What is pinned here is the round's three laws, seen from the API (no mocks, the shipped binary):

1. **Every file the index finished carries its capture date and the label naming its source**
   (`info.taken_at`, `info.taken_from`) — read off the suite's own index bytes, the shape the
   hits relay. (The twin law — a `skipped` row keeps the bytes the index stored, which is what
   the cross-engine parity gate compares — is pinned engine-side,
   `crates/core/tests/capture_dates.rs::a_file_the_index_skipped_keeps_its_row_untouched`;
   the suite's own corpus has no skipped file, so nothing here can see it.)
2. **A window is a POOL, not a post-keep** (the `person:` law): the answer says which window it
   ran on (`taken_from`), its rows are the window's files, and its z's are the pool's — not the
   whole field's.
3. **The server invents no date**: the edge rules are the engine's
   (`taken_window_edges`), relayed verbatim, and every refusal is the API's own 422 shape.

The windows are DERIVED from the suite's own index bytes: the corpus's days are its EXIF capture
dates plus the fetch time of the media `corpus/build.sh` fetched, so a pin that hard-coded a year
would move when the corpus is re-fetched. A corpus with no date spread is an honest red here
(`pytest.fail`, never a skip — AGENTS law: every SKIPPED line is a FAIL).
"""

from __future__ import annotations

import json
import sqlite3
import time

import pytest

from conftest import _cfg
from support import live_server

SOURCES = {"exif", "gps", "container", "name", "file"}

# A window no file can be taken inside: the empty-scope rule's shape.
NO_DAY = {"after": "1971-01-01", "before": "1971-12-31"}


@pytest.fixture(scope="module")
def client(corpus, index, tmp_path_factory):
    with live_server(
        _cfg(index, (corpus,)),
        config_dir=str(tmp_path_factory.mktemp("calendar-config")),
    ) as c:
        yield c


def day_of(epoch: int) -> str:
    """A day spelled the way the engine spells an edge — in the indexing machine's zone
    (a zone-less EXIF wall clock becomes an epoch there, METADATA.md §1)."""
    return time.strftime("%Y-%m-%d", time.localtime(epoch))


def done_dates(index) -> list:
    """Every `done` row's (path, epoch, source), read off the suite's own index bytes."""
    db = sqlite3.connect(f"file:{index / 'index.sqlite'}?mode=ro", uri=True)
    try:
        rows = db.execute(
            "SELECT path, cast(json_extract(info,'$.taken_at') as integer), "
            "json_extract(info,'$.taken_from') FROM files WHERE state = 'done'"
        ).fetchall()
    finally:
        db.close()
    return [row for row in rows if row[1] is not None]


@pytest.fixture(scope="module")
def pool(index):
    """A window the suite's dates can prove: the newest day down to the median day, spelled as
    `YYYY-MM-DD`. It pools some files out and keeps some in — which is the whole content of the
    pool law. Derived from the index, never hard-coded."""
    dates = sorted(row[1] for row in done_dates(index))
    assert dates, "the suite index has no dated file"
    inside, outside = set(), set()
    for epoch in dates:
        (inside if epoch >= dates[len(dates) // 2] else outside).add(epoch)
    if not (inside and outside):
        pytest.fail(
            f"the suite corpus answers ONE capture day ({day_of(dates[0])}) — the pool law needs a "
            "dated spread. Rebuild the corpus (server/tests/corpus/build.sh) so its EXIF dates and "
            "its fetch-time dates differ; do not 'fix' this pin"
        )
    return {"after": day_of(dates[len(dates) // 2]), "before": day_of(dates[-1])}


def search(client, **fields):
    reply = client.post(
        "/api/v1/search", json={"q": "wakeboarding", "limit": 40, **fields}
    )
    assert reply.status_code == 200, reply.text
    return reply.json()


# ── 1. the store's law, read off its bytes ─────────────────────────────────────


def test_every_done_file_carries_its_capture_date_and_its_source(index):
    """METADATA.md §1–§2, on the suite's own index: a `done` file ends with a date, and the
    label says which source of the chain named it. The engine never leaves a finished file
    undated (an undated file is invisible to every window, silently)."""
    db = sqlite3.connect(f"file:{index / 'index.sqlite'}?mode=ro", uri=True)
    try:
        assert db.execute("PRAGMA user_version").fetchone()[0] == 8, (
            "the suite's index is v8 (the Calendar's dates ride the additive column, B0)"
        )
        rows = db.execute(
            "SELECT path, state, info FROM files WHERE state = 'done'"
        ).fetchall()
        assert rows, "the suite index is filled"
        for path, _state, info in rows:
            facts = json.loads(info or "{}")
            for key, value in facts.items():
                assert isinstance(value, str), (
                    f"{path}: info.{key} is {value!r} — the map is strings"
                )
            at = facts.get("taken_at")
            assert at is not None, f"{path} finished with no capture date"
            assert at.isdigit(), (
                f"{path}: taken_at is {at!r}, not seconds spelled as a string"
            )
            assert facts.get("taken_from") in SOURCES, (
                f"{path}: taken_from is {facts.get('taken_from')!r}, not a source of the chain"
            )
    finally:
        db.close()


def test_the_window_mask_runs_on_the_expression_index(index):
    """METADATA.md §2's measurement (2.3 ms indexed against 48 ms unindexed on 173 225 rows)
    is worth nothing if the index is missing: the store creates it with its fill, and the mask
    query must spell the cast exactly as the index does, or SQLite scans."""
    db = sqlite3.connect(f"file:{index / 'index.sqlite'}?mode=ro", uri=True)
    try:
        # `PRAGMA index_list` rows are (seq, name, unique, origin, partial) — the NAME is column 1.
        names = {row[1] for row in db.execute("PRAGMA index_list(files)")}
        assert "files_taken_at" in names, f"the mask has no index: {sorted(names)}"
        plan = db.execute(
            "EXPLAIN QUERY PLAN SELECT id FROM files WHERE "
            "cast(json_extract(info,'$.taken_at') as integer) BETWEEN ? AND ?",
            (0, 2_000_000_000),
        ).fetchall()
        assert any("files_taken_at" in row[-1] for row in plan), (
            f"SQLite would scan: {[row[-1] for row in plan]}"
        )
    finally:
        db.close()


# ── 2. a window is a POOL ───────────────────────────────────────────────────────


def test_the_window_pools_the_search_and_names_itself(client, pool):
    """The answer says the window it ran on (`taken_from`), its rows are files taken inside it,
    and every row says where its date came from — the z's of a window are never the field's."""
    reply = search(client, **pool)
    window = reply["taken_from"]
    assert window, "a windowed answer must name the window it ran on"
    assert {"from", "to", "from_day", "to_day"} <= set(window)
    assert window["from"] < window["to"]
    assert len(window["from_day"]) == 10 and len(window["to_day"]) == 10, (
        f"the days are spelled for the human: {window}"
    )
    assert window["from_day"] == pool["after"] and window["to_day"] == pool["before"], (
        "the engine's edges are the spelled days, inclusive on both"
    )
    for hit in reply["hits"]:
        facts = hit.get("info") or {}
        assert facts.get("taken_from") in SOURCES, f"{hit['path']}: {facts}"
        assert window["from"] <= int(facts["taken_at"]) <= window["to"], (
            f"{hit['path']} is outside the window it answered in"
        )


def test_an_unwindowed_answer_carries_no_window(client):
    """The field-less verb is byte-identical to the pre-Round-13 one: no `taken_from` on the
    reply, no window invented by the server (README §"the engine is not a filter")."""
    plain = search(client)
    assert "taken_from" not in plain, plain.keys()
    for hit in plain["hits"]:
        assert "taken_at" in (hit.get("info") or {}), "every relayed file knows its day"


def test_a_window_holding_no_day_answers_no_hits(client):
    """The empty-scope rule, METADATA.md §3: a window with no file in it answers no hits, never
    an unscoped search — and it says which window it ran on, so the empty is honest."""
    reply = search(client, **NO_DAY)
    assert reply["hits"] == []
    assert reply["strong"] == 0
    assert reply["taken_from"]["from_day"].startswith("1971-")


def test_one_sided_edges_are_a_since_and_an_until_search(client, pool):
    """`after` alone and `before` alone are both legal, and the label says which edge is open
    (`earliest` / `latest`) — the UI's unset edge is not a date the engine has to name."""
    since = search(client, after=pool["after"])
    assert since["taken_from"]["from_day"] == pool["after"]
    assert (
        since["taken_from"]["to"] is None and since["taken_from"]["to_day"] == "latest"
    )

    until = search(client, before=pool["before"])
    assert (
        until["taken_from"]["from"] is None
        and until["taken_from"]["from_day"] == "earliest"
    )
    assert until["taken_from"]["to_day"] == pool["before"]
    for hit in until["hits"]:
        assert int(hit["info"]["taken_at"]) <= until["taken_from"]["to"]


def test_the_windowed_zs_are_the_pools_not_the_fields(client, pool):
    """The pool law, measured: the same rows scored inside a smaller pool. Every hit of the
    windowed answer is in the unwindowed one (a pool drops candidates, it never invents any),
    and the shared rows' z's are NOT the field's — the modality means and the pool mean are
    computed inside the window (METADATA.md §3, the `person:` law)."""
    pooled = search(client, **pool)
    field = search(client)
    whole = {(h["path"], h["segment_id"]): h for h in field["hits"]}
    shared = [
        (whole[key], hit)
        for key, hit in (((h["path"], h["segment_id"]), h) for h in pooled["hits"])
        if key in whole
    ]
    assert shared, (
        "the pool shares no row with the field's answer — with every row at limit 40 over the "
        f"corpus that means the pool ranked its winners out of the field's answer: "
        f"{[h['path'] for h in pooled['hits']]}"
    )
    assert all(abs(a["z"] - b["z"]) > 1e-9 for a, b in shared), (
        "the window's z's are its own: an identical z means the pool was not applied"
    )


def test_find_like_takes_the_window_as_the_pool_it_ranks(client, pool):
    """`/find-like` carries the same fields: the pool the reference's vector ranks. The web UI
    and the desktop app never send them (find-like answers pictures across the field) — the
    verb is published for API and CLI clients, and it says which pool it ranked."""
    seed = search(client, **pool)
    assert seed["hits"], f"the suite corpus answered nothing inside {pool}"
    reference = seed["hits"][0]
    reply = client.post(
        "/api/v1/find-like",
        json={"media_id": reference["media_id"], "limit": 20, **pool},
    )
    assert reply.status_code == 200, reply.text
    body = reply.json()
    assert body["taken_from"]["from_day"] == pool["after"]
    for hit in body["hits"]:
        facts = hit.get("info") or {}
        assert (
            facts.get("taken_from") in SOURCES
            and body["taken_from"]["from"]
            <= int(facts["taken_at"])
            <= body["taken_from"]["to"]
        )


# ── 3. the edge rules, at the API's own gate ───────────────────────────────────


def test_a_number_is_refused_the_way_a_string_field_refuses_it(client):
    """`after`/`before` are spelled, never numeric (METADATA.md §4): the epoch spelling is the
    digits AS a string, and a JSON number is pydantic's `string_type` item."""
    for name in ("after", "before"):
        bad = client.post("/api/v1/search", json={"q": "x", name: 1_700_000_000})
        assert bad.status_code == 422, bad.text
        items = [item for item in bad.json()["detail"] if item["loc"] == ["body", name]]
        assert items and all(item["type"] == "string_type" for item in items), (
            bad.json()["detail"]
        )


def test_a_day_the_calendar_cannot_name_names_its_own_field(client):
    """The engine's own edge rule (`taken_window_edges`) is what answers, relayed as the API's
    422: `value_error` on the field the client sent, with the engine's sentence beside it."""
    bad = client.post("/api/v1/search", json={"q": "x", "after": "last Tuesday"})
    assert bad.status_code == 422, bad.text
    detail = bad.json()["detail"]
    names = {tuple(item["loc"]) for item in detail}
    assert names == {("body", "after")}, detail
    assert all(item["type"] == "value_error" for item in detail)
    assert "not a date" in detail[0]["msg"] and "YYYY-MM-DD" in detail[0]["msg"], detail


def test_a_year_and_a_month_are_windows_the_engine_names(client, pool):
    """`YYYY` names a whole year and `YYYY-MM` a whole month (METADATA.md §4): the edges the
    answer spells are that year's first day and that month's last day."""
    reply = search(client, after="1970", before=pool["before"])
    assert reply["taken_from"]["from_day"] == "1970-01-01"
    assert reply["taken_from"]["to_day"] == pool["before"]
    month = pool["after"][:7]
    edges = search(client, after=month, before=month)
    assert edges["taken_from"]["from_day"] == f"{month}-01"
    assert edges["taken_from"]["to_day"].startswith(month), edges["taken_from"]


def test_an_after_past_its_before_is_said_naming_both_fields(client):
    """A window holding no day has no answer, so the refusal names both fields (the client's
    pair is the error, not one of its halves)."""
    bad = client.post(
        "/api/v1/search", json={"q": "x", "after": "2024-12-31", "before": "2024-01-01"}
    )
    assert bad.status_code == 422, bad.text
    detail = bad.json()["detail"]
    assert {tuple(item["loc"]) for item in detail} == {
        ("body", "after"),
        ("body", "before"),
    }, detail
    assert all("holds no day" in item["msg"] for item in detail), detail
    # The same rules on the reference route, same shapes.
    like = client.post(
        "/api/v1/find-like",
        json={
            "media_id": "deadbeefdeadbe",
            "after": "2024-12-31",
            "before": "2024-01-01",
        },
    )
    assert like.status_code == 422, like.text
    assert {tuple(item["loc"]) for item in like.json()["detail"]} == {
        ("body", "after"),
        ("body", "before"),
    }


def test_a_null_edge_is_the_field_less_verb(client):
    """`null` is "no window" (the models' `str | None`), not a date the engine must parse, and
    it answers exactly like the absent field."""
    named = client.post(
        "/api/v1/search", json={"q": "wakeboarding", "after": None, "before": None}
    ).json()
    absent = search(client)
    assert "taken_from" not in named
    assert [h["path"] for h in named["hits"]] == [h["path"] for h in absent["hits"]]
