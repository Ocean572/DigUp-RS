#!/bin/bash
# Builds DigUp for Linux as a .deb and an AppImage: the Tauri shell (shell/), with DigUp's helper, llama.cpp, PDFium and
# ffmpeg inside. The helper is the Rust engine (crates/ → digup-cli): the shell spawns `digup` helpers over the
# JSON-lines protocol, so the helper folder is what scripts/rust/package-linux.sh assembles for the payload (same
# file set, same $ORIGIN rpaths; digup-server is not part of it — the shell spawns `digup` verbs only). Run it on
# the CPU architecture the packages are for, after scripts/fetch-vendor.sh and
# scripts/build-llama.sh. Needs Rust (the workspace's floor, 1.89, and libclang for bindgen), Tauri's CLI
# (`cargo install tauri-cli --version "^2"`, else Node runs it from
# npm), patchelf, GStreamer's plugins for the AppImage (gstreamer1.0-plugins-base, -plugins-good, -plugins-bad's H.264
# decoder, -gl and -alsa), and
# what scripts/build-ffmpeg.sh needs (it builds the small ffmpeg the packages carry):
#   scripts/package-linux.sh       → shell/src-tauri/target/release/bundle/{deb,appimage}/
set -euo pipefail
cd "$(dirname "$0")/.."
scripts/build-ffmpeg.sh

# The helper: the Rust engine, built from this workspace. The payload scripts assembles the same binary with the
# same libraries (scripts/rust/package-linux.sh); the shell-side staging below keeps the file set the Swift-era
# package carried, so the shell's helper layout (resources, $ORIGIN) is unchanged.
# Faces (FACES.md): the shell's People tab spawns `digup faces-service`, so the shipped helper compiles the faces
# verbs in — the flag ships code, never weights: the face packs stay user-supplied, the consent record gates every
# verb. A helper built without it answers faces-service with the usage text and exit 2.
# Build the helper: DIGUP_SKIP_BUILD=1 uses the binary already in target/release
# (the CUDA payload flow builds it in the CUDA devel container first — glibc-
# matched, linked against the CUDA-flavored llama — and this script only bundles).
if [ "${DIGUP_SKIP_BUILD:-0}" != 1 ]; then
# F-A OCR: the payload ships the text producer (`ocr`): pure Rust on CPU, no C runtime binary, and
# its two weights enter a machine only through `digup download-model --ocr`. Built without it the
# engine answers the portable engine's answer — screenshots keep their picture and their name.
cargo build --release -p digup-cli --features digup-cli/faces,digup-cli/ocr
fi

# What the packages carry beside the shell (shell/src-tauri/helper): the helper finds llama.cpp's backends and ffmpeg
# in its own folder, and each library finds the others there ($ORIGIN, not the build's folders).
# GPU payload (2026-11-23): DIGUP_LLAMA_LIB names the CUDA-flavored llama tree and
# DIGUP_CUDA_LIBS the staged CUDA runtime libraries (gpu-handoff.md §4's recipe:
# cp -a from the CUDA runtime base — the toolkit and libcuda.so.1 are never
# bundled). Unset both and the AppImage ships the CPU payload verbatim.
llama_lib=${DIGUP_LLAMA_LIB:-Vendor/llama/lib}
helper=shell/src-tauri/helper
rm -rf "$helper"
mkdir -p "$helper"
cp target/release/digup Vendor/pdfium/lib/libpdfium.so Vendor/ffmpeg/bin/ffmpeg Vendor/ffmpeg/bin/ffprobe "$helper/"
for file in "$llama_lib"/*.so*; do
  name=${file##*/}
  if [[ -L $file && $name =~ \.so\.[0-9]+$ ]]; then
    cp -L "$file" "$helper/"   # once, under the name the helper asks for (libllama.so.0)
  elif [[ ! -L $file && $name == *.so ]]; then
    cp "$file" "$helper/"      # llama.cpp's backends (libggml-cpu-*.so, libggml-cuda.so), loaded by path
  fi
done
if [ -n "${DIGUP_CUDA_LIBS:-}" ]; then
  cp -a "${DIGUP_CUDA_LIBS}"/lib* "$helper/"
fi
for file in "$helper"/digup "$helper"/*.so*; do
  patchelf --set-rpath '$ORIGIN' "$file"
done

tauri=(npx --yes @tauri-apps/cli@2.12.2)
if cargo tauri --version > /dev/null 2>&1; then tauri=(cargo tauri); fi
# With the release's signing key (TAURI_SIGNING_PRIVATE_KEY, and its password) the packages that update themselves are
# signed for in-app updates (a .sig beside each). Installed copies check those signatures with the public key in
# tauri.conf.json (plugins.updater.pubkey): a release built without it could never update.
signing=
if [[ -n "${TAURI_SIGNING_PRIVATE_KEY:-}" ]]; then
  if grep -q '"pubkey": ""' shell/src-tauri/tauri.conf.json; then
    echo "the signing key is set, but plugins.updater.pubkey in shell/src-tauri/tauri.conf.json is empty" >&2
    exit 1
  fi
  signing=',"createUpdaterArtifacts":true'
fi
# The license of everything the packages carry, beside the app (and the .deb's copyright file, below).
python3 scripts/notices.py linux shell/src-tauri/THIRD-PARTY-NOTICES.txt
if [ -n "${DIGUP_CUDA_LIBS:-}" ]; then
  cat >> shell/src-tauri/THIRD-PARTY-NOTICES.txt <<'NOTICE'

CUDA runtime libraries (libcudart, libcublas, libcublasLt, libnvrtc, libnvrtc-builtins)
  license: NVIDIA License Agreement for CUDA Toolkit (redistributable components)
  https://docs.nvidia.com/cuda/eula/index.html
libnccl
  license: NVIDIA Slackware Public License / BSD 3-Clause (NCCL 2.x)
  https://github.com/NVIDIA/nccl
Shipped per the server CUDA image recipe (docs/implementation/gpu-handoff.md §4):
the runtime libraries only, `cp -a`'d from the CUDA runtime base — the toolkit and
libcuda.so.1 (the host driver's own) are never bundled.
NOTICE
fi
# GStreamer's plugins for the AppImage, which then loads only its own (tauri.linux.conf.json's bundleMediaFramework
# copies every plugin in GSTREAMER_PLUGINS_DIR): the ones WebKit's media player needs for sound and video. Not the build
# system's whole folder, which also holds cameras, CDs, network streams and encoders, some linking GPL libraries.
gstreamer=$(mktemp -d)
gst_plugins=/usr/lib/$(uname -m)-linux-gnu/gstreamer-1.0
plugins=(coreelements typefindfunctions playback app autodetect pulseaudio alsa audioconvert audioresample volume
  audiofx opengl wavparse audioparsers mpg123 flac ogg vorbis opus theora vpx isomp4 matroska avi jpeg id3demux apetag)
if [[ -f $gst_plugins/libgstvideoconvertscale.so ]]; then
  plugins+=(videoconvertscale)   # one plugin from GStreamer 1.22 on
else
  plugins+=(videoconvert videoscale)
fi
# The H.264 decoder (plugins-bad): the commonest video codec. Without it the AppImage's videos
# demux (isomp4) but never decode — sound played, video did not (the user's 2026-12-12 report).
# faad rides with it: the same videos' AAC audio tracks (measured: the user's H.264+AAC mp4s
# fail to preroll without it — "streaming stopped, reason not-linked"), and WebKit's media
# pipeline prerolls the WHOLE stream, so a missing audio decoder kills the video too. Both are
# conditional: a build host without plugins-bad ships as before. openh264 is BSD, faad LGPL —
# the same licence class as GStreamer itself, which the bundle already carries.
if [[ -f $gst_plugins/libgstopenh264.so ]]; then
  plugins+=(openh264)
fi
if [[ -f $gst_plugins/libgstfaad.so ]]; then
  plugins+=(faad)
fi
# The H.264 parser rides with the decoder: qtdemux hands the decoder `avc` caps and
# openh264dec only accepts `byte-stream` (measured: without a parser decodebin answers
# "Missing element: H.264 (Main Profile) decoder" — the user's videos still did not play
# with the decoders alone). videoparsersbad carries h264parse and its siblings
# (h265parse, mpeg4/mpeg/vp9/av1 parsers) in one file.
if [[ -f $gst_plugins/libgstvideoparsersbad.so ]]; then
  plugins+=(videoparsersbad)
fi
# deinterlace: playsink's optional deinterlacer (measured: without it every play logs
# "Missing element 'deinterlace'" and interlaced sources keep their combing). Its only
# dep beyond the base set is liborc, already bundled.
if [[ -f $gst_plugins/libgstdeinterlace.so ]]; then
  plugins+=(deinterlace)
fi
# debugutilsbad: WebKit's media pipeline asks for fakevideosink, its offscreen video
# sink (measured 2026-12-15 on the linux-check gate: all three distro arms died on
# "GStreamer element fakevideosink not found" once the v1.0.0 media path — the loopback
# HTTP server — actually primed the pipeline; v0.9.6's asset:// src never left
# networkState 2, so the check passed without it. The panel itself answered
# (loaded:true) — the check's missing-plugin grep is fatal by design, and a desktop's
# system plugins never reach the bundle: the AppRun hook pins GST_PLUGIN_PATH to the
# bundle). Conditional like the other bad plugins: a build host without plugins-bad
# ships as before. LGPL — the same class the bundle already carries.
if [[ -f $gst_plugins/libgstdebugutilsbad.so ]]; then
  plugins+=(debugutilsbad)
fi
for plugin in "${plugins[@]}"; do
  cp "$gst_plugins/libgst$plugin.so" "$gstreamer/"
done
# The decoders'/parser's libraries ride beside the plugins in the plugins dir. (The appimage
# `files` mapping rejected these entries — the bundler reports the destination "does not
# exist"; the media-framework copy is the mechanism.) The media-framework pass then runs
# `patchelf --set-rpath '$ORIGIN/..:$ORIGIN'` on every staged ELF (measured: the bundled
# libgstopenh264.so carries that RUNPATH where the host's has none), so each finds its
# library in its own dir. `cp -L` dereferences the soname symlink: the real file lands.
if [[ -f /usr/lib/$(uname -m)-linux-gnu/libopenh264.so.8 ]]; then
  cp -L /usr/lib/$(uname -m)-linux-gnu/libopenh264.so.8 "$gstreamer/"
fi
if [[ -f /usr/lib/$(uname -m)-linux-gnu/libfaad.so.2 ]]; then
  cp -L /usr/lib/$(uname -m)-linux-gnu/libfaad.so.2 "$gstreamer/"
fi
if [[ -f /usr/lib/$(uname -m)-linux-gnu/libgstcodecparsers-1.0.so.0 ]]; then
  cp -L /usr/lib/$(uname -m)-linux-gnu/libgstcodecparsers-1.0.so.0 "$gstreamer/"
fi
# Their packages' copyright files go in beside the ones linuxdeploy brings for the libraries.
# plugins-bad rides the list for the bad plugins the bundle carries (openh264, faad,
# videoparsersbad, deinterlace, debugutilsbad) — its copyright file covers them all; the
# build job installs the package unconditionally, so the file is always there.
docs=
for package in gstreamer1.0-plugins-base gstreamer1.0-plugins-good gstreamer1.0-plugins-bad gstreamer1.0-gl gstreamer1.0-alsa; do
  docs+="${docs:+,}\"/usr/share/doc/$package/copyright\":\"/usr/share/doc/$package/copyright\""
done
# Packages of an earlier build (another version) would be taken for this one's.
rm -rf shell/src-tauri/target/release/bundle/deb shell/src-tauri/target/release/bundle/appimage
# The helper folder goes in as the packages' resources here only: Tauri checks resources on every build.
resources='{"helper/":"helper/","THIRD-PARTY-NOTICES.txt":"THIRD-PARTY-NOTICES.txt"}'
(cd shell/src-tauri && GSTREAMER_PLUGINS_DIR="$gstreamer" "${tauri[@]}" build --bundles deb,appimage --config \
  "{\"bundle\":{\"resources\":$resources$signing,\"linux\":{\"appimage\":{\"files\":{$docs}}}}}")
rm -rf "$gstreamer"

# Packed again with xz (Tauri's gzip makes it 51 MB, xz 32). Its name stays "dig-up" (Tauri's spelling of the product's
# name): Debian and Ubuntu already have a "digup" (a digest updating tool), which would replace DigUp at the next update.
deb=$(ls shell/src-tauri/target/release/bundle/deb/*.deb)
repack=$(mktemp -d)
chmod 755 "$repack"   # the package's root: mktemp's 700 would ship as /'s mode
dpkg-deb -R "$deb" "$repack"
mkdir -p "$repack/usr/share/doc/dig-up"
cp shell/src-tauri/THIRD-PARTY-NOTICES.txt "$repack/usr/share/doc/dig-up/copyright"   # where Debian looks for it
# A beta's version as Debian sorts it before the release: 0.7.0~beta.1 (Debian reads 0.7.0-beta.1 as 0.7.0's revision
# beta.1, newer than 0.7.0 itself).
sed -i -E 's/^(Version: [0-9]+\.[0-9]+\.[0-9]+)-/\1~/' "$repack/DEBIAN/control"
dpkg-deb --root-owner-group -Zxz -b "$repack" "$deb" > /dev/null
rm -rf "$repack"
rm -f "$deb.sig"   # signed before the repacking, so no longer its signature (a .deb doesn't update itself anyway)
ls -la shell/src-tauri/target/release/bundle/deb/*.deb shell/src-tauri/target/release/bundle/appimage/*.AppImage
