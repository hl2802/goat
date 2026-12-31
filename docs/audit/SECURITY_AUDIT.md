# GOAT Suite — Security Audit (`SECURITY_AUDIT.md`)

**Scope:** Workspace crates `goat-shapes`, `goat-core`, `goat-motion`, `goat-compose`, `goat-platform`, `goat` (shell), and `goat-island`.
**Audit Basis:** Source inspection and unit/integration verification (`1,757 passed` workspace + `1,376 passed` `--features store`, 0 Clippy warnings). Live interactive/VM exploit testing remains **`BLOCKED`**.

---

## 1. Threat Model & Non-Negotiable OS Boundaries

GOAT is an unprivileged per-user Windows desktop shell and overlay (`SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32)` applied at process startup in `crates/shell/src/main.rs`).

**Hard architectural boundaries:**
- Never replaces `explorer.exe` as the system shell (`Winlogon\Shell`), injects DLLs, hooks external process memory, bypasses UIPI / Secure Desktop, installs kernel drivers, or requests global UAC elevation.
- Defaults to **Coexist Mode** (`General::replace_taskbar = false`, `General::alt_tab = false`, `Ai::default()` all `false`).
- Fails open on desktop/keyboard integration; fails closed on private data persistence, process termination, and updater binary execution.

---

## 2. Attack Surface & Control Matrix (`S07–S20` & `WP01–WP09`)

### 2.1 Clipboard Privacy, Bounds & Legacy Purge (`WP02`)

| Threat / Defect Class | Mitigation & Verified Symbols | Location |
| --- | --- | --- |
| **Unbounded `GlobalSize` allocation / OOM DoS** | `copy_bounded(g: HGLOBAL, max_bytes)` queries `GlobalSize(g)` and rejects `size == 0 || size > max_bytes` **before** `GlobalLock` or `Vec` allocation (`MAX_META_BYTES = 16`, `MAX_TEXT_BYTES = 2 MiB`, `MAX_IMAGE_BYTES = 32 MiB`, `MOST_FILES = 2_000`, `MAX_PNG_DIM = 8192`). Island `bytes_of` enforces the same caps. | `crates/platform/src/clipboard.rs`, `island/src/clipboard/watch.rs` |
| **Unbounded PNG / DIB image decode** | `decode_bounded(b, MAX_PNG_DIM)` and `valid_dimensions` enforce max width/height and `w * h * 4 <= MAX_IMAGE_BYTES` before pixel buffer allocation; DIB header checks checked arithmetic (`checked_add`, `checked_mul`). | `crates/platform/src/image.rs`, `crates/platform/src/clipboard.rs` |
| **`HGLOBAL` memory leak on clipboard errors** | RAII `GlobalGuard` in `put_with` (Shell) and `set_with` (Island) calls `GlobalFree` if `GlobalLock` returns null or `SetClipboardData` fails, disarming only after OS ownership transfer succeeds. | `crates/platform/src/clipboard.rs`, `island/src/clipboard/watch.rs` |
| **Password-manager / cloud-restricted data leakage** | `read_open` evaluates `ExcludeClipboardContentFromMonitorProcessing`, `Clipboard Viewer Ignore`, `GoatInternal`, `CanIncludeInClipboardHistory == 0`, and `CanUploadToCloudClipboard == 0` (`should_capture_meta`, `capture_decision`) **before** decoding payloads, and checks `owner_program` against `skip_apps` before image reads. Re-writes stamp `GoatInternal` + all 3 `private_markers()`. | `crates/platform/src/clipboard.rs`, `island/src/clipboard/watch.rs` |
| **Shell vs. Island pause/disable desync & stale flight** | Shared `Arc<ClipboardSync>` (`crates/core/src/stash.rs`) and `ClipboardPolicySync` (`island/src/clipboard/watch.rs`) coordinate `enabled`, `paused`, `capture_private = false`, and monotonic `revision`. `jobs::capture_if_active` and `App::copied` drop captures if `revision` changed mid-flight; `WM_APP_CLIP_SYNC` immediately halts Island `TIMER_CLIP`. | `crates/core/src/stash.rs`, `crates/shell/src/jobs.rs`, `crates/shell/src/app.rs`, `island/src/lib.rs` |
| **Unencrypted legacy private items on disk** | `scan_legacy_private` / `purge_legacy_private` inspect raw `history.json` & `plain_name`-verified `images/*.png` without logging contents/paths; `audit_legacy_stash` purges unpinned `StashKind::Code` and uncontained `StashKind::Image` paths; `island/src/clipboard/secret.rs` seals private text/files. | `island/src/clipboard/store.rs`, `island/src/clipboard/secret.rs`, `crates/core/src/stash.rs` |

### 2.2 Lifecycle, PID Reuse & Desktop Takeover Safety (`WP01`)

| Threat / Defect Class | Mitigation & Verified Symbols | Location |
| --- | --- | --- |
| **PID reuse race in `--guard` / `--watch` / `--handover`** | `ProcessIdentity { pid, create_time, session_id }` and `open_verified(id, access)` verify `GetProcessTimes` creation time and `ProcessIdToSessionId` **while holding the process handle open**. `guard::parse_guard_target` and `update::parse_handover_identity` encode `<pid>:<create_time>:<session_id>` and reject `pid == 0` or `create_time == 0`. | `crates/platform/src/util.rs`, `crates/shell/src/guard.rs`, `crates/shell/src/win.rs`, `crates/shell/src/update.rs` |
| **Stuck hidden Windows taskbar on crash or Explorer restart** | Atomic versioned `TaskbarJournal` (`taskbar-journal.json`, `Staged` -> `Active` -> `Restoring`) snapshots `original_appbar_state` before hiding; aborts takeover if atomic write fails. `restore()` restores only when session/owner checks pass and deletes the journal only after Explorer bars verify visible. `RehideLimiter` caps Explorer re-hides at `REHIDE_MAX_ATTEMPTS = 5` per `10_000 ms`, releasing takeover back to coexist on loop. | `crates/core/src/store.rs`, `crates/platform/src/taskbar.rs` |
| **Persistent crash-loop locking out desktop** | `CrashTracker` (`crash-state.json`) tracks abnormal exits within `CRASH_WINDOW_SECS = 120`. At `CRASH_LIMIT = 3`, sets `persistent_safe_mode = true`, forcing `safe_mode` (no takeover, hotkeys, guard restart, or clipboard capture). `--quit`, `--reset-settings --yes`, or `"Exit safe mode"` clears both `persistent_safe_mode` and `recent_crashes`. | `crates/core/src/store.rs`, `crates/shell/src/main.rs`, `crates/shell/src/guard.rs` |

### 2.3 Process Actions & Polite Window Close (`S07`, `S08`)

- **Shared Process Action Policy (`S07`):**
  - `ProcessActionPolicy::evaluate` (`crates/platform/src/wins.rs`, mirrored in `island/src/taskmgr/endtask.rs`) denies:
    - System PIDs (`0`, `4`), missing/zero `create_time` (`IdentityMismatch`)
    - Desktop shell process (`is_shell(pid)`)
    - Critical system executables (`CRITICAL_SYSTEM_EXES`: `csrss.exe`, `wininit.exe`, `winlogon.exe`, `services.exe`, `lsass.exe`, `smss.exe`, `dwm.exe`, `explorer.exe`)
    - Elevated targets (`target_elevated && !self_elevated`)
  - `wins::end_verified(ProcessIdentity)` re-verifies identity via `open_verified(..., PROCESS_TERMINATE)` immediately before `TerminateProcess`.
- **Polite `CloseWindow` (`S08`):**
  - `wins::close(h)` enforces `ProcessActionPolicy` on the window's owner PID (including `ApplicationFrameWindow` inner `CoreWindow` PID) before posting `WM_SYSCOMMAND(SC_CLOSE)` / `WM_CLOSE`.
  - `acts.rs` (`Act::CloseApp`, `Act::CloseWindow`) records windows in `st.pending_close` and relies on WinEvent / `IsWindow` reconciliation rather than optimistically removing windows or silently escalating to `TerminateProcess`.

### 2.4 AI Opt-In Privacy Gate (`S09`)

- `crates/core/src/config.rs::Ai::default()` sets `t3: false, claude: false, codex: false`, and `Alerts::default().agents = Agents::Off`. Existing explicit user `[ai]` settings in `config.toml` remain respected on load.
- `crates/shell/src/jobs.rs::collect_limits_with` and `app.rs` (`Tick::Agents`) check opt-in flags before calling `t3_files()`, `claude_app_file()`, `codex_home()`, or `os::agents::read()` — **zero** disk, cache, clipboard, or window reads occur when disabled (`limits_never_touches_disabled_ai_sources`).
- `crates/shell/src/views/settings.rs` (`Page::Ai`, `Page::Privacy`) always allows opting providers on/off and displays `"Nothing is read"` while disabled.

### 2.5 Network Bounds, Lock Hygiene & Input Validation (`S10`, `S20`)

- **No lock held across I/O (`S10`):**
  - `crates/shell/src/jobs.rs::fetched_with` clones cached data and drops the `KEPT` `MutexGuard` before invoking `os::web::get(url)`.
  - `crates/platform/src/web.rs`: WinHTTP enforces HTTPS-only (`is_https_url`, `WINHTTP_FLAG_SECURE`), blocks HTTPS→HTTP redirects (`WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP`), sets `5s`/`10s` step timeouts and `30s`/`90s` total deadlines, and caps reads (`MAX_JSON = 4 MiB`, `MAX_BYTES = 40 MiB`).
  - `island/src/net.rs`: WinRT `HttpClient` disables cookies (`NoCookies`), caching (`NoCache`), and UI prompts (`SetAllowUI(false)`), verifies `https` scheme before and after response (`final_uri`), cancels async operations on bounded `CONNECT_TIMEOUT = 15s`, `STREAM_TIMEOUT = 10s`, `TOTAL_TIMEOUT = 30s`, and caps reads at `MAX_JSON = 4 MiB` / `MAX_BYTES = 40 MiB`.
- **Untrusted Input, Path Containment & Store Registry Safety (`S20`):**
  - Path traversal (`..`), UNC prefixes (`\\`), and uncontained image paths are rejected by `is_contained_image_path` (`crates/core/src/stash.rs`), `plain_name` (`island/src/clipboard/store.rs`), and `valid_asset_name` / `valid_plain_exe_name` (`crates/core/src/release.rs`).
  - `WorkspaceProfile::validate` and `valid_profile_app_id` (`crates/core/src/store.rs`) reject shell metacharacters (`| & ; > < \` $ ...`), URLs, traversal, and script extensions (`.bat`, `.cmd`, `.ps1`, `.vbs`, `.js`, `.hta`, `.py`, etc.), allowing only clean AUMIDs or `.exe` paths.
  - Store-mode registry switches (`island/src/controls/registry.rs`) execute `System32\reg.exe` (`by_reg_exe`) with `CREATE_NO_WINDOW` and propagate errors rather than writing silently to virtualized Store hives.

### 2.6 Windows Controls Capability Accuracy (`S11`)

- `CapabilityMatrix` (`crates/core/src/support.rs` and `island/src/support.rs`) maps all 14 `ControlKind` tiles (`Wifi`, `Bluetooth`, `Brightness`, `Volume`, `Mic`, `EnergySaver`, `NightLight`, `Nearby`, `Hotspot`, `Airplane`, `LiveCaptions`, `Cast`, `Project`, `Accessibility`) to `Supported | Limited | FallbackSettings(ms_settings_uri) | Unavailable`, plus `LOCATION_SETTINGS_URI = "ms-settings:privacy-location"`.
- `island/src/controls/service.rs` and `crates/shell/src/views/quick.rs` never mark a tile `On` when an OS API/WNF/registry call fails, routing unsupported or Store-restricted tiles to their documented `ms-settings:` URI (`acts::tests::settings_uri_allowlist_accepts_documented_pages_and_rejects_unsafe_uris`).

### 2.7 Redacted Logging & Protected Window Affinity (`S16`)

- **Redacted Diagnostics (`S16`):** `main.rs::diagnostics_report` / `state.rs::format_diagnostics_report` emit only version, arch, Windows build, runtime mode, performance profile, D3D11 generation/recovery counts, hook health, conflict/refusal counts, working set/handle counts, and capability summary — never usernames, directory paths, clipboard items, window titles, notes, URLs, or secrets (`diagnostics_report_is_redacted_and_includes_version`). `island/src/log.rs` writes only to `OutputDebugStringW` (never persisted to disk).
- **Protected Window Capture Exclusion:** `wins::protected(h)` (`crates/platform/src/wins.rs`) and `thumbs::is_capturable(h)` (`crates/compose/src/thumbs.rs`) reject invalid, cloaked (`DWMWA_CLOAKED`), and display-affinity-protected (`GetWindowDisplayAffinity != WDA_NONE`, including `WDA_EXCLUDEFROMCAPTURE` / `WDA_MONITOR`) windows so DRM or protected content is never registered as DWM thumbnails or minimized by Show Desktop (`protected_windows_are_never_captured_and_thumbs_respect_budget`).

### 2.8 Updater Fail-Closed Posture (`WP09`)

- `AUTO_INSTALL_ENABLED = false`, `PRODUCTION_UPDATE_KEY = None`, and `FEED = None` keep binary download and `--handover` replacement disabled until signed release infrastructure is provisioned (see [`docs/release/UPDATE_PROTOCOL.md`](../release/UPDATE_PROTOCOL.md)).

---

## 3. Residual Risks & `BLOCKED` Security Verifications

| Risk / Gap | Status & Preconditions |
| --- | --- |
| **Unsigned local & CI candidate binaries** | Local `out/goat.exe` / `out/.staging/*.exe` are `UNSIGNED_DEV_CANDIDATE`. Production Authenticode signing via SignPath Foundation and `PRODUCTION_UPDATE_KEY` manifest signing are **`BLOCKED`** pending SignPath eligibility approval and owner key custody setup (`docs/release/SIGNING_SETUP.md`). |
| **`cargo audit` local run** | Advisory scanning is configured in `.github/workflows/security.yml`; `cargo-audit` was not verified installed locally (`BLOCKED` until CI run or local install). |
| **Live Windows VM adversarial checks** | Live taskbar crash/kill recovery, UIPI/elevated-target interactive denial, Secure Desktop corner suppression, D3D11 TDR recovery, and live `--uninstall` cleanup remain **`BLOCKED`** awaiting an isolated Windows 11 VM run. |
| **User-exported backups & legacy files** | Exported Island/Shell backup JSONs (`island/src/backup.rs`) remain readable by anyone possessing the exported file (`ABOUT` disclosure); legacy unsealed clipboard items from older builds require explicit user confirmation in `Page::Privacy` to purge (does not claim physical SSD sector wiping). |
