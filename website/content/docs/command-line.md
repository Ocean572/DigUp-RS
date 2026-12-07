+++
title = "Command line"
description = "The digup program inside the app: search the app's index from a terminal, or get results as JSON for scripts."
section = "Reference"
order = 3
+++

The helper DigUp uses to index and to search is also a command-line program, `digup`. It ships inside the app, and the [download page](/download/) carries it as a standalone tarball or zip too.

Where it lives, if you want to run it from the app's copy:

- Mac: `DigUp.app/Contents/MacOS/helper/digup`
- Windows: `%LOCALAPPDATA%\DigUp\helper\digup.exe`
- Linux, from the .deb: `/usr/lib/DigUp/helper/digup`

## Search

```sh
digup search "payment declined error"
digup search "a dog on the beach" --kind image,video -n 5
digup search "code: retry a failed call with backoff"
digup search "invoice 2047" --json
```

It searches DigUp's index, the same one the panel uses. `--json` prints the results for scripts and other tools, `--kind` limits them to kinds (screenshot, image, pdf, doc, audio, video, code), and `-n` sets how many. On a Mac and on Linux the app's index is the default; on Windows, point it at the app's index folder — Settings → Storage shows where that is — with `--index`. Each search loads the text part of the model first, so the first result is the slow one.

## Other commands

- `digup status` says what's in the index, and where it is.
- `digup estimate <folder>` says what would be read in a folder and how long its first pass would take, without reading it.
- `digup download-model --ocr` downloads the small OCR weights, so the text inside screenshots and scanned pages becomes searchable.
- `digup mcp` turns the same program into an MCP server for assistants — see [MCP](/docs/mcp/).
- `digup --help` lists everything, including the commands the app itself uses.

`search`, `status` and `estimate` are safe to run while the app runs. Don't run `digup index` on the app's own index, since the app's helper writes to it too; give it another folder with `--index` instead.

## The index file

The index is a plain SQLite file in DigUp's data folder ([where it is](/docs/uninstall/)). You can open it read-only with any SQLite tool, and keyword search works straight from it, since it's SQLite's full-text search. Searching by meaning needs the model, which is what `digup search` adds.