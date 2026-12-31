# ADR — Unified product base (Shell + Island)

**Status:** Accepted (phase 1 in progress)
**Goal:** One source of truth for shared product logic so Taskbar (Shell) and Dynamic Island stay in sync and are cheaper to upgrade.

## Context

GOAT ships as one `goat.exe` combining:

- **Shell** (`crates/shell`, GPL) — floating glass bar, Quick Controls, clipboard stash UI, desktop extensions.
- **Island** (`island/`, MIT) — notch UI and 15 panels; also buildable standalone / Store.

Some concerns are already unified (see below). Others were duplicated (capability matrix, tokens, screen time stores, clipboard Win32 paths, i18n).

## Already shared (keep)

| Concern | Owner | Notes |
| --- | --- | --- |
| OS polling | `goat-platform` + `goat-core::ServiceHubs` | Island uses `IslandProviders` |
| Clipboard **policy** | `goat-core::ClipboardSync` + `ClipboardPolicySync` | Win32 capture still dual until phase 4 |
| GPU | Shell `Gfx` → Island `RenderDevice` | Single D3D11 device + generation |
| Taskbar takeover | `goat_platform::taskbar` when embedded | `is_goat_island()` disables Island dock takeover |

## New crate: `goat-sync` (MIT OR Apache-2.0)

OS-free types both sides can depend on without GPL/MIT conflict:

| Phase | Module | Status |
| --- | --- | --- |
| **1** | `capability` — `ControlKind`, `CapabilityMatrix`, `CapabilityProbe` | **Done** (replaces mirror in `goat-core` + `island/support.rs`) |
| **2** | `tokens` — design/motion tokens (from `looks` / `ui/tokens`) | Planned |
| **3** | `clipboard_policy` — `ClipboardPolicyState` DTO | Planned |
| **4** | `screen_time` — shared schema / retention | Planned |

Shell workspace crates may use `goat-sync` via `goat-core` re-exports where appropriate.

## UI rule

**Do not merge renderers.** Shell uses `goat-compose`; Island uses its own painter. Share **view-model + services**, not draw code.

## Config rule (target)

Single user-facing toggles for clipboard, screen time, performance, privacy — persisted in one logical schema; Island mirrors keys on embed (same pattern as clipboard reconcile today).

## References

- `docs/engineering/UPGRADE_PROGRESS.md` — live checklist for implementers
- `docs/audit/DEPENDENCY_AUDIT.md` — `windows` 0.62 / 0.101 boundary unchanged