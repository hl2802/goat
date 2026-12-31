# SignPath Foundation readiness assessment

**Status: eligibility not established; application not submitted; not accepted.**  
Source snapshot: `b41251bcf73054a74de567f45bd2b7cc6dff99d5` (main). This is a source/documentation review via the GitHub connector, not a Windows binary execution or a malware verdict.

## Official references

- [SignPath Foundation terms for open-source code signing](https://signpath.org/terms)
- [Application](https://signpath.org/apply.html)
- [GitHub integration](https://docs.signpath.io/build-system-integration)
- [SignPath GitHub Actions](https://github.com/SignPath/github-action-submit-signing-request)

Check the current official conditions and exact integration URLs before submission. Foundation eligibility is determined by the Foundation, not by this audit.

## Findings and required evidence

| Area | Observed | Outstanding |
| --- | --- | --- |
| Public source and maintenance | Public repo, eight commits observed, recently created, no stars at snapshot. | Provide verifiable maintenance/reputation history; do not invent popularity or age. |
| Existing release | README distributes an unsigned `out/goat.exe` from a mutable main URL; GitHub Releases listing was empty. | Establish a real versioned public release of the exact form intended for signing, with security review and source/build provenance. This assessment does not authorize publishing one. Ask whether the existing distribution qualifies. |
| Licensing | Root GPL-3.0-only; Island MIT attribution to Rover1218; compose, motion, shapes have MIT/Apache notices; brands include CC0 Simple Icons and LobeHub MIT notices. | Verify every upstream license, resource, trademark/brand permission, vendored component and Cargo dependency for OSI eligibility, compatibility, redistribution and notice obligations. No complete SBOM/license clearance yet. |
| Modified upstreams | README identifies taskbar 0.6.0 at `f8599a83c7216d11eca02cb884f4af203839281f` and Island 1.4.1 at `d593700863bc7b14939ebeab5210da4be3ade865` (Rover1218); GitHub does not mark GOAT as a fork. | Exact upstream repository URLs, commit ancestry, upstream published signed binaries, signature evidence and whether this combined project meets the Foundation's modified-software terms are unverified. A non-fork flag alone does not settle eligibility. |
| Reputation/behavior | Source documents UI customization and system integration. | Independently review behavior, sensitive access, dependency advisories, uninstall and any outstanding detection reports. An antivirus result alone does not establish harmlessness. |
| Build | Windows MSVC Rust workspace, Cargo.lock; CI on windows-2022 with lockfile, clippy/test/build. | Verify clean CI success, versioned artifact and immutable source; pin actions/toolchain, audit dependencies and record provenance. |
| Release workflow | `.github/workflows/release.yml` is manually dispatched, validates version, builds and uploads an unsigned candidate; uses production-release environment. | Verify environment approval settings and branch/tag rules. Do not enable signing or releases until provider approval and authorization. |
| CI permissions | Read-only contents permission was observed; main was reported unprotected by branch endpoint. | Verify repository rulesets, MFA, actual maintainers, required reviews, environment protection and restricted integration credentials. |
| PE metadata | `crates/shell/build.rs` sets product, description, company, file/internal name and copyright; resource build failure only warns, explicit version assignment not observed. | Measure actual PE version fields; select truthful publisher identity, meaningful product and description, enforce the version matching Cargo.toml and fail closed on resource failure. Present static code is not proof of embedded metadata. |
| Binary verification | `scripts/verify.ps1` reads PE architecture, version, product, signature and SHA-256. | Add strict metadata assertions and signature verification for an approved release pipeline; do not rely on stale build-info or presume current binary matches source. |
| Privacy and system changes | README covers trial mode, taskbar recovery and local settings; separate clipboard/privacy controls and network features exist. | Finalize the draft privacy statement, verify opt-in/defaults, disclosure, uninstall and residual-data cleanup on Windows. |
| Signing policy | Proposed root policy. | Confirm roles, MFA, approval, provenance and provider configuration. No certificate, signature, endorsement or approval exists in evidence reviewed. |

## Upstream evidence to collect before application

For both taskbar and Island, record: canonical public repository URL; permalink to the listed original commit; upstream version/release URL; license at that commit; license and attribution differences; proof of upstream signed binaries (download URL, publisher, certificate chain verification, timestamp and SHA-256); and explanation of modifications and visibly attributable fork/derivative relationship. Do not assert the Foundation's fork/repackaging conditions are met without this evidence or written eligibility clarification. If no suitable upstream signed distribution exists, disclose this and ask the Foundation whether it can consider GOAT.

## Proposed code and CI work after blockers are resolved

1. Make build metadata explicit and consistent (file and product version, product name, description, legal copyright and publisher identity). Any Rust/build-script change must follow repository AGENTS.md, including Windows build/verification and execution-state records. No source change is performed in this documentation PR.
2. Add fail-closed PE metadata validation for the clean CI output; record real file version and source commit. On Windows use `(Get-Item .\target\release\goat.exe).VersionInfo`, `Get-AuthenticodeSignature .\target\release\goat.exe` and `Get-FileHash .\target\release\goat.exe -Algorithm SHA256` for evidence; use the artifact path for the actual profile.
3. Verify and pin supported actions by full commit SHA; pin Rust toolchain; retain `cargo --locked` and audit advisory/license results. Require successful checks and review of source and build changes. Record the build run and artifact ID/digest. Never sign the checked-in executable.
4. After approval only, configure the provider's GitHub origin-verification integration and a manual signing policy, using minimum permissions and secrets/OIDC as supported. Restrict it to this repository, reviewed source and authorized environment. No example project IDs, fake certificate names or active signing workflow are added.
5. Verify signed output, timestamp and publisher before any separately authorized release. Record post-sign SHA-256 and immutable provenance; distribute a versioned artifact only after authorization.

## Draft eligibility inquiry / application narrative (English; not submitted)

**Project:** GOAT (proposed public product name; confirm before enrollment)  
**Repository:** https://github.com/hl2802/goat  
**Maintainer:** GitHub account hl2802 (legal identity and contact to be supplied privately)  
**License:** GPL-3.0-only at repository root; additional upstream and asset notices are retained, but the full license inventory is still being verified.  
**Platform:** Windows 11 x64; Rust/MSVC native executable.  
**Purpose:** A desktop productivity application combining a floating taskbar and an Island-style interface for notifications, media, system controls and productivity widgets.

Dear SignPath Foundation team,

I am preparing GOAT for transparent, publicly trusted code signing and would like to clarify its eligibility before a formal application. The public repository combines and modifies existing open-source components, including a taskbar base at commit f8599a83c7216d11eca02cb884f4af203839281f and an Island base attributed to Rover1218 at commit d593700863bc7b14939ebeab5210da4be3ade865. I am verifying their canonical upstream repositories, license obligations and whether their corresponding upstream distributions are signed. I cannot yet provide evidence that the modified-upstream requirements are fulfilled.

The repository currently offers an unsigned executable directly in GitHub; there was no versioned GitHub Release in the audited snapshot. I am preparing evidence of clean GitHub Actions builds, exact source-to-binary provenance, dependency and security review, Windows file metadata, privacy disclosures, and manual signing approval. These controls are planned rather than all implemented.

GOAT interacts with Windows desktop settings, application activity and optional integrations, including clipboard and notification content. I am auditing the actual data handling, consent, defaults and removal/restore behavior and will disclose the findings accurately. I can provide further source, build logs and verification evidence once available.

Could you clarify whether this combined derivative project and existing public unsigned distribution can qualify under your current open-source conditions, and what upstream signing and release history evidence you expect? I will not represent GOAT as accepted by your Foundation or signed by your service unless approval and actual signing have occurred.

Thank you for your time.

## Submission checklist (maintainer)

- [ ] Confirm legal identity/contact, project name, team/roles, MFA, and public project history.
- [ ] Supply canonical upstream URLs, notices, signed-release evidence and any provider eligibility clarification.
- [ ] Complete dependency/asset license inventory, security review, CI verification and binary metadata checks.
- [ ] Verify privacy and consent, system changes, data deletion and uninstall on Windows.
- [ ] Enable and verify branch/environment review controls.
- [ ] Obtain provider clarification on existing distribution and authorize any necessary versioned release separately.
- [ ] Finalize application answers with supporting evidence; submit only when truthful and authorized.

No submission, signing, purchase, merge or publication of software is requested or performed by this PR.

## Verified evidence (2026-12-31)

SignPath Foundation application submitted by the maintainer on 2026-12-31 via https://signpath.org/apply.html (no response yet; not accepted). Release [v0.6.0](https://github.com/hl2802/goat/releases/tag/v0.6.0) is an unsigned pre-release built by GitHub Actions run 52883672737 from commit 1d732fb; its SHA-256 matches SHA256SUMS.txt.

| Item | Result (checked via GitHub API) |
| --- | --- |
| Island upstream | https://github.com/Rover1218/PixelPerch (MIT, not a fork). Commit d593700863bc7b14939ebeab5210da4be3ade865 exists (2026-12-28, merge of PR #434). Upstream publishes releases (latest v1.4.2). |
| Taskbar upstream | **Unresolved.** Commit f8599a83c7216d11eca02cb884f4af203839281f appears in several unrelated GPL-3.0 repositories (for example MajinBarx/leiste), none marked as a fork of another. The maintainer must state the canonical source. |
| Upstream signed binaries | Not checked. |
