# Capability inventory: Cubit against WorldEdit and Amulet

Status on 2026-12-08, at commit 7da84f0; structure files, pasting across versions, region operations, shapes, lines, selection amounts, navigation, biomes and the schematic library updated on 2026-12-09; world data, players, moves, hollow, naturalize and Bedrock updated on 2026-12-15, entities and block entities later that day. The list compares what Cubit does with what the two reference tools say they do, so the gaps can be planned and closed. **Have** means built and checked in the real app; **partial** means a part of the capability exists; **missing** means not built.

Sources, read in full on 2026-12-08:

- WorldEdit (Java Edition), official command reference: <https://worldedit.enginehub.org/en/latest/commands/>. The page lists commands only; masks, patterns and expressions are on its usage pages, which were not read for this list.
- Amulet Map Editor, its own pages: <https://github.com/Amulet-Team/Amulet-Map-Editor> (README, branch 0.10), <https://www.amuletmc.com/>, <https://www.amuletmc.com/readme>, <https://www.amuletmc.com/python>, <https://www.amuletmc.com/faq>. Amulet documents its headline features only: fill and replace, copy and paste across worlds, versions and editions, deleting chunks, import and export to structure formats (not named), Python operations, and a world converter. Its pages say entities are not supported and that it aims at "every feature that exists in MCEdit Unified".

## Worlds and files

| Capability | Reference | Cubit |
|---|---|---|
| Java worlds 1.13 to 26.4.1, both chunk layouts, every palette form | Amulet: Java 1.12+ | **Have**; 26.4 with its biome for each block (2026-12-21, `tools/gate/biomes.mjs` asks the game block by block); worlds of 1.2 to 1.12 read and edited (editing 2026-12-20, judged by the servers of eleven versions, `tools/gate/old-edit.mjs`), worlds of Alpha and Beta read only, their reading judged by 26.3's own upgrade (`tools/gate/old-chunks.mjs` and four real worlds); 1.12 (2026-12-16): every chunk read as the game's own upgrade to 1.13.2 leaves it, block for block, block entities, entities and biomes (`tools/gate/flatten.mjs`: 359 chunks, 7.4 million blocks, no difference from the 1.13.2 server's `--forceUpgrade`; chunks 1.12 had not lit, which the game makes anew, shown as 1.12 kept them), drawn with the 1.13.2 game files, counted, found, copied, exported, converted to Bedrock, shown on Chunk data and World data. Shapes the game settles later (fences that join) are drawn as the game settles them (2026-12-20, `cubit_registry::joins`), and stored as the upgrade leaves them. Players edited (2026-12-21, items through `Era::item`). chunk tags edited in the world's own form (2026-12-21, `tools/gate/old-edit.mjs`); land made anew from the seed by the version's own server or an earlier one's (2026-12-21, `tools/gate/regenerate.mjs`), in the overworld |
| Bedrock worlds | Amulet: Bedrock 1.7+ | **Have** (2026-12-12): worlds of 1.18 on (sub-chunk versions 1, 8, 9) read byte for byte and checked by the Bedrock Dedicated Server; shown in the library and the 3D view, read as Java 26.3 blocks; blocks edited in the app and saved into the database (2026-12-13, `tools/gate/bedrock-stage.mjs`: the server finds every edit and takes a moved chest's items), Bedrock block entities carried by copies and moves; the data of placed blocks Bedrock keeps in block entities written (2026-12-13, `tools/gate/bedrock-block-data.mjs`: colours, chest pairs, pots, pistons told by the game); biomes written (2026-12-13, `tools/gate/bedrock-biomes.mjs`: the game, asked through its Script API, tells each written biome, every one of the 62); entities read (2026-12-13, `tools/gate/bedrock-entities.mjs`: the game lists every entity of three loads and Cubit reads each) and copied, moved and cleared with the blocks (`tools/gate/bedrock-entity-edit.mjs`: the game finds each, riders on their copied mounts, ids its own); players read (2026-12-13, `tools/gate/bedrock-players.mjs`, a person joining: position, values and every item as the game tells them) and, with the world's settings and game rules, shown and changed in World data (2026-12-14, `tools/gate/bedrock-world-data.mjs` and `tools/gate/bedrock-player-edit.mjs`, a person joining twice: the game tells every value and item as Cubit wrote it); chunks deleted (2026-12-14, `tools/gate/bedrock-delete.mjs`: the game makes them anew, the land the same as a fresh world's); entities converted between the editions (2026-12-14, `tools/gate/bedrock-entity-convert.mjs`, `bedrock-entity-looks.mjs`, `bedrock-entity-states.mjs`: both games find type, place, name, tags, health, gear, items, riders, looks, ages, owners, inventories, professions and trades); block entities converted between the editions (2026-12-15, `tools/gate/bedrock-block-entities.mjs`: both games find containers slot by slot, signs, banners, lecterns, jukeboxes, campfires, pots, spawners, beacons and crafters; bees in hives, pot sherds and command blocks' commands named); worlds of every older version read and edited (2026-12-20, `tools/gate/bedrock-old.mjs`, `bedrock-upgrade.mjs`, `bedrock-old-items.mjs`) |
| Convert a world to another version or edition | Amulet: converter | **Have** (2026-12-16): a world made anew in a folder of its own for an older Java version (1.14.4 to 26.2) or the other edition, the source only read; blocks, what they hold, entities, biomes, settings and players with what they carry (all of them to an older Java version, one as the host to the other edition); blocks the target lacks become the closest it has, each named with its count; what cannot come along named; each target judged by its own server against the source (`tools/gate/convert.mjs`, `tools/gate/convert-editions.mjs`, `tools/gate/convert-players.mjs`). To a newer Java version the game upgrades a world itself, and Cubit says so. Maps, statistics, advancements and data packs are not converted |
| Check a world reads and writes back exactly | (neither) | **Have**, Cubit's own |
| Back up before changing; back up by hand | WorldEdit: snapshots | **Have** |
| Restore a backup from the app; restore only a selection from a backup | WorldEdit `/restore`, `/snapshot` | **Have** (selection 2026-12-15): whole backups restore in the app (asked first; the world as it was is kept as a backup by name; staged edits dropped); a selection restores from any backup as an undoable operation (the Restore tool, `cubit stage ... restore`): blocks, block entity data and entities, entities still there keeping their UUIDs, chunks the backup lacks left alone, a backup of an older version brought into the world's, Bedrock worlds too; checked by each game (`tools/gate/restore.mjs`). Biomes with it (2026-12-21) |
| Refuse to write while the game holds the world | (neither documents it) | **Have** |
| Edit world settings: `level.dat` (spawn, game rules, time, weather, difficulty, game mode) | MCEdit Unified, Amulet's stated aim | **Have**: World data, Java 1.13 to 26.3 and Bedrock, each checked by the game; the seed read only |
| Players: list, position, face, open the view there | (neither) | **Have** |
| Players: edit inventory, position, game mode | MCEdit Unified | **Have**: one player at a time, values, items with names, lore and enchantments, the respawn point; Java and Bedrock |

## Navigation and view

| Capability | Reference | Cubit |
|---|---|---|
| Fly with game-like controls, speeds, sprint | (game) | **Have** |
| Go to coordinates, to the spawn, to a player | WorldEdit `/jumpto`, `/up`, `/ascend`, `/descend`, `/thru` | **Have**: coordinates (onto the ground without a height), the spawn, every saved player, across dimensions (Places tab, Ctrl+G); floor up and down (E, Q), onto the cursor block (J), through a wall (Shift+J) by the game's collision shapes |
| Bookmarks of places | MCEdit Unified | **Have**: per world, named, in any dimension (Ctrl+D) |
| Map of the loaded area (top-down), click to fly | (Cubit idea board) | **Have**: the loaded land drawn from above with the game's textures, zoom 64 to 1,024 blocks, under the Nether's roof, click to go (Shift+M) |
| Biome shown under the cursor and as an overlay | WorldEdit `/biomeinfo` | **Have**: under the cursor and where the camera is, every version 1.13 on; the map's biome layer with a legend and hover |
| Chunk grid and chunk info | WorldEdit `/chunkinfo`, `/listchunks` | **Have**: grid with sections and region borders (C); the camera's chunk, region file, status, stored size, compression, when written, inhabited time |
| Xray / cut-away to see inside (hide blocks above a height) | MCEdit Unified | **Have**: blocks above a height left out of the view and the map (X) |

## Selection

| Capability | Reference | Cubit |
|---|---|---|
| Box by two picks; corners as numbers | WorldEdit `//pos1`, `//pos2`, `//hpos1`, `//hpos2` | **Have** |
| Resize and move the box in the view (face handles, arrow keys) | Amulet, MCEdit | **Have** |
| Expand, contract, shift, outset, inset by an amount in a direction | WorldEdit `//expand`, `//contract`, `//shift`, `//outset`, `//inset`, `//expand vert` | **Have**: an amount on one side, the four around or every side; full height from the world's own sections |
| Polygon (columns) selection | WorldEdit `//sel poly` | **Have** (lasso) |
| Flood selection of joined blocks of one kind | (WorldEdit tool floodfill is a fill, not a selection) | **Have** (magic wand) |
| Sphere, ellipsoid, cylinder, convex selections | WorldEdit `//sel` selectors | **Have** (2026-12-15): a box selection can be the ellipsoid or upright cylinder inscribed in it (for an odd-sided box WorldEdit's of that radius, checked against its rule), and the lasso's corners their convex hull; in the app |
| Select a chunk, or the chunks of the box | WorldEdit `//chunk` | **Have** (2026-12-15): Whole chunks takes the chunks the box reaches, from the world's lowest height to its highest |
| Several boxes at once | Amulet construction format (several boxes) | **Have** (2026-12-15): Add another keeps a selection of any kind but the magic wand's and starts the next; every operation works on all of them, each block once, and a move takes them along |
| Trim the selection to blocks matching a mask | WorldEdit `//trim` | **Have** (2026-12-15): Trim shrinks the box to the smallest holding the blocks named, or every block but air, for any selection shape and unsaved edits; `cubit stage <world> trim <box> [blocks]` |
| Count blocks, block distribution of the selection or clipboard | WorldEdit `//count`, `//distr`, `//size` | **Have** (2026-12-15): the Count tab counts the selection (any shape, unsaved edits included) or the copy, by block or by state, with each one's share, and finds a block from its row; `cubit stage <world> count <box> [blocks]`, `cubit structure <file> count`; the counts are the game's own (count gate) |

## Changing blocks in a region

| Capability | Reference | Cubit |
|---|---|---|
| Fill with a weighted pattern | WorldEdit `//set`; Amulet fill | **Have** |
| Replace with a mask | WorldEdit `//replace`; Amulet replace | **Have** |
| Smooth terrain | WorldEdit `//smooth` | **Have** |
| Stack copies in a direction | WorldEdit `//stack` | **Have** |
| Move region contents | WorldEdit `//move` | **Have**: one operation with block data and entities, air moved or not, what is left behind chosen, the selection follows |
| Walls, faces (outline), hollow | WorldEdit `//walls`, `//faces`, `//hollow` | **Have**: walls and faces of a box, any thickness; hollow (Shift+H) |
| Overlay the surface, naturalize, green, snow, thaw | WorldEdit `//overlay`, `//naturalize`, `/green`, `/snow`, `/thaw` | **Have** (green and thaw 2026-12-15): overlay with layers, only on chosen surface blocks; naturalize (Shift+N); snow, thaw and green by the brush, on a whole selection (the Terrain mode) and on the command line (`thaw`, `green [coarse]` on a box), WorldEdit's rules, a thaw taking exactly the snow a snow stroke lays; checked by each game (`tools/gate/terrain.mjs`) |
| Lines and curves between points | WorldEdit `//line`, `//curve` | **Have** (curves 2026-12-15): lines through any number of points, WorldEdit's steps, any thickness; Curved (WorldEdit's Kochanek-Bartels spline, run through the points' block centres so it never misses a point's block); hollow thick lines and curves (`-h`); checked by each game (`tools/gate/regions.mjs`) |
| Flora | WorldEdit `//flora` | **Have** (2026-12-16): a share of the ground's columns gets grass and flowers on grass blocks, dead bushes and cacti on sand, as a brush and over a selection (Terrain mode); a cactus only where the game keeps it, which WorldEdit does not see to; every plant judged by the game (`tools/gate/terrain.mjs`) |
| Forest | WorldEdit `//forest` | **Have** (2026-12-16): 28 kinds of tree, huge mushrooms, fungi and chorus among them, each where the version has its blocks, grown by Cubit's own generators whose trees agree block for block with how often the game's have each (`tools/gate/trees.mjs`, 25 kinds, 192 trees each); over any selection or as a brush, several kinds mixed, on the ground each grows on, its leaves' distances right so none decay. Not tried in a Bedrock world by its server |
| Minecraft features and structures | WorldEdit `//feature`, `//structure` | **Have** (2026-12-17): Game feature (Shift+P), Java 1.19 on: one of the version's configured features, structures or structure templates (read from its game files, offered as you type) placed by the world's own version's server with its `place` command into the selection's chunks as staged, in a world of Cubit's; the selection comes back as one undoable step with what the server made in it; the game's own answer when it cannot place it. App `scripts/place-check.mjs` |
| Regenerate a region from the seed | WorldEdit `//regen` | **Have** (2026-12-17): Restore from The seed (Java, 1.13 on) and `cubit game-world` + `cubit stage <world> regenerate`; the world's own version's server, downloaded from Mojang with its Java runtime after the user agrees to the EULA, generates the selection's chunks in a world of Cubit's (the world's settings, data packs and seed, spawn moved there, time and mobs stopped), and the region comes back as one undoable step with its entities and biomes. Gate `tools/gate/regenerate.mjs`; app `scripts/regenerate-check.mjs`. 1.13 has no forceload: the spawn is moved into the selection, whose chunks the spawn area makes, up to 17 by 17 chunks (all 289 whole, checked on the 1.13.2 server); gate PASS 1.13.2, 1.14.4, 1.16.5, 1.18.2, 1.20.6, 1.21.11, 26.3 + negative |
| Deform or generate from an expression | WorldEdit `//deform`, `//generate` | **Have** (2026-12-16): the Formula mode (Shift+T) and `cubit stage <world> generate|deform`, over any selection, WorldEdit's expression language with its variables, loops and `rotate`/`swap`, its coordinates (scaled, from the middle, the world's, from a place), hollow shapes, the shape outlined as it is typed; a deformed chest keeps its items; checked by each game (`tools/gate/formula.mjs`). Since 2026-12-22 also `perlin`, `voronoi` and `ridgedmulti`, the block numbers `type` and `data`, `query`, `queryAbs` and `queryRel`, `megabuf` and `closest`, and deforming from the copy (`-l`), each equal to WorldEdit's own result block for block (`tools/gate/worldedit-formulas.mjs`). Not built: `gmegabuf` and `gclosest`, memory shared between commands |
| Fill a hole, drain a pool, settle water and lava | WorldEdit `//fill`, `//fillr`, `//drain`, `/fixwater`, `/fixlava` | **Have** (2026-12-15): the Fluids mode (Shift+L) and `cubit stage <world> drain|settle <box>` drain water, lava or both to air (with water its bubble columns, kelp and seagrass, and with Dry waterlogged blocks the water blocks hold) or make every flowing block of the selection a source; checked by each Java game (`tools/gate/fluids.mjs`) and by Bedrock (`tools/gate/bedrock-stage.mjs`, the water layer of a slab included). Holes: the magic wand's Hole selects a hole's air from the face clicked, straight down (`//fill`) or under overhangs too (`//fillr`), within a radius of 64 and a depth, for a fill or any other operation; `cubit stage <world> fill-hole`; checked by each game (`tools/gate/hole.mjs`) |
| Masks beyond a block list: tags, states, expressions, a global mask | WorldEdit masks, `/gmask` | **Have** (2026-12-15): WorldEdit's mask language in every mask field, in Find, in Trim and on the command line: block lists with states, `##tag` as each game version holds it, `!`, `#existing`, `#solid`, `#fullcube`, `#surface`, above (`>`), below (`<`) and beside (`~`), shares (`%50`), biomes (`$`), properties (`^[...]`, `^=[...]`) and expressions of x, y and z; a global mask for every edit (`--mask` on the command line); checked by each game (`tools/gate/masks.mjs`). Since 2026-12-22 also `#region`, `#dregion` and `#clipboard`, and in expressions the noise functions and `query` |

## Shapes

| Capability | Reference | Cubit |
|---|---|---|
| Sphere, cylinder, cone, pyramid, filled or hollow, placed at a point | WorldEdit `//sphere`, `//cyl`, `//cone`, `//pyramid` and hollow forms | **Have**: WorldEdit's blocks for spheres, ellipsoids, cylinders and pyramids (checked against its own algorithm); cones by Cubit's own rule; up or down; the exact outline shown before applying |

## Clipboard and structure files

| Capability | Reference | Cubit |
|---|---|---|
| Copy, cut, paste with turn, mirror and air; see-through preview | WorldEdit `//copy`, `//cut`, `//paste`, `//rotate`, `//flip`; Amulet copy and paste | **Have** |
| Entities and block data come with the copy | WorldEdit `-e`, `-b` | **Have**; biomes too where asked (2026-12-21): a copy holds them, a paste, stack, move and the stamping brush set them |
| Paste into a world of another version | Amulet: across versions and editions | **Have**: blocks translated between Java versions 1.13 to 26.3 (renames, changed properties; blocks a version lacks are named and left out); block entities, entities and the items in them brought into the target's form, step by step as the game's DataFixer does, checked against the game's own upgrade (going down, what the older form cannot hold is named and left out); between the editions, blocks, block entities and entities converted (`Clipboard::for_world`, judged by both games in `tools/gate/bedrock-entity-convert.mjs` and `bedrock-block-entities.mjs`) |
| Revolve a copy around an axis | WorldEdit `//revolve` | **Have** (2026-12-16): the Revolve mode (Shift+K) and `cubit stage <world> revolve` repeat the selection to 2 to 360 around an upright axis through or between blocks, block data included, blocks turned to the nearest quarter; odd angles are looked up backwards, so a copy has no holes where WorldEdit's can; checked by each game. Entities and biomes are not copied |
| Save and load structure files: `.schem` (Sponge), `.schematic` (MCEdit), `.nbt` (game structures), `.litematic`, `.mcstructure` (Bedrock) | WorldEdit `/schematic`; Amulet "various structure formats" | **Have**: `.schem` (Sponge 1 to 3), `.nbt`, `.litematic` and `.mcstructure` (Bedrock, versions 1 and 2) read and written, in the app and the command line, converted between the editions with what they hold (2026-12-15, `tools/gate/bedrock-structures.mjs`: the Bedrock server loads Cubit's files made from Java and from its own, the Java server places Cubit's `.nbt` of Bedrock's; structures a Bedrock world keeps listed and exported by `cubit structures`); MCEdit's `.schematic` from before 1.13 read and brought into 1.13.2's form as the game upgrades a 1.12 chunk (2026-12-15, `tools/gate/legacy.mjs`: every block, block entity and entity the same as the game's own upgrade). WorldEdit 7.4.6 itself loads and pastes Cubit's `.schem` and Cubit reads WorldEdit's of versions 2 and 3, blocks, block data, entities and biomes the same (2026-12-21, `tools/gate/worldedit.mjs`). Litematica itself reads all 1,511 of Mojang's structures from Cubit's `.litematic` as the game reads the originals, and Cubit reads what Litematica saves (2026-12-22, `tools/gate/litematica.mjs`) |
| A library of saved copies | WorldEdit `/schematic list` | **Have**: the schematic library (Ctrl+O) lists a folder's `.schem`, `.nbt` and `.litematic` files four folders deep, each as a picture drawn in the open world's version with its size; search, keys, double-click to paste; pictures kept between sessions. Opens on Litematica's or WorldEdit's folder when one exists |

## Tools and brushes

| Capability | Reference | Cubit |
|---|---|---|
| Pencil and sphere or cylinder brush, with fill and smooth | WorldEdit `/brush sphere`, `/brush cylinder`, `/brush smooth` | **Have** |
| Raise and lower, erode, dilate, morph | WorldEdit `/brush raise`, `/brush lower`, `/brush erode`, `/brush dilate`, `/brush morph` | **Have**: WorldEdit's rules on the region a stroke covers; checked by each game, 1.13 to 26.3 |
| Gravity, splatter, snow, extinguish | WorldEdit `/brush gravity`, `/brush splatter`, `/brush snow`, `/brush extinguish` | **Have**: snow only where the game keeps it; splatter seeded so a preview is its result |
| Paint features or forests; clipboard as a brush | WorldEdit `/brush feature`, `/brush forest`, `/brush clipboard` | **Have**: the copy stamped at each click; forests painted (2026-12-16); 44 of the game's natural features (boulders, ice spikes, veins, geodes, coral, lakes, columns, patches, piles, fallen trees and more) painted, scattered over a selection or set one at a click (2026-12-21), made by Cubit itself for every version and edition; 23 kinds judged against the 26.3 server's, block by block (`tools/gate/features.mjs`), the rest the same shapes with other blocks and sizes but for sugar cane and the pond. Any other feature of the game: Place, by the game's own server (1.19 on) |
| Terrain from a heightmap image | WorldEdit `/brush heightmap` | **Have**: PNG, JPEG, WebP, BMP or GIF in the app; PGM on the command line |
| Biome brush | WorldEdit `/brush biome` | **Have** |
| Flood fill, tree tool, long-range build | WorldEdit `/tool floodfill`, `/tool tree`, `/tool lrbuild` | **Have**: the brush's Flood fill sets what is joined to the block clicked at one click (2026-12-21), the magic wand and Fill in two steps and previewed; the pencil reaches as far as the view; the brush's One tree grows one at each click (2026-12-16) |
| Block info and block state cycler | WorldEdit `/tool info`, `/tool cycler` | **Have** (2026-12-15): hover names the state; Inspect shows each property of the block clicked with the values it takes, and a choice sets it as one step, what the block holds kept |
| Ruler | (neither) | **Have** |
| Hotbar of blocks | (game) | **Have** |

## Biomes, chunks, entities, data

| Capability | Reference | Cubit |
|---|---|---|
| Set and replace biomes in a region | WorldEdit `//setbiome`, `//replacebiome`, `//generatebiome` | **Have**: set and replace on any selection, 1.13 to 26.3 (each version's own biome list; whole columns where the game reads by column), checked by each game; `//generatebiome` (2026-12-16) as an expression the Biome mode is held to, and `cubit stage <world> generate-biome` |
| Delete chunks so the game regenerates them; prune chunks outside an area | Amulet delete chunks; WorldEdit `/delchunks` | **Have** (prune 2026-12-15): delete the chunks a selection reaches, or every chunk of the dimension outside it, keeping those players spent at least a given time in (Java's `InhabitedTime`; Bedrock keeps none), checked by each game (`tools/gate/chunks.mjs`, `prune.mjs`, `bedrock-delete.mjs`) |
| List, remove and edit entities | WorldEdit `/remove`, `/butcher`; Amulet: not supported | **Have** for Java (2026-12-15): listed in the Objects tab and outlined in the view, picked by a click; name, place and facing edited, every tag as a tree or notation; removed by kind, sparing named ones, pets and villagers by default, counted first. Bedrock too, by each record (2026-12-15); health and what each wears and holds edited in both editions |
| Edit block entity data: chest contents, sign text, spawners | MCEdit Unified | **Have** for Java (2026-12-15): container slots with items and their details, both sides of signs (text, dye, glow, wax), names; spawners' mob and timing (2026-12-15), other kinds through their tags. Bedrock too: containers of blocks, chest minecarts and boats, signs, spawners, names, raw tags (2026-12-15) |
| NBT editor for any tag | MCEdit Unified | **Have** for the world's data files (Raw data), for block entities and entities (Inspect, Raw data) and for whole Java chunks (2026-12-16, Chunk data: a chunk's blocks and land, its mobs and items and its points of interest as one tree, each tag in plain words, where the chunk is, its version and its sections' layout fixed; a section's blocks and biomes as kinds with counts, each kind replaced at once; one undoable step, `cubit chunk` and `cubit stage ... chunk`, checked by each game in `tools/gate/chunk-data.mjs`). Bedrock chunks likewise (2026-12-20, `tools/gate/bedrock-chunk-data.mjs`) |

## History, automation, everything else

| Capability | Reference | Cubit |
|---|---|---|
| Undo, redo, kept across sessions, cancellable jobs | WorldEdit `/undo`, `/redo` | **Have** (staged until saved) |
| Search for a block in the palette by name or tag | WorldEdit `/searchitem` | **Have** |
| Find a block in the world | (MCEdit Unified) | **Have** (2026-12-15): blocks by name and state in a dimension or the selection, unsaved edits included, counted, the nearest listed and marked in the view, Go to each (`cubit stage ... find`) |
| Scripts or plugins | WorldEdit CraftScripts; Amulet Python operations | **Have** (2026-12-20): scripts in JavaScript's syntax over a selection (Shift+Y, `cubit stage ... script`), with settings as a form, an editor, printed output and six that come with Cubit; blocks, masks, biomes, block data, items, signs and entities of Java and Bedrock worlds; one undoable step; run by Cubit's own interpreter without files, network or other programs, with limits on memory and always cancellable ([guide](scripts.md)). No plugins of native code: such a one could do anything on the computer |
| Command line | (neither) | **Have** (`cubit stage`, `set-block`, `verify`) |

## What this says

Cubit's base is strong where the two references are weak: exact writing with a check, backups, game-lock safety, staged undo across sessions, and a fast real 3D view. Against WorldEdit's breadth, the clear gaps are, in the order that would help users most:

1. Structure files: done (`.schem`, `.nbt`, `.litematic`, `.mcstructure`, `.schematic` read, and the library).
2. Region operations: done (walls, faces, overlay, move, line, curve, hollow, naturalize, green, thaw and selection amounts).
3. Shapes: done.
4. Navigation: done.
5. Biomes: done.
6. World data: editing entities and block entities in place (settings, game rules, players with items, the respawn point and Raw data done).
7. Chunks: done (delete, prune, and every stored tag of a Java chunk on Chunk data).
8. Brushes: done (raise, lower, erode, dilate, morph, gravity, snow, splatter, extinguish, heightmap, stamping the copy, forests and single trees, features, flood fill, flora and the state cycler).
9. Backups: done (whole worlds and selections).
10. Scripting: done.
11. Java before 1.13: land of the Nether and the End from the seed (the rest done).
