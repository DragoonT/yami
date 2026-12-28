<div align="center">

<img src=".github/assets/logo.svg" width="88" alt="">

# yami

A pixel-art desktop shell for Wayland, drawn in whole pixels: niri, Hyprland, sway and more.

[![Release](https://img.shields.io/github/v/release/Trendorin/yami?label=release&color=a8a29c)](https://github.com/Trendorin/yami/releases/latest)
[![Installs](https://img.shields.io/endpoint?url=https%3A%2F%2Fraw.githubusercontent.com%2FTrendorin%2Fyami%2Fstats%2Fbadge.json)](docs/SECURITY.md#install-count)
[![License](https://img.shields.io/badge/license-MIT-a8a29c)](LICENSE)
![Rust](https://img.shields.io/badge/rust-1.89%2B-a8a29c)
![Compositors](https://img.shields.io/badge/runs%20on-niri%20%C2%B7%20Hyprland%20%C2%B7%20sway-a8a29c)
![Platform](https://img.shields.io/badge/platform-Linux%20%C2%B7%20Wayland-a8a29c)

[Install](#installation) · [New in 4.0](#new-in-40) · [Screenshots](#screenshots) · [Settings](docs/CONFIG.md) · [Changelog](CHANGELOG.md) · [Русский](README.ru.md)

</div>

<img src=".github/assets/clip-desk.webp" width="100%" alt="The yami desktop live: the dock waves under the pointer, the player jumps out of the bar, the launcher converts units">

**yami** (闇, "darkness") is a complete desktop shell for Wayland compositors, the kind the big desktops
have, only drawn in whole pixels: dark graphite, one accent colour, crisp pixel fonts. Its shell,
**yami-shell**, draws the bar, launcher, dock, notifications, lock screen, widgets and settings itself, in
Rust with no toolkit, and idles at **about 15–18 MB PSS** (**~30–37 MB PSS** for the full yami stack
including `yami-agents` and background services). It runs on [niri](https://github.com/YaLTeR/niri)
(its home, where it goes furthest), on [Hyprland](https://hypr.land) (keys, window rules, look and screens
join your config with one line) and on sway and other wlroots compositors. The file manager, image viewer,
player, screenshots, phone link and login screen are modules of their own: take the whole desktop, or only
the pieces your own setup needs. Every app follows the same palette, and updates arrive signed (as ready
binaries on x86_64 and aarch64).

| Compositor | What yami does there |
|---|---|
| niri | everything: workspaces and windows in the bar and dock, keys, window rules, look and screens written for it, the screen-share picker, the curtain for streams, desk mode and our own build, yami-niri |
| Hyprland | workspaces and windows in the bar and dock, minimizing, the same keys, window rules, look, animations and screens through one line in `hyprland.lua` (`yami hypr connect`), the curtain (every window leaves the stream) |
| sway, labwc, Wayfire, river… | the bar, dock, launcher, notifications, tray, widgets, lock screen and settings with the compositor's own windows and workspaces; keys and rules stay in your config |

<img src=".github/assets/features-en.png" width="100%" alt="What is inside: a ~15 MB shell, one accent for everything, music, desk mode, our own login screen, made for games, files, viewer and player, screenshots, a curtain for streams, signed updates, any distribution, eight languages">

Install on any of eight distributions with one command:

```sh
bash <(curl -fsSL https://raw.githubusercontent.com/Trendorin/yami/main/install.sh)
```

Everything it does and its flags: [Installation](#installation).

## New in 4.0

The biggest update so far. Every line of it is in the [changelog](CHANGELOG.md); the loudest parts, live:

https://github.com/user-attachments/assets/e7c01a41-5232-4f42-9911-38327eb6297a

**Theme corrosion** · a new colour or wallpaper eats the old one pixel by pixel, from the pointer to the last corner of the screen

<img src=".github/assets/clip-wave.webp" width="100%" alt="Theme corrosion: a new colour or wallpaper eats the old one pixel by pixel, from the pointer to the last corner of the screen">

**Music, drawn anew** · twelve visualizers, sharp covers, a player that jumps out of the bar, a turntable on the desktop and lyrics that light up in time

<img src=".github/assets/clip-music.webp" width="100%" alt="Music, drawn anew: twelve visualizers, sharp covers, a player that jumps out of the bar, a turntable on the desktop and lyrics that light up in time">

**Desk mode** · title bars that belong to their windows, snapping to edges and corners with a preview, one double click to maximize

<img src=".github/assets/clip-snap.webp" width="100%" alt="Desk mode: title bars that belong to their windows, snapping to edges and corners with a preview, one double click to maximize">

**Settings rebuilt** · a home page, sixteen pages and a search that finds the row itself; icons take any colour, live

<img src=".github/assets/clip-settings.webp" width="100%" alt="Settings rebuilt: a home page, sixteen pages and a search that finds the row itself; icons take any colour, live">

**New Year update** · lights along the bar, snow that settles on the dock, fireworks at midnight

<img src=".github/assets/clip-newyear.webp" width="100%" alt="New Year update: lights along the bar, snow that settles on the dock, fireworks at midnight">

**And also:** any font anywhere and your own font files · a new dock and a desktop with real files · timers and a colour picker · automation rules · bar islands · fingerprint unlock · Wi-Fi by QR · a wallpaper per monitor · the clock behind the subject of the wallpaper · eight languages all the way through.

## Features

- **Native and lightweight.** Software rendering into shared memory through layer-shell; no
  GPU context, no toolkit, no JavaScript. Fonts are memory-mapped, and redraws only happen when
  something changes.
- **Complete desktop shell.** Bar, app launcher with clipboard history (skipping password managers), power menu, lock screen
  (PAM + native `fprintd` fingerprint unlock with a pixel Hand-Map in settings → fingerprint and brute-force backoff), notification server with history and do-not-disturb, per-event OSD, system tray (StatusNotifierItem
  with DBusMenu), calendar, sound (with optional 150% boost)/music/network/Bluetooth/system (`swap`/zram, battery health & charge limits)/power-profile popups, Bluetooth devices paired, connected and forgotten right in settings, a dedicated **Input** tab for mouse/touchpad libinput options, **Caffeine** (`caffeine` bar module, Control Center tile & `yami msg caffeine` to inhibit idle/sleep), 12-hour clock option, and its
  own **polkit password window** instead of a Qt/GTK agent. A privacy light on the bar says which
  program records the microphone, holds the camera or shares the screen. A control center (`Mod+A`, the
  `control` bar module or a right click on the bar): clock, volume and brightness sliders, what is
  playing, quick tiles and the bar's edge; Wi-Fi, Bluetooth, sound and brightness open in it as pages.
  Brightness of a laptop screen and of external monitors over DDC/CI (ddcutil): the `bright` bar module
  with a slider per screen, the wheel and the brightness keys.
  Notification cards and the volume OSD go to whichever corner you click on a screen map.
- **Desktop widgets & depth-clock cutout.** Clock (six faces, alignment, and depth placement behind wallpaper subjects via the interactive `maskedit` lasso/brush cutout editor or optional ONNX cutout), calendar, weather, Bluetooth devices with their battery, the output of your own script, music (a card, a poster, a strip, a scene with
  a turntable or a night city, twelve visualizers), and graphs
  for CPU, RAM, temperature and rx/tx network traffic in five styles (bars, line, blocks, wave,
  dots) and four animations. Drag and resize them freely in edit mode (they stick to a grid, the screen centre and each other; Shift drags freely), style their plates/opacity or tweak them live from an RMB menu. Widgets
  without a frame follow the wallpaper under them: dark text on a light spot, light on a dark one.
- **Pixel dock.** Pinned apps and open windows on any edge, window markers, a hover animation to
  choose (wave, grow, lift or none), a bounce on launch, unread counts and progress; corners, background,
  marks and spacing are yours, with four ready looks. Drop a file on an icon to open it there; never, smart or always hidden.
- **Screenshots.** `Print` freezes the screen under a pixel overlay: area, window or monitor, a
  loupe, pen, frame, arrow, marker, mosaic and numbered badges, a colour picker that copies hex,
  text recognition in eight languages (tesseract) and QR codes (zbarimg) from the selection; copies
  and/or saves, the notification has a thumbnail and open / show-in-folder.
- **Screen recording.** `Shift+Print`, select an area, and it records to mp4, webm or a GIF; press again and the
  file is ready and in the clipboard. Sound of the system and the microphone, pause, countdown, the time in the bar.
  The graphics card compresses when it can, and a still screen costs nothing.
- **A shelf for files.** Drag a file onto the bar: the bar flows down to it, holds it and offers formats as drops.
  Pick one and it is done: pictures, video, sound, archives, to a size you set, without the place and the camera inside.
  It also cleans a file of everything that tells about you, unpacks archives, makes a pdf of pictures and joins videos.
  Take the result right off the shelf, or let it wait in the bar. The idea comes from [Hikari](https://github.com/wioletowa/Hikari).
- **yami-files.** A file manager in the same pixels: tabs, split view, icons and details, places
  in your order (drag, hide, fold), devices that mount by themselves when plugged in (drives and
  cards through udisks2, encrypted ones with a password, phones and cameras over MTP/PTP, iPhone), network shares
  (smb, sftp, ftp, WebDAV, nfs: «connect to a server», addresses remembered without passwords), freedesktop trash, copy/move with progress and conflicts, undo, drag and
  drop, thumbnails, open with. It is also the **file dialog** of every app that uses the portal
  (Firefox, LibreWolf, Chromium, Telegram, Electron, GTK/KDE apps) and answers **show in folder**.
- **Screen sharing.** OBS, Discord/Equibop and browsers get a pixel «what to share» window from the
  shell (monitors and windows); the stream itself comes from niri, through the yami portal (under
  Hyprland from its own portal).
- **yami-view.** A fast image viewer and quick editor (rotate, flip, crop, save as, wallpaper),
  real pixels when zoomed, GIF/WebP animation. Photo viewers open as floating windows.
- **yami-play.** A video and music player in the same pixels: every format ffmpeg knows,
  hardware decoding, subtitles and audio tracks, a cell timeline, folder playlist in natural
  order, resume where you stopped, speed, frame step, saving a frame, a «pixel» scaling mode.
  libmpv is loaded at run time (the only dependency); the screen stays on while a video plays.
- **Screens.** Settings → screens: drag monitors into place, pick resolution, refresh rate, scale,
  rotation and VRR; applied through `~/.config/yami/niri/outputs.kdl`, reverted after 15 s unless kept.
- **Login screen.** Our own: yami-greet draws the lock screen's face inside niri, greetd (a 650 KB
  daemon in Rust) checks the password and starts the session. No Qt, no SDDM. It follows the shell:
  palette, wallpaper, language, monitors, keyboard layouts; if it ever cannot start, greetd's text
  login takes that one boot, so the machine always lets you in. Settings → system → login screen:
  its wallpaper, veil, clock, user list, power buttons, a preview and how its last start went.
- **Desk mode & desktop icons.** Toggle niri between tiling and a classic floating desktop with DE-style title
  bars (`classic`, `compact`, `accent`), maximize/restore, a resize corner on every window, click to focus and raise, minimize/restore, a task
  list in the bar, windows that snap to screen edges, and an optional real `~/Desktop`: thumbnails, rubber-band selection, keyboard,
  drag-and-drop with other windows, copy and paste, «open with», undo and trash.
- **yami-niri.** Our niri: upstream 26.04 plus a short patch series, built for your CPU (fat
  LTO, `target-cpu=native`): tearing for fullscreen games (async page flips, less input lag), a
  realtime compositor thread so a game loading every core doesn't make the desktop stutter. The
  packaged niri stays as an automatic fallback. See [yami-niri](https://github.com/Trendorin/yami-niri).
- **Games.** Settings → games: game windows open fullscreen with VRR (and tearing on yami-niri),
  a big shader cache; while a game has focus notifications wait quietly and the power profile
  switches to «performance»; the shell stops redrawing what the game covers. It finds and uses what
  the system has on any distro: ntsync for Proton, GameMode for the focused game, MangoHud in the
  palette (`yami doctor games` lists it all).
- **Every key rebindable.** Settings → keys: all compositor and shell bindings by category (one table for niri and Hyprland), press the
  new keys right there (even ones niri itself uses), conflicts are freed and named, add your own
  commands. Keyboard layouts too: by default they follow the system languages (an English system
  gets `us`, a Russian one `us,ru`), any xkb codes and the switch combination are a choice. Written
  to `~/.config/yami/niri/binds.kdl`.
- **One palette everywhere (strictly opt-in).** Nine presets or any custom accent recolor the shell and wallpaper immediately; any third-party app is strictly opt-in (up to 24 targets including niri, Hyprland, kitty, ghostty, foot, alacritty, fuzzel, tmux, cava, starship, btop, fastfetch, nvim, zed, vscode, yazi, bat, discord, telegram, spicetify, Qt/KDE, GTK, browser menus, pixel cursor and the login screen — each cleanly reversible), plus your own templates
  (`~/.config/yami/templates`). App icons in the launcher, dock, file manager and tray are
  redrawn as 16×16 pixel art in the palette tones (can be turned off).
- **Qt and KDE apps look like the shell.** Notched buttons, fields, checkboxes and tabs drawn from
  the palette (qt6ct + QSS, KDE apps kept on Fusion instead of Breeze), and their file dialogs open
  in yami-files through the portal, like GTK apps and browsers (Tor Browser included).
- **A curtain for streams.** Mod+Shift+H: viewers of a stream, a Discord demo or an OBS recording
  see the frozen screen blurred (or in big pixels, or just the wallpaper), while you keep your
  desktop and a small «hidden» badge. A single shared window is covered too, and notifications
  never reach a recording (settings → services). Settings → screenshots. Needs yami-niri
  (`show-only-in`, `hide-from`); on other niri the windows turn black in the stream instead.
- **Your wallpaper.** Settings → wallpaper: pick an image from a grid of your wallpaper folder's
  thumbnails (or «set as wallpaper» in yami-files and yami-view), fill or fit, pixel cells, recolour it into the accent or the palette tones, darken
  it, or let the palette follow the image. The login screen gets the same picture. With
  [skwd-wall](https://github.com/liixini/skwd-wall) its picks (videos and Wallpaper Engine scenes
  too) become the wallpaper and its palette recolours the rice; nothing to configure on its side.
- **Your bar, any edge.** Top, bottom, left or right: click an edge on the screen map in settings →
  bar → look. A side bar is a column with every module drawn narrow (the clock as hours over
  minutes, icons instead of labels, windows as icons), and popups, menus, the dock and the widgets
  open beside it. Full-width strip, a centred panel of any length, a floating pill with a gap and
  a shadow, or **Bar Islands** (every module in its own blurred floating pill) plus a collapsible
  `drawer` module with pixel sparks; the centre modules sit dead centre. Windows can get rounded corners and any border
  width (games stay square).
- **Crisp on any screen.** The shell, yami-files and yami-view render at the monitor's real scale
  (fractional-scale + viewporter) and upscale their pixels by nearest neighbour, so a 4K screen at
  scale 2 shows sharp 2×2 pixels instead of a compositor-smeared image. Tiny5 is drawn on its 8 px
  grid with no antialiasing (16/24/32 px by screen size).
- **Your fonts.** Settings → fonts: any font for the shell, separately for yami-files and
  yami-view, for GTK/Qt apps (readable sans by default, or pixel everywhere) and the terminal.
- **Pixel motion.** Panels and windows dissolve in on a Bayer dither grid, matching niri's custom
  window-open shaders. Settings → style offers four more patterns (scanlines, noise, diagonal,
  blocks), the cell size, an instant close and CRT scanlines over the panels.
- **Light or dark.** One switch (settings → color, or `install.sh --theme light`) turns the whole
  rice light: the shell, GTK/Qt/KDE, kitty, the cursor, the lock and login screens.
- **A launcher that does more & emoji picker.** Frecency-ranked apps and windows (list or pixel grid with `Ctrl+G`), inline math (`2+2*3`) and unit
  conversion (`10 km in mi`, `72 f in c`, `512 mib in gb`), `vrr` to land on that setting, `>cmd` to
  run a command, `/name` to find a file at home, plus a built-in Pixel Emoji Picker (`Mod+Period`).
- **Your own bar modules.** Any script in `~/.config/yami/scripts/` that prints text or JSON
  becomes a module or a desktop widget (crypto, GitHub, anything); weather is built in (Open-Meteo,
  bar module and widget); see [docs/CONFIG.md](docs/CONFIG.md).
- **Your phone, no KDE needed.** yami-connect speaks the protocol of KDE Connect: put the KDE
  Connect app on the phone, pair once with a code, and files go both ways, the phone's notifications
  show here with a reply field, the clipboard follows, the music works both ways, the battery sits in
  the bar and «find the phone» makes it ring; a pixel popup, a widget and settings → phone.
- **Backups.** Settings → backups: every setting in one click and once a day by itself, any copy back
  (the current one is kept too), a copy saved as a file or brought back from one (`yami backup`).
- **Small comforts.** Reply to a message right from its notification, modular `~/.config/yami/conf.d/*.json|jsonc` drop-in configs (`yami config files | split | merge`), a night light (wlsunset),
  the programs of your last session reopened at login (opt-in), your themes one click away
  (settings → color → themes), shared as one file or a link (`yami theme export | import`) and the
  whole setup moved to a new system (`yami export | import`).
- **Eight interface languages.** English, Russian, Brazilian Portuguese, Spanish, German, French, Ukrainian and Polish, switchable live in settings; the modules, the login screen and the installer speak them too.
- **Portable installer.** One script for Arch, Fedora (including atomic), Debian/Ubuntu,
  openSUSE, Void, Alpine, Gentoo and NixOS.

## Screenshots

Taken in a hidden session with made-up apps, music and files (`tools/readme-media.sh`), in the `ash` palette.

**The desktop** · the bar in three parts, the clock, a turntable with lyrics, the dock

<img src=".github/assets/desktop-en.webp" width="100%" alt="The desktop: the bar in three parts, the clock, a turntable with lyrics, the dock">

**Music** · the player, its visualizer and the position as a wave, in the colours of the cover

<img src=".github/assets/music-en.webp" width="100%" alt="Music: the player, its visualizer and the position as a wave, in the colours of the cover">

**Settings** · the everyday switches first, big doors to the rest

<img src=".github/assets/settings-home-en.webp" width="100%" alt="Settings: the everyday switches first, big doors to the rest">

**yami-files** · thumbnails, places, tabs and split view; the file dialog of every app

<img src=".github/assets/files-en.webp" width="100%" alt="yami-files: thumbnails, places, tabs and split view; the file dialog of every app">

**Screenshots** · area, window or screen, then arrows, frames, marker, mosaic and badges

<img src=".github/assets/screenshot-en.webp" width="100%" alt="Screenshots: area, window or screen, then arrows, frames, marker, mosaic and badges">

**Login screen** · our own greeter: the lock screen's face, greetd checks the password

<img src=".github/assets/login-en.webp" width="100%" alt="Login screen: our own greeter: the lock screen's face, greetd checks the password">

<details>
<summary><b>More screenshots</b></summary>

**Launcher** · apps, windows, maths, units, files and settings in one field

<img src=".github/assets/launcher-en.webp" width="100%" alt="Launcher: apps, windows, maths, units, files and settings in one field">

**Control center** · sound, brightness, tiles and what is playing

<img src=".github/assets/control-en.webp" width="100%" alt="Control center: sound, brightness, tiles and what is playing">

**Settings → icons** · pixel icons in their own colours, theme tones, greys or any accent

<img src=".github/assets/settings-icons-en.webp" width="100%" alt="Settings → icons: pixel icons in their own colours, theme tones, greys or any accent">

**Settings → music** · twelve visualizers, covers, lyrics

<img src=".github/assets/settings-music-en.webp" width="100%" alt="Settings → music: twelve visualizers, covers, lyrics">

**Settings → colours** · nine palettes or your own accent, the whole desktop follows

<img src=".github/assets/settings-color-en.webp" width="100%" alt="Settings → colours: nine palettes or your own accent, the whole desktop follows">

**Settings → dock** · four ready looks, every detail yours

<img src=".github/assets/settings-dock-en.webp" width="100%" alt="Settings → dock: four ready looks, every detail yours">

**Settings → keys** · every binding by category, recorded live

<img src=".github/assets/settings-keys-en.webp" width="100%" alt="Settings → keys: every binding by category, recorded live">

**Settings → screenshots** · what is on the panel and its quick colours

<img src=".github/assets/settings-shots-en.webp" width="100%" alt="Settings → screenshots: what is on the panel and its quick colours">

</details>

## Installation

One command on a fresh system (it fetches the repository into `~/.local/share/yami/src` and runs
the installer from there):

```sh
bash <(curl -fsSL https://raw.githubusercontent.com/Trendorin/yami/main/install.sh)
```

or from a checkout: `git clone https://github.com/Trendorin/yami yami && yami/install.sh`.

On x86_64 with glibc 2.34 or newer (Ubuntu 22.04, Debian 12, Fedora 35 and everything newer) a release installs
ready binaries with a checked signature: no compiler, a few minutes. Anywhere else it builds from source. Where the
distribution has no niri 26.04 or newer yet (Debian 13, Ubuntu 26.04), niri and xwayland-satellite are built once from source: a
compiler and about half an hour. Packages for
Arch, Debian, Fedora, Gentoo and Nix: [docs/PACKAGING.md](docs/PACKAGING.md).

It installs only the base: niri, the shell, a terminal and what the desktop cannot start without. Run it as
yourself, not with sudo: it asks for the password once, where it is needed, and before anything else it says
how long it will take and how much disk it needs. Then log out and pick the **Niri** session (no login screen
on this system: type `niri-session` in the console). The first-run setup meets you there, one topic per screen with every setting of it a click away: the language and style, colour, wallpaper, look, fonts, bar, dock, widgets, windows, keys, niri,
notifications and services, then which [modules](#modules) to add. Open it again at any time with `yami setup`. Running the
same command again later updates and repairs what is there and keeps your choices.

No flag is needed for a normal install; these are for the rest:

| Flag | Effect |
|---|---|
| `--yes` | no questions |
| `--full` | everything now, no first-run setup at the first login |
| `--apply "files view …"` | install exactly these modules (what the first-run setup runs) |
| `--lang en\|ru\|pt-BR\|es\|de\|fr\|uk\|pl` | language of the installer, the shell and the key hints |
| `--palette ID` | `blood` `ash` `sakura` `amber` `venom` `ice` `dusk` `pine` `frost` |
| `--look ID` | panels: `matte` `glass` `light` `solid` |
| `--font sans\|pixel` | app font: readable sans (default) or the pixel Tiny5 everywhere |
| `--fetch mini\|full` | fastfetch: who, system and desktop, or with the hardware too (default) |
| `--no-ID`, `--ID` | with `--full`: a module off or on |
| `--restyle LIST` | what yami restyles (`all`, `none` — default, or a list from the 24 supported apps such as `gtk` `qt` `cursor` `niri` `hyprland` `kitty` `ghostty` `foot` `alacritty` `btop` `fastfetch` `firefox` `nvim` `vscode`…); a program left out is never touched (later: settings → colours → apps) |
| `--no-wm-config` | leave compositor configs and systemd PATH drop-ins untouched (autostart `yami-shell` yourself) |
| `--no-sudo` | home directory only: no packages, no system files |
| `--power all\|half\|one` | how much of the processor a build takes (default: all cores, fewer when memory is short) |
| `--from-source` | build everything here instead of taking the release's ready binaries |
| `--main` | the head of the development branch instead of the newest release (builds from source) |
| `--prebuilt DIR\|URL` | take the ready binaries from this folder or address |
| `--prebuilt-only` | require signed ready binaries, fail instead of compiling from source |
| `--dry-run` | print the plan, change nothing |
| `--count` | opt-in anonymous install counter (off by default; one request, [details](docs/SECURITY.md#install-count)) |
| `--uninstall` | remove yami and its modules, restore the backups and the previous login manager |
| `--update` | rebuild from this tree keeping every setting, no sudo (what `yami update apply` runs; accepts `--only LIST`) |
| `--no-anim` | disable the installer animations |

What the base install does:

1. Detects the distribution from `/etc/os-release` and installs niri, portals, polkit, PipeWire,
   NetworkManager, BlueZ, power-profiles-daemon, Noto fonts, cliphist, grim, kitty, btop and the night
   light with its native package manager, in one transaction. Names a repository does not carry are reported, not fatal. Enables Bluetooth
   and power profiles, and NetworkManager when nothing else manages the network.
2. Puts the release's ready binaries into `~/.local/bin` after checking their signature, or builds
   the shell with `cargo build --release --locked` (Rust ≥ 1.89; rustup is used when the
   distribution's toolchain is older) when there are none for this system.
3. Installs the pixel fonts (Tiny5, DotGothic16, Terminess).
4. Connects yami to niri's config with one include line at its top (your config stays yours, what
   you write below the line wins); without a config, or with niri's own starting one left as it was, it
   writes yami's starting config and keeps the old file as `config.kdl.bak-yami-DATE`.

yami stays out of your drivers and your boot: no session environment for a driver, no module
options, no initramfs. Everything is logged to `~/.cache/yami/install.log`. On NixOS use the flake
instead: a NixOS module for the system half and a Home Manager module for the home half
([docs/PACKAGING.md](docs/PACKAGING.md#nix)).

### Building the shell by hand

```sh
cd shell
cargo build --release --locked
install -Dm755 target/release/yami-shell ~/.local/bin/yami-shell
```

Runtime libraries: `libxkbcommon`, `libpam`. Optional helpers: `pactl`/`parec` (volume, mixer,
equalizer), `playerctl` (media), `nmcli` (Wi-Fi), BlueZ (Bluetooth), `cliphist` and
`wl-clipboard` (clipboard). Nothing is written in Python any more: the palette export is part of the shell.

## Modules

The programs around the shell are separate, each in its own repository. The first-run setup adds and
removes them, and any of them works without the yami shell: take one into your own setup with
one file and `./yami-files install`, no root needed. The shell's own services, yami-agents (the polkit
and drive password windows, the screen-share picker and portal, apps' global keys such as Discord's
push-to-talk, automount), come with the shell from
this repository; they run as their own process, so restarting the shell never stops a stream.

| Module | What | Needs |
|---|---|---|
| [yami-files](https://github.com/Trendorin/yami-files) | file manager, the file dialog of every app, «show in folder» | any Wayland compositor |
| [yami-view](https://github.com/Trendorin/yami-view) | image viewer and quick editor | any Wayland compositor |
| [yami-play](https://github.com/Trendorin/yami-play) | video and music player | libmpv |
| [yami-shot](https://github.com/Trendorin/yami-shot) | screenshots: freeze, select, mark up, read text and QR; recording to video and GIF | layer-shell, grim, ffmpeg (recording) |
| [yami-connect](https://github.com/Trendorin/yami-connect) | the phone: files, notifications, clipboard, music (the KDE Connect protocol) | OpenSSL 3, the KDE Connect app on the phone |
| [yami-greet](https://github.com/Trendorin/yami-greet) | the login screen | greetd, niri |
| [yami-niri](https://github.com/Trendorin/yami-niri) | niri with tearing for games and a realtime thread | a build from source |

Their system packages come with them: drives and phones (udisks2, gvfs) with yami-files and the shell,
text and QR recognition with yami-shot. With Steam on the machine the first-run setup also offers `games`
(GameMode, MangoHud).

Every module draws through [yami-px](shell/px), the drawing library in this repository (a module takes
it by the tag `px-vX.Y.Z`), and reads one look: `~/.config/yami/style.json`
for all of them, `style.<module>.json` for what one does differently. Outside yami a module is
neutral: the system font, rounded corners, soft shadows. The pixel look of the shell is the preset
`yami`, and the keys go down to every colour: [docs/CONFIG.md](docs/CONFIG.md#the-look-of-every-module).

## Resource usage

Measured on this setup (1920×1080, Arch, PSS — shared library pages split fairly; RSS in brackets):

| What | Memory |
|---|---|
| yami-shell, idle (bar, dock, widgets, notifications, tray) | 12.5 MB (16 MB) |
| yami-shell with the settings open | 18 MB |
| yami-shell during a screenshot (frozen frame), freed on close | 32 MB → 16 MB |
| yami-files --portal (file dialog + FileManager1 service, always on) | 0.8 MB (3.2 MB) |
| yami-files window on the home folder | 11 MB (14 MB) — Dolphin: 69 MB (161 MB) |
| yami-view on a 1080p PNG, both neighbours decoded ahead | 49 MB (53 MB) — Gwenview: 96 MB (188 MB) |
| binaries on disk: shell + files + view + player | 8.7 + 6.4 + 2.3 + 1.6 MB |

Always running: about 13 MB for the shell and the portal together. No GPU context, no toolkit,
no interpreter; windows are drawn into shared memory and only when something changes. Code a
program has stopped running (its start-up, a closed settings window) goes back to the kernel.

## Keys

| Keys | Action |
|---|---|
| `Mod+Space`, `Mod+D` | launcher (`Tab` switches to the clipboard) |
| `Mod+V` | clipboard: `Ctrl+P` pin, `Del` delete |
| `Mod+S` | shell settings |
| `Mod+T` | terminal (kitty, else the one the system has) |
| `Mod+A` | control center |
| `Mod+Shift+Space` | desk mode ↔ tiling |
| `Mod+N`, `Mod+Shift+N` | minimize window, restore the last one |
| `Mod+Q`, `Alt+F4` | close window |
| `Mod+F`, `Mod+Shift+F` | maximize column, fullscreen |
| `Mod+G` | toggle floating |
| `Mod+Tab` | overview |
| `Alt+Tab`, ``Alt+` `` | recent windows, windows of the same app |
| `Mod+1…9`, `Mod+Shift+1…9` | focus workspace, move column there |
| `Mod+arrows`, `Mod+HJKL` | focus; with `Ctrl` move |
| `Print`, `Mod+Shift+S` | screenshot overlay; `Ctrl+Print` monitor, `Alt+Print` window |
| `Shift+Print` | record an area of the screen; again: stop |
| `Mod+E` | yami-files |
| `Mod+Escape` | lock |
| `Mod+Shift+E`, `Ctrl+Alt+Del` | power menu |
| `Mod+B` | hide the bar |
| `Mod+Shift+/` | all key bindings |
| `Alt+Shift` | next keyboard layout (settings → keys → layout) |

These are the defaults: change any of them in settings → keys (`yami-shell binds list` prints the
current set).

In the bar: right click on an empty spot opens the control panel; left click on a task focuses,
minimizes and restores it, middle click closes, right click opens the window menu; scroll over workspaces to switch, over the volume or the brightness to change it. Hover
over the track and a small player jumps out, a click opens the large one (drag its position bar to seek), right click pauses, middle click skips;
the button in the player's header switches it between the cover with the visualizer, the cover
with lyrics, lyrics alone (the sung line lit when the lyrics have timestamps) and a short view.

## The `yami` command

One command for the whole desktop (`~/.local/bin/yami`, the same binary as `yami-shell`);
`yami help` prints it in the palette's colours, `yami help <command>` explains one.

```sh
yami open settings:keys       # launcher clipboard settings[:tab] power lock walls screenshot cal sound media net bt sys profile tray weather privacy
yami palette ash              # list palettes without an argument; a colour: '#3a9fd0'; or wallpaper
yami wallpaper ~/x.png        # own wallpaper; no path: the palette's pixel art
yami restart                  # restart the shell (waits while a game has focus)
yami status                   # what runs: shell, portal, niri, the last update check
yami doctor                   # which programs and D-Bus services are there, what is missing and what it costs
yami doctor games             # ntsync, gamemode, MangoHud: what is there, how to add the rest
yami log                      # the common log: shell, services, modules, niri (-f follows; settings → updates → log)
yami report                   # an archive for an issue: versions, doctor, journal, configs without secrets
yami ocr image.png            # text from an image (like «text» in the screenshot overlay)
yami theme export ~/my.yami   # the look as one file (import: yami theme import FILE or https link)
yami theme save night         # keep the current look in your themes (list | apply NAME | remove NAME)
yami templates                # render your templates, show what came out (force NAME overwrites one)
yami icons add ~/Downloads/set.tar.xz   # install an icon or cursor set (yami icons NAME, yami cursor NAME)
yami export ~/all.yami        # every setting as one file for a new system (yami import FILE)
yami backup save              # a backup of every setting (list without an argument, restore FILE)
yami version                  # every part, the installed commit, the update channel
yami update                   # what is new; apply | list | to X.Y.Z | rollback | status | log | need
```

## Updates

Settings → updates (or `yami update`) checks the repository at login and every 6 hours and shows a card when a
release is out; installing is always your click. The updater keeps its own clone in
`~/.local/share/yami/src` and installs the new version with `install.sh --update` (ready binaries where they fit, else a build)
(settings kept, no sudo). Nothing changes until every part has built, a failed update puts everything back by
itself, and `yami update rollback` returns the programs and configs from before the last update. Channels:
**releases** (`vX.Y.Z` tags) or **every commit** of `main`. The tab shows a small console with the
update log and a progress bar while it runs. An update needs no sudo, so when a new version wants
packages (a new feature's helper) the tab shows them with an **install** button that runs one
`sudo` command in a terminal (`yami update need`, also in `yami doctor`).

Going back is a choice, not a single click: **roll back** opens a list with the previous build
(instant) and the signed releases (`yami update list`, `yami update to 2.1.0`), and only
**install** starts it. Settings an older version does not know are kept aside and come back
when you update again; after any switch the updater makes sure the shell is running.

Releases are signed: once `keys/allowed_signers` holds the author's key, the installed version
accepts only tags signed with it, so a pushed or rewritten tag without the key does not install.
For maintainers:

```sh
tools/release.sh --keygen     # once: an ssh signing key, trusted in keys/allowed_signers (commit it)
tools/release.sh --check 3.1.0 # is everything ready for it: every problem at once, nothing changed
tools/release.sh 3.1.0        # made and signed here first (changelog, versions, modules, binaries, packages), then «publish now?»
tools/release.sh --undo 3.1.0 # takes back a release made here and not published
```

Updates come from this repository over HTTPS; set `updateRepo` to follow a fork instead.

## Configuration

Everything in settings (`Mod+S`) is also a key in `~/.config/yami/shell.json`, reloaded live when
edited by hand; one bad value falls back to its default instead of resetting the file. The full
reference is [docs/CONFIG.md](docs/CONFIG.md). From the terminal:

```sh
yami-shell config list                 # every key, * marks what differs from the default
yami-shell config set dockSide '"left"'
yami-shell config set binds '{"terminal": "Mod+Return"}'
yami-shell config check                # bad values and unknown keys
yami-shell binds list                  # keybindings: id, keys, action
```

- **Settings tabs**: color, wallpaper, look, animations, fonts, bar (the screen edge on a map, drag module
  chips and separators; spacing at the edges, between modules and around the windows with arrows), widgets,
  dock, windows (gaps between windows and from the screen edges, floating rules, cursor), screens, keys,
  screenshots, games, system, login screen, phone, Bluetooth, notifications (where the cards and the OSD go, on a
  map), services (tray, polkit, portals, covers: each can be handed to another program), backups, updates.
- **niri**: your `~/.config/niri/config.kdl` stays yours: yami adds one include line at its top
  (`yami niri connect`, `yami niri disconnect` takes it out), and what you write below it wins. The
  line brings `~/.config/yami/niri/yami.kdl`: the shell's keys (`binds.kdl`), window rules, blur and
  games (`rules.kdl`), colours and cursor, screens (`outputs.kdl`) and yami's niri look (`base.kdl`),
  each switched in settings → system → niri.
- **Hyprland, sway and others**: the shell runs on them too. Under Hyprland the same keys, window rules,
  look and screens come through one line at the top of your `hyprland.lua` (`yami hypr connect`), and
  the installer picks Hyprland by itself when you run it there; under sway and other wlroots
  compositors the bar and dock show their windows and you keep your own config. What needs niri and
  what does not: [docs/CONFIG.md](docs/CONFIG.md#hyprland-sway-and-other-compositors).
- **IPC**: `yami-shell msg <command>`, where the command is one of `launcher`, `launcher TEXT` (with TEXT typed in; `?`, `/` and `>` too), `clipboard`,
  `power`, `settings`, `lock`, `bar`, `stacking`, `minimize`, `restore`, `edit`, `reload`,
  `restart`, `quit`, `settings TAB`, `profile` (next power profile), `popup cal|sound|media|net|bt|sys|profile|tray|phone|bright|control`, `control` (the control center), `bright up|down|+N|-N|N` (the laptop screen, else the monitor in focus over DDC/CI), `screenshot [area|window|screen]`, `record [area|window|screen] [mp4|webm|gif]` (again: stop), `record stop|pause|cancel`, `shelf [FILE…]`,
  `walls` (the wallpaper picker), `wallpaper [PATH]` (no path: the generated pixel wallpaper), `curtain [on|off]` (privacy curtain), `cast-hide` (click a window: its app turns black in screen sharing, or visible again), `night` (night light on/off),
  `media play-pause|next|previous|player` (to the player the bar shows; `player` switches to the next one, as a click on its name in the music popup does).
- **yami-files**: `~/.config/yami/files.json` (also from its ≡ menu → settings). `yami-files
  --pick open|save|dir …` is the dialog the portal runs; `yami-files --portal` is the portal and
  FileManager1 service, started by D-Bus; `yami-files --portal-reload` hands it over to a newly
  installed binary without cutting a recording (the installer runs it).
- **Login screen**: `install-system.sh` of the yami-greet module builds it and installs it on a running
  system (sudo once), greetd from the next boot; the first-run setup does the same.
  `yami login sync` hands it the shell's look at once (the shell does that on every change).

## Repository layout

| Path | Contents |
|---|---|
| `shell/` | yami-shell, the Rust Wayland shell (cargo workspace) |
| `modules.lock` | which version of each module this version of the shell installs |
| `config/portal/` | which portal backend serves what |
| `config/niri/` | niri configuration (keybindings come from the shell) |
| `config/kitty/`, `config/fontconfig/` | terminal and pixel font rendering |
| `shell/px`, `shell/agents` | yami-px, the drawing library every module uses; yami-agents, the shell's services |
| `tools/apply-theme.sh` | fonts and widget style for Qt and GTK |
| `fonts/` | bundled pixel fonts (SIL OFL) |
| `install.sh`, `installer/` | the installer: the entry and the order of its steps, one module per job |
| `flake.nix`, `nix/` | the Nix package and the NixOS and Home Manager modules |
| `docs/` | configuration reference, security notes, packaging and Nix (each also in Russian: `*.ru.md`) |
| `keys/` | release signing keys (`allowed_signers`), read by `yami update` and the installer |
| `VERSION`, `CHANGELOG.md` | the release version and what changed in each release (`CHANGELOG.ru.md` in Russian) |

## yami-niri

Upstream niri v26.04 plus a short patch series, built on your machine. It lives in its own
[repository](https://github.com/Trendorin/yami-niri); the first-run setup builds and enables it, by hand from a clone of it:

```sh
./yami-niri.sh build     # fetch, patch, build (5–25 min), enable from the next login
./yami-niri.sh status    # which niri the next login starts
./yami-niri.sh off       # back to the packaged niri
```

The session starts it through a wrapper that falls back to the packaged niri when the fork rejects
the config or dies right after the start. If the session still does not come up: `Ctrl+Alt+F3`,
log in, `~/.local/lib/yami-niri/yami-niri.sh off`.

## Development

| Command | Does |
|---|---|
| `tools/check.sh` | build without warnings, i18n checks, the English and Russian docs in step (`yami-dev check-docs`), script syntax, niri config, installer dry run (CI runs it too) |
| `tools/map.sh [TEXT]` | every source file with its one-line description |
| `yami-shell shot [TARGET…] --lang en [--transparent] -o DIR` | render panels to PNG without a compositor; fails on untranslated text |
| `yami-agents shot`, `yami-files shot`, `yami-view shot`, `yami-play shot`, `yami-shot shot` | the same for each module (the first-run setup is the shell's `welcome:STEP` targets) |
| `tools/check-modules.sh [NAME…]` | every module next to this repository: no warnings, tests, translations, every state in both looks and every language, every text fits |
| `yami-greet shot -o DIR`, `yami-greet --demo` | the login screen offscreen in each state; `--demo` runs it without greetd (password `yami`) inside a nested niri |
| `yami-dev readme-art`, `tools/readme-media.sh` | the README's logo and cards; its screenshots, clips and film, taken in a hidden session with made-up apps, music and files: yours is neither touched nor seen |
| `tools/release.sh X.Y.Z` | a release: everything made and signed here first (changelog, versions, the changed modules' tags, binaries, packages), then one question before it is published; `--check` first, `--push`, `--status`, `--undo`, `--keygen` once for the key |
| `tools/deploy.sh` | build, install to `~/.local/bin` and restart the running shell (refuses while a game has focus); `--modules` adds the modules next to this repository, `--modules-only` installs only them |

## Thanks

- [Minish777](https://github.com/Minish777) hunts bugs and gaps and writes them up with fixes to
  pick from: player switching, lyrics, the wallpaper picker, the floating bar, weather, app
  templates and more started as those reports, and so did the template audit (#27), the windows
  module in any bar group (#28) and the palette from the wallpaper (#26).

## Made with Claude

yami is written with the help of [Claude](https://claude.ai) by Anthropic, through Claude Code:
much of the code, the yami-niri patches and the docs came out of those sessions. Every change is
still built, checked (`tools/check.sh`) and used every day on a real machine before it ships.

## License

Code: MIT, see [LICENSE](LICENSE). You may use, change and share it, in your own projects too,
as long as every copy and every substantial part of it keeps the copyright line and the license
text. Bundled fonts keep their own licenses (SIL Open Font License, texts in `fonts/`). Monocraft
is downloaded from its upstream release at install time (pinned version, checked against its
SHA-256). yami-niri is built from upstream niri (GPL-3.0)
with the patches of the yami-niri repository.

The license is for the code and gives no rights to the project's name: a fork or a rebuild goes
under its own name and logo and does not present itself as yami or as made by its authors.
