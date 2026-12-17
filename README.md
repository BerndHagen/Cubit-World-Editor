<p align="center">
  <img src="images/cubit-logo.svg" alt="Cubit Logo" width="128" />
</p>

<h1 align="center">Cubit - Minecraft World Editor</h1>

<p align="center">
  <b>See your Minecraft worlds in 3D, build and reshape them, and change their settings, players and items.</b><br>
  <b>Free and open source, and built so that it never damages a world.</b>
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-GPL--3.0-blue?style=flat-square" alt="License"></a>&nbsp;&nbsp;
  <img src="https://img.shields.io/badge/Minecraft-Java%201.13%20to%2026.3-62B47A?style=flat-square" alt="Minecraft versions">&nbsp;&nbsp;
  <img src="https://img.shields.io/badge/Platform-Windows-9f9f9f?style=flat-square" alt="Platform">&nbsp;&nbsp;
  <img src="https://img.shields.io/badge/Rust-1.89-B7410E?style=flat-square&logo=rust" alt="Rust Version">&nbsp;&nbsp;
  <img src="https://img.shields.io/badge/Electron-45-47848F?style=flat-square&logo=electron" alt="Electron Version">&nbsp;&nbsp;
  <img src="https://img.shields.io/badge/Status-In%20development-orange?style=flat-square" alt="Status">
</p>

**Cubit** is a world editor for Minecraft Java Edition. It shows a world in 3D with the game's own textures, lets you select, fill, replace, copy, paste, sculpt and paint it, and edits what the game keeps beside the blocks: the world's settings and game rules, and each player's position, abilities and items. It reads worlds of every version from 1.13 to 26.3, singleplayer saves and server worlds alike.

Every change is staged first, with undo and redo, and is only written when you save. Before the first change Cubit backs the world up, it refuses to write while the game has the world open, and each save is journalled, so a crash or power cut never leaves a world half written.

Cubit is young: version 0.1 is its first release, for Windows. Bedrock Edition worlds can be opened, explored and edited too: blocks, biomes, entities, settings, game rules and players. Cubit is an independent project: it is not an official Minecraft product and is not approved by or associated with Mojang or Microsoft.

## Download

Download the latest version from the [Releases](https://github.com/BerndHagen/Cubit-World-Editor/releases) page:

- **`Cubit-<version>-win-x64-setup.exe`** installs Cubit for your Windows account (or for every account, if you choose), with a Start menu entry; it uninstalls from Windows' Settings.
- **`Cubit-<version>-win-x64.zip`** is the same app to unpack anywhere and run as `Cubit.exe`, without installing. It is portable: it keeps its settings, backups and unsaved edits in the `data` folder beside `Cubit.exe`, so the whole folder can go on a USB drive or to another computer. Delete that folder to have it use your Windows profile, as the installed app does.
- **`Cubit-CLI-<version>-win-x64.zip`** holds `cubit.exe`, the command line, for checking, converting and editing worlds from scripts.

`SHA256SUMS.txt` beside them lists each file's SHA-256, to check a download with `Get-FileHash`. The installer is not code-signed yet, so Windows SmartScreen may say it does not recognise it: choose **More info**, then **Run anyway**.

**Needs** Windows 10 or 11 (64-bit) and a graphics card with DirectX 12 (the 3D view runs on WebGPU). The 3D view draws with the textures of the Minecraft Java Edition you have installed; without it, Cubit fetches the game's files from Mojang once, the first time a world of that version is opened.

**Where Cubit keeps things:** backups in `%LOCALAPPDATA%\Cubit\backups`, unsaved edits in `%LOCALAPPDATA%\Cubit\stages`, settings, pictures and the log in `%APPDATA%\Cubit`, and there, under `game`, the game's servers and Java runtimes Cubit downloads from Mojang to regenerate land, with the worlds it last generated. Uninstalling leaves them, so no backup is lost; delete the folders to remove them.

Before editing a world you care about, it is still wise to keep a copy of your own: Cubit backs a world up before its first change, but it is new software.

## Features

**Worlds**

- **Library** of every world in the Minecraft saves folder and any folder you add, as pictures of the worlds or as a list, with version, game mode, size, players and unsaved edits
- **Server worlds**: where a server such as Paper keeps the Nether and End in folders beside the main world, the three open as one world
- **Check world** reads every chunk and file of a world and writes it back in memory, byte for byte, and lists anything that does not match
- **Backups** before the first change of each session, restorable from the app whole or **a selection at a time**, blocks, their data and entities, even from before the game upgraded the world; the world as it was is kept by name
- **Bedrock worlds** in the library and the 3D view, read exactly and drawn with the Java game's models and textures (their blocks and biomes read as Java 26.3's); Check world and the command line (`cubit info`, `cubit verify`, `cubit block-at`) read them byte for byte. Their blocks and biomes are edited with the same tools as a Java world's and saved into the world's database after a backup, a placed bed or banner keeps its colour and a double chest its pair, a moved chest keeps its contents, entities are copied, moved and cleared with the blocks, a copied rider riding its copied mount, and chunks are deleted for the game to make anew. Entities copied between a Java and a Bedrock world are converted, with their names, health, gear, looks and ages, saddles, chests and what is in them, villagers' professions and trades, and tamed animals given to a player you choose (the data of blocks copied from Java worlds is not converted yet; the Java biomes Bedrock does not have, the void and the End's four, are not offered)

**The 3D view**

- **Drawn with the game's own models and textures**, taken from the Minecraft you have installed; Cubit ships none of Mojang's art
- **Flight like the game's** creative flight, with its speeds; go to coordinates, the spawn or a player; bookmarks, a map, the chunk grid and a cut-away to see inside
- **Moves** up and down a floor, through a wall and onto the block under the cursor

**Converting**

- **Whole worlds** to an older Java version (from 1.14.4) or between Java and Bedrock, as a new world: blocks, chests and signs, mobs, biomes, settings and players with what they carry, with every replaced block named

**Editing**

- **Selections** by box, ellipsoid or cylinder (typed corners or drag handles), lasso, convex hull and magic wand, several at once, with expand, contract and shift
- **Fill and replace** with weighted patterns and WorldEdit's masks (tags, states, neighbours, biomes, expressions) and a global mask over every edit, from a palette of every block of the world's version in the game's inventory order, with a hotbar
- **Copy, cut and paste** with turning and mirroring, block entities and entities included, shown see-through before it is placed
- **Structure files**: open and save `.schem` (Sponge, WorldEdit), `.nbt` (structure blocks), `.litematic` (Litematica) and `.mcstructure` (Bedrock), open MCEdit's `.schematic` from before 1.13, and paste copies made in other game versions or the other edition, translated into the world's: blocks, block entity data, entities and the items in them
- **Shapes, lines and curves** (hollow when thick), stacking, smoothing, hollow and naturalize, filling holes, draining and settling water and lava, and a ruler
- **Formulas**: generate shapes and biomes and deform the land with WorldEdit's expressions, the shape outlined as you type; **revolve** a selection around an axis
- **Terrain brushes**: erode, dilate, morph, raise, lower, gravity, snow, thaw, green, flora, splatter and heightmap, and all but the last two on a **whole selection** at once
- **Trees**: 28 kinds grown as the game grows them, one at a click or a whole forest of mixed kinds on a selection or under the brush
- **Biomes**: set, replace and paint them, and see them on the map
- **Regenerate from the seed**: a selection as the world's own version of the game generates it, land, caves, ores, structures and biomes, made by that version's server in a world of its own and put back as one undoable step
- **Game features and structures**: a tree, an ore vein, a village, a temple or any of the game's structure pieces, placed into the selection by the world's own version of the game's server, by its `place` command (1.19 on)
- **Delete chunks** for the game to generate them anew, or **prune** a world down to an area and the chunks players spent time in
- **Find blocks** in the world by name and state, nearest first, marked in the view, and **count** every block of a selection or the copy
- **Inspect** any block's state, and chests, signs, spawners and mobs in place: a container's items, a sign's text on both sides, a mob's name, place, health and what it wears and holds, a spawner's mob and timing, every tag as a tree; **remove entities** by kind, sparing named ones, pets and villagers

**World data**

- **Settings**: game mode, difficulty, hardcore, commands, the spawn, time, weather and the wandering trader
- **Game rules** of the world's version, in the game's own groups, with their defaults
- **Players**: position, facing, respawn point, health, food, experience and abilities, marked in the 3D view
- **Items** in inventory and ender chest, drawn as the game draws them: put any item in any slot, set its count, name, lore, enchantments, damage and unbreakable
- **Raw data**: every value of every data file as a tree, editable where Cubit has no page for it

**Safety**

- **Staged edits** with undo and redo that survive a restart; nothing is written until you save
- **Game lock**: Cubit will not write while the game or a server has the world open, and the game will not open a world Cubit is saving
- **Journalled saves** that finish or roll back after a crash, so every file holds either its old or its new contents
- **Checked against the game itself**: official servers of each version open the worlds Cubit saves and find every change in place

The [detailed notes](docs/what-works.md) describe how each part reads, writes and checks worlds, and how it was verified.

**Not yet supported:** Bedrock worlds in the forms before 1.2.13, Java worlds from before 1.13 (their schematics open), and chunks compressed by mods with their own algorithm.

## Screenshots

The screenshots below show Cubit on a test world. Cubit is in development, so what you see may change.

<table>
  <tr>
    <th>Library</th>
    <th>3D View</th>
  </tr>
  <tr>
    <td><a href="images/cubit-library.png"><img src="images/cubit-library.png" alt="Cubit Library" width="450"></a></td>
    <td><a href="images/cubit-view.png"><img src="images/cubit-view.png" alt="Cubit 3D View" width="450"></a></td>
  </tr>
  <tr>
    <th>Fill and History</th>
    <th>World Settings</th>
  </tr>
  <tr>
    <td><a href="images/cubit-fill.png"><img src="images/cubit-fill.png" alt="Cubit Fill and History" width="450"></a></td>
    <td><a href="images/cubit-world-data.png"><img src="images/cubit-world-data.png" alt="Cubit World Settings" width="450"></a></td>
  </tr>
  <tr>
    <th>Game Rules</th>
    <th>Player and Items</th>
  </tr>
  <tr>
    <td><a href="images/cubit-game-rules.png"><img src="images/cubit-game-rules.png" alt="Cubit Game Rules" width="450"></a></td>
    <td><a href="images/cubit-player.png"><img src="images/cubit-player.png" alt="Cubit Player and Items" width="450"></a></td>
  </tr>
</table>

## Building

To build Cubit yourself, it needs [Rust](https://rustup.rs/) 1.89 or newer.

```sh
cargo build --release
cargo test --workspace
./target/release/cubit verify "path/to/world"
```

The desktop app also needs [Node.js](https://nodejs.org/) 24 or newer:

```sh
cd app
npm install
npm run build     # builds the core, checks types and bundles the app
npm start
npm run dev       # hot reload while working on the interface
npm test          # unit tests of the interface's logic, run by Node
npm run notices   # the third-party notices a build ships, checked for licences the GPL can take
npm run package   # the installer and the portable zip, in app/release
```

A release is made by pushing a tag `v<version>` that matches the version in `Cargo.toml`, `app/package.json` and a section of [CHANGELOG.md](CHANGELOG.md): the Release workflow runs the tests, builds the installer, the zip and the command line, and leaves them in a draft release to try before publishing it.

`npm run ui-check` drives the built app and checks the library, the world check and the 3D view end to end. `node scripts/edit-check.mjs [world]` edits a fresh copy of a world through the app (palette, select, preview, apply, undo, redo, discard, save) and finds the saved block after a restart. `node scripts/view-bench.mjs <world name> [distance]` measures how long the 3D view takes to fill, its frame times standing and flying, and the app's memory by process, with the GPU memory the GPU process holds. Set `CUBIT_SAVES` to a folder holding copies of worlds (the check expects BuildMuseum, BuildMuseum2, New World and the corpus world 26.3); it never touches the real saves folder. `node scripts/readme-shots.mjs` takes this README's screenshots from the built app on copies of worlds, and `node scripts/icon/make-icon.mjs` draws the app icon and `images/cubit-logo.svg` from the mark's geometry.

Run `cubit verify` on a copy of a world while the game is closed.

### Test corpus

`node tools/structures/fetch.mjs` adds structure files to it: every structure of each corpus server jar, and the test files of FastAsyncWorldEdit and litemapy (GPL, so not kept in this repository).

`node tools/corpus/build.mjs` builds the test corpus: a world generated by the official server of each major version from 1.13.2 to 1.21.11 and of 26.1.2, 26.2 and 26.3, plus an LZ4 variant, with the chunks around spawn loaded in all three dimensions. It then runs `cubit verify` on every world. Servers and the Java runtimes they need are downloaded and checked against their published hashes. Running them accepts the [Minecraft EULA](https://aka.ms/MinecraftEULA).

The corpus is kept in `CUBIT_CORPUS`, by default `%LOCALAPPDATA%\Cubit\corpus` on Windows. `--only <id>` builds one world, `--force` regenerates and `--verify-only` checks the existing worlds.

## Layout

| Folder | Contents | Licence |
| --- | --- | --- |
| `crates/cubit-nbt` | NBT codec | MIT or Apache-2.0 |
| `crates/cubit-anvil` | Java region files | MIT or Apache-2.0 |
| `crates/cubit-chunk` | Typed chunk model: blocks, biomes, height maps, entities | MIT or Apache-2.0 |
| `crates/cubit-json` | Strict JSON for the game's models, block states and text | MIT or Apache-2.0 |
| `crates/cubit-assets` | Block models, block states and textures from the game | MIT or Apache-2.0 |
| `crates/cubit-mesh` | Meshes of chunks for the 3D view | MIT or Apache-2.0 |
| `crates/cubit-registry` | Blocks, items, enchantments, game rules and more of each game version | MIT or Apache-2.0 |
| `crates/cubit-datafix` | Block entity data, entities and items brought from one game version to another | MIT or Apache-2.0 |
| `crates/cubit-session` | Game lock, write journal and backups | MIT or Apache-2.0 |
| `crates/cubit-leveldb` | The LevelDB databases of Bedrock worlds | MIT or Apache-2.0 |
| `crates/cubit-bedrock` | Bedrock worlds: chunk keys, sub-chunks, heightmaps, biomes, `level.dat` | MIT or Apache-2.0 |
| `crates/cubit-world` | World discovery, the world check, world data, structure files and edits | MIT or Apache-2.0 |
| `crates/cubit-cli` | The `cubit` command | GPL-3.0-or-later |
| `crates/cubit-node` | Node-API bindings for the desktop app | GPL-3.0-or-later |
| `app` | The desktop app (Electron, React, TypeScript) | GPL-3.0-or-later |

## Licence

The Cubit application, including the command-line tool, is licensed under the [GNU General Public License v3.0 or later](LICENSE). You may use Cubit for any purpose, study and change its source, and share it, changed or not; whoever passes it on must do so under the same licence and with its source.

The libraries in `crates/`, except `cubit-cli` and `cubit-node`, are available under either the [MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE) licence, so other tools can use them; the table above names each folder's licence.

The tables that read Bedrock blocks and biomes as Java's are derived from [GeyserMC's mappings](https://github.com/GeyserMC/mappings), under the MIT licence kept in [`crates/cubit-registry/data/bedrock-mappings-LICENSE.txt`](crates/cubit-registry/data/bedrock-mappings-LICENSE.txt).
