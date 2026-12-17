# Architecture

Living notes on cross-cutting structure. Per-feature detail belongs near the
code; this file records decisions that span modules.

## `src-tauri/src/db/` — SQLite layer

All persistence lives in Rust. The TypeScript side talks to it only through
Tauri commands; there is no direct SQL on the renderer.

### Layout

```
src-tauri/src/db/
├── mod.rs           Db struct, DbError, public exports
├── migrations.rs    run_migrations() + MIGRATIONS slice + legacy bridge
├── schema.rs        serde IPC types (camelCase on the wire)
├── queries.rs       pure-sync fn(&Connection) -> Result<T, DbError>; all SQL
├── commands.rs      #[tauri::command] async wrappers
└── migrations/      .sql files included via include_str!
```

- `queries.rs` is the only place SQL strings appear. Sync, no Tauri/async
  dependency in its signatures — directly testable against
  `Connection::open_in_memory()`.
- `commands.rs` is a thin async shim — no SQL.
- `schema.rs` is the shared IPC contract; the TS `src/lib/database/index.ts`
  mirrors the same types.

### Concurrency

Single `Arc<Mutex<rusqlite::Connection>>` held in `tauri::State`. Each
`#[tauri::command]` is `async`, clones the `Arc`, and runs its query inside
`tokio::task::spawn_blocking(...).await`. Structured concurrency: every
blocking task is awaited at the call site, no detached work, no actor task,
no pool. Mutex poisoning panics (fail-fast).

### Migrations

Hand-rolled, tracked via `PRAGMA user_version`. The `MIGRATIONS` slice is a
sequence of `include_str!`'d SQL files; `run_migrations` applies any with
version greater than the current `user_version`.

A one-time **legacy bridge** detects the `_sqlx_migrations` table left by the
previous `tauri-plugin-sql` deployment: when present alongside
`user_version == 0`, it stamps `user_version = 2` and continues without
re-running the migrations (the schema is already in place). The
`_sqlx_migrations` table is left untouched for forensic value.

### Command surface

Commands are named after intent, not SQL CRUD. There is no
`save_conversation`, `update_conversation` or rename, and no write command for
chat: turns are recorded by the conversation session (below) through
`queries::append_turn`, which persists a user+assistant pair in one transaction
and creates the conversation (titled by its first user message) when the id is
null. The list/detail split is
enforced — `list_conversation_summaries` returns summaries (no message
bodies); `load_conversation` returns the full conversation on demand.

### Errors

`DbError` is a `thiserror` enum (`Sqlite`, `ConversationNotFound`,
`SystemPromptNotFound`, `InvalidInput`, `AttachedFilesJson`) with a manual
`serde::Serialize` impl that emits `self.to_string()`. Validation rejects the
whole batch — no silent row skipping.

### IDs and timestamps

Generated in Rust. Conversation IDs are uuid v4. Message timestamps are
`max(now_ms(), prev_max_for_conv + 1)` computed atomically inside
`append_message` — replaces the previous TS-side `MESSAGE_ID_OFFSET`
ordering hack.

## `src-tauri/src/settings.rs` — settings store

Every setting Rust reads is owned by Rust; the renderer displays `Settings` and sends intents.

```
renderer ── set_setting({key, value}) ──► apply side effect ─► upsert row ─► store ─► emit "settings-changed"(Settings)
renderer ◄─ get_settings / "settings-changed" ──┘           readers: capture, calibration, push-to-talk, startup, CLI
```

- One `settings!` table generates `Settings` (camelCase on the wire), its defaults, `SettingChange`
  (`{key, value}`, one variant per field) and the load. Adding a field is one line there plus one arm in `apply`
  (exhaustive, so every field states its side effect). TS mirrors it in `src/types/settings.ts`.
- Storage: one row per field in the SQLite `settings` table (key = field name, JSON value). An absent row is the
  field's default; an unparsable one fails startup.- `set` holds the store mutex across apply, persist and emit, so writers serialize; a change is stored only if it
  applied (an unregistrable shortcut set or a refused autostart is rejected whole).
- Startup applies the stored values before any webview: shortcuts, autostart (synced to the setting every start),
  always-on-top, app icon. Shortcut and autostart failures depend on the environment, so they are logged, not
  fatal; the shortcut one is shown in the main bar (`shortcut_error`).
- The pre-Rust localStorage keys are read once by the main window (`src/lib/settings.ts`), sent through
  `import_settings` (stored without apply, then applied like at startup) and deleted.
- `system_prompt.saved_id` follows the `system_prompts` row: editing it updates the text, deleting it clears the id.
- Providers: `aiProviders` / `sttProviders` are `{saved, selected}`, written whole and checked by
  `Providers::validate` (curl parses, has its `{{TEXT}}` / `{{AUDIO}}` slot, unique ids, saved selection).
  Variables are per provider; secrets stay in the keychain. TS presets only autofill the form, whose method, URL and
  variable names come from `provider_template(curl)`. `supportsImages` is derived in the renderer (selected
  provider's `{{IMAGE}}` slot, or the `pluelySelectedModel` modality).
- Stays in localStorage (only the UI reads it): cursor type, auto-scroll, theme, quick actions.

## `src-tauri/src/conversation.rs` — the conversation session

One current conversation, held by Rust; typed chat (overlay and dashboard) and the capture both feed it.

```
stream_chat ─┐ ask() -> history          Session { epoch, current: Option<Conversation>, carry }
capture Ask ─┘ ...answer... record() ──► append_turn ─► reload current ─► emit "conversation-changed"
new_conversation / open_conversation(id) / delete_conversation(_all) of the current ─► switch: epoch+1, carry cleared
```

- `ask` snapshots the history and where the turn was asked (`Asked {epoch, id}`). `record` persists the answered
  turn there: same epoch, into `current` (created on its first turn); after a switch, into the conversation it was
  asked in, leaving `current` alone. So nothing answered is dropped or lands in the next conversation.
- The renderer sends no history and persists nothing: it reads `current_conversation`, renders
  `conversation-changed` (the whole `Option<Conversation>`, emitted under the session lock so in state order) and
  keeps only the in-flight bubble. A turn is recorded before `stream_chat` sends `Done`.
- The dashboard chat opens its conversation before asking, so it becomes the overlay's too; "Open in Overlay" is
  `open_conversation`. A capture start continues the current conversation; "New conversation" switches.
- `carry` (the capture's SKIPped text) is mirrored from `Asked`/`Skipped` turn events and seeds `Turns` on each capture
  start, so renderer-driven restarts (VAD mode, calibration) keep it; "New conversation" restarts a live capture.
- Lock order: db connection, then session.

## `src-tauri/src/llm/` — LLM streaming + provider secrets

All LLM HTTP traffic and all API-key storage live in Rust. The TypeScript
side talks to it through one streaming command and a small set of secret
helpers; the renderer never sees a secret value after it's been set.

### Layout

```
src-tauri/src/llm/
├── mod.rs           LlmState (reqwest::Client + cancel registry); LlmError
├── commands.rs      #[tauri::command] surface
├── secrets.rs       keyring-rs wrappers + `Secrets` write-through cache
├── provider.rs      Provider/Providers + `resolve`, curl parsing, variable substitution, message builder
├── stream.rs        SSE chunking and `responseContentPath` extraction
├── stt.rs           `stt::transcribe`: Pluely-hosted or custom curl template (-F / --data-binary / -d)
├── claude_account.rs `{{CLAUDE_ACCOUNT_TOKEN}}`: the device's current Claude login
└── pluely.rs        Pluely-hosted path: /api/response config, user activity
```

### Streaming engine

- **Transport**: `tauri::ipc::Channel<StreamEvent>` passed as a command
  argument. Per-request, no global event bus, no polling. The channel
  is dropped when `stream_chat` returns.
- **Concurrency**: structured. `stream_chat` registers a
  `oneshot::Sender` in `LlmState.cancels` keyed by request id, then
  `tokio::select!`s between `complete(..)` and the receiver; dropping the
  future is the cancellation. The `stream_*` paths only see an `on_delta`
  callback, so the capture task streams through the same `complete`. No
  detached `tokio::spawn` / `tauri::async_runtime::spawn`. The
  registration is an RAII guard owning the id until the stream exits
  (even after cancel), so a duplicate in-flight `request_id` is rejected
  with `DuplicateRequestId`. `cancel_chat(request_id)` fires the sender;
  it is an idempotent no-op for unknown or finished ids.
- **Termination**: the channel carries `Chunk`s then `Done`; failures
  are the command's `Err` (the renderer listens to the invoke rejection).
- **HTTP**: a single `reqwest::Client` lives in `LlmState`. SSE bodies
  are parsed via `bytes_stream()` + newline buffering; deltas are
  extracted with the provider's `response_content_path` JSON path.
- **System prompt**: `complete` builds it from the settings on every call (`prompt::system(settings, Asker)`):
  the base (chat: `systemPrompt`; capture: it or the capture's own context), then the response length,
  language and formatting rules, and for a capture the SKIP rule. The renderer sends none, so a settings
  change reaches the next answer of a live capture.
- **Provider**: every call resolves it from the settings (`provider::resolve`): Pluely-hosted when
  `pluelyApiEnabled`, else the selected saved provider of that kind. Nothing provider-shaped crosses IPC;
  a capture resolves per turn, so a change reaches its next answer. STT mirrors this: every caller goes
  through `stt::transcribe`; there is no STT command, the renderer never holds audio.

### Secret storage

`keyring-rs` v3 (Keychain on macOS, Credential Manager on Windows,
libsecret on Linux). One entry per (kind, provider) — built-in ids such as
`groq` exist in both kinds:

| Domain               | Service                             | Account   | Value                    |
|----------------------|-------------------------------------|-----------|--------------------------|
| AI provider secrets  | `pluely.provider.<provider_id>`     | `secrets` | JSON map `{name: value}` |
| STT provider secrets | `pluely.stt-provider.<provider_id>` | `secrets` | JSON map `{name: value}` |

`Secrets` (in `LlmState`) is a write-through cache, so the keychain is read
at most once per provider per run. The JS surface is
set / list-names / delete / delete-all, each scoped by `kind: "ai" | "stt"`;
secret values are never exposed to the renderer.

`{{CLAUDE_ACCOUNT_TOKEN}}` is not a secret of ours: it is read per request from
`~/.claude/accounts/current/.credentials.json` (ask_llm's account layout). An
expired one is refreshed only by running `claude -p` on that account, since the
CLI holds the login's lock and refresh tokens rotate.

## Local STT

`nix run` / `nix run .#dev` start `whisper-server` (whisper.cpp, Vulkan, on the
first discrete GPU) on `127.0.0.1:8178` for the app's lifetime; the
`whisper-local` STT provider is a plain curl template against it.

### Errors

`LlmError` is a `thiserror` enum (`Reqwest`, `Keychain`,
`MissingVariable`, `InvalidCurl`, `PluelyUnlicensed`, `PluelyConfig`,
`ProviderApi { status, body }`, `CurlParse`, `Json`, `PluelyStt`,
`SttResponse`, `DuplicateRequestId`, `Cancelled`, `ClaudeAccount`, `ToolsUnsupported`,
`ToolLoop`, `Protocol`) with
a manual `serde::Serialize` impl emitting `self.to_string()`. The
previous fire-and-forget `report_api_error` spawns are awaited inline.

## `src-tauri/src/speaker/` — capture lifecycle

- `AudioState.capture: tokio::sync::Mutex<Option<Capture>>` is the single
  lifecycle state; `Capture` is `{task, control, record}`. Live capture =
  unfinished task; a task that ends on its own reads as idle. No separate flag.
  `system_audio_control` goes through `AudioState::control`: `Config`/`Prompt`
  into the live task, `Record` to the continuous recorder (`Err` in VAD mode).
- A capture lives for the whole session in both modes. In continuous mode
  `Record` start/send/discard only drive the recorder inside it; each recording
  is one turn (`Flush`), and the limit auto-sends. Stop drops everything:
  the recording and any in-flight STT/LLM.
- The capture reads VAD config and devices from the settings store at start. The
  VAD config is a `watch` in `AudioState`; storing the `vad` setting reaches the
  live segmenters and `Turns`. `VadConfig::default` is the only source of
  defaults. The hop is the constant `vad::HOP_MS`, so a live change never
  touches the stream state.
- `start` while live is `Err("Capture already running")`; `stop` is idempotent
  and aborts *and awaits* the task, so the stream is dropped and the device
  released before it returns. No sleep-based sequencing.
- The capture task is the one sanctioned `tokio::spawn`: it outlives the
  command, but its handle is owned by `AudioState` and always joined.
- Calibration holds the slot while sampling, so a concurrent start waits.
- `vad.rs` is a pure segmenter (no Tauri, no clocks): samples + sample rate in,
  `VadEvent`s out. `VadConfig` durations are in ms and validated before use, so
  behaviour is identical across sample rates. The spec is `src-tauri/tests/it/vad.rs` plus
  the fixtures, regenerated with `nix develop -c src-tauri/tests/fixtures/vad/gen.sh`.
- `turn.rs` is the pure turn machine (sans-IO: segments, transcripts, replies
  and the audio clock in; asks and `TurnEvent`s out). It decides when a turn
  closes, joins its fragments chronologically and carries SKIPped text into the
  next ask. The spec is `src-tauri/tests/it/turn.rs`.
- The mic is captured through Pulse (`@DEFAULT_SOURCE@` or a named source),
  next to the monitor. A selected device is read only while something feeds it
  (a sink with a playback stream, or a loopback source whose upstream is fed),
  else the default: OBS's virtual mic falls back to the real devices while OBS
  is closed. Each stream re-checks every second and reopens on the new source. VAD mode requires it; there is no cpal. Continuous
  mode records system audio only.
- Push-to-talk (`speaker/push_to_talk.rs`) is the only other mic consumer
  and the renderer captures no audio. `record_push_to_talk` owns its own
  Pulse stream for the whole call (no spawn) and returns the transcript;
  `finish_push_to_talk` ends it. It is independent of the capture slot (a
  second Pulse stream would work), but the renderer ignores the shortcut
  while a capture runs: capture mode hides the completion row whose popover
  would show the answer.
- Both channels go through their own `Segmenter` in lockstep on one sample
  clock (the system sample count); interviewer events are fed first. A
  device that stops delivering for 2s while the other keeps going ends the
  capture with a `capture-error` naming it.
- `turn.rs` attributes speakers:
  - the interviewer's turn closes on `TURN_GAP_MS` silence, or when the user
    has mic speech after the echo tail (`BLEED_TAIL_MS` past the
    interviewer's last speech end);
  - user speech is never transcribed or asked;
  - interviewer segments shorter than `BACKCHANNEL_MS` are dropped while the
    user holds the floor;
  - echo is judged by timing against the system reference, not by AEC, so
    the user barging in mid-question still waits for `TURN_GAP_MS`.
- The attribution spec is the `src-tauri/tests/it/turn.rs` scenes, assembled from the
  `pauses` fixture (no extra WAVs).
- The capture task (`drive`) owns every STT and LLM future: one answer at a
  time, FIFO, never cancelled by a newer turn. Stopping the capture drops
  them all. Events reach the renderer over the `Channel<TurnEvent>` passed
  to each `start_system_audio_capture`.
- Each ask takes its history from the conversation session, and each answered turn is recorded there
  (`conversation.rs`); a failed save is an extra `Failed` turn event.

## Global shortcuts

- Config is the `shortcuts` setting: registered at startup and on every
  `set_setting`; a startup failure is shown in the main bar.
- `shortcuts::register` validates the whole config first (unknown action ids and
  unparsable keys reject it untouched), then each plugin registration owns its
  `Action` via `on_shortcut`. No lookup map, no re-parsing per press.
- Handlers run on the global-hotkey thread: errors are `tracing::error!`ed,
  never panicked (a panic there kills every shortcut for the session).
- Renderer listeners are mounted exactly once per webview, by
  `useGlobalShortcutListeners` in `useApp`. `useGlobalShortcuts` is only a
  stable callback registry.
- The move-window loop is a sanctioned `spawn`: its handle lives in
  `MoveWindowState` and is aborted on key release or re-registration.
- Linux: X11 key grabs (global-hotkey 0.7) plus a CLI trigger.
  `pluely --action <action_id>` is forwarded to the running instance by
  tauri-plugin-single-instance (D-Bus) and runs the same `run()`. This is the
  Wayland path: the GlobalShortcuts portal is missing on wlroots (sway) and
  Hyprland ignores its proposed triggers. Invalid argv exits 2 before startup;
  `move_window` needs key release, so it stays X11-only. Sway config (defaults
  from `src/config/shortcuts.ts`):

  ```
  bindsym ctrl+shift+d exec pluely --action toggle_dashboard
  bindsym ctrl+backslash exec pluely --action toggle_window
  bindsym ctrl+shift+i exec pluely --action focus_input
  bindsym ctrl+shift+m exec pluely --action system_audio
  bindsym ctrl+shift+a exec pluely --action audio_recording
  bindsym ctrl+shift+s exec pluely --action screenshot
  ```
- `pluely [--system-prompt <file>] [--screenshots <monitor>]` (`src-tauri/src/cli.rs`, flag/value
  pairs, each at most once). `--system-prompt` stores the file's text as the `systemPrompt` setting
  (no saved id), as picking it in the dashboard would. `--screenshots` turns screenshots on (see Screenshots). Both are
  forwarded the same way, so a running instance takes them too; an unknown monitor exits 2 naming the
  available ones.

## Screenshots

`src-tauri/src/screenshots.rs`. One current screenshot of one chosen monitor, held in memory only.

```
Off { monitor: Option<String> } ──take(monitor?)──► On { monitor, shot: Option<Shot> }
        ▲                                               │
        └──────────────── delete_screenshot ────────────┘
```

- "On" at startup comes from `--screenshots <monitor>` alone (`On`, no shot). Every change emits
  `screenshot-changed` with the whole state to every window; there are no secrets in it.
- Capture: Wayland (`WAYLAND_DISPLAY`) shoots with `grim -o <output>` and lists outputs by their
  `wl_output` (v4) names; elsewhere xcap. xcap on Wayland goes through the desktop portal, which is
  missing on bare wlroots and names outputs after XWayland. Shots are downscaled to a 1568px long edge.
- `complete` is the single chokepoint (typed chat and the capture task alike). While on, it requires
  an Anthropic Messages template (URL path `…/v1/messages`) with an `{{IMAGE}}` slot, else
  `ToolsUnsupported`; attaches the current shot to the user turn with a
  `[screenshot of <monitor>, taken Ns ago]` caption; and offers the `screenshot` tool. Off, nothing
  changes. History stays text-only.
- The tool loop (`provider::stream_custom`) rebuilds each reply (`stream::AnthropicReply`), runs every
  `tool_use` through `screenshots::take` (a capture failure is an `is_error` result, so the model sees
  it), appends the assistant turn and the `tool_result`s, and asks again: at most 5 tool rounds, then
  `ToolLoop`. Any protocol violation is `Protocol`, never skipped. Text of all rounds streams.
- A user-taken shot then asks `SCREENSHOT_PROMPT` (`useScreenshots`): during a capture through
  `system_audio_control {kind: "prompt"}` (the transcripts' turn queue), otherwise as a typed turn.
  The button, `--action screenshot` and the dashboard all go through that one `take`.

## Overlay input region

The main window is larger than what it paints (GTK floors it at 200px; it
grows to 600px for popovers). On Linux only the painted parts take input:
`useApp` sends the rects of `[data-input-region]` elements and Radix
popper wrappers to `set_input_region`, which sets the GTK input shape.
Anything else painted in the main window must carry `data-input-region`,
or clicks on it fall through to the app below.

## Logging

`src-tauri/src/logging.rs` owns every sink. One file, `~/.local/state/pluely/pluely.log` (Linux),
appended across runs; each primary instance starts with a `session start` banner (version, OS,
display env, audio devices). Over 16 MiB at startup it moves to `pluely.log.1`; `--action`
forwarders never rotate, since they run next to the live instance.

| Sink   | When                     | Default filter                   |
|--------|--------------------------|----------------------------------|
| file   | always (Linux)           | `info,pluely_lib=debug,js=debug` |
| stderr | stderr is a TTY, or not Linux | `info`                      |

`RUST_LOG` replaces both defaults; an invalid one panics. Off a TTY the log file is `dup2`'d onto
fd 2, so raw GLib/WebKit/GStreamer output (web processes inherit fd 2) and glibc abort messages
land in it too. The panic hook logs location, thread and a forced backtrace at `target: panic`.

- Spans sit at the chokepoints: `complete` (all LLM), `stt::transcribe` (all STT), the capture
  task (`start_system_audio_capture`, with `segment` / `answer{turn}` children), and the
  user-facing commands (`#[instrument(err)]`). Every invoke is a `debug` line.
- Errors are logged as `error = &e as &dyn Error`, so the fmt layer prints `error.sources`.
- Secrets: values are never fields. `resolve_vars` logs each variable's *source*
  (`keychain` / `user` / `missing`); request logs carry the template URL (still `{{VAR}}`);
  `LlmError::Reqwest` drops the substituted URL. Provider bodies are clipped to `BODY_CLIP`.
- The renderer logs through `jsLog(level, ...)` (`src/lib/log.ts`); `forwardConsole()` in
  `main.tsx` also forwards `console.error`/`warn`, `error` and `unhandledrejection` events.
  Events carry the webview label as `window`.
