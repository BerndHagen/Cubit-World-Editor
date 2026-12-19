# <img src="images/cubit-logo.svg" alt="" width="40" align="top"> Cubit

Cubit is a free world editor for Minecraft on Windows. Open a world, fly through it in 3D with the game's own textures, and change it: fill and replace blocks, copy buildings between worlds, shape the land, plant forests, or fix a player's inventory. You need no server, no mods and no commands, and the game does not have to run.

It works with Java worlds from 1.13 to 26.3 and with Bedrock worlds. If you know WorldEdit, you will recognise its patterns, masks and brushes; here you see what you select before you change it.

![A museum of builds seen from above in Cubit: tools along the top, the Fill settings and block palette on the right, the edit history below](images/cubit-view.png)

**Your worlds are safe to try things on.** Edits are only previewed in Cubit until you press Save, with undo and redo, and Cubit backs the world up before it first changes it. See [How Cubit protects your worlds](#how-cubit-protects-your-worlds).

## Install

> [!NOTE]
> The first release, 0.1.0, is being prepared. Until it appears on the [Releases](https://github.com/BerndHagen/Cubit-World-Editor/releases) page, you can [build Cubit from source](#build-from-source).

You need Windows 10 or 11 (64-bit) and a graphics card that supports DirectX 12. Choose one download:

| Download | For |
| --- | --- |
| **Installer** (`…-setup.exe`) | Most people. Adds Cubit to the Start menu; uninstall it in Windows' Settings. |
| **Portable** (`Cubit-…-win-x64.zip`) | Running without installing, such as from a USB drive. Unpack it and start `Cubit.exe`; everything it writes stays in the `data` folder beside it. |
| **Command line** (`Cubit-CLI-…zip`) | [Scripts and servers](#command-line). |

Cubit is not code-signed yet, so Windows may warn about an unknown app when you start it. Choose **More info**, then **Run anyway**. To check your download first, compare it with `SHA256SUMS.txt` on the same page.

Cubit draws worlds with the textures of your installed Minecraft Java Edition. If it isn't installed, Cubit downloads the files it needs from Mojang when you first open a world.

## Your first edit

This fills a part of a world with glass. Nothing is written into the world until the last step.

1. **Close the world in Minecraft.** Cubit does not write to a world the game has open.
2. **Open it in Cubit.** The library lists the worlds in your Minecraft folder. Choose one and press **Open**.
3. **Fly there.** Click the view to look around, then use <kbd>W</kbd> <kbd>A</kbd> <kbd>S</kbd> <kbd>D</kbd>, <kbd>Space</kbd> and <kbd>Shift</kbd>, as in creative mode. <kbd>Esc</kbd> gives the mouse back.
4. **Select a box.** Press <kbd>B</kbd> and drag over the blocks. Drag a face of the box to resize it.
5. **Fill it.** Press <kbd>Shift</kbd>+<kbd>F</kbd>, choose a block from the palette and press **Apply**.
6. **Save, or don't.** <kbd>Ctrl</kbd>+<kbd>Z</kbd> undoes the fill, **Discard** drops every edit, and <kbd>Ctrl</kbd>+<kbd>S</kbd> writes them into the world.

![A box of light blue glass in the world, listed in the history as one unsaved change, with the Save button at the top right](images/cubit-fill.png)

*After step 5: the glass is in the view and in the history, but not yet in the world's files.*

<kbd>F1</kbd> lists every shortcut.

## What you can do

### Find and check your worlds

The library shows each world as a picture taken at its spawn point. From here you open a world, check it for damage, convert it, or restore a backup. Worlds kept elsewhere, server folders included, can be dropped onto the window.

![The library with three worlds; the details of the chosen one on the right, with Check world, World data and Convert](images/cubit-library.png)

### Build and shape

| To… | Use |
| --- | --- |
| select exactly what you mean | box, ellipsoid, cylinder, lasso or magic wand, several at once |
| change blocks | fill and replace with mixed patterns, such as 70% stone bricks and 30% cracked ones |
| limit an edit to certain blocks | WorldEdit's masks: `##logs` for all logs, `>grass_block` for what stands on grass |
| shape terrain | twelve brushes, smoothing, overlays, and WorldEdit's formulas |
| plant | 28 kinds of tree, one at a time or as a mixed forest |
| fix water and lava | drain an area, or settle flowing water and lava into still blocks |
| undo damage | restore only the selected area from a backup, or regenerate it from the world's seed |
| add what the game generates | place a village, a temple or an ore vein with the game's own generator |
| shrink a world | delete chunks, or keep one area and drop the rest |

Regenerating and placing use Minecraft's own server, in a separate temporary world. Cubit downloads it from Mojang the first time, after asking you to accept the Minecraft EULA.

### Move builds between worlds

Copy a build, open another world and paste it, turned or mirrored. Chests keep their contents, and signs and mobs come along. If the other world is an older version or the other edition, Cubit translates the blocks and items and names those it had to replace.

To share a build or use a downloaded one, save and open these files:

| Format | Used by | Open | Save |
| --- | --- | --- | --- |
| `.schem` | WorldEdit, FastAsyncWorldEdit | yes | yes |
| `.litematic` | Litematica | yes | yes |
| `.nbt` | Minecraft's structure blocks | yes | yes |
| `.mcstructure` | Bedrock's structure blocks | yes | yes |
| `.schematic` | MCEdit and old WorldEdit (before 1.13) | yes | no |

### Change settings, players and items

**World data** holds what is not a block: game mode and difficulty, game rules, time and weather, and every player. Move a player who is stuck, give back lost items, or change an item's name and enchantments. The **Inspect** tool does the same in the world for chests, signs, mobs and spawners.

![A player's page: position, health and abilities on the left, the inventory on the right with a named pickaxe and its enchantments](images/cubit-player.png)

### Convert a whole world

**Convert** makes a new world for an older Java version, or for the other edition, and leaves the original alone. The result lists every kind of block that had to be replaced. Maps, statistics, advancements and data packs are not converted. For a *newer* Java version you don't need Cubit: Minecraft upgrades a world when it opens it.

## Which worlds work

| World | Open and look | Edit | Convert to |
| --- | --- | --- | --- |
| Java 1.13 to 26.3 | yes | yes | an older Java version (1.14.4 or later), or Bedrock |
| Java 1.12 | yes | no | Bedrock |
| Java before 1.12 | no | no | Open it in a newer Minecraft first, which upgrades it |
| Bedrock 1.18 and later | yes | yes | Java |
| Bedrock before 1.18 | not tested; worlds before 1.2.13 do not open | not tested | not tested |

Minecraft upgrades a world piece by piece, as players go there, so a world that is years old often still has land from before 1.13. Cubit shows such land from 1.12, leaves older land blank and says so, and changes neither. To edit it, choose **Edit > Optimize World** in Minecraft's world list once, which upgrades the whole world.

Some tools need a certain version: regenerating from the seed works on Java worlds from 1.13, and placing the game's features and structures on Java worlds from 1.19.

Not supported: worlds whose chunks a mod compresses in its own format, and scripts or plugins for Cubit. Compared with WorldEdit, its noise functions and the `#region` and `#clipboard` masks are missing. The [capability inventory](docs/capability-inventory.md) compares Cubit with WorldEdit and Amulet feature by feature.

## How Cubit protects your worlds

- **Nothing is written until you save.** Unsaved edits live in a folder of their own, outside the world, and are still there after a restart.
- **A backup comes first.** Cubit backs the world up before its first change. To go back, choose the world in the library and press **Restore** under Backups.
- **The game and Cubit never write at the same time.** Saving waits while Minecraft or a server has the world open.
- **An interrupted save repairs itself.** If the power fails while saving, no file is left half-written, and Cubit finishes the save when it next sees the world. If you played there in between, what you played is kept.

These promises are tested with Minecraft itself. About fifty [test programs](tools/gate/README.md) edit a world with Cubit, start Mojang's official server on it and ask the server whether every block, chest and mob is where it should be. They cover Java versions from 1.13.2 to 26.3 and the Bedrock server.

Cubit is still new software. Keep your own copy of any world you could not bear to lose.

<details>
<summary><b>Where Cubit keeps its files</b></summary>

| What | Installed app |
| --- | --- |
| Backups | `%LOCALAPPDATA%\Cubit\backups` |
| Unsaved edits | `%LOCALAPPDATA%\Cubit\stages` |
| Settings, pictures and the log | `%APPDATA%\Cubit` |

The portable app keeps all of this in its `data` folder. Uninstalling leaves these folders in place, so your backups are not lost.

</details>

## Common questions

**The Save button waits, or Back up now is greyed out.** The world is still open in Minecraft or on a server. Close it there first.

**My world is not in the library.** Cubit looks in the standard Minecraft folders. For a launcher that keeps worlds elsewhere, press **Add world** or drop the folder onto the window.

**Does it work on a server's world?** Yes, while the server is stopped. If the server keeps the Nether and the End in separate folders, as Paper does, Cubit opens all three as one world.

**A world looks wrong after an edit.** Restore the backup first, then please [open an issue](https://github.com/BerndHagen/Cubit-World-Editor/issues) with the world's version and what you did. Report security problems [privately](SECURITY.md).

## Command line

`cubit.exe` does the same work from scripts. Edits are staged here too and reach the world with `save`:

```sh
# Read every block, item and mob and report damage; this changes nothing
cubit verify "MyWorld"

# Replace all logs in an area, save a copy of a house as a file, then write the edit into the world
cubit stage "MyWorld" replace 0 -64 0 30 100 30 "##logs" stone_bricks
cubit stage "MyWorld" export 0 60 0 30 90 30 house.schem
cubit stage "MyWorld" save

# Convert a structure file for Litematica
cubit structure house.schem house.litematic
```

`cubit help` lists every command.

## Build from source

Install [Rust](https://rustup.rs/) 1.89 or newer and [Node.js](https://nodejs.org/) 24 or newer, then:

```sh
git clone https://github.com/BerndHagen/Cubit-World-Editor.git
cd Cubit-World-Editor/app
npm install
npm run build
npm start
```

For the command line alone, run `cargo build --release` in the main folder; Node.js is not needed. `npm run package` makes the installer and the portable zip.

Cubit's core is written in Rust, in [`crates`](crates); the app around it is Electron and React, in [`app`](app). To contribute, start with [CONTRIBUTING.md](CONTRIBUTING.md). How each part reads and writes worlds is described in [What works today, in detail](docs/what-works.md).

<details>
<summary><b>The crates and their licences</b></summary>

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

</details>

## Licence

The app and the command line are free software under the [GNU GPL, version 3 or later](LICENSE). The other crates can be used in your own tools under [MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE). Cubit's translation between Bedrock and Java blocks builds on [GeyserMC's mappings](https://github.com/GeyserMC/mappings), used under [their MIT licence](crates/cubit-registry/data/bedrock-mappings-LICENSE.txt).

Cubit is not an official Minecraft product. It is not approved by or associated with Mojang or Microsoft, and ships none of the game's textures or models.
