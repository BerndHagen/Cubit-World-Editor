# Cubit

Cubit is a free, open-source world editor for Minecraft. It is being built to edit Java and Bedrock worlds on Windows, macOS and Linux without ever damaging them.

Cubit is in early development and cannot edit worlds yet. The first milestone is the world-file engine: reading and writing every chunk exactly as the game stored it.

Cubit is an independent project. It is not an official Minecraft product and is not approved by or associated with Mojang or Microsoft.

## What works today

- `cubit-nbt` reads and writes NBT for Java (big-endian, modified UTF-8) and Bedrock (little-endian, UTF-8). A document written back is byte-for-byte identical to the one read, including compound order, empty-list types, float bit patterns and strings that are not canonically encoded.
- `cubit-anvil` reads and writes Java region files (`.mca`), including external `.mcc` chunks and chunks stored with gzip, zlib, LZ4 (a server option since 1.20.5) or no compression. Unedited chunks are stored with their original compressed bytes.
- `cubit verify <world>` checks a whole world: every chunk, entity file, POI file, `level.dat`, player file and data file must read and write back byte for byte. It never changes the world.
- `cubit info <world>` shows the world's name, version and file counts.
- The desktop app lists the worlds in the Minecraft saves folder and any other folder you add, with their version, game mode, size and chunk count. **Check world** runs the same check as `cubit verify` in the background, with progress, and lists every warning and failure by file and world chunk coordinates. The report can be copied as text.

Not yet supported: chunks compressed by mods with their own algorithm, Bedrock worlds, and any editing.

## Building

Cubit needs [Rust](https://rustup.rs/) 1.88 or newer.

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
```

`npm run ui-check` drives the built app and checks the library and world check end to end. Set `CUBIT_SAVES` to a folder holding copies of worlds; it never touches the real saves folder.

Run `cubit verify` on a copy of a world while the game is closed.

## Layout

| Folder | Contents | Licence |
| --- | --- | --- |
| `crates/cubit-nbt` | NBT codec | MIT or Apache-2.0 |
| `crates/cubit-anvil` | Java region files | MIT or Apache-2.0 |
| `crates/cubit-world` | World discovery, summaries and the world check | MIT or Apache-2.0 |
| `crates/cubit-cli` | The `cubit` command | GPL-3.0-or-later |
| `crates/cubit-node` | Node-API bindings for the desktop app | GPL-3.0-or-later |
| `app` | The desktop app (Electron, React, TypeScript) | GPL-3.0-or-later |

## Licence

The Cubit application, including the command-line tool, is licensed under the [GNU General Public License v3.0 or later](LICENSE). The format libraries under `crates/cubit-nbt`, `crates/cubit-anvil` and `crates/cubit-world` are available under either the [MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE) licence, so other tools can use them.
