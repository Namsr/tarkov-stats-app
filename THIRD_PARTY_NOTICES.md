# Third-party notices and license scope

The MIT license in [LICENSE](LICENSE) is for original Tarkov Stats source code
and original project documentation authored by Namsr and the contributors.
It does not relicense third-party graphics, game/reference data, trademarks or
other material owned by others, nor does it grant permission to represent
a modified build as an official release.

## Map thumbnails

- **The Hideout — Escape from Tarkov SVG Maps Project.** Eleven reduced,
  desaturated raster adaptations of its
  [SVG maps](https://github.com/the-hideout/tarkov-dev-svg-maps/tree/5a8b6115d1c0cf56f2ebaac1a96fa5ae3074d178)
  remain under [CC BY-NC-SA 4.0](https://creativecommons.org/licenses/by-nc-sa/4.0/).
  Retain the creator attribution, indication of changes and that license.
  See the upstream project's published use restrictions.
- Icebreaker and Labyrinth are separate raster sources from Tarkov.dev.
  Neither the SVG atlas license nor the MIT code license establishes rights
  to those raster tiles. No other license is asserted here.

The full map notice, source URLs and CC BY-NC-SA 4.0 legal text are in
[assets/map-thumbnails/LICENSE.md](assets/map-thumbnails/LICENSE.md)
(installed as Map-Thumbnails-License.md).

## NPC reference catalog

`src/killer_names.tsv` contains normalized NPC aliases, transliterations and
faction/group identifiers. Its sources include bot-name and locale tables from
[Single Player Tushonka, commit 731d7a2](https://github.com/SP-Tushonka/server-csharp/tree/731d7a2a4418865c37141862ec5ad2451525f7f8/Libraries/SPTushonka.Server.Assets/SPT_Data/database)
(Archangel; modified from Single Player Tarkov), cross-checks against community
lists and observations of NPCs in raid results.

The pinned source publishes a [CC BY-NC-SA 4.0 license](https://github.com/SP-Tushonka/server-csharp/blob/731d7a2a4418865c37141862ec5ad2451525f7f8/LICENSE).
The source-derived adaptations retain that license to the extent it grants
rights in the materials. The MIT grant does not cover them. The license text
is also included in the map notice linked above. This does not establish that
the source had authority to relicense underlying game content or data from
other parties.

Community reference pages consulted:

- [Glukhar](https://wikiwiki.jp/eft/Glukhar)
- [Shturman](https://wikiwiki.jp/eft/Shturman)
- [Reshala](https://wikiwiki.jp/eft/Reshala)
- [Sanitar](https://wikiwiki.jp/eft/Sanitar)
- [Kollontay](https://wikiwiki.jp/eft/Kollontay)
- [Kaban](https://wikiwiki.jp/eft/Kaban)
- [Raiders](https://wikiwiki.jp/eft/SCAV%E3%83%AC%E3%82%A4%E3%83%80%E3%83%BC)
- [Rogues](https://wikiwiki.jp/eft/%E3%83%AD%E3%83%BC%E3%82%B0USEC)
- [Black Division](https://wikiwiki.jp/eft/BLACK%20DIVISION)
- [RUAF](https://wikiwiki.jp/eft/RUAF)

The [WIKIWIKI terms](https://wikiwiki.jp/pp/policies) do not establish a general
reuse license for outside parties. Listing the references documents provenance,
not blanket permission to redistribute their databases or other content.

## Other third-party material

Reference catalogs and artwork are not relicensed by the project's MIT grant.
This notice does not establish additional redistribution rights for those
materials. The Rust dependencies and the installer tools retain their own
licenses. Escape from Tarkov and third-party names and marks belong to their
respective owners; Tarkov Stats is an independent community project.

The MIT license is not an assertion that the complete distribution is
licensed wholly under MIT.

## Notices in the Windows installation

The installation directory includes the project MIT license (`LICENSE`), this
notice, `Map-Thumbnails-License.md`, the crate inventory with upstream texts
(`licenses/Rust-Crates.txt`), and the build toolchain's Rust standard-library
notices (`licenses/COPYRIGHT-library.html`). The inventory also lists build
tools for completeness. The bundled SQLite engine is
[public domain](https://sqlite.org/copyright.html). The installer is built
with [Inno Setup](https://jrsoftware.org/isinfo.php).
