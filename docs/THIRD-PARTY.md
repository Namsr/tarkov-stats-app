# Distribution inventory

The project MIT grant applies to the contributors' original code and documentation.
It does not relicense third-party work or grant rights to the game or its marks.
The official Windows app is provided free of charge.

## Standard build only

- The Hideout, [Tarkov.dev SVG maps](https://github.com/the-hideout/tarkov-dev-svg-maps).
  The reduced, desaturated raster tiles in tiles.bgra are adaptations under
  [CC BY-NC-SA 4.0](https://creativecommons.org/licenses/by-nc-sa/4.0/).
  Retain attribution, a license link, modification notices and the same license
  for adaptations. No commercial use of these maps. Review the upstream
  restrictions on cheat tools. See Map-Thumbnails-License.md in the installation.
- Icebreaker and Labyrinth in extra.bgra use separate raster tiles from
  [Tarkov.dev](https://github.com/the-hideout/tarkov-dev/blob/main/src/data/maps.json).
  Sources and transformations are listed in assets/map-thumbnails/LICENSE.md.
  The SVG grant does not establish licensing for those tiles. Obtain permission
  or replace them before public distribution. Review screenshots in docs too.
- The extended NPC alias list (src/killer_names.tsv) and installer/tarkov-stats.ico
  lack documented provenance in this checkout. Confirm rights before redistribution.
- Weapon labels in src/telemetry_weapons_v1.txt are derived from
  [TarkovTracker/tarkovdata](https://github.com/TarkovTracker/tarkovdata/tree/1b9bc2ac).
  The package metadata identifies Thaddeus Bond and declares ISC. No separate
  repository license file was found at this revision. Confirm scope for game data
  before redistribution. The standard build retains the existing dictionary.

## Signing candidate

The signing feature and SigningBuild installer exclude the above assets.
Map markers are generated from geometry. The extended name lookup is unavailable
and shared weapon codes are limited to the built-in normalization cases.
This is a candidate for review. The foundation must assess the whole repository,
including resources excluded from the artifact. Do not assume approval.

## Both builds

- Dependency-Licenses.txt includes the license notices for the locked Windows
  Cargo dependency set, including build tools. MIT is selected where available,
  with the additional Unicode notice where required. Keep the Zlib notices.
- SQLite is bundled via libsqlite3-sys. See https://sqlite.org/copyright.html.
- The installer is generated with Inno Setup 6.7.4 by Jordan Russell and
  Martijn Laan. Keep the tool's built-in credits and URLs.
  https://github.com/jrsoftware/issrc/blob/is-6_7_4/license.txt
- Windows APIs, fonts, OCR, PowerShell and curl are provided by the operating system.
