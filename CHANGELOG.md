# Changelog

All notable changes to Cubit are listed here, newest first. Versions follow [Semantic Versioning](https://semver.org/); until 1.0, a minor version may change how things work.

## 0.1.0 - 2026-12-19

The first release: a Windows installer and a portable zip of the app, and the `cubit` command line.

### Worlds

- A library of every world in the Minecraft saves folder, the Bedrock game's folders and any folder you add, as pictures or as a list, with version, game mode, size, players and unsaved edits; server worlds whose Nether and End sit beside them open as one world.
- Java worlds from 1.13 to 26.3, and Bedrock worlds from 1.18 on, read and written byte for byte; worlds of 1.12 open read only, as the game's own upgrade to 1.13 leaves them.
- Check world reads every chunk and file and writes it back in memory, listing anything that would not come back the same.
- A backup before the first change of each session, and by hand; whole backups restored from the app, or only a selection of one as an undoable operation.
- Convert a whole world to an older Java version (from 1.14.4) or to the other edition, as a new world: blocks, block data, entities, biomes, settings and players with what they carry.
- Regenerate a selection from the world's seed (Java, from 1.13): the world's own version of the game's server generates the land in a world of Cubit's beside it, and Restore puts it back, blocks, entities and biomes, as one undoable step. Cubit downloads that server and the Java runtime it runs on from Mojang once, after you agree to the Minecraft EULA; it never opens your world.

### The 3D view

- Drawn with the game's own models and textures, from the Minecraft installed or fetched from Mojang once; Cubit ships none of Mojang's art.
- Flight like the game's creative mode, a flying speed to choose or step with the mouse wheel, moves through floors and walls, coordinates, players, bookmarks, a map, the chunk grid and a cut-away.

### Editing

- Box, ellipsoid, cylinder, lasso, convex hull and magic wand selections, several at once; fill, replace, smooth, overlay, hollow, naturalize, fluids, terrain, biomes, formulas, stack, revolve, move, restore and delete chunks; WorldEdit's masks and expressions, and a global mask.
- Copy, cut and paste with turning and mirroring; structure files (`.schem`, `.nbt`, `.litematic`, `.mcstructure`, and MCEdit's `.schematic`) from any game version or edition, with a schematic library that pictures every file of a folder.
- Game feature: the game's own features (trees, ores, lakes, fossils), structures (villages, temples, shipwrecks) and structure templates placed into a selection as it is staged, by the world's own version of the game's server (Java, from 1.19), as one undoable step.
- Pencil and brush, whose strokes show every block they will change while the button is held; shapes, lines and curves; trees and forests; a ruler.
- Inspect any block's state and the data of chests, signs, spawners and mobs in place; remove entities by kind.
- World data: settings, game rules, players, their items and every stored value; Chunk data: everything the game keeps of a chunk.
- Every change staged, with undo and redo that survive a restart; nothing written until you save; saves journalled, refused while the game has the world open.

### Working in the app

- Context menus on worlds, folders, the 3D view and every text field; Del deletes the selected blocks; F1 lists every shortcut.
- The library's details, the inspector and the panel under the view can be resized, and are kept between sessions; nothing is cut off at the smallest window size.

### Known limitations

- Land in an upgraded world that nobody visited since before 1.13 is shown from 1.12 on and not edited; Minecraft's Optimize World upgrades it.
- Windows 10 and 11, 64-bit, only. The installer is not code-signed yet, so Windows SmartScreen may warn before it runs.
- Bedrock worlds in the forms before 1.2.13, Java worlds before 1.12, and chunks compressed by mods with their own algorithm are not read; worlds of 1.12 are not changed.
- Regenerating from the seed and the game's features and structures run the game's own server, so they need a Java world, a connection to Mojang the first time and your agreement to the Minecraft EULA; features and structures need 1.19 or later (its `place` command), and regenerating 1.13 a selection of at most 17 by 17 chunks, which that version's server, without forceload, makes as its spawn area. What a feature or structure would make beyond the selection is left out.
