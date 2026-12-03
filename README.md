# Fortnite Chest Counter (Linux Port)

A native Linux port of [rossalv/fortnite-chest-counter](https://github.com/rossalv/fortnite-chest-counter).

It uses a lightweight Rust Wayland overlay and tray app, and runs the original .NET replay reader only when a new replay file needs to be parsed.

## Setup

1. Download `FortniteChestCounter-x86_64.AppImage` and make it executable:
   ```bash
   chmod +x FortniteChestCounter-x86_64.AppImage
   ./FortniteChestCounter-x86_64.AppImage
   ```
2. Right-click the tray icon and open **Settings...**.
3. Set **Wine / Proton Prefix** to the root folder of your Fortnite Wine or Proton prefix (for example `~/.local/share/Rare/Rare/compatdata/default` or `~/Games/Heroic/Prefixes/Fortnite`).
   - You only need to pick the root prefix folder. It will automatically look inside `pfx/drive_c/users/` or `drive_c/users/` (trying `steamuser` first, then any other user folder except `Public`) for `AppData/Local/FortniteGame/Saved/Demos`.
4. Click **Save & Apply**.

## Requirements

- Wayland compositor with `wlr-layer-shell` support (for example niri, Hyprland, Sway)
- GTK 3, `gtk-layer-shell`, `libayatana-appindicator3`
- .NET 10 runtime (for the bundled replay reader)

## Credits

Original Windows version and `ChestReplayReader` by [rfalv / rossalv](https://github.com/rossalv/fortnite-chest-counter).
