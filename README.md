<div align="center">

<img src="public/icon-192.png" alt="Payload logo" width="72" height="72" />

# Payload

**A lightweight, zero-dependency local token usage dashboard & Desktop PWA for Google Antigravity.**

[![Release](https://img.shields.io/github/v/release/srgb197/payload?style=flat-square&color=10a37f)](https://github.com/srgb197/payload/releases/latest)
[![Node.js 22+](https://img.shields.io/badge/Node.js-22%2B-10a37f?style=flat-square&logo=node.js&logoColor=white)](https://nodejs.org/)
[![Zero Dependencies](https://img.shields.io/badge/dependencies-0-3b82f6?style=flat-square)](package.json)
[![License: MIT](https://img.shields.io/badge/License-MIT-8b5cf6?style=flat-square)](LICENSE)
[![Local Only](https://img.shields.io/badge/privacy-100%25%20local-10a37f?style=flat-square)](#privacy--architecture)

<br />

<img src="assets/preview-overview.png" alt="Payload Dashboard Overview" width="900" />

</div>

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

## Why Payload?

Payload reads your local Antigravity session transcripts (`~/.gemini/antigravity/brain`) and renders a fast, real-time, Codex-inspired analytics dashboard in your browser or as an installable Desktop PWA—with **zero external npm packages**, **zero telemetry**, and **~35 MB background RAM**.

---

## Features

- **Real-Time Sync (SSE + File Watcher):** Automatically updates as you chat in Antigravity—no manual refreshing or RPC probing.
- **At-a-Glance Metrics:** Tracks **Lifetime tokens**, **Peak day**, **Longest & Current streaks**, plus **Today**, **This week**, **This month**, and **This year**.
- **Interactive Activity Graphs:** Switch smoothly between **Daily** (53×7 contribution grid with ambient shimmer), **Weekly**, **Monthly**, and **Cumulative** charts.
- **Total vs. Output Toggle:** Switch between total processed tokens (`input + cache_read + output`) and newly generated **Output** tokens only.
- **Activity Rhythm & Model Breakdown:** 24-hour local activity sparkbar with prompt cache hit rate, plus top models grouped by family (`Hydrogen`, `Neon`, `Flash`) with estimated pay-as-you-go API value.
- **Multi-Profile Support & Compare:** Create secondary profiles on the same machine, move chats between profiles (subagents follow their parent chat automatically), and compare two profiles side by side.
- **Chat Inspector & Tooltips:** Search/filter all chats with `Today` / `Yesterday` date breakers, click any chat for its step-by-step timeline, and hover any control for contextual tooltips.

---

## Quick Start

### Windows (One-Click Installer)

1. Download **`Payload-v1.0.0-Windows.zip`** from the [Latest Release](https://github.com/srgb197/payload/releases/latest) and extract it anywhere permanent (e.g. `Documents\Payload`).
2. Double-click **`install.bat`**:
   - Automatically checks for **Node.js 22+** (installs via `winget` if missing).
   - Registers Payload to start silently in the background on Windows login.
   - Creates **`launch-payload.vbs`** (auto-starts the server if stopped and opens Payload in a standalone app window).
3. *(Optional)* Click **Install App** in the top-right corner of the browser to install the Desktop PWA.

### macOS / Linux / Manual Run

Requires **Node.js v22.0+** (uses built-in `node:sqlite`).

```bash
git clone https://github.com/srgb197/payload.git
cd payload
npm start
```

Open **[http://127.0.0.1:47821](http://127.0.0.1:47821)** in your browser.

---

## Keyboard Shortcuts

| Key | Action |
| :--- | :--- |
| `1` `2` `3` `4` | Switch between **Daily**, **Weekly**, **Monthly**, **Cumulative** |
| `T` | Toggle **Total** / **Output** tokens |
| `/` | Focus chat search |
| `R` | Resync latest token data |
| `Esc` | Close active modal, profile menu, or `Move` mode |

---

## Privacy & Architecture

- **100% Local:** Everything runs on `127.0.0.1:47821`. Nothing is ever sent to any external server.
- **Read-Only Data Access:** Reads `~/.gemini/antigravity/brain/*/.system_generated/logs/transcript.jsonl` with an `mtime + size` cache and opens `~/.gemini/antigravity/conversation_summaries.db` in read-only mode.
- **Uninstall (Windows):** Double-click `uninstall.bat` to stop the background server and remove the Windows Startup entry.

---

## License

[MIT](LICENSE) © 2026 [srgb197](https://github.com/srgb197)
