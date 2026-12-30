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
