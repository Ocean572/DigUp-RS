# Connect an AI agent — DigUp as an MCP server

DigUp answers the **Model Context Protocol** (JSON-RPC 2.0, protocol version `2025-06-18`).
Any MCP-capable harness — Claude Desktop, Claude Code, opencode, pi, Cursor, Codex CLI, or
your own client — can connect and search the folders you indexed. Every tool answer is the
engine's own: the same rows, scores, z-statistics and timings the DigUp UI reads, relayed
verbatim. Nothing re-ranks, reformats, or invents a number, and a refusal (an `ok:false`, a
z-gate empty answer) is the engine declining to guess — the harness passes it on. Your files
stay on your computer; what the agent receives are the engine's answers.

The full REST-side contract (every field, every gate) is in
[`server/docs/API.md`](../server/docs/API.md) §"Connect an AI agent". This page is the
setup guide, harness by harness.

## The two shapes

**stdio — the local desktop.** The `digup` binary (shipped with every desktop package) runs:

```sh
digup mcp [FOLDER]... [--index DIR] [--allow-admin]
```

One JSON-RPC message per line on stdin, one per line on stdout, over the folders you name
(the same folders `digup search` reads, the same index). Tools: `search`, `status`, `show`,
`read`, `find_like` — plus `estimate` with `--allow-admin`. There is no `index` tool here (a
stdio run has no job runner to reach) and no `people` tool (the consent record lives in the
server's config). Nothing listens on a port; the agent starts the command itself.

**HTTP — a server deployment (LAN, self-hosted).** `POST /api/v1/mcp`, the stateless
streamable shape: one JSON-RPC message per POST, one JSON answer per POST (an
`mcp-session-id` header is echoed on every answer); a notification answers `202` with an
empty body, a malformed body `400` with the parse error. The bearer key rides the same gate
as the REST API:

| key | tools it sees |
|---|---|
| read | `search`, `status`, `show`, `read`, `find_like`, `people` |
| admin | the read set, plus `estimate` and `index` |
| none (inert deployment) | the full set, key-free — matching what that deployment's REST admin routes answer key-free |

A read key calling a mutating tool lands on the REST gate's own refusal words. The `person`
filter and the `people` tool ride the faces consent wall (a deployment answers `400` until
the acceptance is recorded).

## The tools

| tool | what it answers |
|---|---|
| `search` | the engine's search answer: `hits` (path, kind, segment, score, z, loc, excerpt…), `strong`, `meaning`. Filters: `limit` (default 10, max 100), `kinds`, `code`, `name_only`, `under` (folder scope), `ext`, `show_duplicates`; HTTP adds `person` and the `after`/`before` calendar window (a pool — the answer's z's are the window's, and it says so via `taken_from`) |
| `status` | the index's live counts, verbatim |
| `show` | one segment's stored full text by its `segment_id` (from a hit row) |
| `read` | a whole indexed file, or a slice: every content segment in location order, relayed verbatim. `from_loc`/`to_loc` slice by location (a neighbour read around a hit), `max_chars` caps the text (the answer says `truncated` when there is more), `code` reads the code index. Stored indexed text only — a path outside the index answers empty, never another file's words; the path never reaches disk |
| `find_like` | similar images (#162/#121). HTTP names the reference by the clicked hit's media handle (paths never cross the REST law); stdio is local and names it by path |
| `people` (HTTP) | the faces surface: status/persons/pending/person/scan, consent-gated as above |
| `estimate`, `index` (HTTP, admin) | the crawl forecast; queue one crawl (a running writer answers the `409` text) |

`read` is the escalation path: when a search row names the right file but the answer is not
in the returned segment, the agent reads the file (or a range around the hit) and grounds
the answer in the whole text.

## Setting up, harness by harness

The digup binary path differs per install: the desktop app ships it inside its bundle
(Linux: `/usr/lib/DigUp/helper/digup` in the AppImage layout; macOS: inside `DigUp.app`;
Windows: inside the install directory), or build it from source (`cargo build --release` →
`target/release/digup`). Replace `/path/to/digup` below accordingly. The DigUp desktop app
also writes this for you: **Settings → MCP** has *Copy the MCP config* (the `mcpServers`
block every client's settings take), *Add to a project* (`.mcp.json`), and a one-click
Claude Desktop registration.

### Claude Desktop

The one-click version: **DigUp app → Settings → MCP → "Claude Desktop: add DigUp
automatically"** — the app writes (or removes) its own line in Claude Desktop's settings
file and touches nothing else in it.

Manually, paste this block into Claude Desktop's `claude_desktop_config.json` (macOS:
`~/Library/Application Support/Claude/`, Linux: `~/.config/Claude/`, Windows:
`%APPDATA%\Claude\`):

```json
{
  "mcpServers": {
    "digup": {
      "command": "/path/to/digup",
      "args": ["mcp", "/data/photos"]
    }
  }
}
```

Then restart Claude Desktop. Folders you add later are picked up by the one-click toggle
automatically; a manual block names the folders it should search.

### Claude Code

stdio:

```sh
claude mcp add digup -- /path/to/digup mcp /data/photos
```

HTTP (a server deployment):

```sh
claude mcp add --transport http digup http://localhost:8787/api/v1/mcp \
  --header "Authorization: Bearer $DIGUP_TOKEN"
```

### opencode

In `opencode.json` (user-level `~/.config/opencode/opencode.json` or project-level):

```json
{
  "mcp": {
    "digup": {
      "type": "local",
      "command": ["/path/to/digup", "mcp", "/data/photos"],
      "enabled": true
    }
  }
}
```

Against a server deployment, the remote shape (the key rides an environment variable, never
the file):

```json
{
  "mcp": {
    "digup": {
      "type": "remote",
      "url": "http://localhost:8787/api/v1/mcp",
      "headers": { "Authorization": "Bearer {env:DIGUP_TOKEN}" },
      "enabled": true
    }
  }
}
```

### pi

pi (https://pi.dev) speaks MCP over stdio and streamable HTTP:

```sh
pi mcp add digup -- /path/to/digup mcp /data/photos          # stdio
pi mcp add digup --url http://localhost:8787/api/v1/mcp \
  --bearer-token-env-var DIGUP_TOKEN                          # HTTP
pi mcp list                                                    # verify: state + tools
```

pi's config files (`~/.pi/agent/mcp.json`, project `.pi/mcp.json`) take the same
`mcpServers` block as Claude Desktop. Two pi notes: its HTTP client is streamable —
DigUp's stateless POST answers plain JSON, which that transport accepts (pi's default
`protocol: "auto"` starts with the `initialize` handshake DigUp answers); and pi's default
tool exposure is `codemode` (tools callable from scripts) — set `"exposure": "direct"` on
the entry if you want the tools declared to the model outright.

### Any other client

The `{"mcpServers": {...}}` block above is the shape Claude Desktop, Cursor, and pi read;
Codex CLI takes the same entry as TOML (`[mcp_servers.digup]`). For a hand-rolled client,
the whole protocol is three POSTs (HTTP shape):

```sh
# initialize
curl -s -X POST http://localhost:8787/api/v1/mcp -H 'content-type: application/json' \
  -H "Authorization: Bearer $DIGUP_TOKEN" \
  -d '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}'
# tools/list, then tools/call
curl -s -X POST http://localhost:8787/api/v1/mcp -H 'content-type: application/json' \
  -H "Authorization: Bearer $DIGUP_TOKEN" \
  -d '{"jsonrpc":"2.0","id":2,"method":"tools/call",
       "params":{"name":"search","arguments":{"q":"what the files say","limit":10}}}'
```

A stdio client writes the same messages as lines on the process's stdin.

## Keys (HTTP deployments)

- **Server-minted keys:** an admin key `GET /api/v1/tokens` lists/rotates them; they land
  in `<config>/tokens.json` (0600). Guarded deployments never mint from the environment.
- **Environment-keyed deployments:** the operator sets the read/admin keys as environment
  variables; there is nothing to mint, and rotation is the operator's.
- Keys ride the `Authorization: Bearer` header — never in argv, never in a URL. The desktop
  app's own MCP entry needs no key at all (stdio is your own machine, your own index).

## Measured behaviour worth knowing

- **First stdio search warms the encoder** — the first semantic query loads the embedding
  model (a few seconds); later searches are warm. The server pre-warms at boot (its health
  endpoint answers 503 until ready).
- **One writer, one index job:** the `index` tool answers the server's `409` text while a
  job runs — never "fix" a 409.
- **Small corpora, fewer strong hits:** the engine's 2.0σ z-gate over a small indexed set
  is the engine's own honesty, identical on every platform — not a server filter.
- **Protocol surface:** `initialize`, `ping`, `tools/list`, `tools/call`, and notifications
  are all answered; unknown methods answer the JSON-RPC error, tool refusals ride
  `isError` with the engine's words.
