+++
title = "REST API"
description = "Every endpoint of digup-server: search, index, jobs, media and people over HTTP, with tokens, status codes and the engine's own answers."
section = "Reference"
order = 6
+++

`digup-server` answers `/api/v1` over HTTP: the engine's own search, indexing and job answers, relayed verbatim. The interactive documentation is in the running server itself — `/api/v1/docs` — and the machine-readable schema is `/api/v1/openapi.json`. Both, like `GET /api/v1/health`, are deliberately open; everything else follows the tokens below.

## Endpoints

| Endpoint | Scope | What it does |
|---|---|---|
| `GET /api/v1/health` | open | the container's health; `503` while the searcher warms or respawns — the health check counts it as alive |
| `GET /api/v1/status` | read | what's in the index: counts by kind, roots, progress |
| `POST /api/v1/search` | read | one query, the engine's answer — below |
| `POST /api/v1/find-like` | read | the files most like a hit already found |
| `POST /api/v1/embed_ahead` | read | warm the model on a query before searching it |
| `POST /api/v1/estimate` | admin | what a folder would add to the index, and how long the first pass takes |
| `POST /api/v1/index` | admin | start an index job: `202` when queued, `409` while one runs; `{"prune": true}` retires rows for files no longer under the roots |
| `GET /api/v1/jobs`, `GET /api/v1/jobs/{id}` | read | the job log, newest first |
| `GET /api/v1/media/{id}/preview`, `/text`, `/file` | read | a hit's preview (an image, a PDF page, a video frame at its moment, seekable), its stored text, the file itself |
| `GET`/`POST /api/v1/faces/…` | consent-gated | the People surface: consent, scan, persons, naming — every route answers the consent wall's `400` until the deployment records an acceptance |
| `POST /api/v1/mcp` | read (+admin tools) | the Model Context Protocol, one JSON-RPC message per POST — [the MCP page](/docs/mcp/) |
| `GET`/`POST /api/v1/targets` | admin | the named indexes the server supervises — below |

## Search

```sh
curl -s -X POST http://127.0.0.1:8787/api/v1/search \
  -H 'content-type: application/json' \
  -d '{"q": "wakeboarding", "limit": 5}'
```

The answer is the engine's: `hits` (path, kind, segment, score, z, location, excerpt…), `strong`, and the timing — nothing re-ranked or reworded on the way. The fields:

| field | default | notes |
|---|---|---|
| `q` | required | up to 512 characters. Prefixes inside it are the engine's: `code: …` searches the code index, `name: …` searches file and folder names only |
| `kinds` | all | `screenshot`, `image`, `pdf`, `doc`, `audio`, `video`, `code` |
| `limit` | 40 | 1 to 100 — the engine's own cap |
| `meaning` | true | `false` is keyword-only: words, no embedding |
| `code` | false | the code index (the same as typing `code:`) |
| `name_only` | false | file and folder names only, no model |
| `under` | — | folder paths: answers only for files under them |
| `ext` | — | file-type keep list, lowercase, no dot |
| `person` | — | pool the search into one person's photos (People, consent-gated) |
| `after`, `before` | — | the Calendar window: files taken on or after / before a day, `YYYY-MM-DD`, `YYYY-MM` or `YYYY` |
| `show_duplicates` | false | `true` answers one row per path; byte-identical copies otherwise collapse to their best representative |

Results must clear the engine's statistical gate (a 2.0σ z-gate) to count as strong — on a small index, few or no results is the honest answer, not a fault. `422` names a field the engine would refuse; `409` never happens here (searches don't queue).

## Tokens

Off by default on a loopback-only deployment. With environment keys, every guarded endpoint wants `Authorization: Bearer <token>`:

| variable | scope |
|---|---|
| `DIGUP_SERVER_TOKEN` | reads: search, status, previews, jobs |
| `DIGUP_SERVER_ADMIN_TOKEN` | adds estimate and index (it covers reads too) |
| `DIGUP_SERVER_READ_TOKENS` | named `name:token` pairs, comma-separated: one secret per client, named in the access log |

No credential answers `401`; a read token on an admin endpoint answers `403` saying so. `health`, `docs` and `openapi.json` stay open so the container's health check and the documentation page work without a key.

## Named indexes

One server can supervise several indexes: the deployment's own (`media`, reserved) plus named application targets, each with its own roots, index folder, jobs and token — `DIGUP_SERVER_APP_TARGETS=name=roots:index`, or registered at runtime with the admin key: `POST /api/v1/targets {"name": …, "roots": …}` mints the target's key. A target-bound token — `app:<name>:<secret>` — answers its own target only and is refused on the others, so each application is confined to its own index. `?target=<name>` scopes a guarded endpoint to a named target.

## Errors

| code | when |
|---|---|
| `400` | the faces consent wall, or a malformed body |
| `401` | no credential, or one that isn't this server's |
| `403` | a read token on an admin endpoint; an `app:` token on another target |
| `404` | an unknown job, media id or target |
| `409` | a job (or a faces scan) is already running — busy, never a fault |
| `422` | a field the engine refuses, named in the answer |
| `503` | the engine said "not right now" in its own words, or the searcher is mid-respawn |

The full contract — every reply field, the media range requests, the faces flows — is in the repository's [`server/docs/API.md`]({{ site.github }}/blob/main/server/docs/API.md), which the contract suite in `server/tests/` pins test by test.

::: tip Next
[The server guide](/docs/server/) covers running it; [MCP](/docs/mcp/) connects assistants to the same answers.
:::