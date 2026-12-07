+++
title = "What DigUp reads"
description = "Every kind of file DigUp reads on each system, what it reads from it, and what it leaves out."
section = "Your files"
order = 2
+++

## By kind

| Kind | Formats | What's read |
|---|---|---|
| Photos and pictures | JPEG, PNG, HEIC and HEIF, WebP, AVIF, GIF, TIFF, BMP, RAW photos (CR2, NEF, ARW, DNG and others) and SVG — the same list on every system | The picture |
| Screenshots | The same formats | The picture, and the text in it, for exact words — the OCR weights, a one-time download |
| PDFs | Any, scans included | Each page's text; a page with little or no text, like a scan, as a picture, and its text too (OCR) |
| Documents | txt, md, typ, rtf, docx, odt, html, old Word .doc, exported mail messages (.emlx) | The text, in passages of about 1,800 characters |
| Spreadsheets and slides | xlsx, ods, pptx, odp | Each sheet's name and rows; each slide's text and speaker notes |
| Audio | MP3, M4A, AAC, WAV, AIFF, FLAC, OGG, Opus, WMA and more — the same list on every system | 30 seconds at a time, every 25 seconds, silence skipped |
| Video | MP4, MOV, M4V, MKV, WebM, AVI, WMV and more — the same list on every system | A frame every few seconds, one per shot, plus the soundtrack as audio |
| Code (only with code search) | Source files, YAML, TOML, notebooks, a repository's docs | Stretches of whole lines, notebook cells without outputs |

The same readers run on every system: FFmpeg for audio and video, PDFium for PDFs, stb for pictures, and small Rust readers for camera RAW and SVG. The engine is the same code everywhere, so a format reads the same on a Mac as on Windows and Linux.

## Screenshots

Screenshots are found by what they're named — Screenshot…, Screen Shot…, CleanShot… and SCR-…, the names the snipping tools on each system use — and a picture in a folder named Screenshots counts as one, whatever it's called. That's true on every system: DigUp reads names, not the marks a system might put on a file.

## Text inside screenshots and scans

DigUp reads the text inside screenshots and scanned pages with its own OCR — two small weight files, about 12 MB between them, a one-time download that isn't part of the app:

```sh
digup download-model --ocr
```

Run it with the `digup` that ships inside the app ([where it lives](/docs/command-line/)) or with a CLI tarball; the weights land in the same models folder the app uses, which Settings → Storage shows. Until then, screenshots and scans are still searched by what they show. The OCR reads Latin-script text — English and the other languages written with the Latin alphabet.

## Long files

Audio and video of any length are read whole. A PDF over 50 pages gets its first 30 pages in the first pass and the rest once everything else is in, 30 at a time, up to 5,000 pages. Long documents work the same way, 40 passages first, up to 5,000 passages.

## Small and odd files

- Pictures smaller than 256 pixels and recordings shorter than 2 seconds are skipped.
- Text that's mostly numbers, like a data export, is found by its exact text only: it has no meaning for the model to place.
- Copy-protected songs (.m4p, from Apple Music or the old iTunes Store) are skipped, since only the Music app can play them.
- A file that can't be read, or whose reading runs away, is skipped, and the rest go on.

## Not read

Pages, Keynote and Numbers files, EPUB books, a mail app's own store (exported .emlx messages are read, though), archives like zip, apps, and code outside the folders you pick for code search. DigUp never reads keys or certificates, and never changes, moves or uploads any file.
