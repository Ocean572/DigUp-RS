+++
title = "Server"
description = "Run DigUp's engine as a server: the web UI, the REST API and an MCP endpoint in one container, with tokens, named indexes and a CUDA image."
section = "Reference"
order = 5
+++

`digup-server` is the same engine as the desktop app, without the desktop: it answers search, index and jobs over HTTP, serves a web UI, and speaks MCP to assistants and scripts. One container, one process, your files mounted read-only.

## Up in a minute

From the repository's `deploy/` folder:

```sh
mkdir -p data/{index,models,config,media} && sudo chown -R 990:990 data
docker compose up -d --build
```

Then open <http://127.0.0.1:8787/>: the web UI searches, and its **Estimate** and **Index now** buttons start the first read of your folders. Indexing never starts by itself. The `chown 990` matters: Docker creates bind directories root-owned on first start, and the server needs to write its index, model and config there.

The published images need no build step: `ghcr.io/ocean572/digup-server:latest` (CPU) or `:latest-cuda` (NVIDIA cards). `deploy/docker-compose.ghcr.yml` pulls the published image instead of building.

## What's in the box

- **The web UI** at `/`: search with the same ranking as the app, kind filters, the People and Calendar windows, previews, job progress, and the estimate before an index run.
- **The REST API** at `/api/v1` — [its full reference](/docs/api/), with OpenAPI at `/api/v1/openapi.json` and interactive docs at `/api/v1/docs`.
- **MCP** at `POST /api/v1/mcp`, for assistants over the network — [the MCP page](/docs/mcp/).
- **The engine's own verbs** underneath: the same JSON-lines protocol the desktop app drives, so nothing above re-ranks or invents scores.

## Where things live

Index, models, config and media are bind mounts — recreating the container never destroys them, and the paths come from the environment: `DIGUP_INDEX_DIR`, `DIGUP_MODELS_DIR`, `DIGUP_CONFIG_DIR`, `DIGUP_MEDIA_DIR` (defaults inside `deploy/data/`), with `DIGUP_SERVER_ROOTS` naming the folders the searcher answers for and `DIGUP_PUBLISH_PORT` moving the host port. The media mount is read-only: the server never touches your files.

Three rules that save hours, all measured:

- **One writer per index.** A second index job against the same folder answers `409` — busy means a job is running. Never force a second writer.
- **Index rows carry the roots they were crawled from.** Moving the media mount to a new path makes answers thin and leaves ghost rows; re-index with `{"prune": true}` to retire them.
- **Exactly one server process.** Media ids and the job runner live inside one `digup-server` process; replicas or several workers break them. Concurrency within the process is fine.

## Tokens

Authentication is off by default: a loopback-only server has no auth state to leak, and the web UI on the same machine searches key-free. To guard it, name tokens in the environment — `DIGUP_SERVER_TOKEN` for reads, `DIGUP_SERVER_ADMIN_TOKEN` for indexing and estimates, `DIGUP_SERVER_READ_TOKENS` for named per-client keys. A client without a key answers `401`; a read key on an admin endpoint answers `403`.

Never publish the port on a routable interface unauthenticated — put HTTPS in front with a reverse proxy, and keep the API on loopback behind it. One server can also supervise several named indexes, each application with its own token and its own index (`app:<name>:<secret>` keys bind an application to its own target) — the [REST API reference](/docs/api/#named-indexes) has the shape.

## Graphics cards

The `:latest` image runs the model on the processor; `:latest-cuda` carries CUDA for NVIDIA cards. Which device wins is the engine's decision, measured, not assumed: `digup speed --model --json` reports the device and a cosine agreement against the CPU result, and a build that embeds on the CPU is a result to report, not a fault to hide.

::: tip Next
[The REST API](/docs/api/) documents every endpoint; [MCP](/docs/mcp/) connects assistants; [the command line](/docs/command-line/) covers the same engine in a terminal without Docker.
:::