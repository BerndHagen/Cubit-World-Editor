<p align="center">
  <img src="images/cubit-logo.svg" alt="Cubit Logo" width="128" />
</p>

<h1 align="center">Cubit - Minecraft World Editor</h1>

<p align="center">
  <b>Open your Minecraft worlds in 3D, reshape them, and fix what the game won't let you.</b><br>
  <b>Free and open source, for Java and Bedrock, without a server, mods or commands.</b>
</p>

<p align="center">
  <a href="https://github.com/BerndHagen/Cubit-World-Editor/releases/latest"><img src="https://img.shields.io/github/v/release/BerndHagen/Cubit-World-Editor?style=flat-square&label=Release&color=brightgreen" alt="Latest release"></a>&nbsp;&nbsp;
  <img src="https://img.shields.io/badge/Java%20Edition-1.2%20to%2026.4-62B47A?style=flat-square" alt="Minecraft Java Edition 1.2 to 26.4">&nbsp;&nbsp;
  <img src="https://img.shields.io/badge/Bedrock%20Edition-all%20versions-4C9BD6?style=flat-square" alt="Minecraft Bedrock Edition, all versions">&nbsp;&nbsp;
  <img src="https://img.shields.io/badge/Platform-Windows%2010%20%C2%B7%2011-9f9f9f?style=flat-square" alt="Platform: Windows 10 and 11">&nbsp;&nbsp;
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-GPL--3.0-blue?style=flat-square" alt="License: GPL-3.0"></a>&nbsp;&nbsp;
  <img src="https://img.shields.io/badge/Rust-1.89-B7410E?style=flat-square&logo=rust&logoColor=white" alt="Rust 1.89">&nbsp;&nbsp;
  <img src="https://img.shields.io/badge/Electron-45-47848F?style=flat-square&logo=electron&logoColor=white" alt="Electron 45">
</p>

**Cubit** is a world editor for Minecraft on Windows. It shows a world in 3D with the game's own textures. You fly through it as in creative mode, select an area and change it: fill and replace blocks, copy buildings from one world to another, shape the land, plant forests, or bring back land from the world's seed. It also edits what isn't a block: game rules, chests, signs, mobs, and each player's position, health and items.

You see every change before it counts. Edits stay in Cubit, with undo and redo, until you press **Save**, and the world is backed up before its first change. If you know WorldEdit, its patterns, masks and expressions work here too.

> **[Download Cubit for Windows](https://github.com/BerndHagen/Cubit-World-Editor/releases/latest)** - free, as an installer or a portable zip. See [Install Cubit](#install-cubit).

## Features

**Exploring**

- **World library** with a picture of every world, its version, size, players and backups; add other folders or server worlds by dropping them onto the window
- **3D view** with the game's textures, creative-mode flight, bookmarks, a map, and a cut-away view for looking inside buildings and caves
- **Find and count** any block across a whole world, such as every diamond ore or every chest

**Building**

- **Selections** by box, ellipsoid, cylinder, lasso or magic wand, several at once
- **Fill and replace** with mixed patterns, limited by WorldEdit masks, such as `##logs` for every log
- **Copy and paste** with turning and mirroring: drag the copy into place or nudge it with the arrow keys; chests keep their contents, signs and mobs come along, and biomes too if you want them
- **Scripts:** build a maze, light every cave floor or age a castle with the scripts that come with Cubit, or [write your own](docs/scripts.md)
- **Schematics:** open and save `.schem`, `.litematic`, `.nbt` and `.mcstructure`, open old `.schematic` files, and browse a folder of them as pictures

**Landscape**

- **Twelve terrain brushes** to raise, lower, erode, smooth out and paint the land
- **Trees and forests** of 28 kinds, grown the way the game grows them
- **Natural features** of 50 kinds, such as boulders, icicles, geodes, coral and ore veins, painted with the brush or scattered over a selection
- **Formulas** in WorldEdit's expression language, noise included, for shapes, rolling land and caves
- **Regenerate from the seed:** puts a selection back as the game first made it, caves and ores included
- **Structures:** place a village, a temple or any other structure with the game's own generator

**Worlds and players**

- **Players:** move someone who is stuck, set health and experience, or give back lost items with their names and enchantments
- **World settings:** game rules, difficulty, time, weather and the spawn point
- **Convert** a whole world to an older Java version, or between Java and Bedrock, as a new world with its players, items, maps and scoreboard
- **Shrink** a world by deleting chunks or keeping only the area you choose

## Table of Contents

1. [Getting Started](#getting-started)
   - [Install Cubit](#install-cubit)
   - [Make Your First Edit](#make-your-first-edit)
   - [Controls](#controls)
2. [Supported Worlds](#supported-worlds)
3. [Keeping Your Worlds Safe](#keeping-your-worlds-safe)
4. [Troubleshooting](#troubleshooting)
5. [Command Line](#command-line)
6. [For Developers](#for-developers)
   - [Build from Source](#build-from-source)
   - [Project Structure](#project-structure)
   - [How Cubit Is Tested](#how-cubit-is-tested)
7. [License](#license)
8. [Screenshots](#screenshots)

## Getting Started

### Install Cubit

You need Windows 10 or 11 (64-bit) and a graphics card that supports DirectX 12.

| Download | Use it to |
|----------|-----------|
| `Cubit-<version>-win-x64-setup.exe` | install Cubit with a Start menu entry |
| `Cubit-<version>-win-x64.zip` | run Cubit without installing it, for example from a USB drive: unpack it and start `Cubit.exe` |
| `Cubit-CLI-<version>-win-x64.zip` | use the [command line](#command-line) in scripts |

> Cubit is not code-signed, so Windows SmartScreen may show *"Windows protected your PC"*. Click **More info**, then **Run anyway**. `SHA256SUMS.txt`, next to the downloads, lets you check a file first.

Cubit uses the textures of your installed Minecraft Java Edition. If it isn't installed, Cubit downloads the files it needs from Mojang when you first open a world.

### Make Your First Edit

This fills part of a world with glass. Nothing reaches the world until the last step.

1. Close the world in Minecraft. Cubit never saves into a world that is being played.
2. Choose the world in Cubit's library and click **Open**.
3. Click the view to look around, and fly with **W A S D**, **Space** and **Shift**. **Esc** gives you the mouse back.
4. Press **B** and drag a box over some blocks. Drag a side of the box to resize it.
5. Press **Shift+F**, pick a block on the right and click **Apply**. The result appears in the view and in the history below.
6. Press **Ctrl+S** to save it into the world, or **Ctrl+Z** to undo it.

### Controls

| Key | Action | Key | Action |
|-----|--------|-----|--------|
| **B** / **O** / **M** | Box, lasso, magic wand | **Ctrl+C** / **X** / **V** | Copy, cut, paste |
| **Shift+F** / **R** | Fill, replace | **Ctrl+O** | Schematic library |
| **P** / **U** | Pencil, brush | **Ctrl+G** | Go to coordinates or a player |
| **I** | Inspect a chest, sign or mob | **E** / **Q** | Up or down one floor |
| **Shift+G** | Terrain and forests | **X** | Cut away everything above you |
| **Shift+Y** | Scripts | **Ctrl+F** | Find blocks |
| **Shift+R** | Restore from a backup or the seed | **Arrows**, **PgUp** / **PgDn** | Move a paste or shape one block, with **Ctrl** ten |
| **Right-click** | Menu for a block, such as setting the world spawn there | **F1** | All shortcuts |

## Supported Worlds

| World | View and copy | Edit | Convert to |
|-------|:---:|:---:|------------|
| Java 1.13 to 26.4 | Yes | Yes | Older Java versions from 1.14.4, or Bedrock |
| Java 1.2 to 1.12 | Yes | Yes | Bedrock |
| Java Alpha and Beta, up to 1.1 | Yes | No | Bedrock |
| Bedrock, all versions | Yes | Yes | Java |

- **Old worlds keep their version.** Cubit saves a 1.8 world as a 1.8 world. Blocks that version doesn't have are left out, and Cubit tells you which.
- **Newer worlds played across many versions** often still contain land from before 1.13, because Minecraft only upgrades what players visit. Cubit shows that land but doesn't change it. To edit it, choose **Edit > Optimize World** in Minecraft first.
- **Version limits:** regenerating from the seed needs a Java world from 1.2; before 1.13 it works in the Overworld only. Placing structures needs one from 1.19. Both use Minecraft's own server, which Cubit downloads from Mojang after asking you to accept the Minecraft EULA.
- **Not supported:** plugins, WorldEdit's own CraftScripts, and worlds whose chunks a mod stores in its own compression.

The [capability inventory](docs/capability-inventory.md) compares Cubit with WorldEdit and Amulet in detail.

## Keeping Your Worlds Safe

- **Nothing is written until you save.** Unsaved edits are kept separately and survive closing the app.
- **Every world is backed up** before its first change. To go back, select the world in the library and click **Restore** next to a backup. You can also restore just a selected area.
- **Cubit and Minecraft never write at the same time.** Saving waits while the game or a server has the world open.
- **A power cut doesn't leave broken files.** Cubit finishes an interrupted save the next time it sees the world, and never over something you played in the meantime.

Cubit is new software, so keep your own copy of worlds that matter to you.

| Stored by the installed app | Location |
|-----------------------------|----------|
| Backups | `%LOCALAPPDATA%\Cubit\backups` |
| Unsaved edits | `%LOCALAPPDATA%\Cubit\stages` |
| Settings and log | `%APPDATA%\Cubit` |

Uninstalling keeps these folders. The portable version stores everything in its own `data` folder instead.

## Troubleshooting

| Problem | Solution |
|---------|----------|
| Saving waits, or **Back up now** is disabled | The world is still open in Minecraft or on a server. Close it there. |
| A world is missing from the library | Your launcher may keep worlds in another folder. Click **Add world** or drop the folder onto the window. |
| Part of a newer world can't be changed | That land was last saved before Minecraft 1.13. Use **Optimize World** in Minecraft, as described under [Supported Worlds](#supported-worlds). |
| A server world won't save | Stop the server first. Worlds with separate Nether and End folders, as Paper makes them, open as one. |
| A world looks wrong after an edit | Restore its backup, then [open an issue](https://github.com/BerndHagen/Cubit-World-Editor/issues) with the world's version and what you did. |

Security problems can be [reported privately](SECURITY.md).

## Command Line

`cubit.exe` does the same work in scripts. Edits are collected first and written with `save`:

```sh
# Read every block, item and mob and report damage; changes nothing
cubit verify "MyWorld"

# Replace all logs in an area, then save
cubit stage "MyWorld" replace 0 -64 0 30 100 30 "##logs" stone_bricks
cubit stage "MyWorld" save

# Export an area as a schematic, and convert one for Litematica
cubit stage "MyWorld" export 0 60 0 30 90 30 house.schem
cubit structure house.schem house.litematic
```

`cubit help` lists every command.

## For Developers

### Build from Source

Requires [Rust](https://rustup.rs/) 1.89 or newer and [Node.js](https://nodejs.org/) 24 or newer.

```sh
git clone https://github.com/BerndHagen/Cubit-World-Editor.git
cd Cubit-World-Editor/app
npm install
npm run build
npm start
```

| Command | Result |
|---------|--------|
| `npm run package` (in `app`) | Installer and portable zip in `app/release` |
| `cargo build --release` | The command line alone, in `target/release`; needs no Node.js |
| `cargo test --workspace` | Tests of the core |
| `npm test` (in `app`) | Tests of the interface's logic |

### Project Structure

```text
app/                     Desktop app: Electron, React and TypeScript
app/scripts/             Checks that drive the real app, and the README's screenshots
crates/cubit-world/      Editing, schematics, converting and world data
crates/cubit-session/    Backups, Minecraft's world lock and safe saving
crates/cubit-anvil/      Java region files
crates/cubit-chunk/      Blocks, biomes and entities of a Java chunk
crates/cubit-nbt/        Minecraft's data format
crates/cubit-bedrock/    Bedrock worlds
crates/cubit-leveldb/    The database Bedrock worlds are stored in
crates/cubit-datafix/    Moving data from one game version to another
crates/cubit-registry/   Blocks, items and game rules of every version
crates/cubit-assets/     The game's models and textures
crates/cubit-json/       The game's JSON files
crates/cubit-noise/      The noise functions of WorldEdit's expressions (LGPL)
crates/cubit-mesh/       What the 3D view and the icons draw
crates/cubit-node/       Connects the core to the app
crates/cubit-cli/        The command line
docs/                    How each part works, and the comparison with other editors
tools/gate/              Tests judged by Minecraft's own servers
```

### How Cubit Is Tested

Minecraft itself decides whether Cubit is right. More than fifty [server tests](tools/gate/README.md) change a world with Cubit, start Mojang's official server on it, and ask the server whether every block, item and mob is where it should be. They cover Java versions from 1.2.5 to 26.4.1 and the Bedrock server.

[CONTRIBUTING.md](CONTRIBUTING.md) explains how to report problems and send changes, and [What works today](docs/what-works.md) describes how each part reads and writes worlds.

## License

The app and the command line are distributed under the [GNU General Public License v3.0](LICENSE) or later. `cubit-noise`, a translation of [jlibnoise](https://github.com/RaeASunshine/jlibnoise)'s noise functions, is under the [LGPL v3.0](crates/cubit-noise/COPYING.LESSER) or later. All other crates are also available under [MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE), so you can use them in your own tools. Translating between Bedrock and Java blocks builds on [GeyserMC's mappings](https://github.com/GeyserMC/mappings) ([MIT](crates/cubit-registry/data/bedrock-mappings-LICENSE.txt)).

Cubit is not an official Minecraft product. It is not approved by or associated with Mojang or Microsoft, and it includes none of the game's textures or models.

## Screenshots

Click a picture to see it in full size. They show a server's world, test worlds and an invented player.

<table>
  <tr>
    <th>Cubit - World Library</th>
    <th>Cubit - 3D View</th>
  </tr>
  <tr>
    <td><a href="images/cubit-library.png"><img src="images/cubit-library.png" alt="The library with four worlds and the details of the selected one" width="450"></a></td>
    <td><a href="images/cubit-view.png"><img src="images/cubit-view.png" alt="A Japanese town with a pagoda and cherry trees in the 3D view" width="450"></a></td>
  </tr>
  <tr>
    <th>Cubit - Shapes and History</th>
    <th>Cubit - Cutaway</th>
  </tr>
  <tr>
    <td><a href="images/cubit-dome.png"><img src="images/cubit-dome.png" alt="A glass dome placed over an arena in the desert, listed in the history as unsaved" width="450"></a></td>
    <td><a href="images/cubit-cutaway.png"><img src="images/cubit-cutaway.png" alt="The same town with everything above one height left out, showing the rooms of its houses" width="450"></a></td>
  </tr>
  <tr>
    <th>Cubit - Selecting and Counting</th>
    <th>Cubit - Saved Places</th>
  </tr>
  <tr>
    <td><a href="images/cubit-count.png"><img src="images/cubit-count.png" alt="A box around a dark mansion and the blocks in it, counted by kind" width="450"></a></td>
    <td><a href="images/cubit-places.png"><img src="images/cubit-places.png" alt="A village built into a cliff by the sea, with the list of saved places below" width="450"></a></td>
  </tr>
  <tr>
    <th>Cubit - Map</th>
    <th>Cubit - Forest Planting</th>
  </tr>
  <tr>
    <td><a href="images/cubit-map.png"><img src="images/cubit-map.png" alt="A village in the jungle with the map of its surroundings open" width="450"></a></td>
    <td><a href="images/cubit-forest.png"><img src="images/cubit-forest.png" alt="A forest of cherry, oak and birch trees planted on a hillside" width="450"></a></td>
  </tr>
  <tr>
    <th>Cubit - Schematic Library</th>
    <th>Cubit - Player and Items</th>
  </tr>
  <tr>
    <td><a href="images/cubit-schematics.png"><img src="images/cubit-schematics.png" alt="Schematics shown as pictures in the schematic library" width="450"></a></td>
    <td><a href="images/cubit-player.png"><img src="images/cubit-player.png" alt="A player's position, health, inventory and an enchanted pickaxe" width="450"></a></td>
  </tr>
</table>
