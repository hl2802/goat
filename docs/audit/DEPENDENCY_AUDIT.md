# GOAT Suite — Dependency & Hygiene Audit (WP05)

- **Date:** 2026-12-30
- **Commands verified:** `cargo tree -d --locked`, `cargo clippy --workspace --locked --message-format=short`

## 1. Duplicate Crates (`cargo tree -d --locked`)

| Crate | Versions | Consumers | Impact & Mitigation |
| --- | --- | --- | --- |
| `windows` (+ `windows-core`, `windows-collections`, `windows-future`, `windows-numerics`, `windows-implement`, `windows-interface`) | `0.62.2` vs `0.101.0` | `crates/{shell,compose,platform}` use `0.62.2`; `goat-island` uses `0.101.0` (plus `shell-windows` alias `0.62.2` for COM `ID3D11Device` handoff) | Doubles Win32 binding compile time and increases metadata size. **ADR decision below.** |
| `toml` / `toml_datetime` | `0.9.12` (`0.7.5`) vs `1.2.3` (`1.1.3`) | `goat-core` uses `0.9.12`; `goat-island` & `winresource` use `1.2.3` | Low risk; align `goat-core` to `toml 1.2` in a dedicated PR after config tests. |
| `syn` | `2.0.119` vs `3.0.10` | Transitive (`windows-*` proc-macros vs `serde_derive`) | Upstream-driven; resolves naturally once `windows` crates align. |

## 2. ADR — `windows 0.62.2` vs `0.101.0` Alignment

- **Decision:** Keep both pinned for now; do **not** perform a blind workspace-wide upgrade.
- **Why:** `0.101.0` reorganizes Win32 namespaces and ABI wrappers across `platform`, `compose`, and `shell`. Both versions currently pass `cargo check --workspace --locked` cleanly, and `RenderDevice::from_shell` transfers the single `ID3D11Device` COM pointer safely across the boundary.
- **Migration path:** Upgrade one crate at a time (`goat-compose` -> `goat-platform` -> `goat-shell`), verifying all unit tests and live Windows VM checks after each step.

## 3. Clippy Baseline (`cargo clippy --workspace --locked`)

- `crates/{shapes,core,motion,compose,platform,shell}`: **0 warnings**
- `goat-island` (lib): **0 warnings** (cleaned from 55 → 13 → 0; 0 errors).
- Note: `island/src/lib.rs:2` still has `#![allow(dead_code)]`. Do not remove standalone modules until reachability across embedded vs standalone modes is verified.
- Note: `cargo audit` / `cargo deny` were not run (not verified installed in this session).
