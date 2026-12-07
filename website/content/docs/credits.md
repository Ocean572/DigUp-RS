+++
title = "Credits and licenses"
description = "The model and the open-source projects DigUp is built on, their licenses, and trademarks."
section = "Project"
order = 2
+++

DigUp is open source under the [MIT license]({{ site.github }}/blob/main/LICENSE). It was created by [{{ site.author }}]({{ site.author_url }}); [{{ site.repo }}]({{ site.github }}) is the community's pure-Rust port of it. It's built on:

| | What it does in DigUp | License |
|---|---|---|
| [{{ site.model.name }}]({{ site.model.url }}) by {{ site.model.by }} | The model: one space for text, pictures, sound and video | {{ site.model.license }} |
| [llama.cpp](https://github.com/ggml-org/llama.cpp) | Runs the model | MIT |
| [Tauri](https://tauri.app) | The desktop app on every system, and its signed updater | MIT or Apache 2.0 |
| [PDFium](https://pdfium.googlesource.com/pdfium/) | Reads PDFs | BSD |
| [FFmpeg](https://ffmpeg.org) | Reads audio and video | LGPL |
| [stb](https://github.com/nothings/stb) | Reads pictures | Public domain |
| [miniz](https://github.com/richgel999/miniz) | Reads documents, spreadsheets and slides | MIT |
| [flashraw](https://github.com/ybouane/flashraw) | Reads camera RAW photos (CR2, NEF, ARW, DNG and others) | MIT or Apache 2.0 |
| [resvg](https://github.com/linebender/resvg) | Reads SVG pictures | Apache 2.0 or MIT |
| [ocrs](https://github.com/robertknight/ocrs) and [rten](https://github.com/robertknight/rten) | Reads the text inside screenshots and scanned pages | MIT or Apache 2.0 |
| [SQLite](https://sqlite.org) | The index | Public domain |

The OCR reads Latin-script text; its weight files are trained exclusively on the HierText dataset, whose license is CC BY-SA 4.0 — an attribution and share-alike term on the training data. That's why the weights ship in no package and arrive by a download you direct: `digup download-model --ocr` fetches them with their checksums. Face search (People) uses face-model packs you download yourself, under their publishers' terms; DigUp ships none.

Their license notices ship with the app: in Settings → Storage → Licenses, on every system.

The photos, clips and sounds in DigUp's demos are free stock from Pexels, Mixkit and Freesound. This site uses the [Inter](https://github.com/rsms/inter) typeface, under the SIL Open Font License.

## Trademarks

DigUp isn't affiliated with Google, Apple or Microsoft. Gemma is a trademark of Google LLC; Mac and Spotlight are trademarks of Apple Inc.; Windows is a trademark of Microsoft Corporation.