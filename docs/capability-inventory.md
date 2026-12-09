# Capability inventory: Cubit against WorldEdit and Amulet

Status on 2026-12-08, at commit 3fd546d; structure files and pasting across versions updated on 2026-12-09. The list compares what Cubit does with what the two reference tools say they do, so the gaps can be planned and closed. **Have** means built and checked in the real app; **partial** means a part of the capability exists; **missing** means not built.

Sources, read in full on 2026-12-08:

- WorldEdit (Java Edition), official command reference: <https://worldedit.enginehub.org/en/latest/commands/>. The page lists commands only; masks, patterns and expressions are on its usage pages, which were not read for this list.
- Amulet Map Editor, its own pages: <https://github.com/Amulet-Team/Amulet-Map-Editor> (README, branch 0.10), <https://www.amuletmc.com/>, <https://www.amuletmc.com/readme>, <https://www.amuletmc.com/python>, <https://www.amuletmc.com/faq>. Amulet documents its headline features only: fill and replace, copy and paste across worlds, versions and editions, deleting chunks, import and export to structure formats (not named), Python operations, and a world converter. Its pages say entities are not supported and that it aims at "every feature that exists in MCEdit Unified".

## Worlds and files

| Capability | Reference | Cubit |
|---|---|---|
| Java worlds 1.13 to 26.3, both chunk layouts, every palette form | Amulet: Java 1.12+ | **Have** (1.12 missing) |
| Bedrock worlds | Amulet: Bedrock 1.7+ | **Missing** |
| Convert a world to another version or edition | Amulet: converter | **Missing** |
| Check a world reads and writes back exactly | (neither) | **Have**, Cubit's own |
| Back up before changing; back up by hand | WorldEdit: snapshots | **Have** |
| Restore a backup from the app; restore only a selection from a backup | WorldEdit `/restore`, `/snapshot` | **Partial**: list in the app, restore with `cubit restore` only |
| Refuse to write while the game holds the world | (neither documents it) | **Have** |
| Edit world settings: `level.dat` (spawn, game rules, time, weather, difficulty, game mode) | MCEdit Unified, Amulet's stated aim | **Missing** |
| Players: list, position, face, open the view there | (neither) | **Have** |
| Players: edit inventory, position, game mode | MCEdit Unified | **Missing** |

## Navigation and view

| Capability | Reference | Cubit |
|---|---|---|
| Fly with game-like controls, speeds, sprint | (game) | **Have** |
| Go to coordinates, to the spawn, to a player | WorldEdit `/jumpto`, `/up`, `/ascend`, `/descend`, `/thru` | **Partial**: a player's place from the library only |
| Bookmarks of places | MCEdit Unified | **Missing** |
| Map of the loaded area (top-down), click to fly | (Cubit idea board) | **Missing** |
| Biome shown under the cursor and as an overlay | WorldEdit `/biomeinfo` | **Missing** |
| Chunk grid and chunk info | WorldEdit `/chunkinfo`, `/listchunks` | **Missing** |
| Xray / cut-away to see inside (hide blocks above a height) | MCEdit Unified | **Missing** |

## Selection

| Capability | Reference | Cubit |
|---|---|---|
| Box by two picks; corners as numbers | WorldEdit `//pos1`, `//pos2`, `//hpos1`, `//hpos2` | **Have** |
| Resize and move the box in the view (face handles, arrow keys) | Amulet, MCEdit | **Have** |
| Expand, contract, shift, outset, inset by an amount in a direction | WorldEdit `//expand`, `//contract`, `//shift`, `//outset`, `//inset`, `//expand vert` | **Partial**: one block at a time by keys; no amounts, no "all directions", no full height |
| Polygon (columns) selection | WorldEdit `//sel poly` | **Have** (lasso) |
| Flood selection of joined blocks of one kind | (WorldEdit tool floodfill is a fill, not a selection) | **Have** (magic wand) |
| Sphere, ellipsoid, cylinder, convex selections | WorldEdit `//sel` selectors | **Missing** |
| Select a chunk, or the chunks of the box | WorldEdit `//chunk` | **Missing** |
| Several boxes at once | Amulet construction format (several boxes) | **Missing** |
| Trim the selection to blocks matching a mask | WorldEdit `//trim` | **Missing** |
| Count blocks, block distribution of the selection or clipboard | WorldEdit `//count`, `//distr`, `//size` | **Partial**: size and volume shown; no counts per block |

## Changing blocks in a region

| Capability | Reference | Cubit |
|---|---|---|
| Fill with a weighted pattern | WorldEdit `//set`; Amulet fill | **Have** |
| Replace with a mask | WorldEdit `//replace`; Amulet replace | **Have** |
| Smooth terrain | WorldEdit `//smooth` | **Have** |
| Stack copies in a direction | WorldEdit `//stack` | **Have** |
| Move region contents | WorldEdit `//move` | **Partial**: cut and paste do it in two steps |
| Walls, faces (outline), hollow | WorldEdit `//walls`, `//faces`, `//hollow` | **Missing** |
| Overlay the surface, naturalize, green, snow, thaw | WorldEdit `//overlay`, `//naturalize`, `/green`, `/snow`, `/thaw` | **Missing** |
| Lines and curves between points | WorldEdit `//line`, `//curve` | **Missing** |
| Forest and flora, Minecraft features and structures | WorldEdit `//forest`, `//flora`, `//feature`, `//structure` | **Missing** |
| Regenerate a region from the seed | WorldEdit `//regen` | **Missing** |
| Deform or generate from an expression | WorldEdit `//deform`, `//generate` | **Missing** |
| Fill a hole, drain a pool, settle water and lava | WorldEdit `//fill`, `//fillr`, `//drain`, `/fixwater`, `/fixlava` | **Missing** |
| Masks beyond a block list: tags, states, expressions, a global mask | WorldEdit masks, `/gmask` | **Partial**: block lists with states |

## Shapes

| Capability | Reference | Cubit |
|---|---|---|
| Sphere, cylinder, cone, pyramid, filled or hollow, placed at a point | WorldEdit `//sphere`, `//cyl`, `//cone`, `//pyramid` and hollow forms | **Missing** (the brush paints spheres and cylinders) |

## Clipboard and structure files

| Capability | Reference | Cubit |
|---|---|---|
| Copy, cut, paste with turn, mirror and air; see-through preview | WorldEdit `//copy`, `//cut`, `//paste`, `//rotate`, `//flip`; Amulet copy and paste | **Have** |
| Entities and block data come with the copy | WorldEdit `-e`, `-b` | **Have** |
| Paste into a world of another version | Amulet: across versions and editions | **Partial**: blocks translated between Java versions 1.13 to 26.3 (renames, changed properties; blocks a version lacks are named and left out); block entity and entity data kept as written, which the game does not upgrade (items do not load intact across 1.20.5); no Bedrock |
| Revolve a copy around an axis | WorldEdit `//revolve` | **Missing** |
| Save and load structure files: `.schem` (Sponge), `.schematic` (MCEdit), `.nbt` (game structures), `.litematic`, `.mcstructure` (Bedrock) | WorldEdit `/schematic`; Amulet "various structure formats" | **Partial**: `.schem` (Sponge 1 to 3), `.nbt` and `.litematic` read and written, in the app and the command line; `.schematic` refused with a reason; `.mcstructure` missing. Not yet checked in WorldEdit or Litematica themselves |
| A library of saved copies | WorldEdit `/schematic list` | **Missing** |

## Tools and brushes

| Capability | Reference | Cubit |
|---|---|---|
| Pencil and sphere or cylinder brush, with fill and smooth | WorldEdit `/brush sphere`, `/brush cylinder`, `/brush smooth` | **Have** |
| Raise and lower, erode, dilate, morph | WorldEdit `/brush raise`, `/brush lower`, `/brush erode`, `/brush dilate`, `/brush morph` | **Missing** |
| Gravity, splatter, snow, extinguish | WorldEdit `/brush gravity`, `/brush splatter`, `/brush snow`, `/brush extinguish` | **Missing** |
| Paint features or forests; clipboard as a brush | WorldEdit `/brush feature`, `/brush forest`, `/brush clipboard` | **Missing** |
| Terrain from a heightmap image | WorldEdit `/brush heightmap` | **Missing** |
| Biome brush | WorldEdit `/brush biome` | **Missing** |
| Flood fill, tree tool, long-range build | WorldEdit `/tool floodfill`, `/tool tree`, `/tool lrbuild` | **Missing** |
| Block info and block state cycler | WorldEdit `/tool info`, `/tool cycler` | **Partial**: hover names the state; no cycler |
| Ruler | (neither) | **Have** |
| Hotbar of blocks | (game) | **Have** |

## Biomes, chunks, entities, data

| Capability | Reference | Cubit |
|---|---|---|
| Set and replace biomes in a region | WorldEdit `//setbiome`, `//replacebiome`, `//generatebiome` | **Missing** |
| Delete chunks so the game regenerates them; prune chunks outside an area | Amulet delete chunks; WorldEdit `/delchunks` | **Missing** |
| List, remove and edit entities | WorldEdit `/remove`, `/butcher`; Amulet: not supported | **Missing** |
| Edit block entity data: chest contents, sign text, spawners | MCEdit Unified | **Missing** |
| NBT editor for any tag | MCEdit Unified | **Missing** |

## History, automation, everything else

| Capability | Reference | Cubit |
|---|---|---|
| Undo, redo, kept across sessions, cancellable jobs | WorldEdit `/undo`, `/redo` | **Have** (staged until saved) |
| Search for a block in the palette by name or tag | WorldEdit `/searchitem` | **Have** |
| Find a block in the world | (MCEdit Unified) | **Missing** |
| Scripts or plugins | WorldEdit CraftScripts; Amulet Python operations | **Missing** |
| Command line | (neither) | **Have** (`cubit stage`, `set-block`, `verify`) |

## What this says

Cubit's base is strong where the two references are weak: exact writing with a check, backups, game-lock safety, staged undo across sessions, and a fast real 3D view. Against WorldEdit's breadth, the clear gaps are, in the order that would help users most:

1. Structure files: `.schem`, `.nbt`, `.litematic`, `.schematic`, `.mcstructure` import and export, with a library.
2. Region operations: walls, faces, hollow, overlay, move, line; selection amounts (expand, contract, shift, outset, inset, full height).
3. Shapes: sphere, cylinder, cone, pyramid, filled and hollow.
4. Navigation: go to coordinates, spawn and players; bookmarks; the map; the chunk grid.
5. Biomes: show, set, replace, brush.
6. World data: `level.dat` settings, players, entities, block entities, an NBT editor.
7. Chunks: delete and prune.
8. Brushes: raise, lower, erode, dilate, gravity, features, heightmap.
9. Restore a backup, or a selection from one, in the app.
10. Bedrock, conversion between versions, scripting.
