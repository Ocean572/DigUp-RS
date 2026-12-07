+++
title = "How it works"
description = "How DigUp turns your files into one searchable space with EmbeddingGemma 2, ranks results, runs the model, and keeps its index valid."
section = "Under the hood"
order = 1
+++

## The model

[{{ site.model.name }}]({{ site.model.url }}) is the embedding model {{ site.model.by }} released in {{ site.model.released }}. It takes text, pictures, sound or video, and turns each into a list of {{ site.model.dims }} numbers, a point in one shared space where things that mean the same land close together, whatever kind of input they came from. A photo of a dog on a beach lands next to the words "a dog on the beach", in any of the model's {{ site.model.languages }} languages. It's open under {{ site.model.license }}, and at {{ site.model.params }} parameters it's small enough to run on a laptop.

DigUp runs [ggml-org's 8-bit build]({{ site.model.gguf_url }}) of it through [llama.cpp](https://github.com/ggml-org/llama.cpp). The build comes as two files: the text part ({{ site.model.text_part }}) and the image and audio encoders ({{ site.model.encoders }}). That's the one download DigUp makes.

Two facts about the model shape the design. It listens to 30 seconds of sound per input, so long recordings are read as overlapping 30-second windows. And it takes a limited number of video frames at once, so DigUp embeds a video's keyframes as pictures, one per shot, plus its soundtrack as sound.

## From files to points

Nothing long is squeezed into one point. Each file is read in pieces the size the model handles well, each piece gets its own point with its place in the file, and at search time the best piece of a file is its score. That's also where the result opens.

| Kind | What becomes a point | Where it opens |
|---|---|---|
| Photo | The picture | The file |
| Screenshot | The picture, at twice a photo's detail. Its text is read too, for exact words | The file |
| PDF | Each page's text; a page with little text, like a scan, as a picture | The page |
| Document, spreadsheet, slides | Passages of about 1,800 characters; sheets by name and rows, slides with their notes | The passage |
| Audio | 30-second windows, one every 25 seconds, so no sentence falls between two | The moment |
| Video | A frame every 3 seconds, kept when the picture changed (about one per shot), plus the soundtrack | The moment |
| Code | Stretches of whole lines up to 1,800 characters, with the file's path in its repository | The line |

The readers that turn files into pictures, text and sound are the same everywhere: PDFium for PDFs, FFmpeg for audio and video, stb for pictures, miniz for documents and spreadsheets, and small Rust readers for camera RAW and SVG. They only decode files. Everything after that is the same code on every system.

## One file for the index

Every point is stored at half precision (1.5 KB each) in one SQLite file, next to a keyword index of the same text. A search compares your words with every point by plain matrix multiplication; for the tens of thousands of points a home folder makes, that takes a few milliseconds, so there's no separate vector database. Code search keeps a second file of its own.

## Ranking

Your words go through the same model, with its search prompt, while you type. Each piece in the index gets a meaning score: how close it is to your words, measured against the other pieces of its kind for this search, so a picture and a page can be ranked together. Exact words add to it: the more of your words a file has, in its name or its text, the more they count, and a query that looks like an invoice number or an error code counts them double. A kind you name ("in a video") gets a small boost.

This combination was chosen by measurement. On the project's test sets, it put the right file first more often than fusing two ranked lists did, because rank fusion throws away how strong each match is: one common word in a terminal screenshot could beat a chart that matched by meaning.

Results below half the best score fold under "weaker matches", a display rule only.

## Exact words

Keyword search runs in SQLite's full-text index over file names, document and page text, and the text read from screenshots and scans. Words match whole, with their endings; a word of three letters or more that's in no file as typed matches as the start of longer words. Numbers of four digits or more are matched as written. Exact words are what find invoice numbers and error codes the model alone can't place by meaning.

## Running the model

The model runs in a helper process next to the app. On a Mac it runs on the GPU with Metal. On Windows and Linux it runs on the graphics card with Vulkan when a quick check at setup finds that faster and giving the same results, and on the processor otherwise.

The indexing helper reads the next batch of files while the model embeds the current one, and quits when it's done. A smaller helper holds just the text part of the model while you search, and quits after ten minutes without one. If reading a file runs away, the helper stops it, notes the file, skips it and goes on.

## Keeping the index valid

The index remembers which model, revision and version of its vectors made them, and never mixes them. Before any update to llama.cpp ships, a test checks that fixed inputs (texts, pictures, a recording) still give the stored reference vectors, at a cosine similarity of 0.999 or more. An update that passes keeps your index; one that didn't would make DigUp read everything again by itself.

## Speed

How fast DigUp is depends on your machine — the model is small enough to run on a laptop, and a graphics card helps where it's supported. The first pass over a folder takes as long as the folder needs; after that, only what's new or changed is read. `digup speed` measures your machine next to the reference, and `speed.log` in the app's log folder records what the setup check found.

The code is open: [github.com/{{ site.repo }}]({{ site.github }}).
