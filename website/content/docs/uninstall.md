+++
title = "Uninstall"
description = "How to remove DigUp from each system, with the model, the index and the settings."
section = "Reference"
order = 4
+++

DigUp keeps its model, its index and its settings in a few known places, so removing it leaves nothing behind.

:::: tabs
::: tab Mac
Quit DigUp from its menu, then:

1. Delete DigUp from Applications.
2. Delete `~/.local/share/digup` — the index.
3. Delete `~/Library/Application Support/DigUp` — the model.
4. Delete `~/Library/Application Support/com.abdurrahim.DigUp` — the settings, and the face vectors if you turned People on.
5. Delete `~/Library/Logs/com.abdurrahim.DigUp` — the logs.
:::
::: tab Windows
Uninstall DigUp in Settings → Apps → Installed apps. Tick "Delete the application data" to remove the model and the index too — they live in `%LOCALAPPDATA%\DigUp`.

By hand, the settings and the face vectors are in `%APPDATA%\com.abdurrahim.DigUp`, and the logs in `%LOCALAPPDATA%\com.abdurrahim.DigUp\logs`.
:::
::: tab Linux
Remove the package, or delete the AppImage:

```sh
sudo apt remove dig-up
```

Then delete:

- `~/.local/share/digup` — the model and the index
- `~/.config/com.abdurrahim.DigUp` — the settings, and the face vectors if you turned People on
- `~/.local/share/com.abdurrahim.DigUp` — the logs
- the autostart entry in `~/.config/autostart`, if DigUp opened at login

On GNOME, also remove DigUp's shortcut in Settings → Keyboard → Keyboard Shortcuts.
:::
::::

Your own files are never changed by DigUp, so there's nothing to undo in them.