+++
title = "Install on Windows"
description = "Install DigUp on 64-bit Windows 10 or 11, without admin rights."
section = "Get started"
order = 2
platforms = ["windows"]
+++

The search is the same as on the Mac, with the same model and the same results. The app is newer on this system than on the Mac, so expect some rough edges and please [report them](/docs/report-a-bug/).

## What you need

DigUp needs {{ site.requirements.windows }} on a 64-bit Intel or AMD processor, and about 1 GB of free space for the model and the app. A graphics card helps but isn't needed.

## Install

::: steps
1. Download the installer, `DigUp_x.y.z_x64-setup.exe`, from the [download page](/download/#windows).
2. Run it. It installs DigUp for you only, with no admin rights, and adds it to the Start menu.
3. DigUp opens to setup; see [First launch](/docs/first-launch/).
:::

::: warning Windows may say it protected your PC
The installer isn't code-signed yet, so Microsoft Defender SmartScreen may stop it the first time. Choose **More info**, then **Run anyway**. The file to run is the one from GitHub Releases; its SHA-256 is on the [download page](/download/#windows).
:::

## Graphics card or processor

During setup, DigUp times the model on your graphics card (with Vulkan) and on the processor, and uses the card only if it's faster and gives the same results. On a processor alone a picture takes a few seconds, so a large photo library can take hours the first time; setup shows the estimate before anything runs.

If searches come back empty or wrong after indexing on a graphics card, turn on Settings → General → **Run the model on the processor**. The last line of `speed.log`, in `%LOCALAPPDATA%\com.abdurrahim.DigUp\logs`, says which one DigUp picked.

## On Windows

<figure><img src="/assets/img/shots/windows-podcast.jpg" alt="DigUp's search panel on Windows 11 with the search 'where they talk about sleep': a podcast selected, with the line 'Matches what's heard at 9:10'" width="1600" height="826" loading="lazy"><figcaption>The panel on Windows: a podcast, found at the minute they talk about sleep.</figcaption></figure>

DigUp lives in the tray. A click on its icon opens the window or the search panel, as you choose in Settings, and a right-click opens its menu. <kbd>Ctrl</kbd><kbd>Shift</kbd><kbd>Space</kbd> opens the panel from any app.

This build reads everything the Mac build reads: the same formats, old .doc files, RAW photos and SVG pictures included, and the same OCR reads the text inside screenshots and scanned pages, with a one-time weights download (see [What DigUp reads](/docs/file-types/)). Files that only live in OneDrive — online-only, not downloaded — are left alone.

PDFs open at the page in Edge, Chrome, Firefox, Acrobat or SumatraPDF, and recordings and videos at the moment in VLC, mpv or MPC-HC, if that's the app Windows opens them with. See [Opening results](/docs/opening-results/).
