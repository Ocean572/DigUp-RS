+++
title = "MCP"
description = "Let Claude Desktop, Claude Code, Cursor and any MCP client search your files: the tools DigUp exposes over stdio and HTTP, and the app's one-click registration."
section = "Reference"
order = 7
+++

DigUp ships a [Model Context Protocol](https://modelcontextprotocol.io) server in the same `digup` binary the app uses, so an assistant can search your files as tools — the same engine, the same answers the app shows, with nothing re-ranked or reformatted on the way. It comes in two shapes: **stdio**, for agents on your own machine, and **HTTP**, for agents on your network.

## In the app: one click

Settings → General → **AI agents (MCP server)** hands over the entry agents read, three ways:

- the checkbox writes it into **Claude Desktop's** own config file;
- **Copy the MCP config** puts exactly that document on the clipboard, for any other client's MCP settings — Cursor, Claude Code, Codex CLI, Gemini CLI, opencode and the rest;
- **Add to a project (.mcp.json)** merges it into a folder's `.mcp.json`, the project file Claude Code, Cursor, Codex CLI and opencode read.

Every entry carries the app's live folders, and a folder change rewrites the entries it wrote — an agent searching a stale folder list is worse than a rewrite of DigUp's own line. Only DigUp's key is touched in your file: everything else stays where it is, the first write keeps a `.digupbak`, and a file that doesn't read as JSON is refused untouched. **Remove from .mcp.json** takes DigUp's entry back out.

## The tools

| tool | scope | what it answers |
|---|---|---|
| `search` | read | the search answer: hits with path, kind, segment, score, z, location and excerpt, plus `strong`. `limit` defaults to 10 (max 100) to keep agent context small; `kinds`, `code`, `name_only`, `under`, `ext`, `show_duplicates`, `person` and the `after`/`before` Calendar window ride the REST model |
| `find_like` | read | the files most like a hit already found |
| `status` | read | what's in the index, verbatim from `GET /api/v1/status` |
| `show` | read | one segment's stored full text, by the `segment_id` a hit carries |
| `people` | read (HTTP only) | the People surface: status, persons, pending, naming, scan — behind the same consent wall as REST |
| `estimate` | admin | what a folder would add, and how long the first pass takes |
| `index` | admin (HTTP only) | queue one crawl; a running writer answers with the `409` text |

A tool reply carries the engine's answer verbatim beside a short text block for skimming: the same rows, scores, counts and timings the web UI reads. The gate is the REST gate — bearer tokens, the read/admin split, target scoping and the access log cover MCP calls like any other request.

## Over stdio

The `digup` binary in every desktop package — and the CLI tarballs — runs the server locally:

```sh
digup mcp [FOLDER]... [--index DIR] [--allow-admin]
```

One JSON-RPC message per line on stdin, one per line on stdout, on the folders you name. A stdio run has no job runner, so `index` doesn't exist there, and `estimate` appears only with `--allow-admin`. Claude Desktop's config block:

```json
{ "mcpServers": { "digup": {
    "command": "/usr/lib/DigUp/helper/digup",
    "args": ["mcp", "--index", "/home/me/digup-index", "/data/photos"]
} } }
```

On Windows, point `--index` at the app's index folder (Settings → Storage shows where); see [Command line](/docs/command-line/).

## Over HTTP

`POST /api/v1/mcp` on the [server](/docs/server/): one JSON-RPC 2.0 message per POST, one answer per POST, an `mcp-session-id` header echoed on every answer. Send the bearer key like every other guarded endpoint — the read key answers `search`, `status`, `show`, `find_like` and `people`; the admin key adds `estimate` and `index`. An unguarded deployment answers the full tool set key-free.

```sh
curl -s -X POST http://127.0.0.1:8787/api/v1/mcp \
  -H 'content-type: application/json' -H "Authorization: Bearer $DIGUP_READ_TOKEN" \
  -d '{"jsonrpc":"2.0","id":1,"method":"tools/call",
       "params":{"name":"search","arguments":{"q":"wakeboarding","limit":10}}}'
```

::: tip Next
[The REST API](/docs/api/) documents the endpoints these tools relay; [the server guide](/docs/server/) covers running it.
:::