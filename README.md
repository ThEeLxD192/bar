# bar

A status bar for Hyprland, written in Rust: egui drawn on layer-shell
surfaces through [egui-wayland](https://github.com/ThEeLxD192/egui-wayland).
It replaces a Quickshell (QML) bar with the same look and features, at about a
quarter of its memory (59 MB PSS against 202 MB, idle).

One bar per monitor. Each pill opens a popup:

- Clock, with a calendar, reminders and alarms
- Network, Bluetooth, volume (outputs, inputs and per-app streams)
- CPU, RAM and battery; weather; wireless mouse battery
- Workspaces, the media player (MPRIS) with cover and seek
- System tray (StatusNotifierItem), with DBusMenu menus
- Notes, clipboard history (cliphist), screenshots and GIFs, night light,
  wallpapers (with a palette from matugen), notifications and power menu
- A keybinds cheatsheet, read from `hyprctl binds`
- Updates of itself, launcher, notifications, stickynotes and diskmap from
  their GitHub releases: a pill shows when there are, one click installs
  them in `~/.local/bin` and restarts what runs

## Build

It uses egui-wayland, [egui-theme](https://github.com/ThEeLxD192/egui-theme)
and [release-updater](https://github.com/ThEeLxD192/release-updater) by path,
so clone them next to this folder:

```
git clone https://github.com/ThEeLxD192/egui-wayland
git clone https://github.com/ThEeLxD192/egui-theme
git clone https://github.com/ThEeLxD192/release-updater
git clone https://github.com/ThEeLxD192/bar
cd bar && cargo build --release
install -m755 target/release/bar ~/.local/bin/bar
```

Native libraries: libpulse, OpenSSL, wayland, and a Vulkan or GL driver for
wgpu.

## Setup

The helper scripts (wallpaper, GIF, OCR, night light) are read from
`~/.config/bar/scripts`:

```
mkdir -p ~/.config/bar && ln -s "$PWD/scripts" ~/.config/bar/scripts
```

Start it with the session as a systemd user service, which starts it again
if it crashes (programs it opened are left running). It needs a session that
reaches `graphical-session.target`, as uwsm's does:

```
install -m644 extra/bar.service ~/.config/systemd/user/
systemctl --user enable --now bar.service
```

Without uwsm, start it from Hyprland instead (`hl.exec_cmd("bar")`).

In `hyprland.lua` (or `hyprland.conf`), bind its popups:

```lua
hl.bind(mainMod .. " + SHIFT + V", hl.dsp.exec_cmd("bar ipc clipboard toggle"))
hl.bind(mainMod .. " + S", hl.dsp.exec_cmd("bar ipc screenshot toggle"))
hl.bind(mainMod .. " + slash", hl.dsp.exec_cmd("bar ipc cheatsheet toggle"))
```

Colors come from `~/.local/state/wallpaper-theme/colors.json`, written by
`scripts/set-wallpaper.sh` through matugen; the template is
`extra/matugen-bar-colors.json`. Without it the bar uses its default palette.

Reminders are kept in `~/.local/share/bar/reminders.json`.

## Command line

```
bar                              the bar (reserves 37 px at the top)
bar --version                    print the version
bar --overlay                    the same, reserving no space (for testing)
bar ipc <popup> toggle|open|close
bar --snapshot out.png           draws the bar off screen
bar --snapshot-popup <kind> out.png
```

MIT license.
