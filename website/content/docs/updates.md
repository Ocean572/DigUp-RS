+++
title = "Updates and versions"
description = "How DigUp updates itself on each system, and how one version line covers the Mac, Windows and Linux."
section = "Reference"
order = 2
+++

## How updates arrive

Once a day, DigUp checks GitHub for a newer version. The check asks for one small file and sends nothing about your files; you can turn it off in Settings → General, and Check Now checks whenever you like.

A new version waits quietly instead of interrupting you: "Update to DigUp x.y.z…" appears in the menu and the window; choosing it shows what changed, then installs and restarts. "Check for Updates…" sits in the same places, plus Settings.

| | How it updates |
|---|---|
| Mac | One click, in the app |
| Windows | One click, in the app |
| Linux, AppImage | One click, in the app |
| Linux, .deb | DigUp opens the release page; install the new .deb over the old one |

Updates are signed. An installed DigUp checks the signature and refuses an update that isn't signed with the project's key.

## Versions

One version line covers every system: a number names one state of the code, and each system's update feed lists only the releases it carries, so nobody downloads an update that changes nothing for them.

The last part of a version goes up for fixes, the middle part for new features.

## What changed

The [changelog](/changelog/) lists every release with its notes, and has a [feed](/changelog/feed.xml) to follow.
