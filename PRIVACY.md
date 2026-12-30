<<<<<<< HEAD
# Privacy Policy

Last updated: 2026-12-31. This policy applies to **goat** (`https://github.com/hl2802/goat`), including both the floating taskbar shell and the integrated Dynamic Island.

**Summary:** goat has no user accounts, no advertising, and no telemetry or analytics. The maintainer (`@hl2802`) does not receive any personal data from your device. All application data remains locally on your PC unless you explicitly use an optional online feature.

## Data Stored Locally on Your PC

Application settings and user data are stored locally under `%LOCALAPPDATA%\goat` (with Dynamic Island data in its `Island` subfolder). Using `--try` runs in an isolated temporary directory.

- **Settings & layout preferences:** Stored locally in configuration files.
- **Clipboard history (optional):** Stored locally if enabled; can be cleared or disabled in Settings.
- **Notes, tasks, reminders, calendar URLs, shelf paths, and screen-time statistics (optional):** Stored locally on your PC until you delete them or disable the corresponding feature.
- **Manual backups:** Exported `.goat` backup files are created only when you explicitly request an export and are saved to the location you choose.

For detailed per-feature storage behavior in the Dynamic Island module, see [island/PRIVACY.md](island/PRIVACY.md).

## Optional Network Requests

goat does not send data over the network unless you explicitly enable or trigger one of the following features:

| Service | When it is contacted | Data sent |
| --- | --- | --- |
| [Open-Meteo](https://open-meteo.com) | When weather is enabled with a location you entered | The location/coordinates you entered |
| [Wallhaven](https://wallhaven.cc), [Picsum](https://picsum.photos), [Bing](https://www.bing.com) | When you browse the Wallpapers tab or enable daily wallpaper | The wallpaper category/query you chose |
| [LRCLIB](https://lrclib.net) | Only when "Synced lyrics" is enabled while music plays | Currently playing track title and artist |
| Your calendar provider (Google Calendar, Outlook, etc.) | Only after you add an ICS calendar URL in Settings | Standard HTTP request to the URL you provided |
| [GitHub Releases](https://github.com/hl2802/goat/releases) | When checking for updates | Standard request for latest release metadata |

These external services see your IP address as with any standard web request and are governed by their own privacy policies.

## Contact

For privacy questions, open an issue at `https://github.com/hl2802/goat/issues` (do not include personal or sensitive data in public issues).
=======
# GOAT privacy and system-change statement (draft for maintainer verification)

This draft describes source-level findings for the combined GOAT shell and embedded Island component. It is not a completed privacy audit or a guarantee about a shipped binary. The maintainer must verify the actual behavior, defaults, retention rules and network endpoints for each release before adopting this as the public policy.

## Local data

GOAT stores its main configuration in `%LOCALAPPDATA%\goat`; Island uses its own `Island` subdirectory. Trial mode uses a separate temporary location. Depending on enabled features and permissions, local data may include clipboard history (text, images and files), notification contents, screen-time/application activity, notes, reminders, calendar configuration, screenshots and shelf content, and settings. Exported backups can include personal information: keep them private. The camera/microphone indicators read Windows activity state; recording behavior has not been established by this review.

Both shell and Island have separate privacy and clipboard controls. Existing configurations and fresh installations may differ. The source currently includes enabled-by-default clipboard and AI integration flags and update-check settings. Do not assume that disabling one component disables the other. Review both components' settings before handling sensitive information; disable features not needed and clear/delete their local history and exported backups as appropriate. Retention periods and deletion behavior have not yet been comprehensively verified.

## Network and optional services

Source inspection identifies the following features that can make external requests or open external services:

| Feature | Information potentially involved |
| --- | --- |
| Weather (Open-Meteo) | Selected place, coordinates and normal network request metadata. |
| GitHub contribution/update features | Configured username and repository/release requests. |
| Island wallpaper sources | Image/search requests to configured providers, including Wallhaven, Picsum and Bing. |
| Optional lyrics lookup (LRCLIB) | Track title and artist. |
| Calendar feeds | User-configured feed URL and its request metadata; private feed URLs may contain credentials. |
| Web search and linked services | Search terms or requested page sent to the chosen provider when opened. |
| AI-related tiles and integrations | Local T3, Claude and Codex data/configuration may be read; opening a third-party application or website is subject to that provider's privacy terms. Claude integration setup can modify its local settings file. |

Before finalizing, link the applicable privacy policies for each provider, disclose any automatic external transfers during installation or first-run setup, and provide controls to disable them. External providers may receive IP addresses and other ordinary request metadata under their own policies. No claim of zero telemetry, zero upload, or exhaustive endpoint coverage is made without further verification. The repository's release updater is not configured to automatically install updates; the embedded Island update feed is unset in the inspected configuration. Verify both in the release candidate.

## Windows integration and removal

GOAT can replace/hide the native taskbar when explicitly configured, register startup and install shortcuts for the current Windows account, and integrate with other local software. Review settings and actual prompts before enabling such features. On a new configuration the main app is documented to preserve the Windows taskbar; trial mode is available. Island settings include a startup default whose integrated effect needs verification. All system changes must be disclosed before they occur and be reversible.

Use the README's documented commands for trial mode, quitting and restoring the native taskbar. Review the application settings for disabling startup; verify the actual uninstallation procedure and residual files with the release candidate before publication. Removing an executable alone may not remove saved data or registration. Backup important data before deleting the local application data folder.

## Contact

Use the project's [GitHub repository](https://github.com/hl2802/goat) to request clarification about this draft. Do not share personal data, clipboard contents, access tokens, private calendar URLs or logs containing secrets in public issues. A verified private security/privacy contact and retention/deletion procedure must be established by the maintainer before the policy is finalized.
>>>>>>> 9fada05296ead5c7740f7c023436f59201e1a050
