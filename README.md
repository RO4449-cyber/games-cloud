<div align="center">

<img src="docs/images/icon.png" width="112" alt="">

# Games Cloud

**One home for your games, with saves that follow you between Mac and Windows.**

[![Download](https://img.shields.io/github/v/release/RO4449-cyber/games-cloud?label=Download&color=3b82f6)](https://github.com/RO4449-cyber/games-cloud/releases/latest)
[![Tests](https://github.com/RO4449-cyber/games-cloud/actions/workflows/ci.yml/badge.svg)](https://github.com/RO4449-cyber/games-cloud/actions/workflows/ci.yml)
![macOS and Windows](https://img.shields.io/badge/macOS%20%7C%20Windows-0b101b)

<img src="docs/images/library.jpg" width="900" alt="The library: a Continue playing banner, tag filters, collections in the sidebar and a grid of game covers">

<sub>The games in these pictures are invented.</sub>

</div>

## What it does

- **Finds your games.** Steam, GOG and Epic installs appear by themselves. Add anything else by hand, including Windows games in CrossOver, Whisky or Wine. Covers and your Steam hours come along, with no keys to set up.
- **Backs up saves automatically.** It works out where a game keeps its saves, then takes a snapshot each time you quit.
- **Syncs through your own Google Drive.** Backups go to a hidden app folder that only Games Cloud can see. You can add encryption with a key only you hold, or skip the account and stay offline.
- **Never overwrites without a way back.** Every file is checked with SHA-256, and a safety backup is taken before any restore.
- **Keeps itself up to date.** It tells you when there is a new version and installs it when you say so.

## A closer look

### Separate playthroughs of the same game

Keep an "Evil run" next to your main save and switch between them. The saves you have now are always put aside first.

<img src="docs/images/playthroughs.jpg" width="820" alt="The Saves tab: save locations, two playthroughs with a Switch button, and a timeline of snapshots">

### Big Picture

A full-screen view for the sofa, made for a controller.

<img src="docs/images/big-picture.jpg" width="820" alt="Big Picture: a large game title with Play and Back up buttons above a row of covers">

<table>
<tr>
<td width="50%" valign="top"><img src="docs/images/stats.jpg" alt="Play Stats: streaks and a bar chart of hours played"><br><b>Play stats</b><br>Hours, streaks, most played games and a year in review.</td>
<td width="50%" valign="top"><img src="docs/images/notes.jpg" alt="Notes and screenshots on a game's page, with tags and collections"><br><b>Notes, screenshots, tags and collections</b><br>Remember where you left off, and sort your library your way.</td>
</tr>
<tr>
<td valign="top"><img src="docs/images/crash-doctor.jpg" alt="Crash Doctor: the collected logs with private details removed"><br><b>Crash Doctor</b><br>Collects the logs, removes private details, and asks the AI you choose for a fix. You approve every change.</td>
<td valign="top"><img src="docs/images/themes.jpg" alt="Settings with five themes and an accent colour picker"><br><b>Five themes</b><br>Plus your own accent colour, and glass effects you can turn off.</td>
</tr>
</table>

## Install

Get the newest version from [**Releases**](https://github.com/RO4449-cyber/games-cloud/releases/latest).

| | File | First time you open it |
|---|---|---|
| **Mac** (Apple silicon and Intel) | `.dmg` | macOS warns that it can't check the app. Go to **System Settings → Privacy & Security** and click **Open Anyway**. |
| **Windows** 10 and 11 | `-setup.exe` | SmartScreen may warn you. Click **More info → Run anyway**. |

The warnings appear because the app isn't signed with a paid Apple or Microsoft certificate. The Windows version is built and tested automatically, but it has had little real-world use so far.

New here? The app offers a short tutorial with demo games, and never touches your own library while it runs.

## Privacy

- There is no Games Cloud server and no tracking. Your library, notes and stats stay on your device; backups go only where you choose.
- Google access is limited to the app's own files. It can't see the rest of your Drive.
- To find covers, the app sends game titles (or a store's game number) to Steam and GOG, and to SteamGridDB if you add a key. Steam hours are read from files on your computer.
- Sign-in tokens, AI keys and the encryption key are kept in the macOS Keychain or Windows Credential Manager.
- Crash reports go to a cloud AI only when you click Analyze, and only after paths, names and keys are removed.

## Build it yourself

You need [Node 24](https://nodejs.org), [Rust](https://rustup.rs) and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/).

```bash
npm install
npx tauri dev
```

For Google sign-in, create a **Desktop app** OAuth client in Google Cloud, enable the Drive API, and copy `.env.example` to `.env` with your client's details. Everything else works without it. `npm run dev` opens the interface in a browser with made-up data.

```bash
npm test
(cd src-tauri && cargo test)
```

Built with [Tauri](https://tauri.app), Rust, React and SQLite. Save locations come from the [Ludusavi Manifest](https://github.com/mtkennerly/ludusavi-manifest), and artwork from Steam, GOG and [SteamGridDB](https://www.steamgriddb.com).
