# Tarkov Stats

A free, local raid journal for **Escape from Tarkov** on Windows. See where you survived, how a raid ended, and what you earned. No account is needed.

[Download the Windows installer](https://github.com/Namsr/tarkov-stats-app/releases/latest) · 23-second tour: [4K / 60 fps](https://github.com/Namsr/tarkov-stats-app/releases/download/v0.6.1/Tarkov-Stats-4K60.mp4) · [1080p / 60 fps](https://github.com/Namsr/tarkov-stats-app/releases/download/v0.6.1/Tarkov-Stats-1080p60.mp4)

![Journal filtered by date, with map survival, a calendar and recent raids](docs/journal.png)

Pick a map, day, mode or character to filter your history. Open a raid to see the kills, shots, hits, damage and XP the app could recognize. A recorded zero is shown as **0**; missing information is not silently converted to zero.

![A raid showing its combat statistics and XP breakdown](docs/screenshots/raid-statistics.png)

## First raid

1. On 64-bit Windows 10 or 11, download **TarkovStatsSetup.exe** from Releases.
2. Select your language and confirm the Tarkov **Logs** folder the installer found, or choose it manually. A fresh journal starts with new raids.
3. After the raid, visit the result, statistics and XP pages normally. If recognition is enabled, the app reads the visible information locally. Fields the game never showed or the app could not read can remain empty.

Tarkov Stats reads the original game logs without changing them. Your journal stays on this PC. Account sign-in, online sharing and leaderboards are disabled in this version. Automatic GitHub update **checks** are on by default and have their own switch in Settings; downloading and installing an update is your choice. See the [privacy notice](PRIVACY.md).

<details>
<summary>Settings and supported languages</summary>

The app and installer support English and Russian. In Settings you can adjust result recognition and update checks. This is the actual English interface with synthetic demo data, not a mockup.

![Recognition and update settings in the English app](docs/screenshots/settings.png)
</details>

The product tour is recorded with the v0.6.0 demo. The screenshots above are from the current journal.

## Build

On Windows, install a Rust toolchain, a C compiler compatible with that target (for bundled SQLite), Python 3.10+ and Inno Setup 6.7. With a minimal Rust installation, first run `rustup component add rust-docs` for the release toolchain. No installer is needed to explore the demo:

```powershell
cargo run --locked -- --demo --lang en
```

To package a release locally:

```powershell
python installer/prepare-notices.py
ISCC.exe installer/setup.iss
```

The release script builds the Windows executable and prepares the matching dependency notices. The installer is written to `target/installer/TarkovStatsSetup.exe`.

## Credits

The project’s own code is [MIT-licensed](LICENSE). Map artwork, game names and reference data are **not** granted under that license. See [third-party notices](THIRD_PARTY_NOTICES.md) and [map credits](assets/map-thumbnails/LICENSE.md). This is an independent community project, not an official Battlestate Games product.
