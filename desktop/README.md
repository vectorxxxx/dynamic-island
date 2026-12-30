<p align="center">
  <img src="src-tauri/icons/128x128@2x.png" width="96" alt="Dynamic Island" />
</p>

<h1 align="center">Dynamic Island for Windows</h1>

<p align="center">
  An Apple-styled <strong>Dynamic Island</strong> that lives at the top of your Windows desktop.
  <br/>
  Live agent status &middot; Now Playing &middot; Activity toasts &middot; Glass morphing capsule
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Tauri-2-FFC131?logo=tauri&logoColor=white" alt="Tauri 2" />
  <img src="https://img.shields.io/badge/React-19-61DAFB?logo=react" alt="React 19" />
  <img src="https://img.shields.io/badge/TypeScript-5.8-3178C6?logo=typescript&logoColor=white" alt="TypeScript" />
  <img src="https://img.shields.io/badge/Rust-2021-DEA584?logo=rust&logoColor=white" alt="Rust Edition 2021" />
  <img src="https://img.shields.io/badge/platform-Windows-0078D6?logo=windows&logoColor=white" alt="Windows" />
  <img src="https://img.shields.io/badge/license-MIT-blue" alt="MIT" />
</p>

---

## Demo

![Dynamic Island Demo](assets/demo.gif)

*Replace `assets/demo.gif` with a screen recording of the island in action.*

---

## What it does

Dynamic Island shows the live **red / amber / green status** of your AI coding agents
(**Codex**, **Claude Code**, and **Antigravity**), your **now-playing music**, and slides in small
**activity toasts** — all wrapped in a fluid, glassy capsule that morphs between a
compact pill and an expanded panel, just like the iOS Dynamic Island.

## Features

### Agent traffic light
Green = working, amber = waiting (notification / approval), red = error, dim = idle, green check on completion.
Multiple sessions stack with a count badge; the compact pill shows the highest-priority status.

### Real agent integration
The desktop app automatically watches local session logs in `~/.claude/projects`, `~/.codex/sessions`, and the Antigravity directories below. Optional hooks provide precise lifecycle events.

### Now Playing
Reads the Windows System Media Transport Controls (SMTC): title, artist, album art, progress, and
play / pause / next / prev controls.

### Activity toasts
Attention, completion, and error events slide in under the island with smooth spring animations.

### Apple aesthetic
Dark glass, single blue accent, tight type, soft shadow, spring morph.
See [`.agents/DESIGN_GUIDE.md`](.agents/DESIGN_GUIDE.md) for the full design system.

### Desktop-native
Frameless, transparent, always-on-top, off the taskbar, and click-through everywhere except
the island itself. Tray menu with quick actions.

## Prerequisites

- **Windows 10+** (Windows 11 recommended for the best typography match)
- [**Node.js**](https://nodejs.org/) ≥ 18
- [**Rust**](https://rustup.rs/) (stable toolchain, edition 2021)
- [**Microsoft Visual C++ Build Tools**](https://visualstudio.microsoft.com/visual-cpp-build-tools/)
  required by Tauri on Windows

```powershell
winget install Microsoft.VisualStudio.2022.BuildTools --override "--add Microsoft.VisualStudio.Workload.VCTools"
```

## Quick start

```bash
npm install
npm run tauri dev
```

For optional Claude Code and Codex hooks, open the island (hover it) and click **Connect agents**, or use the tray menu → **Connect agents…**.
Restart any running Codex / Claude Code sessions to pick up the hooks.

## Architecture

- A tiny HTTP server (`tiny_http`) listens on `127.0.0.1:8787` for agent lifecycle events.
- **Claude Code** sends events via native HTTP hooks; **Codex** forwards them through the bundled `island-cli` binary.
- Events flow into a session state machine, which emits updates to the React UI via Tauri's IPC bridge.
- The React frontend (Framer Motion) renders a glass-morphing capsule that transitions between compact and expanded modes.

> The server only ever binds `127.0.0.1`. Existing config files are backed up to
> `*.island-backup-<timestamp>` before any change.

### Antigravity transcripts

The observer checks `~/.gemini/antigravity/brain`, `~/.gemini/antigravity-cli/brain`, and `~/.gemini/antigravity-ide/brain` when present. It reads only recent `<conversation_id>/.system_generated/logs/transcript.jsonl` files. The directory name matches the hook's `conversationId`, so both sources update one session. Replies become idle after 60 seconds of inactivity.

For optional real-time updates, configure `~/.gemini/config/hooks.json` separately to run `island-cli antigravity <Event>`. It forwards events to `/hook/antigravity`. Hook completion and error states take priority for 8 and 45 seconds respectively.

### Agent hooks

**Claude Code** — `~/.claude/settings.json` gets native HTTP hooks for
`SessionStart`, `UserPromptSubmit`, `PreToolUse`, `PostToolUse`, `Notification`,
`Stop`, and `SessionEnd`, all pointing at `http://127.0.0.1:8787/hook/claude`.

**Codex** — `~/.codex/config.toml` gets `features.hooks = true` plus command
hooks that run `island-cli codex <Event>`, which forwards the event to
`http://127.0.0.1:8787/hook/codex`. The managed block is delimited so re-running
setup stays idempotent.

### Event → status mapping

| Event | Status |
| --- | --- |
| `SessionStart` | idle |
| `UserPromptSubmit`, `PreToolUse`, `PostToolUse` | working (green) |
| `Notification`, `PermissionRequest` | waiting (amber) |
| `Stop` | done (green check) |
| `StopFailure`, `PostToolUseFailure` | error (red) |
| `SessionEnd` | session removed |


## Build an installer

```bash
npm run tauri build
```

This stages `island-cli` as a bundled resource and produces an NSIS installer under
`target/release/bundle/`.

## Tech stack

| Layer | Technology |
| --- | --- |
| Desktop shell | [Tauri 2](https://v2.tauri.app/) |
| Frontend | React 19, TypeScript, [Framer Motion](https://www.framer.com/motion/) |
| Styling | [Tailwind CSS 3](https://tailwindcss.com/), CSS custom properties |
| Backend server | [tiny_http](https://github.com/tiny-http/tiny-http) (Rust) |
| Media | Windows SMTC via `windows-rs` crate |
| Bundler | [Vite 7](https://vite.dev/) |
| Installer | NSIS (via Tauri bundler) |

## Notes

- **Fonts**: SF Pro is not licensed for redistribution on Windows, so the app uses **Inter**
  with a fallback to **Segoe UI Variable** (very close to SF on Windows 11). Install
  [Inter](https://rsms.me/inter/) for the most faithful look.
- **Click-through**: the window is ignored by the cursor except over the island. Rust polls
  the OS cursor against the island's reported bounds and toggles interactivity, also driving
  hover-to-expand.
- **Tray menu**: Connect agents, Show / hide island, Settings, Quit.

## License

MIT — see [LICENSE](LICENSE) for details.

---

Built with Tauri 2, React, and Rust.
