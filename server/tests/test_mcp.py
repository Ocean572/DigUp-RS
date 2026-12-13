"""The Model Context Protocol peer (POST /api/v1/mcp), as the SHIPPED server answers it.

The contract this pins is the thin-client law one layer up from REST: a `tools/call`
answer carries the engine's reply VERBATIM in `structuredContent` (the same fields the
desktop UI reads, the transport `id` stripped exactly like REST strips it) plus a short
skimming text — the server authors no numbers here. The gating mirrors the REST gate
field for field: bearer 401s, the read/admin split, the 403 refusal quoted in the
gate's own words, the target scoping, and the deployment's method shapes (the mount's
404/405 ride the route untouched).

Transport: streamable-HTTP stateless — one JSON-RPC 2.0 message per POST, one answer
per POST, `mcp-session-id` echoed; a notification answers 202 with an empty body (the
spec's rule). The stdio front-end (`digup mcp`) is pinned by the CLI suite.
"""

from __future__ import annotations

import pytest

from conftest import _cfg
from support import live_server

READ = "s3cret"
ADMIN = "adm1n"

# The REST gate's refusal, quoted (crates/services/src/mcp.rs READ_SCOPE_WORDS):
# the MCP layer repeats the gate's words, it does not author new refusals.
SCOPE_WORDS = (
    "that is this server's read-scope token; indexing and estimating "
    "need the admin token"
)


@pytest.fixture(scope="module")
def mcp_open(corpus, index, tmp_path_factory):
    """No tokens named: the gate is inert, so key-free reads — and the admin tools
    riding the same openness — are what an inert deployment must answer.
    (FACE_MIN_FACES=1: the people-scan law below pins the singleton shape —
    the core law is the engine's default and pinned by the daemon gates; the
    suite relay runs the law-off deployment, testing the knob chain live.)"""
    with live_server(
        _cfg(index, (corpus,)),
        config_dir=str(tmp_path_factory.mktemp("mcp-open-config")),
        env_extra={"DIGUP_SERVER_FACE_MIN_FACES": "1"},
    ) as c:
        yield c


@pytest.fixture(scope="module")
def mcp_scoped(corpus, index, tmp_path_factory):
    with live_server(
        _cfg(index, (corpus,)),
        config_dir=str(tmp_path_factory.mktemp("mcp-scoped-config")),
        env_extra={
            "DIGUP_SERVER_TOKEN": READ,
            "DIGUP_SERVER_ADMIN_TOKEN": ADMIN,
            "DIGUP_SERVER_FACE_MIN_FACES": "1",
        },
    ) as c:
        yield c


@pytest.fixture(scope="module")
def mcp_admin_only(tmp_path_factory):
    """The admin-only env shape (issue #28): ONE admin token named, no read key —
    the deployment test_security pins as "the read side stays open" while
    index/estimate keep their guard (anonymous /index 401, keyed /index 202).
    The MCP layer mirrors that law: the mutating tools stay behind the key, and
    the gate's anonymous word on the open-reads path is `none` — never the inert
    gate's empty string. Empty tree: the gate test proves the gate, not the
    engine (test_security's precedent)."""
    tree = tmp_path_factory.mktemp("mcp-admin-roots")
    with live_server(
        _cfg(tmp_path_factory.mktemp("mcp-admin-index"), (tree,)),
        config_dir=str(tmp_path_factory.mktemp("mcp-admin-config")),
        env_extra={"DIGUP_SERVER_ADMIN_TOKEN": ADMIN},
    ) as c:
        yield c


@pytest.fixture(scope="module")
def mcp_named_readers(tmp_path_factory):
    """A named reader beside the admin key — the Nextcloud compose shape:
    DIGUP_SERVER_READ_TOKENS names the app's token, so its principal is the
    token's NAME (`nc-a`), never the literal `read` (issue #28: the scan wall
    used to check the literal alone). Empty tree, same precedent."""
    tree = tmp_path_factory.mktemp("mcp-named-roots")
    with live_server(
        _cfg(tmp_path_factory.mktemp("mcp-named-index"), (tree,)),
        config_dir=str(tmp_path_factory.mktemp("mcp-named-config")),
        env_extra={
            "DIGUP_SERVER_ADMIN_TOKEN": ADMIN,
            "DIGUP_SERVER_READ_TOKENS": "nc-a:reader-a",
        },
    ) as c:
        yield c


def rpc(client, token, method, params=None, msg_id=None, raw=None):
    headers = {} if token is None else {"Authorization": f"Bearer {token}"}
    if raw is not None:
        return client.post("/api/v1/mcp", content=raw, headers=headers)
    body = {"jsonrpc": "2.0", "method": method}
    if msg_id is not None:
        body["id"] = msg_id
    if params is not None:
        body["params"] = params
    return client.post("/api/v1/mcp", json=body, headers=headers)


def call(client, token, tool, arguments=None, msg_id=1):
    return rpc(
        client,
        token,
        "tools/call",
        {"name": tool, "arguments": arguments or {}},
        msg_id,
    ).json()["result"]


def tool_names(client, token):
    body = rpc(client, token, "tools/list", msg_id=2).json()
    return [defn["name"] for defn in body["result"]["tools"]]


def comparable(reply, *, drop=("ms", "warning")):
    """One reply stripped to what TWO calls can share — the relay compare's one law.

    Per-call fields go: `ms` (timings move per call; facts don't) and `warning` (an
    encoder warning belongs to the call that paid the load). The media handles go row
    by row on both sides: preview handles are minted PER reply (the media contract: a
    fresh id per answer), so two calls can never compare equal on them. Everything
    else stays verbatim — the engine's facts must compare field for field."""
    out = dict(reply)
    for key in drop:
        out.pop(key, None)
    for row in out.get("hits", []):
        row.pop("media_id", None)
    return out


# ── the handshake, the gate, and the transport shapes ──────────────────────────


def test_initialize_negotiates_the_version_and_echoes_the_session_header(mcp_open):
    first = rpc(
        mcp_open,
        None,
        "initialize",
        {
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": {"name": "suite", "version": "1"},
        },
        msg_id=1,
    )
    assert first.status_code == 200, first.text
    result = first.json()["result"]
    assert result["protocolVersion"] == "2025-06-18"
    assert result["serverInfo"]["name"] == "digup"
    assert (
        isinstance(result["serverInfo"]["version"], str)
        and result["serverInfo"]["version"]
    )
    assert isinstance(result["capabilities"]["tools"], dict)
    assert result["instructions"]  # the relay law, stated to clients

    session = first.headers["mcp-session-id"]
    assert session
    ping = rpc(mcp_open, None, "ping", msg_id=2)
    assert ping.status_code == 200
    assert ping.headers["mcp-session-id"] == session  # stable for the process
    assert ping.json()["result"] == {}


def test_the_bearer_gate_guards_the_endpoint(mcp_scoped):
    naked = rpc(mcp_scoped, None, "initialize", {}, msg_id=1)
    assert naked.status_code == 401
    assert naked.headers["www-authenticate"] == "Bearer"
    assert isinstance(naked.json()["detail"], str)
    assert rpc(mcp_scoped, "wrong", "ping", msg_id=1).status_code == 401
    assert rpc(mcp_scoped, READ, "ping", msg_id=1).status_code == 200


def test_a_notification_answers_202_with_an_empty_body(mcp_scoped):
    accepted = rpc(
        mcp_scoped, READ, "notifications/initialized"
    )  # no id: a notification
    assert accepted.status_code == 202, accepted.text
    assert accepted.content == b""


def test_malformed_bodies_answer_400_with_the_jsonrpc_error(mcp_scoped):
    broken = rpc(mcp_scoped, READ, None, raw=b"{not json")
    assert broken.status_code == 400
    assert broken.json()["error"]["code"] == -32700
    batch = rpc(
        mcp_scoped, READ, None, raw=b'[{"jsonrpc":"2.0","id":1,"method":"ping"}]'
    )
    assert batch.status_code == 400
    assert batch.json()["error"]["code"] == -32600  # one message per POST, spec rule


def test_the_route_rides_the_deployment_method_shapes(mcp_scoped):
    """The 404/405 machinery is the router's, not the endpoint's: GET is the UI mount's
    miss (JSON 404, the measured shape), PUT is the mount's constant 405 `allow: GET, HEAD`."""
    get = mcp_scoped.get("/api/v1/mcp", headers={"Authorization": f"Bearer {READ}"})
    assert get.status_code == 404
    assert get.json()["detail"] == "Not Found"
    put = mcp_scoped.put(
        "/api/v1/mcp", json={}, headers={"Authorization": f"Bearer {READ}"}
    )
    assert put.status_code == 405
    assert put.headers["allow"] == "GET, HEAD"
    assert put.json()["detail"] == "Method Not Allowed"


# ── the tool set mirrors the REST gate ─────────────────────────────────────────


def test_the_read_key_sees_the_read_tools_the_admin_sees_the_mutating_pair(mcp_scoped):
    # `people` is a read tool for the manifest (the faces GETs ride the ordinary
    # bearer gate, so a read key may call it — the consent wall then answers 400
    # through the relay, pinned below); `scan` inside it rides the REST admin gate.
    # `find_like` (#162/#121) is a read verb on the searcher — the read key sees it.
    assert tool_names(mcp_scoped, READ) == [
        "search",
        "status",
        "show",
        "read",
        "find_like",
        "people",
    ]
    assert tool_names(mcp_scoped, ADMIN) == [
        "search",
        "status",
        "show",
        "read",
        "find_like",
        "people",
        "estimate",
        "index",
    ]


def test_the_inert_gate_advertises_the_full_tool_set_key_free(mcp_open):
    # No tokens named: the REST gate is inert — key-free estimate/index answer 202/200
    # (test_security pins that). The MCP tools ride the SAME openness: an inert box is
    # the user's own localhost, and hiding tools the same key-free HTTP answers plainly
    # would invent a gate the deployment does not have.
    assert tool_names(mcp_open, None) == [
        "search",
        "status",
        "show",
        "read",
        "find_like",
        "people",
        "estimate",
        "index",
    ]


def test_a_read_key_calling_the_mutating_tools_lands_on_the_rest_gate_words(mcp_scoped):
    for tool in ("estimate", "index"):
        result = call(mcp_scoped, READ, tool)
        assert result["isError"] is True
        assert result["content"][0]["text"] == SCOPE_WORDS, tool
        assert result["structuredContent"]["detail"] == SCOPE_WORDS, tool
        assert result["structuredContent"]["status"] == 403, tool


def test_an_admin_key_can_estimate_and_index(mcp_scoped):
    forecast = call(mcp_scoped, ADMIN, "estimate")
    assert forecast["isError"] is False, forecast
    folders = forecast["structuredContent"]["folders"]
    assert isinstance(folders, list) and folders
    assert all("folder" in row for row in folders)  # the engine's per-folder rows

    queued = call(mcp_scoped, ADMIN, "index")
    assert queued["isError"] is False, queued
    job = queued["structuredContent"]["job"]  # the REST 202 body: {"ok", "job": {…}}
    assert isinstance(job["id"], str)
    assert job["state"] in ("queued", "running")
    jobs = mcp_scoped.get("/api/v1/jobs", headers={"Authorization": f"Bearer {READ}"})
    assert jobs.status_code == 200
    assert any(record["id"] == job["id"] for record in jobs.json()["jobs"])


def test_an_admin_only_deployment_keeps_the_mutating_tools_behind_the_key(
    mcp_admin_only,
):
    # Issue #28, measured on the shipped binary before the fix: this deployment
    # names ONE admin token, and the REST law test_security pins is "reads open,
    # index/estimate guarded" (anonymous /index 401, keyed /index 202). The MCP
    # layer mirrored neither half: with no read key named, the gate's open-reads
    # path skipped the bearer block, the EMPTY principal reached /mcp, read as
    # admin, and an anonymous tools/call queued a real index job. The gate now
    # answers that path's anonymous caller `none` — the mutating pair stays
    # behind the key, the read tools stay visible (the shape's open reads).
    assert tool_names(mcp_admin_only, None) == [
        "search",
        "status",
        "show",
        "read",
        "find_like",
        "people",
    ]
    for tool in ("estimate", "index"):
        result = call(mcp_admin_only, None, tool)
        assert result["isError"] is True, tool
        assert result["content"][0]["text"] == SCOPE_WORDS, tool
        assert result["structuredContent"]["detail"] == SCOPE_WORDS, tool
        assert result["structuredContent"]["status"] == 403, tool
    # The anonymous scan answer rides the same wall (the gate's anonymous word
    # `none` is not the admin wall's): REST refuses the anonymous scan 401 at
    # the admin route; the tool layer's one refusal shape is the admin wall's
    # words — the transport is the JSON-RPC result, and the wall answers the
    # principal's scope, not the missing header.
    scan = call(mcp_admin_only, None, "people", {"action": "scan"})
    assert scan["isError"] is True
    assert scan["structuredContent"]["detail"] == SCOPE_WORDS
    # The REST wall, field for field: anonymous index 401, the admin key 202.
    assert mcp_admin_only.post("/api/v1/index", json={}).status_code == 401
    assert (
        mcp_admin_only.post(
            "/api/v1/index",
            json={},
            headers={"Authorization": f"Bearer {ADMIN}"},
            timeout=300.0,
        ).status_code
        == 202
    )
    # The wall refuses scope, not the key: the admin key's own tool call works.
    # The keyed calls ride generous timeouts — a cold target's first engine call
    # pays the searcher spawn + ready handshake (the suite's slow pins do the
    # same); the wall refusals above answer without the engine.
    body = {
        "jsonrpc": "2.0",
        "id": 61,
        "method": "tools/call",
        "params": {"name": "estimate", "arguments": {}},
    }
    forecast = mcp_admin_only.post(
        "/api/v1/mcp",
        json=body,
        headers={"Authorization": f"Bearer {ADMIN}"},
        timeout=300.0,
    ).json()["result"]
    assert forecast["isError"] is False, forecast


# ── the relay law: the engine's answer, verbatim ───────────────────────────────


def test_a_search_tool_call_relays_the_rest_answer_field_for_field(mcp_scoped):
    direct = mcp_scoped.post(
        "/api/v1/search",
        json={"q": "wakeboarding", "limit": 5},
        headers={"Authorization": f"Bearer {READ}"},
    )
    assert direct.status_code == 200, direct.text
    result = call(mcp_scoped, READ, "search", {"q": "wakeboarding", "limit": 5})
    assert result["isError"] is False
    assert "id" not in result["structuredContent"] and "id" not in direct.json()
    relayed, rest = comparable(result["structuredContent"]), comparable(direct.json())
    assert relayed == rest, (
        "the tool must answer exactly what the REST endpoint answers"
    )
    assert relayed["hits"], "the corpus's planted wakeboard answers must come through"
    summary = result["content"][0]["text"]
    assert summary.startswith(f"{len(rest['hits'])} hits,")


def test_the_search_tool_relays_the_name_only_arg_to_the_rest_field(mcp_scoped):
    # #66 (2026-11-25): the tool IS the REST handler (the relay law), so the
    # `name_only` arg answers exactly what the endpoint answers — the names-only
    # rows, `meaning` false, no invented filter.
    direct = mcp_scoped.post(
        "/api/v1/search",
        json={"q": "wakeboarding", "name_only": True, "limit": 5},
        headers={"Authorization": f"Bearer {READ}"},
    )
    assert direct.status_code == 200, direct.text
    result = call(
        mcp_scoped, READ, "search", {"q": "wakeboarding", "name_only": True, "limit": 5}
    )
    assert result["isError"] is False
    relayed, rest = comparable(result["structuredContent"]), comparable(direct.json())
    assert relayed == rest, (
        "the tool must answer exactly what the REST endpoint answers"
    )
    assert relayed["meaning"] is False and relayed["hits"]


def test_the_search_tool_relays_the_scope_args(mcp_scoped, corpus):
    # #206/#132/#188 (2026-11-25): the tool IS the REST handler (the relay law),
    # so the `under`/`ext` args answer exactly what the endpoint answers — the
    # scoped extension rows, the engine's scores verbatim, no invented filter.
    body = {
        "q": "wakeboarding",
        "under": [f"{corpus}/videos"],
        "ext": ["webm"],
        "limit": 5,
    }
    direct = mcp_scoped.post(
        "/api/v1/search", json=body, headers={"Authorization": f"Bearer {READ}"}
    )
    assert direct.status_code == 200, direct.text
    result = call(mcp_scoped, READ, "search", body)
    assert result["isError"] is False
    relayed, rest = comparable(result["structuredContent"]), comparable(direct.json())
    assert relayed == rest, (
        "the tool must answer exactly what the REST endpoint answers"
    )
    assert relayed["hits"]
    videos = f"{corpus}/videos"
    assert all(
        h["path"].startswith(videos) and h["path"].endswith(".webm")
        for h in relayed["hits"]
    )


# ── find_like (#162/#121, 2026-11-25): the tool IS the REST route (the `people`
# law): the API surface names the reference by its minted handle — paths never
# cross the API — and the answer relays field for field, refusals' bodies included.


def test_the_find_like_tool_names_the_minted_handle_not_the_path(mcp_scoped):
    defs = rpc(mcp_scoped, READ, "tools/list", msg_id=9).json()["result"]["tools"]
    find = next(defn for defn in defs if defn["name"] == "find_like")
    props = find["inputSchema"]["properties"]
    assert "media_id" in props, "the API surface names the reference by its handle"
    assert "path" not in props, "paths never cross the API surface"
    assert find["inputSchema"]["required"] == ["media_id"]


# The Calendar window (round thirteen, 2026-12-01, METADATA.md §4): the tools publish
# `after`/`before` and relay the REST answer field for field — including `taken_from`, the
# window the pool ran on. The tool authors no edge rule of its own: a date the calendar cannot
# name is the REST route's 422 body, quoted on the tool reply.


def test_the_search_tools_publish_the_calendar_window(mcp_scoped):
    defs = rpc(mcp_scoped, READ, "tools/list", msg_id=10).json()["result"]["tools"]
    for name in ("search", "find_like"):
        schema = next(d for d in defs if d["name"] == name)["inputSchema"]
        props = schema["properties"]
        assert {"after", "before"} <= set(props), f"{name} publishes no window"
        assert all(props[key]["type"] == "string" for key in ("after", "before")), (
            "dates are spelled, never numeric"
        )
        assert "after" not in schema.get("required", []) and "before" not in schema.get(
            "required", []
        ), "the window is always optional"


def test_a_windowed_tool_call_relays_the_window_the_pool_ran_on(mcp_scoped):
    window = {"after": "2024-01-01", "before": "2024-12-31"}
    body = {"q": "wakeboarding", "limit": 20, **window}
    direct = mcp_scoped.post(
        "/api/v1/search", json=body, headers={"Authorization": f"Bearer {READ}"}
    )
    assert direct.status_code == 200, direct.text
    result = call(mcp_scoped, READ, "search", body)
    assert result["isError"] is False
    relayed, rest = comparable(result["structuredContent"]), comparable(direct.json())
    assert relayed == rest, "the tool relays the REST answer, taken_from included"
    assert relayed["taken_from"]["from_day"].startswith("2024-01-01")

    refused = call(mcp_scoped, READ, "search", {"q": "x", "after": "last Tuesday"})
    assert refused["isError"] is True, (
        "a date the calendar cannot name is refused, not ignored"
    )
    assert "not a date" in refused["content"][0]["text"], (
        "the agent's skimming text carries the API's own 422 words, not a shrug"
    )


def test_the_find_like_tool_relays_the_rest_answer_field_for_field(mcp_scoped):
    seed = mcp_scoped.post(
        "/api/v1/search",
        json={"q": "wakeboarding", "limit": 20},
        headers={"Authorization": f"Bearer {READ}"},
    ).json()
    photo = next(h for h in seed["hits"] if h["kind"] == "image")
    body = {"media_id": photo["media_id"], "limit": 8}
    direct = mcp_scoped.post(
        "/api/v1/find-like", json=body, headers={"Authorization": f"Bearer {READ}"}
    )
    assert direct.status_code == 200, direct.text
    result = call(mcp_scoped, READ, "find_like", body)
    assert result["isError"] is False
    relayed, rest = comparable(result["structuredContent"]), comparable(direct.json())
    found = {"media_id": photo["media_id"], "kind": "image"}
    assert relayed.pop("found_from", None) == found
    assert rest.pop("found_from", None) == found
    assert relayed == rest, (
        "the tool must answer exactly what the REST endpoint answers"
    )
    # The suite pool's measured gate answer (see test_api's find-like pin): the tool
    # relays the engine's honest empty — it never pads it.
    assert relayed["hits"] == [] and relayed["meaning"] is True


def test_find_like_with_an_unknown_handle_answers_the_media_404(mcp_scoped):
    result = call(mcp_scoped, READ, "find_like", {"media_id": "deadbeef"})
    assert result["isError"] is True
    # The relay passes the REST body through verbatim (relay() in server/src/mcp.rs:
    # strip the daemon id, add nothing) — the media route's 404 detail rides plain.
    assert result["structuredContent"] == {"detail": "no media handle deadbeef"}
    assert result["content"][0]["text"], "the skim text always rides"


def test_the_status_tool_counts_match_the_rest_status(mcp_scoped):
    rest = mcp_scoped.get(
        "/api/v1/status", headers={"Authorization": f"Bearer {READ}"}
    ).json()
    result = call(mcp_scoped, READ, "status")
    assert result["isError"] is False
    counts = result["structuredContent"]
    for key in ("files", "searchable", "pending", "unfinished", "vectors"):
        assert counts[key] == rest[key], key


def test_the_people_tool_relays_the_consent_wall_exactly_as_the_rest_gate(mcp_scoped):
    # The faces wall on the tool reply: the same handler the browser calls, so the
    # 400 sentence is the gate's own words, verbatim (the peer core authors none).
    result = call(mcp_scoped, READ, "people", {"action": "persons"})
    assert result["isError"] is True
    direct = mcp_scoped.get(
        "/api/v1/faces/persons", headers={"Authorization": f"Bearer {READ}"}
    )
    assert direct.status_code == 400, direct.text
    # The relay is the REST body, whole: the consent wall's 400 carries `detail`
    # (the bearer gate's 403 body carries `status` — the estimate/index pin above
    # proves that shape; the faces wall's body does not invent one).
    assert result["structuredContent"] == direct.json(), (result, direct.json())
    # A read key asking the scan lands on the bearer admin wall — measured
    # 2026-11-22, this box: the MIDDLEWARE fires first on REST (403 with the
    # SCOPE body, {"detail": …} as refuse() shapes it), before the handler's
    # consent guard. A tool call skips the middleware, so the front-end quotes
    # the SAME sentence for the SAME principal (the thin-client law: the tool
    # answers exactly what REST answers).
    refused = call(mcp_scoped, READ, "people", {"action": "scan"})
    assert refused["isError"] is True
    rest_scan = mcp_scoped.post(
        "/api/v1/faces/scan", json={}, headers={"Authorization": f"Bearer {READ}"}
    )
    assert rest_scan.status_code == 403, rest_scan.text
    assert refused["structuredContent"] == rest_scan.json(), (refused, rest_scan.json())
    # An unknown action lands on the JSON-RPC invalid-params refusal — the same
    # shape as `show` without a segment_id: execute()'s Err goes out as an
    # envelope error (there is no tools/call result to read), not an isError
    # tool result.
    bad = rpc(
        mcp_scoped,
        READ,
        "tools/call",
        {"name": "people", "arguments": {"action": "reboot"}},
        msg_id=41,
    ).json()
    assert bad["error"]["code"] == -32602, bad
    assert "no such action" in bad["error"]["message"], bad["error"]
    # action=person without a person id is refused as bad params.
    missing = rpc(
        mcp_scoped,
        READ,
        "tools/call",
        {"name": "people", "arguments": {"action": "person"}},
        msg_id=42,
    ).json()
    assert missing["error"]["code"] == -32602, missing


def test_the_scan_wall_refuses_every_read_principal_not_just_the_literal_one(
    mcp_named_readers,
):
    # Issue #28, measured: the tool's scan wall checked the literal principal
    # `read` alone — a NAMED reader (the Nextcloud compose shape: its principal
    # is the token's NAME) slipped past it to the consent guard, while REST's
    # admin wall refuses the same caller 403. The wall is now the gate's own
    # verdict on the principal (answers_admin_wall): every read key answers on
    # the tool exactly what REST answers on the route.
    named = {"Authorization": "Bearer reader-a"}
    rest_named = mcp_named_readers.post("/api/v1/faces/scan", json={}, headers=named)
    assert rest_named.status_code == 403, rest_named.text
    refused = call(mcp_named_readers, "reader-a", "people", {"action": "scan"})
    assert refused["isError"] is True
    assert refused["structuredContent"] == rest_named.json(), (
        refused,
        rest_named.json(),
    )
    # Admin passes the wall — the consent guard is what answers it: the 400 on
    # the unconsented deployment, the gate's own words through the relay (the
    # wall order the faces law measures: the admin wall's 403 fires before the
    # handler's consent 400, for the read keys; the admin key rides past both).
    body = {
        "jsonrpc": "2.0",
        "id": 60,
        "method": "tools/call",
        "params": {"name": "people", "arguments": {"action": "scan"}},
    }
    admin_scan = mcp_named_readers.post(
        "/api/v1/mcp",
        json=body,
        headers={"Authorization": f"Bearer {ADMIN}"},
        timeout=300.0,
    ).json()["result"]
    assert admin_scan["isError"] is True, admin_scan
    direct = mcp_named_readers.post(
        "/api/v1/faces/scan",
        json={},
        headers={"Authorization": f"Bearer {ADMIN}"},
        timeout=300.0,
    )
    assert direct.status_code == 400, direct.text
    assert admin_scan["structuredContent"] == direct.json(), (admin_scan, direct.json())


def test_the_people_tool_scans_the_corpus_and_relays_the_person_rows(mcp_open):
    # The inert box is the user's own localhost: the key-free consent act, the key-free
    # scan (synchronous on the engine's clock — the 12 corpus photos, seconds per
    # photo), and the rows relay field-for-field from the same REST answers.
    status = call(mcp_open, None, "people")
    assert (
        status["isError"] is False and status["structuredContent"]["consented"] is False
    )
    assert (
        mcp_open.post("/api/v1/faces/consent", json={"accept": True}).json()[
            "consented"
        ]
        is True
    )

    body = {
        "jsonrpc": "2.0",
        "id": 50,
        "method": "tools/call",
        "params": {"name": "people", "arguments": {"action": "scan"}},
    }
    scanned = mcp_open.post("/api/v1/mcp", json=body, timeout=900.0).json()["result"]
    assert scanned["isError"] is False, scanned
    scan = scanned["structuredContent"]["scan"]
    # The law, not one run's numbers: the 12 corpus photos are walked whole —
    # first run decodes them (files 12, fresh 0), a suite rerun on the same
    # faces.sqlite skips every one as recorded (files 0, fresh 12; schema 2's
    # piggyback freshness). And the scan's own arithmetic: every face assigned.
    assert scan["files"] + scan["fresh"] == 12, scan
    assert scan["assigned"] == scan["faces"], scan
    assert scan["faces"] >= 0, scan

    counts = mcp_open.get("/api/v1/faces/status").json()["counts"]
    rest = mcp_open.get("/api/v1/faces/persons").json()
    relayed = call(mcp_open, None, "people", {"action": "persons"})
    assert relayed["isError"] is False
    # Preview handles are minted per answer (the media contract: a fresh id per
    # reply), so they cannot compare equal across two calls — strip them row by
    # row, on both sides, exactly as the search relay test does (every cover row
    # carries one on both sides — asserted on the way through the strip). The
    # pre-rendered card handle (round eleven) is minted per answer by the same law.
    for row in relayed["structuredContent"]["persons"] + rest["persons"]:
        assert "media_id" in row["cover_face"], row
        row["cover_face"].pop("media_id")
        assert "cover_media" in row, row
        row.pop("cover_media")
    assert relayed["structuredContent"] == rest, "the tool answers what REST answers"
    # The paintable window rides the tool too: the `limit` arg becomes the route's
    # `?limit=` (the tool relays the route, including its 422 for a bad limit).
    windowed = call(mcp_open, None, "people", {"action": "persons", "limit": 1})
    assert windowed["isError"] is False
    rest1 = mcp_open.get("/api/v1/faces/persons", params={"limit": 1}).json()
    for row in windowed["structuredContent"]["persons"] + rest1["persons"]:
        row["cover_face"].pop("media_id")
        row.pop("cover_media")
    assert windowed["structuredContent"] == rest1, (
        "the tool answers what REST answers, window included"
    )
    assert len(rest1["persons"]) == 1, rest1
    bad = call(mcp_open, None, "people", {"action": "persons", "limit": 0})
    assert bad["isError"] is True and bad["structuredContent"]["detail"][0]["loc"] == [
        "query",
        "limit",
    ], bad
    persons = rest["persons"]
    # Person law (the suite's law for centroid geometry, FACES.md): every stored
    # face lands in a person, nothing queued, 1 <= persons <= faces.
    assert counts["assigned"] == counts["faces"], counts
    assert counts["pending"] == 0, counts
    assert 1 <= len(persons) <= counts["faces"], (persons, counts)
    assert sum(p["count"] for p in persons) == counts["assigned"]  # every face landed
    assert all(
        p["cover_face"]["width"] > 0 for p in persons
    )  # the crop map rides the relay
    one = call(
        mcp_open, None, "people", {"action": "person", "person": persons[0]["id"]}
    )
    assert one["isError"] is False
    assert [f["id"] for f in one["structuredContent"]["faces"]] == [
        f["id"]
        for f in mcp_open.get(f"/api/v1/faces/person/{persons[0]['id']}").json()[
            "faces"
        ]
    ]
    # The painted page rides the tool too (same relay law as the window above).
    page = call(
        mcp_open,
        None,
        "people",
        {
            "action": "person",
            "person": persons[0]["id"],
            "limit": 1,
            "offset": 0,
            "order": "photo",
        },
    )
    assert page["isError"] is False
    rest_page = mcp_open.get(
        f"/api/v1/faces/person/{persons[0]['id']}",
        params={"limit": 1, "offset": 0, "order": "photo"},
    ).json()
    for face in page["structuredContent"]["faces"] + rest_page["faces"]:
        face.pop("media_id")
    assert page["structuredContent"] == rest_page, (
        "the tool answers what REST answers, page included"
    )
    assert len(rest_page["faces"]) == 1, rest_page

    # The People filter on the search tool (round six, 2026-11-23): the `person` arg
    # rides the REST search body, and the answer is the REST answer — the faces-store
    # membership relay, rows dropped whole, the engine's numbers untouched.
    q = "name: corpus"  # the roots' folder token hits every corpus file's name segment
    plain = call(mcp_open, None, "search", {"q": q, "limit": 100})
    assert plain["isError"] is False
    plain_paths = {h["path"] for h in plain["structuredContent"]["hits"]}
    assert plain_paths, "the corpus answers its own folder token"
    owned = {f["path"] for f in one["structuredContent"]["faces"]}
    person = persons[0]["id"]
    rest_filtered = mcp_open.post(
        "/api/v1/search", json={"q": q, "limit": 100, "person": person}
    ).json()
    tool_filtered = call(
        mcp_open, None, "search", {"q": q, "limit": 100, "person": person}
    )
    assert tool_filtered["isError"] is False
    # The mint law is read BEFORE the strip below: `dict()` is SHALLOW, so the pop
    # loop walks the tool's OWN row dicts — a `h["media_id"]` assert after the pops
    # is a KeyError on rows the strip already mutated (measured 2026-11-25: the
    # `KeyError 'media_id'` in CI #68 and in the suite runs is this ordering —
    # the relay itself carries the per-call minted ids just like REST does).
    assert all(h.get("media_id") for h in tool_filtered["structuredContent"]["hits"]), (
        "the filtered relay mints handles on every row"
    )
    relayed, rest = (
        comparable(tool_filtered["structuredContent"]),
        comparable(rest_filtered),
    )
    assert relayed == rest, "the tool answers what REST answers, filter included"
    kept = {h["path"] for h in rest["hits"]}
    assert kept == plain_paths & owned, (kept, plain_paths, owned)  # membership relayed
    # The 422 law rides the tool as the REST body's own item.
    bad = call(mcp_open, None, "search", {"q": q, "person": 0})
    assert bad["isError"] is True and bad["structuredContent"]["detail"][0]["loc"] == [
        "body",
        "person",
    ], bad


def test_the_show_tool_reads_a_segments_stored_text(mcp_scoped):
    # The folder token answers ONLY name segments (every file's name row carries its
    # excerpt text), so hits[0] is a name row on every crawl — a visual query's top
    # hit can be an image/frame row, which stores no text, making the pick
    # crawl-dependent (measured 2026-11-25: the "wakeboarding" pick flipped between
    # suite runs — the relay merge / rowid-tie law the repo notes pin).
    hits = mcp_scoped.post(
        "/api/v1/search",
        json={"q": "name: corpus", "limit": 5},
        headers={"Authorization": f"Bearer {READ}"},
    ).json()["hits"]
    assert hits
    result = call(mcp_scoped, READ, "show", {"segment_id": hits[0]["segment_id"]})
    assert result["isError"] is False, result
    assert isinstance(result["structuredContent"]["text"], str)
    assert (
        "id" not in result["structuredContent"]
    )  # the daemon's transport id, stripped


def test_an_unknown_tool_and_method_answer_jsonrpc_errors(mcp_scoped):
    unknown = rpc(mcp_scoped, READ, "tools/call", {"name": "reboot"}, msg_id=9).json()
    assert unknown["error"]["code"] == -32602
    method = rpc(mcp_scoped, READ, "resources/read", {}, msg_id=10).json()
    assert method["error"]["code"] == -32601
