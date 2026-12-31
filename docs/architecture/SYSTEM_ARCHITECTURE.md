# GOAT Suite — System Architecture (`SYSTEM_ARCHITECTURE.md`)

---

## 1. Workspace Crate Dependency Graph

The workspace (`Cargo.toml`, MSRV `1.90`, verified on `rustc 1.99.1`, target `x86_64-pc-windows-msvc`) consists of 7 crates split across two license tiers (`GPL-3.0-only` workspace crates and `MIT` / `MIT OR Apache-2.0` component crates):

```text
                       ┌──────────────────────┐
                       │   goat (crates/shell) │  bin: goat.exe (GPL-3.0-only)
                       └─┬───┬─────┬─────┬──┬─┘
                         │   │     │     │  │
        ┌────────────────┘   │     │     │  └────────────────────┐
        ▼                    ▼     ▼     ▼                       ▼
┌──────────────┐   ┌──────────┐  │  ┌──────────────┐   ┌────────────────────┐
│ goat-platform│   │goat-compose│ │ │ goat-motion  │   │ goat-island        │
│ (GPL-3.0)    │   │(MIT/Ap2) │  │  │ (MIT/Ap2)    │   │ (MIT, Ed. 2024)    │
│ windows 0.62 │   │win 0.62  │  │  │ zero OS deps │   │ windows 0.101      │
└──────┬───────┘   └────┬─────┘  │  └──────▲───────┘   │ + shell-windows    │
       │                │        │         │           │   0.62 (D3D11 only)│
       ▼                │        ▼         │           └────────────────────┘
┌──────────────┐        │  ┌───────────┐   │
│  goat-core   │────────┼─▶│goat-shapes│   │
│ (GPL-3.0)    │        │  │ (MIT/Ap2) │   │
│ OS-FREE      │        └──┴───▲───────┴───┘
└──────────────┘               │
```

### Verified Crate Inventory

| Crate | Path | Edition / License | Direct Workspace & External Dependencies |
| --- | --- | --- | --- |
| `goat-shapes` | `crates/shapes/` | 2021 / `MIT OR Apache-2.0` | `serde` |
| `goat-motion` | `crates/motion/` | 2021 / `MIT OR Apache-2.0` | *(none)* |
| `goat-core` | `crates/core/` | 2021 / `GPL-3.0-only` | `goat-shapes`, `serde`, `serde_json`, `toml` (`0.9`) |
| `goat-compose` | `crates/compose/` | 2021 / `MIT OR Apache-2.0` | `goat-shapes`, `goat-motion`, `windows =0.62.2`, `windows-core =0.62.2`, `windows-numerics 0.3` |
| `goat-platform` | `crates/platform/` | 2021 / `GPL-3.0-only` | `goat-core`, `windows =0.62.2`, `windows-core =0.62.2`, `windows-collections 0.3` |
| `goat-island` | `island/` | 2024 / `MIT` | `windows 0.101`, `windows-core 0.101`, `shell-windows` (`windows =0.62.2`, `Win32_Graphics_Direct3D11` only), `chrono`, `serde`, `serde_json`, `toml 1.2.3`; features: `store`, `standalone` |
| `goat` | `crates/shell/` | 2021 / `GPL-3.0-only` | `goat-island`, `goat-core`, `goat-motion`, `goat-compose`, `goat-platform`, `serde_json`, `windows =0.62.2`, `windows-core =0.62.2`, `windows-numerics 0.3`; build-dep: `winresource 0.1` |

### 1.1 `goat-core` OS-Free Invariant
- `crates/core/Cargo.toml` contains **zero** Win32/WinRT dependencies (`windows` is absent).
- All configuration parsing, layout geometry (`layout.rs`), calendar ICS/recurrence (`ics.rs`), clipboard state/sync (`stash.rs`), taskbar/crash/workspace-profile journals (`store.rs`), capability matrix (`support.rs`), design tokens (`looks.rs`), release manifest verification (`release.rs`), and cross-ABI service hubs (`hubs.rs`) execute deterministically as pure Rust.

### 1.2 `windows 0.62.2` vs. `0.101` ABI Boundary
- `crates/{compose,platform,shell}` pin `windows = "=0.62.2"` while `goat-island` uses `windows = "0.101"` (`docs/audit/DEPENDENCY_AUDIT.md`).
- **Rule:** Win32/WinRT types never cross the Shell <-> Island boundary except the single shared `ID3D11Device` COM pointer via `shell-windows` (`=0.62.2` with only `Win32_Graphics_Direct3D11` enabled) in `Island::attach_with_providers`, `Island::recover_device`, and `RenderDevice::{from_shell_with_generation, rebind_shell_device}`.
- All other cross-crate communication (media, audio, notifications, metrics, clipboard policy) uses pure-Rust snapshots and trait objects (`ServiceHubs`, `IslandProviders`, `ClipboardPolicySync`).

---

## 2. Threading & Message-Pump Model

### 2.1 Single-Threaded Apartment (STA) UI Thread
- Owned by `crates/shell/src/main.rs` -> `app::start` -> `App::new`.
- Initializes COM/OLE (`COINIT_APARTMENTTHREADED`, `OleInitialize`) and creates the WinRT `DispatcherQueueController` (`DQTYPE_THREAD_CURRENT`, `DQTAT_COM_STA`) required by `Windows.UI.Composition` (`Gfx` and `RenderDevice`).
- Both Shell overlay windows and the embedded `Island` window (`HWND`) run on this shared STA UI thread and pump messages via `win::host()` / `Island`.
- **Deadlock safety:** Cross-component calls on the UI thread (`Island::recover_device`, `Island::purge_legacy_private`) use typed `Arc<Mutex<Option<...>>>` slots (`PendingDeviceSlot`, `PurgeResultSlot`) paired with `SendMessageW` / `PostMessageW` — never passing raw COM pointers through `WPARAM`/`LPARAM`.

### 2.2 Background Multithreaded Apartment (MTA) Workers
- Spawned via `goat_platform::util::thread(name, f)` (512 KiB stack, `COINIT_MULTITHREADED`) and `island/src/net.rs::spawn`.
- Background workers cover: WinRT media (`SMTC`), WASAPI audio/levels, WinRT `UserNotificationListener`, PDH/system metrics, WinHTTP/WinRT HTTPS feeds, clipboard monitoring, icon loading (`Loader` pool of 4 threads), and async Explorer `SHAppBarMessage` calls (`taskbar::ask`).
- **Backpressure & Wakeup:** Shell workers communicate back to the STA UI thread over `jobs::Link` (`mpsc::Sender<Msg>` coalesced with an `AtomicBool` `woken` flag posting `win::WAKE` once until drained).
- **Lock hygiene:** No `Mutex` or `RwLock` is held across network or blocking disk I/O (`jobs::fetched_with`, `jobs::claude_app`, `SubscriberHub` callbacks).

---

## 3. Shared Cross-ABI Service Hubs (`crates/core/src/hubs.rs`)

`ServiceHubs` eliminates duplicate OS polling between Shell and Island while keeping `goat-core` free of OS types:

```text
  OS Producer (crates/platform)        goat-core/hubs.rs            Consumers (Shell + Island)
 ┌──────────────────────────────┐     ┌──────────────────────┐     ┌────────────────────────────┐
 │ audio / media / notify /     │────▶│ SubscriberHub<T>     │────▶│ Shell HubGuards            │
 │ stats / net hubs             │     │ - revision: u64      │     │ IslandProviders            │
 │ (sleep when subscribers == 0)│◀────│ - HubGuard<T> (RAII) │◀────│ (subscribe on open/visible)│
 └──────────────────────────────┘     │ - history (cap 16)   │     └────────────────────────────┘
                                      │ - cancel_all()       │
                                      └──────────────────────┘
```

- **Hubs in `ServiceHubs`:** `media: Arc<SubscriberHub<MediaSnapshot>>`, `audio: Arc<SubscriberHub<AudioSnapshot>>`, `notify: Arc<SubscriberHub<NotifySnapshot>>`, `metrics: Arc<SubscriberHub<MetricsSnapshot>>`, `power_net: Arc<SubscriberHub<PowerNetSnapshot>>`.
- **Subscriber lifecycle:**
  - `subscribe()` returns an RAII `HubGuard<T>`. When `subscriber_count` transitions `0 -> 1`, `on_activity(true)` and `wait_while_inactive` wake the producer thread.
  - Dropping the last `HubGuard<T>` transitions `1 -> 0` and notifies `on_activity(false)` so background WinRT/PDH polling suspends automatically.
  - `on_update` / `on_activity` callbacks are cloned out of the `Mutex` and invoked **outside the lock** (`MAX_HUB_LISTENERS = 64`), preventing re-entrant deadlocks.
  - On shutdown, `ServiceHubs::cancel_all()` marks all hubs cancelled and `Services::shutdown()` joins worker `HubHandle`s within bounded deadlines.
- **Island Bridge (`island/src/lib.rs`):** `IslandProviders` injects `NotifProvider`, `MediaProvider`, `AudioProvider`, and `MetricsProvider` into `Island::attach_with_providers`, plus `Arc<dyn ClipboardPolicySync>` bridging `goat_core::stash::ClipboardSync`.

---

## 4. Shared D3D11 Device & Generation Recovery Lifecycle

Shell `Gfx` (`crates/compose/src/gfx.rs`) is the **single authoritative owner** of the shared `ID3D11Device` and monotonic `generation: u64`:

1. **Startup:** `Gfx::new()` creates the `Compositor`, single-threaded `ID2D1Factory1`, `ID3D11Device` (preferring `D3D_DRIVER_TYPE_WARP`, fallback `D3D_DRIVER_TYPE_HARDWARE` to avoid waking discrete GPUs unnecessarily), `ID2D1Device`, and `CompositionGraphicsDevice` (`generation = 1`).
2. **Handoff:** `App::new` passes `gfx.d3d_clone()` and `gfx.generation()` into `Island::attach_with_providers` -> `RenderDevice::from_shell_with_generation(device, generation)` (`island/src/render/device.rs`).
3. **Staleness tracking:** Each painted `Layer` (`crates/compose/src/gfx.rs`) records `painted: Cell<u64>` and compares via `Layer::stale()` (`is_stale(painted, gfx.generation())`).
4. **Device-Loss Coordination (`GpuRecoveryState` in `island/src/render/lost.rs`):**
   - When D2D/DXGI reports device removal (`DXGI_ERROR_DEVICE_REMOVED | RESET | HUNG`, `D2DERR_RECREATE_TARGET`), Island posts `WM_APP_SHELL_GPU_LOST` to `host_hwnd` instead of minting an uncoordinated D3D11 device.
   - `GpuRecoveryState` deduplicates concurrent lost notifications and schedules bounded exponential backoff via `next_retry_ms`: `500, 1000, 2000, 4000, 8000 ms` (`MAX_RETRY_ATTEMPTS = 5`).
   - Shell drives `Gfx::recover()` (recreating `ID3D11Device` + `ID2D1Device`, calling `ICompositionGraphicsDeviceInterop::SetRenderingDevice`, incrementing `generation`) and pushes the new device + generation synchronously to Island via `Island::recover_device()` -> `WM_APP_GPU_GENERATION` -> `RenderDevice::rebind_shell_device()`.
   - `rebind_shell_device` drops cached D2D resources and updates `self.d3d`, `self.d2d`, and `self.generation` in lockstep.
   - **Exhaustion fallback:** If all 5 retries fail, `GpuRecoveryState::on_retry_failed()` emits `RecoveryAction::ReleaseTakeover`, prompting Shell to run `taskbar::give_back`, stop global hooks, and exit safely without leaving the Windows taskbar hidden.

---

## 5. Design Tokens, Adaptive Budget & DComp Thumbnails

### 5.1 Unified Design Tokens & Motion
- `crates/core/src/looks.rs` defines `DesignTokens`, `MotionTokens`, `FocusRingMetrics`, and `scaled_px(dip, dpi_scale)`:
  - Supports `Theme::{Dark, Light, Auto}`, Windows High Contrast (`border_width = 2.0`, opaque surfaces, `>= 7.0` contrast), and `reduced_motion` (`MotionTokens::ZERO`, collapsing `100..250 ms` durations to `0 ms`).
  - `island/src/ui/tokens.rs` mirrors these semantics (`UiTokens`, `MotionTokens`, `TimedValue`) without adding a `goat-core` dependency to `goat-island`.

### 5.2 Adaptive Performance Budgets (`crates/core/src/config.rs`)
- `effective_profile(configured, auto_adapt, on_battery_saver, fullscreen_game, presentation_focus)` resolves the active `PerformanceProfile` (`Gaming` > `Presentation` > `Eco` > configured `Balanced`/`Performance`).
- `AdaptiveBudget::for_profile` controls stats polling cadence (`500..5000 ms`), D3D/D2D trim timing (`aggressive_trim`, `trim_delay_ms`), `thumbnail_cache_cap` (`100..800`), `reduced_motion`, and `blur_fallback`.

### 5.3 Rounded DWM Thumbnails (`crates/compose/src/thumbs.rs`)
- `Thumbs` renders live window previews in Switcher 2.0 and Mission Control using `DwmRegisterThumbnail` + DirectComposition (`IDCompositionDesktopDevice`, `CreateRectangleClip` for rounded corners, bounded by `DEFAULT_MAX_THUMBS = 32` and `AdaptiveBudget.thumbnail_cache_cap`).
- `is_capturable(source)` checks `IsWindow`, `!DWMWA_CLOAKED`, and `GetWindowDisplayAffinity == WDA_NONE` before registering any thumbnail.
- `after_commit` recovers deterministically from DComp `Commit()` failures: rebuilds the DComp tree once (`Recovery::Rebuild`), and if `Commit()` fails again falls back cleanly to plain DWM thumbnails (`Recovery::Plain`).
