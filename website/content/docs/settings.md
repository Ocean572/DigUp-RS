+++
title = "Settings"
description = "Every setting in DigUp, tab by tab."
section = "Reference"
order = 1
+++

Open Settings from the menu bar or the tray menu. The same five tabs are on every system: General, Folders, People, Code and Storage.

## General

The shortcut
: The keys that open the search panel from any app — <kbd>⇧</kbd><kbd>⌘</kbd><kbd>Space</kbd> on a Mac, <kbd>Ctrl</kbd><kbd>Shift</kbd><kbd>Space</kbd> elsewhere. Click to record others; DigUp refuses keys the system already uses, and says why. On GNOME and KDE under Wayland, the shortcut is set in the desktop's keyboard settings instead.

Open DigUp at login
: Keeps DigUp in the menu bar or tray from the start, so the shortcut always works.

AI agents (MCP server)
: How assistants reach your index. Copy the MCP config for Claude Desktop or any MCP client, or add DigUp to a project's `.mcp.json` in one click. See [MCP](/docs/mcp/).

Updates
: Once a day DigUp asks GitHub for its newest version; nothing about your files is sent. Check Now checks right away. See [Updates and versions](/docs/updates/).

Clicking DigUp's tray icon (Windows and Linux)
: Opens the window, or shows the search panel. A right-click opens the menu either way.

Center the search panel (Linux, on desktops that place windows themselves)
: On these desktops the panel opens where the desktop puts new windows. Centered, it opens where it does on a Mac, but DigUp then keeps a transparent window over the whole screen: more memory and more processor time while you type, so it's a choice.

Run the model on the processor (Windows and Linux)
: For a computer whose graphics card gives empty or wrong results. Slower; the results are the same either way.

## Folders

Folders to search
: Each folder with its counts by kind, how many files are indexed, and "N not read" with the reasons. Removing a folder takes its files out of the index right away. Pause stops indexing until you resume.

Add Folders…
: Your usual folders that aren't searched yet, with estimates and one level of subfolders, plus any folder you choose.

Skip these folders
: Folders inside the ones you search that stay out. Code projects, app bundles and caches are skipped anyway.

Skip these file types
: Extensions to leave out, like `heic, txt`.

Index dataset folders
: Off by default: folders that look like datasets — hundreds of machine-named files of one kind — are skipped. Turn this on to index them too.

## People

Face search is off until you turn it on here, and DigUp ships no face-model weights: the packs it uses are downloads you direct, under their publishers' terms. Face vectors live in a local store on your machine; turning the feature off deletes them, and it never deletes your photos.

## Code

Code folders
: The folders that hold your repositories, each with how long reading it takes and how much room its index needs. Add Folders… adds more.

Skip these code folders
: Folders inside your code folders that stay out of code search.

Open code in
: The editor results open in, at the line that matched.

Turn Off Code Search
: Deletes the code index. Turning it on again reads the code again.

## Storage

Model
: {{ site.model.name }} by {{ site.model.by }}, {{ site.model.license }}, {{ site.model.download }}: whether it's downloaded, and where it is.

Index
: Its size on disk (and the code index's), and where it is.

Privacy
: What DigUp reads and when it goes online.

Licenses
: The notices of the open-source parts the app carries.