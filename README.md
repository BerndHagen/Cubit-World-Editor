# Cubit

Cubit is a free, open-source world editor for Minecraft. It is being built to edit Java and Bedrock worlds on Windows, macOS and Linux without ever damaging them.

Cubit is in early development. It reads and checks worlds from 1.13 to 26.3, and its write path is complete: edits are staged with undo and redo, locked against the game, journalled, backed up and safe against crashes. The app shows worlds in 3D and edits them: select a box with the mouse or by coordinates, fill it or replace blocks in it with a weighted pattern, preview what changes, undo and redo, and save into the world.

Cubit is an independent project. It is not an official Minecraft product and is not approved by or associated with Mojang or Microsoft.

## What works today

- `cubit-nbt` reads and writes NBT for Java (big-endian, modified UTF-8) and Bedrock (little-endian, UTF-8). A document written back is byte-for-byte identical to the one read, including compound order, empty-list types, float bit patterns and strings that are not canonically encoded.
- `cubit-anvil` reads and writes Java region files (`.mca`), including external `.mcc` chunks and chunks stored with gzip, zlib, LZ4 (a server option since 1.20.5) or no compression. Unedited chunks are stored with their original compressed bytes.
- `cubit-chunk` decodes block chunks from 1.13 on into palettes of block states and biomes, height maps, block entities and entities, in both the `Level` layout (1.13 to 1.17) and the flat layout (1.18 and later), and writes them back in place. Palettes are read in every form the game has written, including the 26.3 form that stores a block's default state by its id alone; new states are written in the form of the chunk's version. Fields it does not model, including those of mods, are kept, and an unchanged chunk writes back byte for byte.
- `cubit verify <world>` checks a whole world: every chunk, entity file, POI file, `level.dat`, player file and data file must read and write back byte for byte. Block chunks are also decoded with `cubit-chunk` and encoded again from the model alone, which must give the same bytes. It never changes the world.
- `cubit-world` finds a world's files in both layouts: dimensions in the world folder, `DIM-1` and `DIM1` up to 26.1, and under `dimensions/minecraft/` since then, with player files in `players/data/` and the seed in `data/minecraft/world_gen_settings.dat`.
- `cubit-registry` knows the default state of every block, taken from the official server's data reports by `tools/registry/defaults.mjs`, and, for every version in the test corpus, which blocks the game gives a block entity when it places them, asked of the official server by `tools/registry/block-entities.mjs`. It also has the creative inventory's tabs and their blocks in the game's order for each corpus version, taken by running the game's own code on the client jar (through Mojang's official mappings before 26.1) with `tools/registry/creative-tabs.mjs`; the block palette uses them as its order and categories. Turning and mirroring block states (`crates/cubit-world/src/transform.rs`) is checked against the game's own code for every state of every block with `tools/registry/transforms.mjs`: Cubit gives the game's result everywhere except where the game's is geometrically wrong (double chests, stairs mirrored across their facing, fire and chorus plants, anvils, and old versions' bugs), as the module documents. The 3D view and `set-block` use it for 26.3 chunks: a block stored by its id alone is drawn in its default state, and an edit stores a default state by its id, as the game does.
- `cubit info <world>` shows the world's name, version and file counts.
- `cubit-session` makes writing safe:
  - It holds the world's `session.lock` the way the game does, so Cubit refuses to write while the game or a server has the world open, and the game refuses to open a world Cubit is editing.
  - Every change is a journalled commit: new files are staged in full inside the world's `.cubit` folder, a single rename marks the commit, and files are then replaced atomically. If the process is killed at any point, the next session completes or discards the commit, so every file holds either its old or its new contents.
  - Before a session's first change the whole world is backed up, and after every commit a snapshot records the files that changed. Backups are content-addressed, so each snapshot can restore the complete world while storing only what changed.
- `cubit-assets` reads the game's own block art from the client jar the player has installed; Cubit never ships it. It resolves block states through their variants or multipart rules, merges models with their parents and bakes them into quads with element and block state rotations, uvlock and cull faces, including the 26.1 additions (texture objects with `force_translucent`, shade direction overrides, light emission, multi-axis element rotation). Textures are decoded by its own zip and PNG readers into one texture array; render layers come from the textures' transparency. Water and lava, and blocks the game draws with entity renderers (chests, signs, beds), are reported as such.
- `cubit stage <world> ...` edits in a stage, as the app will: `fill` and `replace` (with a mask) a box with a weighted pattern such as `60%stone_bricks,40%cracked_stone_bricks`, `preview` counts what an operation would change, `undo` and `redo` step through the history, and only `save` writes the staged chunks into the world, through a session. The stage keeps each operation's chunks before and after it on disk, so the history survives a restart, and every step is safe against a crash. Saving refuses when the game changed a region file since its chunks were staged. Edits follow the same rules as `set-block`. Servers of 1.13.2, 1.16.5, 1.21.11 and 26.3 open a world saved this way, with fills across a region border, a replace, an undo and a redo, without a warning, and the world checks byte for byte before and after the game saves it. `paste` copies a box and pastes it elsewhere, turned in quarter turns and mirrored, with its block entities' data and its entities (in the chunks before 1.17, in the `entities` files since): each copy is a new entity, turned with the blocks, and hanging entities move with their wall. In the app the paste shows see-through, turned and mirrored, before it is applied. The same servers find every pasted block in its place and facing, and an armor stand, item frame and two-wide painting summoned by the game in their turned and mirrored places, across a region border, without a warning.
- `cubit set-block <world> <x> <y> <z> <block>` sets one block through such a session, anywhere within the build height: in worlds before 1.18, which leave out sections that are all air, it adds the section. It leaves the chunk's height maps out, so the game computes them by its own rules when it loads the chunk, and treats block entities as the game does when it places a block: a different block takes the old one's data with it (a chest's contents), a block the game gives a block entity gets a fresh one, and the same block in another state keeps its data. Servers of 1.13.2 to 26.3 confirm all three. From 1.14 on, the game is also asked to fit the block and its neighbours to each other when it loads the chunks, across chunk and region borders: fences connect, a chest leaves its partner, as when the game places a block itself. `cubit backups` lists a world's snapshots, `cubit restore` puts one back (backing up the current state first), and `cubit recover` finishes an interrupted change.
- The desktop app's world view is an editor: a tool row (Undo, Redo, Look, Box select, Fill, Replace), an operation inspector with the selection's exact corners, the mask and the weighted pattern, Preview and Apply, and a History panel. Edits are staged and drawn at once; the title row counts unsaved changes, and Save writes them into the world (backed up first, refused while the game has it open) while Discard, after asking, drops them. The Blocks palette lists every block of the world's version with icons drawn from the installed game's textures, full cubes as the game's inventory shows them; search it, pick from it with the mouse or the arrow keys, or middle-click a block in the view; recent blocks stay at hand, and a hotbar of nine slots along the bottom of the view keeps picked blocks where they are, as the game's does: keys 1 to 9 put a slot's block into the pattern, also while flying. Two clicks pick a box's corners; drag a face of the box to resize it, Ctrl+drag to move it, or use the arrow keys and Page Up and Down (Ctrl grows, Alt shrinks). Flying is the game's creative flight: W A S D, Space and Shift to rise and sink, Ctrl to fly faster, scroll for the speed, with the game's speeds and a glide to a stop; the right mouse button looks around. B, L, Shift+F, R, Ctrl+Z, Ctrl+Y, Ctrl+S and Ctrl+Enter are the shortcuts.
- The desktop app lists the worlds in the Minecraft saves folder and any other folder you add, with their version, game mode, size and chunk count. **Check world** runs the same check as `cubit verify` in the background, with progress, and lists every warning and failure by file and world chunk coordinates. The report can be copied as text. The selected world turns slowly on the library's stage, above the list of worlds, seen from its spawn as a player standing there sees it, as the game's title screen turns: the chunks within 8 of the spawn, drawn by the 3D view's renderer from game files already on the computer (selecting a world never downloads any); drag to look around, and it stands still for people who ask for reduced motion. Below it are the players the world has saved (`playerdata/`, `players/data/` since 26.1, and the singleplayer host in `level.dat` before then), named from Paper's player data or the game's `usercache.json`, with their own skin's face (looked up as the game does, from Mojang's session and texture servers, for real accounts only, kept for a day; the only time Cubit contacts a server other than for game files), or else the face the game shows them without one (picked by the game's own rule, checked against its code), and where they last stood; **Open here** starts the 3D view at their eyes, looking where they looked.

Not yet supported: chunks compressed by mods with their own algorithm, Bedrock worlds, and editing beyond single blocks. `set-block` asks the game to recalculate the edited chunk's light and height maps when it loads it; 1.13 has no way to ask for either light or shapes, so a 1.13 edit keeps the light and the neighbours' shapes it had, and new sections get the sky light falling into them from above.

## Building

Cubit needs [Rust](https://rustup.rs/) 1.89 or newer.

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
```

`npm run ui-check` drives the built app and checks the library, the world check and the 3D view end to end. `node scripts/edit-check.mjs [world]` edits a fresh copy of a world through the app (palette, select, preview, apply, undo, redo, discard, save) and finds the saved block after a restart. `node scripts/view-bench.mjs <world name> [distance]` measures how long the 3D view takes to fill, its frame times standing and flying, and the app's memory by process, with the GPU memory the GPU process holds. Set `CUBIT_SAVES` to a folder holding copies of worlds (the check expects BuildMuseum, BuildMuseum2, New World and the corpus world 26.3); it never touches the real saves folder.

Run `cubit verify` on a copy of a world while the game is closed.

### Test corpus

`node tools/corpus/build.mjs` builds the test corpus: a world generated by the official server of each major version from 1.13.2 to 1.21.11 and of 26.1.2, 26.2 and 26.3, plus an LZ4 variant, with the chunks around spawn loaded in all three dimensions. It then runs `cubit verify` on every world. Servers and the Java runtimes they need are downloaded and checked against their published hashes. Running them accepts the [Minecraft EULA](https://aka.ms/MinecraftEULA).

The corpus is kept in `CUBIT_CORPUS`, by default `%LOCALAPPDATA%\Cubit\corpus` on Windows. `--only <id>` builds one world, `--force` regenerates and `--verify-only` checks the existing worlds.

## Layout

| Folder | Contents | Licence |
| --- | --- | --- |
| `crates/cubit-nbt` | NBT codec | MIT or Apache-2.0 |
| `crates/cubit-anvil` | Java region files | MIT or Apache-2.0 |
| `crates/cubit-chunk` | Typed chunk model: blocks, biomes, height maps, entities | MIT or Apache-2.0 |
| `crates/cubit-assets` | Block models, block states and textures from the game | MIT or Apache-2.0 |
| `crates/cubit-registry` | Default block states and block entities of each game version | MIT or Apache-2.0 |
| `crates/cubit-session` | Game lock, write journal and backups | MIT or Apache-2.0 |
| `crates/cubit-world` | World discovery, summaries and the world check | MIT or Apache-2.0 |
| `crates/cubit-cli` | The `cubit` command | GPL-3.0-or-later |
| `crates/cubit-node` | Node-API bindings for the desktop app | GPL-3.0-or-later |
| `app` | The desktop app (Electron, React, TypeScript) | GPL-3.0-or-later |

## Licence

The Cubit application, including the command-line tool, is licensed under the [GNU General Public License v3.0 or later](LICENSE). The libraries under `crates/cubit-nbt`, `crates/cubit-anvil`, `crates/cubit-chunk`, `crates/cubit-assets`, `crates/cubit-registry`, `crates/cubit-session` and `crates/cubit-world` are available under either the [MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE) licence, so other tools can use them.
