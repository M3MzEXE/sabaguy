# sabaguy

A local-first personal AI agent for Windows. Native Rust backend, Tauri 2 shell, React frontend.
It runs as an **agent runtime** (orchestrator + tool registry + planner + memory), not a chat
wrapper: models can call tools, the harness executes them, and multi-step tasks are planned and
tracked. Everything is stored locally; the only network traffic is the model and web calls you
authorize with your own keys.

Design language: **Sharp Wabi-Sabi** — squared-off UI, white-based palette, IBM Plex Serif for
headings, Space Grotesk for body, IBM Plex Mono for labels/code, slow ease-in-out motion.

## What's new in 2.5.1

- Native TTS through sherpa-onnx (Piper/VITS and Kokoro) running multi-threaded in the Rust backend - no WASM stalls in the UI.
- Verified voice models: Kokoro Multilingual (103 voices, 8 languages), Kokoro English int8, and VITS LJSpeech as a second engine family.
- Per-model CPU/GPU device choice and a speech mode toggle (whole reply / by paragraph / by phrase), with a voice number picker.
- Piper voices now phonemize through piper-plus-g2p when the model has no lexicon.
- The bundled WASM speech models were removed; every model is installed, swapped or deleted from the in-app store.
## What's new in 2.5

- Local speech engines with an in-app model manager (Speech settings): Whisper and Moonshine for live captions, Kokoro multilingual voices for replies. Models are stored on disk and can be swapped or deleted at any time.
- Conversational mic: listening stays open across rounds, sends after you pause, and resumes. Voice and language are remembered between calls.
- Calls force reasoning off (zero budget) and tell the model it is on a call with camera frames.
- Pinned canvas tools (`write_canvas`, `write_overlay`) for interactive canvases and reactive camera overlays.
- Replies are spoken only once finished, with word-following captions.
## What's new in 2.4

A deep-audit release: data-loss and security fixes plus agent-quality improvements.

- Turn safety: one turn per thread, dangling tool sequences are repaired, compaction only cuts at turn boundaries, cancels abort the request.
- Robust streaming: UTF-8-safe SSE parsing, malformed tool arguments are reported instead of silently ignored, partial output is kept, rate limits retry before fallback.
- MCP: protocol negotiation (2025-06-18), real tool schemas, pagination, graceful shutdown, stderr logs, hot connect/disconnect, per-server header config.
- Files and git: default roots sandbox new installs, git output is capped, checkpoints per thread, single-instance guard.
- Proactive: the scheduler no longer blocks on turns, background-thread permissions reach the UI, deleted threads detach their tasks.
- Agent: verify self-review, auto thread titles, automatic durable-memory extraction, OpenRouter capability metadata in routing.
- UI: permission queue, background-thread status, stick-to-bottom chat, IME-safe Enter, drag-and-drop and clipboard attachments, Ctrl+K palette, two-step delete.
## What's new in 2.3

- Call view: camera preview, live captions, spoken replies, push-to-talk voice notes, and voice picker.
- Full-body tracking (face, hands, pose) with MediaPipe running locally from bundled WASM and models; reactive overlays are sandboxed HTML documents fed landmark frames via postMessage.
- Browser recovers from dead connections and supports a headed takeover mode; terminal tool with approval; Computer status panel with browser thumbnail and pause/resume.
- Video attachments become extracted frames; audio files and mic recordings are sent as input_audio; composer model selector no longer overflows.
- ruNNtime integration: drop Software Mansion's runtime bundle into `public/runntime/` to enable Live Captions and alternate TTS; without it the app uses Windows speech synthesis and model-based transcription.
## What's new in 2.0

- Model-decided planning (`make_plan` tool or `/plan`), conversation-aware planner, and goal anchoring after tool rounds.
- Reasoning control (off / default / low / medium / max) per conversation.
- Per-thread project workspace under the app data dir with git checkpoints before each turn.
- Built-in headless browser tools: open, click, type, extract, screenshot, download.
- Sub-agents (`spawn_subagent`), verify loop (`agent.verify_command`), and context compaction with per-model context windows.
- MCP Windows command resolution, clear errors, and hot connect/disconnect without restarting.
- Durable attachments in the thread, pinned memories, artifacts tab, `/` commands, tokens-per-second, and update checks that read the installer folder.
## What's new in 1.2

- The repository moved to `github.com/M3MzEXE/sabaguy`; update checks and the landing page
  download link follow it.
- Sabaguy is now licensed under the **GNU AGPL v3** (see `LICENSE`).
- The public landing page is a single `index.html` at the repo root; the desktop app builds
  from `app.html`.

## What's new in 1.1

- **Files & git tools**: `fs_list`, `fs_read`, `fs_write`, `fs_edit`, `git_status`, `git_diff`,
  `git_log`, `git_commit`, plus a Files page with an editor and git panel.
- **Proactive agent**: scheduled tasks (once / daily / weekly / interval) that notify and can run
  turns on their own, with an hourly budget. Manage them on the Tasks page or ask the agent.
- **Always-on profile**: name, birthdate, reminders and preferences injected into every turn.
- **Rich chat**: message actions (edit & resend, copy, regenerate, emoji reactions), inline tool
  cards, artifacts panel, and model-emitted UI blocks (calendar, email, question, quiz, timer,
  card, chart, graphic).
- **Model switcher**: choose the exact model per conversation in the composer.
- **Built-in web search**: works with no external server (SearXNG/Brave/Tavily still supported).
- **Smarter planning**: the planning pass now runs only when a request looks multi-step.
- **Time awareness**: local date, time and timezone are appended to every user message.
- **Desktop niceties**: tray icon, minimize-to-tray, start with Windows (window or tray), in-app
  updates from GitHub, onboarding and a what's-new screen.

---

## Feature overview

| Area | What it does |
| --- | --- |
| Harness | Event bus, tool registry, planner, orchestrator loop with tool-calling, cancellation |
| Model routing | BYOK via OpenRouter + LM Studio, per-category chains, automatic fallback |
| Memory | SQLite conversations + long-term memory with lexical recall + always-on profile |
| Web | Built-in search, SearXNG/Brave/Tavily, scrape/extract (text, markdown, links, tables, meta) |
| Files & git | Sandboxed file browse/read/write/edit and git status/diff/log/commit |
| Proactivity | Scheduler for timed, daily, weekly and interval tasks that can run the agent |
| MCP | Host that connects stdio/HTTP MCP servers; also exposes its own tools as an MCP server |
| Skills | TOML-defined, parameterized, composable prompt/script capabilities |
| Computer use | Screenshot capture + mouse/keyboard control gated by a permission policy |
| Vision | Image attachments; auto-describe with a vision model for text-only models |
| Desktop | Tray icon, minimize to tray, start on boot (window or tray), in-app updates |

### Scope notes

- **Browser automation** is provided through the MCP integration: connect a Playwright or
  browser MCP server and its tools become available to the agent (`mcp__<server>__<tool>`). This
  keeps browser drivers out of the Rust process.
- **Gaming** is built from the computer-use primitives (screenshot → vision model → input) and
  shipped as the `play-a-game` skill rather than a separate module.
- **Script skills** run a user-supplied command (documented, allow-listed by you) and are launched
  from the Skills panel; the model cannot execute them on its own.
- **Search**: a true embedded SearXNG is not possible in a pure-Rust process (SearXNG is a Python
  service, and this project keeps no Python daemons). The `builtin` provider queries DuckDuckGo's
  HTML endpoint from Rust instead; point `searxng_url` at your own instance if you prefer.


---

## Project layout

The application is organized as a Tauri 2 project: the Rust agent runtime and harness live under
`src-tauri/src`, and the React front end under `src`. See the architecture section above for the
module map, and `sabaguy.toml.example` plus `mcp.servers.example.json` for configuration templates.

## Architecture

```
src-tauri/src/
  lib.rs            AppState + Tauri wiring
  config.rs         AppConfig (TOML), model categories, defaults
  events.rs         EventBus -> frontend `harness://event`
  store.rs          SQLite: conversations, messages, memories, kv (+ tests)
  commands.rs       Tauri IPC commands; config patching; bootstrap
  cli.rs            `--mcp-server` mode: Sabaguy's tools as an MCP server over stdio
  harness/
    registry.rs     Tool trait + ToolRegistry (dynamic tool set)
    planner.rs      LLM-backed task planner with graceful fallback
    orchestrator.rs Agent loop: plan -> complete -> execute tools -> repeat
  llm/
    mod.rs          OpenAI-compatible client (streaming SSE, tool calls) for OR + LM Studio
    router.rs       Category chains + fallback, model listing (+ tests)
  web/
    mod.rs          WebModule facade
    search.rs       SearXNG / Brave / Tavily providers
    scrape.rs       reqwest + scraper extraction to markdown (+ tests)
  mcp/
    client.rs       JSON-RPC over stdio or streamable HTTP
    host.rs         Server lifecycle + registers MCP tools into the registry
  skills.rs         Skill store: load/save/render/compose (+ tests)
  tools/
    mod.rs          Built-in tools: web_search, web_fetch, remember, recall, skills, computer
    computer.rs     Screenshot, enigo input, permission gate + abort
src/
  App.tsx           Shell: sidebar, main view, right panel, keyboard shortcuts
  api.ts            Typed IPC wrappers + event listener
  styles.css        The Sharp Wabi-Sabi design system
  components/       ChatView, RightPanel, WebView, SkillsView, ToolsView, MemoryView, SettingsView
  hooks/            Event subscription, async loader, debounce
```

The **event bus** is the spine: modules emit `token`, `run_state`, `step`, `tool`, `permission`
and `error` events that the UI consumes to render streaming output, plan steps, tool activity and
safety prompts.


---

## Build & run

### Prerequisites

- **Rust** (stable) with the MSVC toolchain: https://rustup.rs
- **Node.js 18+** and npm
- **Microsoft C++ Build Tools** and **WebView2** (present on Windows 10/11 by default)
- Optional: **LM Studio** for fully local models, a **SearXNG** instance for search

### Develop

```powershell
cd sabaguy
npm install
npm run tauri dev
```

### Build a release binary

```powershell
npm run tauri build
```

This produces the app plus Windows installers:

- `src-tauri/target/release/sabaguy.exe`
- `src-tauri/target/release/bundle/nsis/Sabaguy_2.5.2_x64-setup.exe` (recommended installer)
- `src-tauri/target/release/bundle/msi/Sabaguy_2.5.2_x64_en-US.msi`

The Settings screen is grouped into tabs (Models, Routing, Web, Agent, Computer, MCP, Paths)
so every option is at most two clicks away.

> No Rust/Node toolchain is required at *authoring* time, but it is required to compile. The
> bundled icons are placeholders; replace `src-tauri/icons/*` with real artwork (or run
> `npm run tauri icon path\to\logo.png`).

### First run

1. Launch the app. A config file and SQLite database are created in `%APPDATA%\sabaguy\`.
2. Open **Settings → Providers**, paste your OpenRouter key (or set the LM Studio URL), save.
3. Open **Settings → Model routing**, add at least one model to the `chat` chain.
4. Return to **Chat** and send a message.

---

## Configuration

All settings live in `%APPDATA%\sabaguy\sabaguy.toml` (edited by the Settings UI or by hand).
Secret fields are write-only from the UI: the app shows whether a key is set, never its value.

```toml
[providers.openrouter]
api_key = ""
base_url = "https://openrouter.ai/api/v1"
referer = "https://sabaguy.app"
title = "Sabaguy"

[providers.lmstudio]
base_url = "http://localhost:1234/v1"
api_key = "lm-studio"

[routing]
chat = ["openai/gpt-4o-mini", "anthropic/claude-3.5-sonnet"]
coding = ["anthropic/claude-3.5-sonnet"]
vision = ["openai/gpt-4o-mini"]
fast = ["openai/gpt-4o-mini"]
agentic = ["anthropic/claude-3.5-sonnet"]
describe_images = true
```

### Module config reference

**providers.openrouter**
- `api_key` (string) — your OpenRouter key. Required for OpenRouter routing.
- `base_url` (string) — OpenAI-compatible endpoint. Default `https://openrouter.ai/api/v1`.
- `referer`, `title` (string) — sent as `HTTP-Referer` / `X-Title` attribution headers.

**providers.lmstudio**
- `base_url` (string) — LM Studio's OpenAI-compatible server. Default `http://localhost:1234/v1`.
- `api_key` (string) — LM Studio ignores it, but the client sends it. Default `lm-studio`.

The Settings → Models tab also exposes LM Studio's **native API** (`GET /api/v0/models`)
showing each model's load state, type (llm / vlm / embeddings), quantization and context
length. Load, unload and download actions run through LM Studio's documented `lms` CLI
(`lms load <model>`, `lms unload <model>`, `lms get <model> --yes`); install LM Studio once
so the CLI is available on PATH. Vision-capable (VLM) models are flagged in the routing editor.

**routing** (each is an ordered fallback list)
- `chat`, `coding`, `vision`, `fast`, `agentic` (string[]) — model IDs. A model entry is
  `model` (OpenRouter) or `provider:model`, e.g. `lmstudio:qwen2.5-7b-instruct`. The first model is
  tried first; on failure or rate-limit the next is tried. A category with an empty list falls back
  to the `chat` chain.
- `describe_images` (bool) — when true and the `vision` chain has a model, images attached to a turn
  are described by the vision model before being passed to a text-only main model.

**web**
- `search_provider` (`builtin` | `searxng` | `brave` | `tavily`) — which search backend to use.
  `builtin` needs no setup.
- `searxng_url` (string) — base URL of a SearXNG instance with the JSON format enabled.
- `brave_api_key`, `tavily_api_key` (string) — keys for those providers.
- `scrape_api_key`, `scrape_api_base` (string) — optional API-backed scraper (e.g. Jina `https://r.jina.ai`).
- `user_agent` (string) — HTTP user agent for scraping.
- `max_bytes` (int) — maximum response body read per page (default 2,000,000).

**agent**
- `max_steps` (int) — maximum model/tool iterations per turn.
- `max_tokens` (int) — completion token cap.
- `temperature` (float) — sampling temperature.
- `planning` (`auto` | `always` | `never`) — when to run the planning pass. `auto` plans only
  when the request looks multi-step and tools exist.
- `system_prompt` (string) — overrides the default agent persona when non-empty.
- `memory_recall_limit` (int) — how many memories are injected per turn.
- `history_limit` (int) — how many recent messages are sent as context.

**files**
- `allowed_roots` (string[]) — directories file and git tools may touch. Empty means no
  restriction; set roots to sandbox the agent.

**proactive**
- `enabled` (bool) — run the scheduler.
- `tick_seconds` (int) — how often due tasks are checked.
- `auto_run` (bool) — run a model turn for due tasks instead of only notifying.
- `max_runs_per_hour` (int) — budget for autonomous turns.

**startup**
- `autostart` (bool) — start with Windows (written to the user Run registry key).
- `mode` (`window` | `tray`) — what the boot launch shows.

**computer**
- `permission` (`ask` | `allowlist` | `deny`) — policy for physical input.
- `allowlist` (string[]) — action kinds auto-approved under `allowlist` (e.g. `screenshot`, `click`).
- `screenshot_dir` (string) — where screenshots are saved; blank means don't persist to disk.
- `confirm_timeout_secs` (int) — how long a pending approval waits.

**mcp.servers** (array of tables)
- `name` (string), `transport` (`stdio` | `http`), `command`, `args`, `env`, `url`, `enabled`.

See `sabaguy.toml.example` and `mcp.servers.example.json`.

---

## MCP

Sabaguy is both an MCP **host** and an MCP **server**.

- **Host:** add servers under `[[mcp.servers]]` (or import `mcp.servers.example.json`). Enabled
  servers connect at startup; their tools appear to the model as `mcp__<server>__<tool>`. You can
  connect/disconnect from **Tools**.
- **Server:** run `sabaguy.exe --mcp-server` to expose Sabaguy's own tools (web fetch/search,
  memory, skills) over stdio to external MCP clients. Point any MCP client at that command.

Example `[[mcp.servers]]`:

```toml
[[mcp.servers]]
name = "filesystem"
transport = "stdio"
command = "npx"
args = ["-y", "@modelcontextprotocol/server-filesystem", "C:\\Users\\you\\Documents"]
enabled = true
```

---

## Skills

Skills are TOML files in `%APPDATA%\sabaguy\skills\` (bundled examples live in `skills/`; copy them
in, or drop files there and hit **Reload** on the Skills page).

```toml
name = "summarize-url"
description = "Fetch a URL and summarize it."
category = "web"
kind = "prompt"            # prompt | script
params = [
  { name = "url", description = "Page", required = true },
  { name = "style", required = false, default = "concise" },
]
calls = ["other-skill"]     # composition hint
body = """
Fetch {{url}} and summarize it in {{style}} bullets.
"""
```

- `{{param}}` placeholders are substituted from provided values or defaults; missing required
  params raise an error.
- `kind = "script"` skills carry `command` + `args` and are launched from the Skills panel (the
  model is not allowed to execute them).
- `calls` documents composition: a skill can reference others, and the model may invoke them in
  sequence within one task.

Shipped examples: `summarize-url`, `find-and-download`, `draft-email`, `research-topic`,
`play-a-game`.

---

## Computer use & gaming

- `computer_screenshot` captures the screen and returns a PNG data URL (usable by vision models).
- `computer_input` performs `click`, `move`, `type`, `key`, `hotkey`, `scroll`. Every action is
  gated by the **permission policy**: `ask` shows an approval dialog with a preview of exactly what
  will happen; `allowlist` auto-approves only listed kinds; `deny` blocks all. The **Abort** button
  in the right panel cancels pending actions.
- Gaming uses the same primitives: the agent screenshots the game, a vision model interprets the
  state, and the policy model sends input. See the `play-a-game` skill.

---

## Rich UI blocks

Assistant messages can embed fenced blocks tagged `ui:<type>` with JSON. The chat renders them
as interactive widgets: `card`, `calendar`, `email`, `question`, `quiz`, `timer`, `chart` and
`graphic` (SVG). Long code blocks (8+ lines) also become artifacts with previews for HTML, SVG
and Markdown.

## Updates, tray and startup

- The app checks `github.com/M3MzEXE/sabaguy` releases (Settings → About) and can download
  and launch the installer. Installing keeps your data directory and config intact.
- Closing the window hides Sabaguy in the system tray; quit from the tray menu.
- "Start with Windows" writes a per-user Run entry. In tray mode the entry passes `--tray` so the
  window stays hidden at boot.

## Upgrading from 1.0

Just install the 1.1 setup. The database is migrated in place (new columns and tables are added
automatically), and the 1.0 config loads with defaults for every new option. A backup copy of the
data directory is written before major changes by the installer's normal upgrade flow, and you
can always copy `%APPDATA%\sabaguy` yourself.

## Keyboard shortcuts

`Ctrl+N` new conversation · `Ctrl+\` toggle right panel · `Ctrl+1..8` jump between Chat, Tasks,
Files, Skills, Web, Tools, Memory and Settings · `Enter` send · `Shift+Enter` newline.

---

## Tests

```powershell
cd src-tauri
cargo test
```

Unit tests cover the SQLite store and migrations, router fallback chains, HTML extraction, skill
templating, MCP SSE parsing, JSON planning extraction, planning heuristics, schedule computation,
profile merging, version comparison, config secret patching, 1.0 config compatibility and message
shaping.

---

## Security notes

- Keys are stored only in your local `sabaguy.toml`. Never hardcoded, never logged, never sent to
  the UI.
- The WebView can only call the Tauri commands listed in `lib.rs`; there is no filesystem or shell
  permission in the default capability.
- Computer input is off by default (`ask`) and always reversible via Abort.
- MCP servers run as local processes you configure; treat their commands as you would any tool you
  install.

## License

Sabaguy is free software licensed under the **GNU Affero General Public License v3.0**
(AGPL-3.0). See [`LICENSE`](LICENSE) for the full text. If you run a modified version as a network
service, the AGPL requires you to offer its source to the users of that service.
