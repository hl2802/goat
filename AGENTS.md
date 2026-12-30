# GOAT Suite — Root Agent Instructions

Read this file together with `island/AGENTS.md` (and `island/CLAUDE.md`) when working inside `island/`.

## Mandatory Task-End Build Gate (V3.1)

After any coding task that modifies Rust sources, `Cargo.toml`, `Cargo.lock`, manifests, resources, `build.rs`, or build scripts:

1. Run the local Task build orchestrator from the repository root:
   ```powershell
   .\scripts\build.ps1 -Mode Task -TaskId <TASK_ID>
   ```
2. Verify the emitted `out/build-info.json`, `out/SHA256SUMS.txt`, and `OUT_UPDATED` / `HASH_MATCH` status.
3. If `out/goat.exe` is locked by a running instance, **do not** force-kill it. Keep the verified staged candidate in `out/.staging/`, report `OUT_UPDATED=False (PENDING_LOCKED)`, and instruct the user to run `.\out\goat.exe --quit`.
4. Never push, tag, publish a GitHub Release, or enable `AUTO_INSTALL_ENABLED` without explicit owner authorization and production signing trust configuration.
5. Keep `docs/engineering/EXECUTION_STATE.md` updated with actual commands, exit codes, commit/fingerprint, and next task.
