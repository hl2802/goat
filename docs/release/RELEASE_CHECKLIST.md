# GOAT Suite — Release Checklist (`RELEASE_CHECKLIST.md`)

**Rule:** Every automated gate below MUST pass with `--locked` and zero errors/warnings before tagging or distributing a release candidate. Any gate marked **`BLOCKED`** must be completed on a clean Windows VM / hardware lab or with owner signing credentials before public release promotion.

---

## 1. Automated Code, Lint, Test & Build Gates

| # | Gate | Exact Command | Expected Outcome | Current Status |
| --- | --- | --- | --- | --- |
| 1 | Workspace type & compile check | `cargo check --workspace --locked --message-format=short` | Exit `0`, 0 errors | **PASS** |
| 2 | Workspace Clippy lint (`-D warnings`) | `cargo clippy --workspace --locked --message-format=short -- -D warnings` | Exit `0`, 0 warnings | **PASS** |
| 3 | Workspace unit & integration suite | `cargo test --workspace --locked --profile fast` | Exit `0`, 0 failures | **PASS** (`1,757 passed; 0 failed; 106 ignored`) |
| 4 | Store feature-variant suite | `cargo test -p goat-island --features store --locked --profile fast` | Exit `0`, 0 failures | **PASS** (`1,376 passed; 0 failed; 105 ignored`) |
| 5 | Release Candidate orchestrator | `.\scripts\build.ps1 -Mode ReleaseCandidate -TaskId RC` | Exit `0`, clean `target/release/goat.exe`, `out/build-info.json`, `out/SHA256SUMS.txt` | **PASS** (verified under `-Mode Task -TaskId M7`; `PENDING_LOCKED` on host while live `out/goat.exe` runs) |
| 6 | Duplicate dependency audit | `cargo tree -d --locked` | Matches `docs/audit/DEPENDENCY_AUDIT.md` | **PASS** |
| 7 | Advisory vulnerability audit | `cargo audit` (`.github/workflows/security.yml`) | 0 unmitigated advisories | **`BLOCKED`** (`cargo-audit` runs in CI `security.yml`; not installed/run locally) |

---

## 2. Release Integrity & Configuration Gates

- [x] **Updater fail-closed invariants verified (pre-signing):**
  - `crates/shell/src/update.rs::AUTO_INSTALL_ENABLED == false`
  - `crates/core/src/release.rs::PRODUCTION_UPDATE_KEY == None`
  - `island/src/update/mod.rs::FEED == None`
  - `crates/core/src/config.rs::Ai::default()` has `t3: false, claude: false, codex: false`
  - `crates/core/src/config.rs::General::default()` has `replace_taskbar: false, alt_tab: false`
- [ ] **Tag & version parity:** Git release tag `v<X.Y.Z>` matches `[workspace.package].version` in root `Cargo.toml` (`0.6.0`) and embedded PE `FileVersion` (`0.6.0`). **`BLOCKED`** until release tag is authorized.
- [ ] **Clean git working tree:** Release Candidate built from a clean, committed, pushed commit on `main` (`dirty = false`, `artifact_type = "local_release_candidate"` or CI artifact). **`BLOCKED`** (current working tree has uncommitted M2–M8 changes awaiting review/commit).
- [ ] **PE metadata & SHA-256 verification:** Run `.\scripts\verify.ps1 -ExePath .\out\goat.exe` (or CI `target\release\goat.exe`) and confirm `ARCH: x86_64`, `MANIFEST_HASH_MATCH: True`, and `out/SHA256SUMS.txt` matches `(Get-FileHash .\out\goat.exe -Algorithm SHA256).Hash.ToLowerInvariant()`.
- [ ] **Authenticode signature & timestamp (SignPath Foundation):** **`BLOCKED`** — run `.github/workflows/release.yml` in `production-release` after SignPath eligibility approval; verify `Get-AuthenticodeSignature` returns `Status = Valid`, `SignerCertificate` matches `SignPath Foundation`, `TimeStamperCertificate` is present, and `SHA256SUMS.txt` is recomputed on the signed binary.
- [ ] **Production manifest key provisioning (if enabling auto-update):** **`BLOCKED`** — provision `PRODUCTION_UPDATE_KEY`, sign release manifest with key in `..\goat-Keys`, verify offline with `verify_manifest_bytes`, and set `AUTO_INSTALL_ENABLED = true` only with explicit owner approval.

---

## 3. LKG & Rollback Verification

- [x] **LKG retention (`out/.lkg/`):** `scripts/build.ps1` retains the latest 3 previous `out/goat.exe` binaries before sync (verified: `out/.lkg/goat-20261231-023419-858b0a8c.exe`).
- [x] **Local LKG rollback dry-run:** `.\scripts\rollback.ps1 -WhatIf` succeeds (exit `0`), resolving latest LKG and verifying SHA-256 (`858b0a8c14af0c339f488d67577ebda4dcc6342802ee9bb59c6b969aaaa91a35`).
- [x] **Updater handover rollback simulation:** `update::tests::isolated_staging_and_simulated_handover_rollback` passes, confirming `.old.exe` restoration and `Memory.failed` persistence.
- [ ] **Live `--handover` rollback in VM:** **`BLOCKED`** until production signing and a Windows VM soak test are executed.

---

## 4. `BLOCKED` Windows VM & Hardware Soak Criteria

All live interactive OS, hardware, and soak tests below are intentionally **`BLOCKED`** on the host dev machine to protect the live desktop and await an isolated Windows 11 VM / multi-monitor hardware pass:

1. **Taskbar Takeover & Crash-Loop Recovery:**
   - Enable `replace_taskbar = true`, kill `goat.exe` (`Stop-Process -Force` / panic exit `101`), verify `--guard` / `--watch` restores the Windows taskbar within 2s and `taskbar-journal.json` is cleared.
   - Trigger 3 crashes within `120s` and verify `crash-state.json` engages `persistent_safe_mode = true`; verify `--quit` or UI `"Exit safe mode"` clears both `persistent_safe_mode` and `recent_crashes`.
   - Restart Explorer (`explorer.exe`) repeatedly (>5 times in `10s`) and verify `RehideLimiter` releases takeover back to coexist mode.
2. **Lifecycle & CLI Verification (`--try`, `--safe-mode`, `--install`, `--uninstall`, `--restore`, `--reset-settings --yes`):**
   - Run `--try` and confirm zero writes to `%LOCALAPPDATA%\goat`, zero autostart registry entries, zero global hotkeys, and zero taskbar hiding.
   - Run `--install` and `--uninstall` in VM, confirming Start Menu shortcut, ARP entry, autostart cleanup, and taskbar restoration.
3. **Interactive Input, IME, UIA & Window Management:**
   - Live Alt+Tab (`Switcher 2.0`), `Ctrl+Alt+Tab` (`Mission Control`), `Win+N`, `Win+V`, `Win+1..9`, Smart Snap (`SnapUndoStack` undo vs manual move refusal), Smart Corners (`ShowDesktopJournal` round-trip), Vietnamese Telex/VNI IME composition, and Narrator/UIA navigation.
4. **Mixed-DPI, Multi-Monitor & GPU Device-Loss Soak:**
   - 100% / 125% / 150% / 200% DPI scaling across negative-origin left monitors (`x < 0`).
   - Simulated TDR / GPU driver restart verifying `Gfx::recover()` -> `Island::recover_device()` generation sync without orphan D3D11 devices or hidden taskbar.
   - 8+ hour idle/active soak verifying bounded working set & handle count (`--diagnostics`).
