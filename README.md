<div align="center">

<img src="assets/icon.png" alt="Payload logo" width="76" height="76" />

# Payload

**Pure Rust native token usage monitor for Google Antigravity.**

*33 ms launch · ~22 MB RAM · 4.65 MB standalone binary · 100% local*

[![Release](https://img.shields.io/github/v/release/srgb197/payload?style=flat-square&color=d42e34)](https://github.com/srgb197/payload/releases/latest)
[![Rust](https://img.shields.io/badge/Rust-2021-d42e34?style=flat-square&logo=rust&logoColor=white)](Cargo.toml)
[![RAM Usage](https://img.shields.io/badge/RAM-~22%20MB-10a37f?style=flat-square)](#rust-native-vs-legacy-pwa)
[![Launch Time](https://img.shields.io/badge/launch-33%20ms-3b82f6?style=flat-square)](#rust-native-vs-legacy-pwa)
[![License: MIT](https://img.shields.io/badge/License-MIT-8b5cf6?style=flat-square)](LICENSE)
[![Local Only](https://img.shields.io/badge/privacy-100%25%20local-10a37f?style=flat-square)](#privacy--architecture)

<br />

<img src="assets/preview-overview.png" alt="Payload Dashboard Overview" width="900" />

</div>

---

## Rust Native vs. Legacy PWA

Payload `v2.0` is a ground-up native rewrite in **Rust** (`eframe` / `egui` + `rusqlite` + `notify`), replacing the old Node.js + browser PWA stack with a single `4.65 MB` executable:

| Metric | Payload v2.0 (Rust Native) | Legacy v1.x (PWA + Node.js) |
| :--- | :---: | :---: |
| **Memory (Private WS)** | **`~22 MB`** | `~218 MB` *(9 Edge processes + Node)* |
| **Launch to First Frame** | **`33 ms`** *(instant snapshot)* | Browser + server startup |
| **Distribution** | **Single `4.65 MB` `.exe`** | Node.js 22+ & browser runtime |
| **Scroll & Animations** | **Native monitor VSync (60–165 Hz)** | Browser-throttled |

---

## Highlights

<table>
  <tr>
    <td width="50%" align="center">
      <strong>Activity Rhythm, Models & Chats</strong><br /><br />
      <img src="assets/preview-insights.png" alt="Activity Rhythm, Models, and Date-Grouped Chats" width="100%" />
    </td>
    <td width="50%" align="center">
      <strong>Multi-Profile Comparison</strong><br /><br />
      <img src="assets/preview-compare.png" alt="Compare Profiles Modal" width="100%" />
    </td>
  </tr>
</table>

---

## Features

- **Instant Frame-1 Startup:** Loads a compact local snapshot (`%APPDATA%\Payload\snapshot_v1.json`) in `33 ms` before opening the window, then silently refreshes in the background via a native `notify` filesystem watcher.
- **Smooth Native-Hz Motion:** Kinetic smooth scrolling locked to your monitor's refresh rate, smooth chart morphing when toggling **Total / Output**, and a fixed stage height across **Daily / Weekly / Monthly / Cumulative** so the layout never jumps.
- **6 Built-in Themes:** Switch live in **Settings** between **Emerald**, **Crimson**, **Amber**, **Cobalt**, **Violet**, and **Mono** with smooth color transitions.
- **Default & Wide Layout Modes:** Toggle between classic centered (`772px`) and wide centered (`1060px`) in **Settings** without losing clean proportions.
- **At-a-Glance Metrics & Models:** Tracks **Lifetime tokens**, **Peak day**, **Longest & Current streaks**, **Today / This week / This month / This year**, 24-hour **Activity rhythm** + prompt cache hit rate, and model families (`Hydrogen`, `Neon`, `Flash`) with estimated pay-as-you-go API value.
- **Multi-Profile & Compare:** Create secondary profiles, move chats between profiles (subagents follow their parent automatically), and compare two profiles side by side.
- **Chat Inspector:** Search chats or workspaces, filter `All | Main | Subagents`, and click any chat for its full step-by-step token breakdown.

---

## Quick Start

### Windows (Prebuilt Binary — Zero Dependencies)

1. Download **`Payload-v2.0.0-Windows.zip`** from the [Latest Release](https://github.com/srgb197/payload/releases/latest).
2. Extract **`payload.exe`** anywhere and double-click to launch.

*(No Node.js, no browser, no installer, and no background services required.)*

### Build from Source

Requires [Rust](https://rustup.rs/) (`1.75+`):

```bash
git clone https://github.com/srgb197/payload.git
cd payload
cargo build --release
```

The optimized binary will be at `target/release/payload.exe`.

---

## Keyboard Shortcuts

| Key | Action |
| :--- | :--- |
| `1` – `4` | Switch **Daily / Weekly / Monthly / Cumulative** |
| `T` | Toggle **Total / Output** tokens |
| `/` | Focus **Search chats** |
| `R` | Force rescan / refresh |
| `Esc` | Close active modal, menu, dropdown, or Move mode |

---

## Privacy & Architecture

- **100% Local:** Reads only your local Antigravity transcripts in `~/.gemini/antigravity/brain` and conversation metadata in `~/.gemini/antigravity/conversation_summaries.db`.
- **Zero Network Calls:** No telemetry, no analytics, no outbound requests.
- **Local State:** Profiles, theme, layout preference, and startup snapshot are stored locally in `%APPDATA%\Payload\`.

---

## License

[MIT](LICENSE)
