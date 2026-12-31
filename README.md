# Tarkov Stats

**English** | [Русский](README.ru.md)

[![Code license: MIT](https://img.shields.io/badge/Code_license-MIT-blue.svg)](LICENSE) ![Platform: Windows](https://img.shields.io/badge/Platform-Windows-0078D4.svg) ![Built with Rust](https://img.shields.io/badge/Built_with-Rust-CE422B.svg) ![Status: Beta](https://img.shields.io/badge/Status-Beta-yellow.svg)

## See it in action

[![Tarkov Stats product tour - Track your progress](docs/screenshots/promo-preview.jpg)](https://www.github.com/user-attachments/assets/3744b08c-524d-4108-893e-a0e6db07776b)

<details>
<summary>Watch the 23-second tour (1080p60)</summary>

https://github.com/user-attachments/assets/3744b08c-524d-4108-893e-a0e6db07776b

</details>

*Recorded with the actual v0.6.0 app in demo mode.*

## What is Tarkov Stats?

Tarkov Stats is a free, local raid journal for **Escape from Tarkov** on Windows. Track survival, time in raid, kills, combat performance and XP across maps, days, characters and game modes, whenever the underlying information is available.

![Journal with map survival, a calendar and recent raids](docs/journal.png)

It reads the original game logs without changing them. After a raid, optional Windows screen recognition (OCR) reads result pages locally. Missing fields remain unknown; a recorded zero is displayed as **0**.

![Combat statistics and XP breakdown](docs/screenshots/raid-statistics.png)

## Resource use

On one Windows 11 PC with a Ryzen 7 5800X3D, the isolated journal used about **34-45 MiB of working-set RAM** with 41-10,000 synthetic raids in two 60-second idle samples. Following rapid UI use, it used 41-53 MiB.

The highest measured process CPU reading in four 15-second idle samples was **0.033% of total CPU capacity**. These are demo measurements, not live-game capture or OCR limits.

## Data and privacy

Your journal is stored on your PC under `%LOCALAPPDATA%\TarkovStatsApp`. No account is needed. The current public release, 0.6.1, does not upload raids. This unreleased 0.6.2 candidate supports optional new raid and daily app activity statistics only after your explicit agreement and activation of the verified receiving service. Production contribution remains disabled pending final verification and release approval. Account sign-in and online leaderboards remain disabled. Raid screen images are not saved by default. Automatic GitHub update checks are enabled by default and have their own switch; downloading and installing an update is your choice.

Read the [privacy notice](PRIVACY.md) for what is recorded and how to keep or delete local data.

<details>
<summary>Settings and compact layout</summary>

The app and installer support English and Russian. These screenshots use synthetic demo raid records. The settings preview is illustrative, not the default configuration.

![English recognition and update settings](docs/screenshots/settings.png)

![Compact journal layout](docs/journal-narrow.png)
</details>

## Get the app

1. Open [**Releases**](https://github.com/Namsr/tarkov-stats-app/releases).

   ![Releases link on the repository page](docs/screenshots/releases-link.png)

2. Download **`TarkovStatsSetup.exe`** from a published version.

   ![Installer link in GitHub release Assets](docs/screenshots/release-assets.png)

*Screenshots show the published v0.6.1 release.*

Windows 10 or 11 (64-bit). Confirm the Tarkov Logs folder during setup. A fresh journal starts with new raids.

<details>
<summary>Build from source</summary>

On Windows, install a Rust toolchain, a compatible C compiler for bundled SQLite, Python 3.10+ and Inno Setup 6.7. With a minimal Rust installation, first run `rustup component add rust-docs` for the release toolchain.

Explore the demo with `cargo run --locked -- --demo --lang en`.

To package a release locally:

```powershell
python installer/prepare-notices.py
ISCC.exe installer/setup.iss
```

The first command builds the Windows executable along with matching dependency notices. The installer is written to `target/installer/TarkovStatsSetup.exe`.
</details>

## Credits

Developed by [Namsr](https://github.com/Namsr). The project's own code is [MIT-licensed](LICENSE); artwork and reference data are governed separately. See the [third-party notices](THIRD_PARTY_NOTICES.md) and [map credits](assets/map-thumbnails/LICENSE.md). This is an independent community project, not an official Battlestate Games product.

**Currently in beta.** Watch the repository for updates.
