# GOAT Suite — Feature Registry (`FEATURE_REGISTRY.md`)

This registry inventories every shipped/implemented surface, panel, extension (`EXT01–EXT18`), product integration (`F-01..F-13`), diagnostic/privacy capability, and CLI mode in this repository, mapped directly to verified source paths and test coverage.

---

## 1. Shell Surfaces (`crates/shell/`)

### 1.1 Bar Islands (`crates/core/src/config.rs::Island`, `crates/shell/src/views/bar.rs`)

| Island Variant | Config Name | Purpose | Source Paths | Status & Gating |
| --- | --- | --- | --- | --- |
| `Island::Status` | `status` | Clock, network, volume, battery, weather summary; opens `Quick::Main` | `crates/shell/src/views/bar.rs`, `views/quick.rs` | Enabled (`fixed()`). |
| `Island::Pill` | `pill` | Dynamic pill: media track, timer, calendar next event, screenshot drag (`Shot`), toast/T3 alert, login code (`Code`) | `crates/shell/src/views/bar.rs`, `state.rs`, `views/home.rs` | Enabled (`fixed()`). |
| `Island::Apps` | `apps` | Pinned & running Windows tasks, drag-reorder, overflow `Widget(Island::Apps)` | `crates/shell/src/views/bar.rs`, `crates/core/src/tasks.rs` | Enabled (`fixed()`). |
| `Island::Memory` | `memory` | RAM usage pill & top-memory popover (`Widget(Island::Memory)`) | `crates/shell/src/views/bar.rs`, `views/widgets.rs` | Configurable; uses shared `MetricsSnapshot`. |
| `Island::Cpu` | `cpu` | CPU % pill & 60-point sparkline + top-CPU popover | `crates/shell/src/views/bar.rs`, `views/widgets.rs` | Configurable; uses shared `MetricsSnapshot`. |
| `Island::Disk` | `disk` | Drive free space or activity % (`DiskShows::Free \| Activity`) & drive popover | `crates/shell/src/views/bar.rs`, `views/widgets.rs` | Configurable; uses shared `MetricsSnapshot`. |
| `Island::Network` | `network` | Live download/upload speed & 60-point traffic graph popover | `crates/shell/src/views/bar.rs`, `views/widgets.rs` | Configurable; uses shared `MetricsSnapshot`. |
| `Island::Ai` | `ai` | Opt-in AI usage rings/numbers/names (`T3 Code`, `Claude`, `Codex`, custom sources) | `crates/shell/src/views/bar.rs`, `views/widgets.rs`, `crates/core/src/usage.rs` | **Opt-in default `false`** (`Ai::default()`, S09). |
| `Island::Github` | `github` | Public GitHub contribution heatmap widget | `crates/shell/src/views/bar.rs`, `views/widgets.rs`, `crates/core/src/feeds.rs` | Opt-in via `[feeds].github`. |
| `Island::ScreenTime` | `screen-time` | Local active-app daily screen time pill & breakdown widget | `crates/shell/src/views/bar.rs`, `views/widgets.rs`, `crates/core/src/store.rs` | Controlled by `feeds.screen_time`. |
| `Island::Wallpaper` | `wallpaper` | Quick desktop wallpaper picker popover | `crates/shell/src/views/bar.rs`, `views/widgets.rs`, `crates/platform/src/wallpaper.rs` | Configurable. |
| `Island::Tray` | `tray` | Pinned system tray notification icons (`bar.tray_pins`) & menu | `crates/shell/src/views/bar.rs`, `crates/platform/src/tray.rs` | Configurable. |
| `Island::ShowDesktop` | `show-desktop` | Reversible Show Desktop button (`ShowDesktopJournal`) | `crates/shell/src/views/bar.rs`, `acts.rs`, `crates/core/src/layout.rs` | Configurable. |

### 1.2 Shell Popovers, Menus & Settings Pages (`crates/shell/src/state.rs`)

- **Surfaces (`What`):** `Island(Island)`, `Home` (Stash / Todo / Notes + Calendar), `Start` (Universal Command Palette + Workspaces), `Code` (transient OTP/login code pill), `Clips` (Clipboard history), `Shot` (Screenshot drag target), `Update` (Release notes / update card), `Switcher` (`SwitcherMode::AltTab` & `SwitcherMode::MissionControl`), `Quick(Quick)` (`Main`, `Tray`, `Wifi`, `Bluetooth`, `Sound`, `Power`), `Widget(Island)`, `Weather`, `Windows(String)`, `Carried(isize)`, `Menu(Menu)` (`App`, `StartApp`, `Uninstall`, `File`, `Bar`, `Power`, `Language`, `Stash`, `Tray`, `Window`, `Snap`), `Tip(String)`, `Settings(Page)`, `Welcome(u8)`.
- **Settings Pages (`Page::ALL` — 12 pages in `crates/shell/src/views/settings.rs`):**
  `General`, `Look`, `Bar`, `Home`, `Search`, `Alerts`, `Keys`, `Ai`, `Feeds`, `Privacy`, `Diagnostics`, `About`.

---

## 2. Embedded Island Panels (`PanelId` in `island/src/panels/mod.rs` — 15 Panels)

All 15 `PanelId` variants are preserved, configured via `panel_order` / `reordered`, and embedded inside Shell via `goat_island::Island::attach_with_providers`:

| # | `PanelId` | Config Name | Purpose | Source Module | Shared Hub / Policy |
| --- | --- | --- | --- | --- | --- |
| 1 | `PanelId::Music` | `music` | Media transport, album art, synced lyrics (`LRCLIB`), closed-island live lyric | `island/src/music/` | `MediaProvider` + `AudioProvider` (`ServiceHubs`) |
| 2 | `PanelId::Ai` | `ai` | Quick-launch tiles for configured AI tools & web links (`is_site`) | `island/src/ai/` | Manual user links/apps |
| 3 | `PanelId::Calendar` | `calendar` | Month calendar, `.ics` feeds, reminders, natural-language quick-add | `island/src/calendar/` | HTTPS-only `Net` |
| 4 | `PanelId::Todo` | `todo` | To-do list with due dates and completion tracking | `island/src/todo/` | Unified `backup.rs` |
| 5 | `PanelId::Notes` | `notes` | Scratchpad notes with rich text editing (`ui::edit`) & persistence | `island/src/notes/` | Unified `backup.rs` |
| 6 | `PanelId::Widgets` | `widgets` | Weather (Open-Meteo), disk drives, countdown timer | `island/src/widgets/` | HTTPS-only `Net` |
| 7 | `PanelId::Wallpapers` | `wallpapers` | Bing / Wallhaven / Picsum / local wallpaper browser & theme accent | `island/src/wallpaper/` | HTTPS-only `Net` |
| 8 | `PanelId::Search` | `search` | Apps, Windows Search index, running windows, calculator, settings pages | `island/src/search/` | Local OS APIs |
| 9 | `PanelId::Tools` | `tools` | Screen region capture/shade, Office/LibreOffice/PDF/media conversion | `island/src/tools/` | Bounded local conversion |
| 10 | `PanelId::Shelf` | `shelf` | Drag-and-drop temporary file shelf | `island/src/shelf/` | Local data folder |
| 11 | `PanelId::TaskMgr` | `taskmgr` | Live CPU/GPU/RAM/disk/process monitor + safe polite/force end-task | `island/src/taskmgr/` | `MetricsProvider` + `endtask.rs` (`ProcessActionPolicy`) |
| 12 | `PanelId::ScreenTime` | `screentime` | Daily/weekly/monthly/yearly foreground app usage analytics | `island/src/screentime/` | Local retention & clear control |
| 13 | `PanelId::Clipboard` | `clipboard` | Sealed private clipboard store, search, pin, drag-out, pause sync | `island/src/clipboard/` | `ClipboardPolicySync` (`ClipboardSync`), `secret.rs`, `scan/purge_legacy_private` |
| 14 | `PanelId::Notifications` | `notifications` | Grouped Windows toast notifications, swipe-dismiss, DND toggle | `island/src/notifications/` | `NotifProvider` (`ServiceHubs`) |
| 15 | `PanelId::Controls` | `controls` | Wi-Fi, Bluetooth, audio mixer, brightness, Energy Saver, Night Light, Nearby, Project, Accessibility | `island/src/controls/` | `AudioProvider`, `CapabilityMatrix` (`support.rs`) |

---

## 3. Desktop Experience Extensions (`EXT01–EXT18`)

| ID Range | Feature | Key Symbols & Source Paths | Status & Gating | Automated Tests |
| --- | --- | --- | --- | --- |
| **EXT01–EXT03** | **Window Switcher 2.0** | `crates/shell/src/views/switcher.rs`, `crates/compose/src/thumbs.rs` (`Thumbs`, `show_bounded`, `is_capturable`), `crates/platform/src/wins.rs` (`Lister`, `protected`) | Default `General::alt_tab = false` for new users (opt-in in Settings/Welcome); protected/cloaked windows never captured; fails open to native Alt+Tab. | `thumbs::tests::*`, `switcher::tests::minimized_windows_have_a_picture_too`, `protected_windows_are_never_captured_and_thumbs_respect_budget`, `keys::tests::alt_tab` |
| **EXT04–EXT06** | **Mission Control** | `SwitcherMode::MissionControl`, `mission_control_groups` (`views/switcher.rs`), `wins::virtual_desktop_batch` (`IVirtualDesktopManager` public COM), `Key::MissionControl` (`Ctrl+Alt+Tab` in `keys.rs`, `views/settings.rs`) | Per-monitor & normalized `window_group_key` clustering; keyboard focus + visual left/right & up/down navigation; virtual-desktop badge via public `IVirtualDesktopManager` batch only (never hijacks `Win+Tab`). | `switcher::tests::{mission_control_groups_by_monitor_and_app_group, mission_control_navigation_follows_visual_layout_when_mru_differs}`, `wins::tests::virtual_desktop_rejects_invalid_and_handles_live_windows_safely`, `keys::tests::ctrl_alt_tab_opens_mission_control_without_hijacking_win_tab` |
| **EXT07–EXT09** | **Window Action Palette** | `Menu::Window(hwnd)`, `Menu::Snap(hwnd)` (`views/menu.rs`), `Act::{MinimizeWindow, MaximizeWindow, CloseWindow, ToggleTopmost, MoveToMonitor, SnapWindow, UndoSnap}` (`acts.rs`), `wins::{set_topmost, close, landing, move_to}` | Overlay-only GOAT palette; enforces `ProcessActionPolicy` & HWND identity before every command; never injects/subclasses external windows. | `menu::tests::window_palette_includes_actions_other_monitors_and_undo_when_present`, `wins::tests::topmost_toggle_and_rejections_work_safely` |
| **EXT10–EXT12** | **Smart Snap & Window Memory** | `SnapPreset` (15 layouts), `SnapGridSpec`, `snap_rect`, `clamp_rect_to_work_area`, `SnapUndoStack` (`crates/core/src/layout.rs`), `wins::{eligible_to_snap, snap_window, restore_window_rect}` | Checks `WS_THICKFRAME`, non-shell/non-disabled/non-protected, handles negative monitor coordinates & mixed DPI; `SnapUndoStack` refuses undo after manual move/resize. | `layout::tests::snap_presets_tile_cleanly_across_negative_coords_and_mixed_dpi`, `snap_undo_stack_restores_unmodified_and_rejects_manual_move_or_resize`, `wins::tests::eligible_to_snap_rejects_invalid_shell_disabled_non_resizable_and_protected_windows` |
| **EXT13–EXT15** | **Smart Corners & Reversible Peek Desktop** | `Corner`, `CornerAction`, `CornerPolicy`, `CornerTracker`, `CornerSuppression`, `ShowDesktopJournal` (`crates/core/src/layout.rs`), `wins::{corner_suppression, collect_show_desktop_targets, minimize_show_desktop_targets, restore_show_desktop_targets}`, `input.rs`, `overlay.rs` (`corner_mask_rects`) | Bottom-right click = Show Desktop by default; hover-dwell opt-in (`Tick::CornerDwell` + `CornersCfg::to_policy`); active corner hit-test masks in `Overlay::mask`; suppressed on fullscreen, confined cursor, locked/RDP, or secure desktop; `ShowDesktopJournal` restores only still-minimized alive windows of matching `(pid, create_time)` & generation. | `layout::tests::corner_tracker_respects_defaults_dwell_cooldown_and_suppressions`, `show_desktop_journal_restores_only_still_minimized_alive_windows_of_generation`, `input::tests::{smart_corner_helper_triggers_only_when_unrestricted_and_unsuppressed, corner_config_policy_wiring_arms_and_fires_stationary_hover_dwell, release_skips_corner_click_when_show_desktop_spot_already_acted}`, `overlay::tests::corner_mask_rects_emits_exact_hit_boxes_only_for_active_corners`, `wins::tests::show_desktop_restore_rejects_mismatched_identity_and_corner_suppression_is_safe` |
| **EXT16–EXT18** | **Workspace Profiles & Universal Command Palette** | `WorkspaceProfile`, `WorkspaceProfileStore` (builtins: `Coding`, `Office`, `Study`, `Meeting`, `Gaming`), `valid_profile_app_id`, `WorkspaceRestorePlan` (`crates/core/src/store.rs`), `crates/shell/src/search.rs`, `views/start.rs` | Zero raw shell commands/scripts/secrets; deduplicates running apps on restore; Start/Search unifies apps, open windows, GOAT actions, clipboard (gated), calculator, files, and workspace profiles with generation-based query cancellation. | `store::tests::workspace_profile_*`, `search::tests::workspace_profiles_and_window_palette_actions_appear_in_results`, `clipboard_hits_respect_enabled_unpaused_and_not_safe_mode`, `results_for_generation_cancels_stale_queries` |

---

## 4. Product Features (`F-01..F-13`) & Core Systems

| ID | Feature | Source Paths | Status & Gating |
| --- | --- | --- | --- |
| **F-01 / F-02** | Unified Shell + Island Glass Bar & Dynamic Pill | `crates/shell/src/{app,surface,overlay,views/bar}.rs`, `island/src/app.rs` | Implemented; coexist default (`replace_taskbar = false`). |
| **F-03** | Quick Controls Audio Mixer | `crates/shell/src/views/quick.rs` (`Quick::Sound`), `island/src/controls/{panel,audio}.rs` | Implemented via shared `AudioHubHandle` / `AudioProvider`. |
| **F-04** | Multi-Monitor Control | `crates/shell/src/views/quick.rs::brightness`, `overlay.rs`, `wins::landing/move_to` | Implemented; per-monitor brightness & window placement. |
| **F-05** | Hotkey Manager | `crates/platform/src/keys.rs`, `crates/shell/src/views/settings.rs` (`Page::Keys`), `island/src/window/hotkeys.rs` | Implemented; restricted off in `--try` / `--safe-mode`. |
| **F-06** | Focus / Presentation Controls | `crates/core/src/store.rs` (`KeptTimer`), `crates/shell/src/{app.rs, views/home.rs}`, `PerformanceProfile::Presentation`, `alerts.do_not_disturb` | Implemented; `KeptTimer` defined in `store.rs`, rendered in `views/home.rs`, persisted across restarts/updates in `app.rs`, paired with DND & reduced distractions. |
| **F-07** | Quick Tools | `island/src/tools/` (`capture`, `convert`, `documents`, `libre`, `media`, `office`, `pdf`, `picker`, `shade`) | Implemented inside `PanelId::Tools`. |
| **F-08** | Screen Time | `crates/core/src/store.rs::ScreenTime`, `crates/shell/src/views/widgets.rs`, `island/src/screentime/` | Implemented; local only, clearable in Privacy Center 2.0. |
| **F-09** | File Shelf | `island/src/shelf/` (`PanelId::Shelf`) | Implemented; drag-and-drop staging shelf. |
| **F-10** | Status Center | `crates/shell/src/views/quick.rs`, `crates/shell/src/views/bar.rs`, `island/src/notifications/` | Implemented with `CapabilityMatrix` accuracy. |
| **F-11** | Declarative Profile Automation | `crates/core/src/store.rs::WorkspaceProfile`, `crates/core/src/config.rs::effective_profile` | Implemented; allowlisted triggers (battery saver, fullscreen game, presentation focus) & validated profile store only. |
| **F-12** | Diagnostics & Redacted Support | `crates/shell/src/main.rs::diagnostics_report`, `state.rs::format_diagnostics_report`, `views/settings.rs` (`Page::Diagnostics`) | Implemented; CLI `--diagnostics` + UI copy button; strictly redacted. |
| **F-13** | Explicit-Consent AI Integrations | `crates/core/src/config.rs::Ai`, `crates/shell/src/jobs.rs::collect_limits_with`, `views/settings.rs` (`Page::Ai`) | Implemented; all AI providers default `false`; zero reads when off. |
| **F-14** | Extension SDK | — | **Deferred / Out of scope** for v0.6.0 (no runtime plugin host shipped). |

### Privacy Center 2.0 & Adaptive Performance

- **Privacy Center 2.0 (`crates/shell/src/views/settings.rs` `Page::Privacy`):** Unified clipboard toggle + pause/resume + confirmed legacy private purge (`ArmPurgeLegacyClipboard` -> `PurgeLegacyClipboard`), AI opt-in toggles, Screen Time toggle + confirmed clear, notification access status/URI (`ms-settings:privacy-notifications`), online feeds summary, data folder opener, and confirmed cache clear (`ClearCache` preserving notes/tasks/clipboard/settings).
- **Adaptive Performance (`crates/core/src/config.rs`):** `PerformanceProfile::{Eco, Balanced, Performance, Gaming, Presentation}`, `PerformanceCfg { profile, auto_adapt }`, `effective_profile(...)`, and `AdaptiveBudget` scaling stats cadence (`500ms..5000ms`), GPU/D2D trim timing (`500ms..15000ms`), thumbnail cache cap (`100..800`), reduced motion, and blur fallback.

---

## 5. CLI Flags (`crates/shell/src/main.rs`)

| Flag / Invocation | Behavior | Safety / Scope |
| --- | --- | --- |
| *(none)* | Starts GOAT or shows/settings-activates existing instance (`win::Call::Show`) | Enforces `CrashTracker` persistent safe mode if `>= 3` crashes in `120s`. |
| `--try` | Trial mode beside Windows taskbar; isolated `%TEMP%\goat-try-<pid>-<n>` data dir deleted on exit | No taskbar hide, no global hotkeys, no clipboard capture, no guard. |
| `--safe-mode` | Starts against real `%LOCALAPPDATA%\goat` for recovery without takeover, hotkeys, or clipboard capture | Calls `taskbar::give_back(PATIENCE)` at startup. |
| `--restart [--safe-mode]` | Sends `Call::Quit`, waits via `guard::ended`, and starts a fresh instance | Clean process-identity exit handshake. |
| `--diagnostics` | Prints redacted `DiagnosticsSnapshot` to attached console and exits | Zero side effects; verified no secrets/paths/titles/clipboard leaks (`diagnostics_report_is_redacted_and_includes_version`). |
| `--reset-settings --yes` | Backs up `config.toml` and `Island/config.toml` to `before-reset-<ts>`, removes them, clears `CrashTracker` | Fails closed without `--yes`; preserves `todos.json`, notes, reminders (`reset_settings_requires_yes_and_preserves_user_lists`). |
| `--quit` | Requests clean exit via `Call::Quit`, waits for exit, clears `CrashTracker` safe mode | Restores Windows taskbar before exit. |
| `--restore` | Runs `taskbar::restore()` directly from journal (`taskbar-journal.json` / legacy `taskbar.txt`) | Safe standalone taskbar recovery command. |
| `--enable-startup` | Registers an interactive logon task for the current user and removes the legacy Run entry | Uses limited privileges. Disable in Start with Windows settings. |
| `--install` | Copies executable to `%LOCALAPPDATA%\Programs\Goat\goat.exe`, creates Start Menu shortcut & ARP uninstall entry | Current-user only (HKCU); no elevation required. |
| `--uninstall` | Stops running copy, restores taskbar, removes autostart, shortcut, ARP entry, and non-user files | Interactive VM verification `BLOCKED`. |
| `--render <view> <out.png> ...` | Offscreen D2D render of views into PNG (`crates/shell/src/render.rs`) | No desktop window shown. |
| `--version` | Prints `goat <CARGO_PKG_VERSION>` (`goat 0.6.0`) | Used by updater `says()` probe (`CREATE_NO_WINDOW`). |
| `--help` / `-h` / `/?` | Prints CLI help text (`HELP`) | Read-only. |
| `--guard <id>` / `--watch <id>` | Detached two-stage watchdog monitoring `pid:create_time:session_id` | Restores taskbar on abnormal exit; consults `CrashTracker` before restart. |
| `--handover <pid:ct:sid> <ver> [nonce]` | Authenticated update handover watcher | **Fail-closed** while `AUTO_INSTALL_ENABLED == false`. |
| `--claude-statusline` | Bridges Claude Code statusline stdin JSON to `claude.json` (`install::claude_line`) | Local user data dir only. |
