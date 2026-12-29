# Cleanup

Cleanup is a native macOS app for finding large files, clearing caches, and removing apps along with their leftover data. It’s written in Rust with [GPUI](https://www.gpui.rs/).

[Download the latest DMG](https://github.com/MaxLaneDev/cleanup/releases/latest) · Apple silicon · macOS 14 or later

![Disk Map showing how folders share disk space, with a size-sorted list on the right](screenshots/disk-map.png)

## Install

1. Open the `.dmg` and drag **Cleanup** to **Applications**. If your previous copy is in `~/Applications`, quit it and replace it in that folder instead.
2. Eject the disk image and open the installed copy.
3. If a folder is unavailable, open **Settings → Disk Access** to check its permissions. Grant Full Disk Access only if you need to scan protected locations.

The release is ad hoc signed, without an Apple Developer ID or notarization. Gatekeeper may block the downloaded app. You can also [build it from source](#build-from-source).

Cleanup follows your macOS language preferences. It uses the first supported language, English or Russian, and defaults to English. To choose a language just for Cleanup, go to **System Settings → General → Language & Region → Applications**, add Cleanup, then reopen it.

## Find large files

Choose **Disk Map**, then select a drive or folder. Click a tile to open a folder, or switch to **List** to see entries too small to draw. **Large Files** lists the largest files below the current folder. Click a file to review its path before removing it.

The map measures allocated blocks. APFS clones can share blocks, so deleting a file may free less space than the map shows. Use **Refresh** to pick up changes made outside Cleanup.

## Clear caches

Select browsers and tools individually, then click **Review Selection** to inspect the proposed actions. Cleanup remembers categories across launches. Unchecking a file during review affects only that run. The rules draw on [mac-cleanup](https://github.com/fwartner/mac-cleanup) without downloading or running its script.

![System Cleanup with individual browser and developer caches selected for review](screenshots/cleanup.png)

## Remove apps and leftovers

In **Apps**, expand a row to inspect related files. Selecting a related file also selects the app. You can review several apps at once. Cleanup asks before quitting a running app and asks again before force-quitting one that has not responded for ten seconds.

**App Leftovers** looks in `~/Library/Application Support` and `/Library/Application Support`. A missing app does not prove that its folder is disposable. Use **Show in Finder** to check for documents, profiles, or files shared with other apps.

## Know what happens before you confirm

**Move to Trash** is the default. Files stay recoverable and continue to occupy space until you empty the Trash. **Delete Permanently** skips the Trash. Emptying the Trash and running external cleanup commands cannot be undone in either mode.

- **Reset Simulators** quits Simulator and runs `simctl shutdown all`. Only after shutdown succeeds does `simctl erase all` erase apps and data on every simulator. Choose **Xcode and Simulator Caches** to keep device data.
- **Docker Cleanup** starts Docker Desktop if needed and runs `docker system prune -af` against the local engine. This removes stopped containers, unused images and networks, and build cache. It keeps volumes.
- **Google Drive Cache** asks to quit the running client before clearing selected caches. Wait for sync to finish first. Offline copies and unsynced changes may be lost.

Cleanup groups operations that need administrator privileges into one macOS authorization request. macOS handles authentication and may ask separately for access to specific folders.

![Settings for appearance, removal behavior, parallel processing, and disk access](screenshots/settings.png)

## Navigation and preferences

| Shortcut | Action |
| --- | --- |
| `⌘[` / `⌘]` | Back / forward in Disk Map |
| `⌘↑` | Open the parent folder |
| `⌘,` | Open Settings |
| `⌘W` | Close the window |

Cleanup restores the last main tab and display. If that display is disconnected, the window opens on the primary display. Pending removals are never restored.

- `~/Library/Application Support/Cleanup/categories` stores selected category IDs.
- `~/Library/Caches/Cleanup/DiskMap` stores folder summaries for quick previews. Cleanup invalidates them after removal.
- macOS stores app preferences under `local.cleanup.desktop`.

## Build from source

Install a current stable Rust toolchain and the Xcode Command Line Tools (`xcode-select --install`). On macOS, run:

```sh
git clone https://github.com/MaxLaneDev/cleanup.git
cd cleanup
cargo test --locked
make app
open target/Cleanup.app
```

Run `make installer` to build a release for the current Mac’s architecture. The script verifies the app signature and disk image, then writes `dist/Cleanup-<version>-<arch>.dmg`. It does not install the app.

## Project layout

| Path | Responsibility |
| --- | --- |
| `src/system` | Cache rules and external commands |
| `src/apps` | Installed apps, related files, and leftover detection |
| `src/cleanup` | Preview, file validation, authorization, and execution |
| `src/disk` | Directory scans, change tracking, and cached summaries |
| `src/ui` | GPUI views, map layout, confirmation, and reports |
| `src/native.rs` | macOS integration and window preferences |
| `src/i18n.rs`, `locales/` | Language selection and translations |
| `packaging/` | App resources, localized privacy prompts, and DMG build script |

[MIT License](LICENSE) © 2026 Max Lane
