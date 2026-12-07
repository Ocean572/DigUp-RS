+++
title = "Install on Mac"
description = "Download DigUp for Mac — the universal app for Apple Silicon and Intel — and get started."
section = "Get started"
order = 1
platforms = ["mac"]
+++

## What you need

DigUp needs {{ site.requirements.mac }}. You'll also need about 1 GB of free space for the model and the app, plus room for the index, which is small for pictures and grows with the text in your documents ([how big it gets](/docs/faq/#index-size)).

## Download

::: steps
1. Download the app from the [download page](/download/#mac) — `DigUp_x.y.z_universal.app.tar.gz`, one build for Apple Silicon and Intel.
2. Extract it and drag DigUp to your Applications folder.
3. Open DigUp from Applications. Setup starts; see [First launch](/docs/first-launch/).
:::

::: note The first launch
The Mac builds aren't notarized by Apple yet. If macOS stops DigUp the first time, right-click it in Applications and choose **Open** — once is enough.
:::

## What macOS asks

DigUp asks for nothing at install. Later, macOS may ask:

- once for each protected folder you choose, like Desktop, Documents and Downloads, whether DigUp may read it. Choose Allow, or DigUp sees those folders as empty.

You can change this later in System Settings → Privacy & Security, under Files and Folders.

## On a Mac

The model runs on the Mac's GPU with Metal. The same readers run as on every other system: the text inside screenshots and scanned PDF pages is read by OCR — a small one-time download, see [What DigUp reads](/docs/file-types/). DigUp lives in the menu bar; it has no Dock icon.

::: tip Next
[First launch](/docs/first-launch/) walks through setup, and [Searching](/docs/searching/) through the panel.
:::