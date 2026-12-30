# Code signing policy (proposed; not yet in effect)

GOAT is currently unsigned. This document proposes controls for a future publicly trusted Windows Authenticode signing process. GOAT has not been accepted by SignPath Foundation, has no verified signing certificate or configured SignPath project, and does not claim to be signed or endorsed by SignPath. No signing service may be activated until eligibility and account ownership are confirmed.

## Scope and responsibilities

- Proposed project owner, administrator and release approver: GitHub maintainer `hl2802`; identity, actual team membership and role assignments must be confirmed before enrollment.
- Only authorized project maintainers may request signatures, and only an authorized release approver may approve them manually. Separate request and approval roles where possible; document any single-maintainer exception with the provider.
- Require MFA for all relevant GitHub and signing-provider accounts. Verify this privately before claiming compliance. Restrict the signing integration to this repository and minimum permissions.
- Review all source, dependency, build pipeline and policy changes; require independent review for contributions from outside the authorized maintainer team. Protect the release branch and tags, enforce required checks, and record review evidence. These controls are proposed, not verified as enabled.

## Signing and verification

1. Sign only clean builds from the reviewed, immutable GOAT source commit on GitHub-hosted runners, after upstream licensing/provenance and security issues have been resolved. Do not sign uploaded local executables, arbitrary third-party binaries, or mutable prebuilt files from `out/`.
2. Pin actions and toolchain versions, use the committed lockfile, run dependency and security checks, tests, and a release build; fail closed on any required check or resource/metadata failure. Record the source commit, versions, CI run and unsigned artifact SHA-256.
3. Use SignPath's supported origin verification and submit only that CI artifact. The authorized approver must verify its origin, result, release version, file list and SHA-256 before approval. Signing requests must never be automatic for untrusted PRs or arbitrary input.
4. Verify the returned Authenticode signature, certificate chain, expected certificate publisher, timestamp, file identity and version. Record the signed file's SHA-256 separately: signing changes its bytes. Reject mismatches. No software release is authorized by this policy alone.
5. Publish signed artifacts only in a separately authorized, immutable versioned release with a checksum, source link and release notes. Document any key/certificate incident, halt signing, contact the provider and notify affected users as appropriate.

The proposed free signing provider is SignPath Foundation; the certificate would be issued to the Foundation, not the individual maintainer. Add its required public credit and signing configuration only once approved and actually in use. No claim is made that unsigned or signed code is free of vulnerabilities, or that signing eliminates SmartScreen warnings.

See [readiness assessment](docs/audit/SIGNPATH_READINESS.md) and [privacy statement](PRIVACY.md).
