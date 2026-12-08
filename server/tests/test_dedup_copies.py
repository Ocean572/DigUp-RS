"""B0 UI round (2026-12-07) — `path_ids`: the copies surface's handles.

The server mints a media handle for EVERY path of a grouped hit, parallel to the
engine's `paths[]` (index 0 is the representative's own `media_id`), so a preview can
list every copy of a content and open the one on screen — the open button belongs to
the image you are looking at. The pin is self-contained on purpose: the suite corpus
carries no identical-content groups (B0's own commit law — grouping is a no-op for
every existing pin), so this module plants its own byte-identical pair in a tmp tree,
indexes it, and reads the answer through the live server. Nothing here touches the
shared corpus or the shared index.
"""

from __future__ import annotations

import shutil
from pathlib import Path

import pytest

from conftest import _cfg, _cli_index
from support import live_server


@pytest.fixture(scope="module")
def copies_client(corpus, tmp_path_factory):
    """A tiny tree: one photo, its byte-identical copy in another folder, one unique
    photo. Indexed once through the plain CLI (the conftest's own shape), served by a
    live app over its own config dir."""
    root = tmp_path_factory.mktemp("copies-corpus")
    photos, inbox = root / "photos", root / "inbox"
    photos.mkdir()
    inbox.mkdir()
    shutil.copy(corpus / "photos" / "cat-sitting-on-a-sofa.jpg", photos / "cat.jpg")
    shutil.copy(
        corpus / "photos" / "cat-sitting-on-a-sofa.jpg", inbox / "cat-backup.jpg"
    )
    shutil.copy(corpus / "photos" / "wakeboard-logan.jpg", photos / "wakeboard.jpg")
    folder = tmp_path_factory.mktemp("copies-index")
    _cli_index(_cfg(folder, (root,)), timeout=1800.0)
    config = str(tmp_path_factory.mktemp("copies-config"))
    with live_server(_cfg(folder, (root,)), config_dir=config) as c:
        yield c, root


def test_the_grouped_hit_carries_path_ids_parallel_to_paths(copies_client):
    client, root = copies_client
    reply = client.post(
        "/api/v1/search", json={"q": "cat", "name_only": True, "limit": 10}
    ).json()
    grouped = [h for h in reply["hits"] if h.get("paths")]
    assert len(grouped) == 1, "the byte-identical pair collapses to one representative"
    hit = grouped[0]
    paths = hit["paths"]
    assert paths[0] == hit["path"], "the engine answers the own path first"
    assert set(paths) == {
        str(root / "photos" / "cat.jpg"),
        str(root / "inbox" / "cat-backup.jpg"),
    }
    ids = hit["path_ids"]
    assert len(ids) == len(paths), "path_ids is parallel to paths"
    assert ids[0] == hit["media_id"], "index 0 is the representative's own handle"
    assert len(set(ids)) == len(ids), "every copy gets its own handle"


def test_every_copy_handle_serves_the_copies_own_bytes(copies_client):
    client, _ = copies_client
    reply = client.post(
        "/api/v1/search", json={"q": "cat", "name_only": True, "limit": 10}
    ).json()
    hit = next(h for h in reply["hits"] if h.get("paths"))
    for path, media_id in zip(hit["paths"], hit["path_ids"]):
        got = client.get(f"/api/v1/media/{media_id}/file")
        assert got.status_code == 200, f"the copy's handle must serve its bytes: {path}"
        assert got.content == Path(path).read_bytes(), (
            f"the handle serves the WRONG file: {path}"
        )


def test_a_unique_hit_carries_neither_paths_nor_path_ids(copies_client):
    client, _ = copies_client
    reply = client.post(
        "/api/v1/search", json={"q": "wakeboard", "name_only": True, "limit": 10}
    ).json()
    assert reply["hits"], "the unique photo answers"
    for hit in reply["hits"]:
        assert "paths" not in hit, "unique content carries no paths field"
        assert "path_ids" not in hit, "unique content carries no path_ids field"


def test_show_duplicates_brings_the_copies_back_as_rows_without_either_field(
    copies_client,
):
    client, root = copies_client
    reply = client.post(
        "/api/v1/search",
        json={"q": "cat", "name_only": True, "limit": 10, "show_duplicates": True},
    ).json()
    rows = reply["hits"]
    assert len(rows) == 2, "one row per copy"
    assert {r["path"] for r in rows} == {
        str(root / "photos" / "cat.jpg"),
        str(root / "inbox" / "cat-backup.jpg"),
    }
    for row in rows:
        assert "paths" not in row and "path_ids" not in row, (
            "the ungrouped shape never carries the copies fields"
        )
        assert row["media_id"], "every row keeps its own handle"
