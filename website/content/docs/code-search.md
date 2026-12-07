+++
title = "Code search"
description = "Search your projects by what the code does, go to where a name is defined, and open the result in your editor at the line."
section = "Search"
order = 4
+++

{{ site.model.name }} reads code too, so DigUp can search your projects. Code search is off until you choose folders for it, and code has an index of its own: it never shows up in your other searches, and your other files never show up in it.

<figure><img src="/assets/img/shots/linux-code.jpg" alt="DigUp's search panel on Ubuntu with the search 'code: retry with backoff': retry.ts selected, its code in the preview with the words retry, backoff and with marked" width="1600" height="738" loading="lazy"><figcaption>Code search on Linux: the function found by what it does.</figcaption></figure>

## Turn it on

Choose the folders that hold your repositories in Settings → Code; setup offers it too when your computer has code projects. Each repository shows how long reading it will take and how much room its index needs, before anything runs. Code folders are read after your other folders.

## Search

Start a search with `code:`, or pick the Code filter in the search window. Then:

- say what the code does: "code: retry a failed call with backoff" finds the function, whatever it's called.
- type a name that's in it: "code: refreshAccessToken" goes to the line that defines it, not the places that call it.
- describe a notebook cell: "code: plot how many examples each class has".

Results open in your editor at the line. Pick the editor under Open code in: {{ site.editors.all }}. Until you pick one, DigUp uses the first one it finds.

## What it reads

Source files, YAML and TOML, a repository's own docs (Markdown, reStructuredText, text), and notebooks, cell by cell, without their outputs. Each stretch of code is read with its path in the repository, which helps the model place it.

It skips what git ignores, vendored and built folders (like `vendor/`, `third_party/`, `build/`, `dist/`), submodules and worktrees, data files (JSON, CSV, lockfiles, logs), minified and generated code, files over 1 MB, folders with a `CACHEDIR.TAG`, keys and password files by name, and any file that holds a private key. Skip these code folders, and Skip a Folder… for individual ones, on the Code tab leave out more.

## Keeping up

While you work, files change on every save. The code index catches up shortly after your code goes quiet, and at most every ten minutes while it keeps changing. Changes inside `.git`, builds and dependencies don't count.

## Turning it off

Turn Off Code Search deletes the code index. Turning it on again reads the code again.
