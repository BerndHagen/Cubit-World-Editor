# Changelog

All notable changes to Cubit are listed here, newest first. Versions follow [Semantic Versioning](https://semver.org/); until 1.0, a minor version may change how things work.

## 0.5.0 - 2026-12-26

Move things by hand in the 3D view, point at a block to set the spawn, and use the keyboard in every field and list. Minecraft 26.4's ice caves now work in Bedrock worlds and in conversions.

### Added

- A paste, the target of a move, a shape and a mob opened in Inspect are moved in the view: drag them by any side, with Ctrl to push or pull. Arrow keys and PgUp or PgDn move them a block, with Ctrl ten. Enter applies, Esc puts back.
- The world spawn is set where you point: right-click a block and choose Set the world spawn here, or use Pick in the view in World data. Players, their respawn points, the axis of Revolve and mobs are placed the same way. World data keeps the change until you save it there, as before.
- Number fields take Up and Down, with Shift or PgUp and PgDn by ten, and with Ctrl by a tenth where a field takes decimals. Esc puts the old value back. Three coordinates pasted into one of X, Y and Z fill all three, also as F3+C copies them in the game.
- World data has undo and redo (Ctrl+Z, Ctrl+Y) for changes not saved yet.
- Lists of places, finds, objects, chunks and raw data work from the keyboard: arrows, Home and End to choose, Enter to go or open, F2 to rename a bookmark, Del to remove it. Rows of buttons where one is chosen are one Tab stop and take the arrows.
- Ctrl and the mouse wheel size the brush. Alt+Left leaves World data and Chunk data.
- What Minecraft 26.4 added is now in Bedrock worlds too: the packed ice, snow, calcite and soulshale blocks, icicles and ice crystals, ice balls, the frostbite and the ice caves. They convert between Java and Bedrock both ways.
- Natural features have the ice caves' own: ice crystals, crevasses, clusters of icicles and large icicles, and the dripstone clusters and large dripstone of dripstone caves.

### Changed

- Biomes of Bedrock worlds are set block by block, as the game keeps them, no longer in cells of 4 by 4 by 4 blocks. Converting between Bedrock and Java 26.4 keeps the biome of every block.
- Converting a world of 26.4 to an older version puts the closest block in place of each new one, such as packed ice for packed ice bricks, and names each in the report. The ice caves become snowy plains.
- A paste, and a structure opened from a file or the library, starts where you are looking instead of waiting for a click. Ctrl+V again takes it to the block under the cursor.

### Fixed

- Converting to Java 1.15, 1.16 or 1.17 could give the land above a cave the cave's biome. It now takes the biome at sea level.
- Inspect outlines the frostbite in its own size.

### Known limitations

- Java worlds from before 1.2 are shown, copied from and converted to Bedrock, but not changed.
- Land from before 1.13 in a newer Java world is shown and not edited; Minecraft's Optimize World upgrades it.
- Conversions leave out boss bars made by command and structures saved by structure blocks. Between Java and Bedrock they also leave out data packs, statistics and advancements, and the skins of player heads. Commands of Bedrock's command blocks stay as they were written on the way to Java.
- Scripts for WorldEdit (CraftScripts) do not run as they are, as they use WorldEdit's own names.
- Windows 10 and 11, 64-bit, only. The installer is not code-signed, so Windows SmartScreen may warn before it runs.

## 0.4.0 - 2026-12-23

Conversions between Java and Bedrock that keep far more: paintings, marks on maps, scoreboards, recipes, and command blocks whose commands Bedrock understands. If you have converted a world between Java and Bedrock, read about the levers below.

### Added

- Converting between Java and Bedrock, and pasting from one into the other, keeps more of what was left out or lost:
  - Paintings: all 47 pictures the two games share, on every wall where they hung.
  - Colours, bold and italics of signs, names, lore and books. Bedrock has no underlined or struck text; the report names what is lost.
  - Bees in their hives, books in chiseled bookshelves, and the patterns of decorated pots, placed or carried.
  - Effects of players and mobs. An armour stand hidden in Java is hidden in Bedrock.
  - Marks on maps: explorer maps of all kinds keep their mark and their kind, and banners show as the green mark Bedrock has, without colour and name.
  - Learned recipes.
  - Commands of command blocks and their minecarts, from Java to Bedrock, in Bedrock's own words: selectors, `execute`, titles and chat messages, items, blocks, effects, scores and most others. What Bedrock has no command for stays as it was written, and the report names it; so do most commands written the way they were before 1.13, which newer Java versions refuse too.

  Checked with the servers of both games, there and back, and looked at in Minecraft for Windows. Bedrock keeps no statistics and advancements in a world and no skins on heads, so these still stay behind.
- Converting a world brings its scoreboard along, to older Java versions and between Java and Bedrock: objectives, scores, where they are shown, and in Java the teams.
- Converting to an older Java version brings data packs and what commands stored along. A pack made for that version goes on working; any other is copied and switched off, and the report names it.
- The report of a conversion names boss bars made by command and structures saved by structure blocks, which are left out.

### Fixed

- Levers on floors and ceilings that face south or east were switched the other way in every conversion, paste and view of a Bedrock world: one that was on came out off. Bedrock worlds converted with an earlier version may have such levers the wrong way round.
- Explorer maps were lost on the way to Bedrock, and the five kinds that came with 26.3 on the way to older Java versions. In those they are plain maps now, with their picture and name.
- Chests of shipwrecks and buried treasures and the jungle temple's dispensers that nobody had opened were empty after converting to Bedrock, as it names their loot otherwise. Minecarts and boats with a chest nobody opened lost theirs.
- A painting copied in a Bedrock world and pasted turned or mirrored kept facing the old way.
- Converting a world to Bedrock stopped with an error where it held an end gateway, a test block or a piston on the move. End gateways come along now, both ways, and lead where they led; the other two, which Bedrock does not have, are replaced and named in the report.
- A world with two mobs of the same id, as crashes and copied region files leave them, could not be converted to Bedrock: the conversion stopped. Both come along now. Three of 34 worlds people had played in were like that.
- End gateways and double slabs of wool and concrete could not be set in Bedrock worlds: Cubit took them for blocks Bedrock does not have, as its commands refuse them. Copies hold them too; what Bedrock really lacks is left out of a paste and named.
- Maps of a dimension the new world does not have, such as one a server added, were left out of conversions to Bedrock and to versions before 1.16, and hung empty in their frames. They keep their picture now, and are locked so the game does not draw other land over it.
- Fire on walls and under ceilings in Java worlds from before 1.13 and in Bedrock worlds is drawn there; it was drawn on the floor. Checked against 400 fires the game's own server placed.
- A script with very many brackets in one another took seconds to be refused.

### Known limitations

- Java worlds from before 1.2 are shown, copied from and converted to Bedrock, but not changed.
- Land from before 1.13 in a newer Java world is shown and not edited; Minecraft's Optimize World upgrades it.
- Conversions leave out boss bars made by command and structures saved by structure blocks. Between Java and Bedrock they also leave out data packs, statistics and advancements, and the skins of player heads. Commands of Bedrock's command blocks stay as they were written on the way to Java.
- Scripts for WorldEdit (CraftScripts) do not run as they are, as they use WorldEdit's own names.
- Windows 10 and 11, 64-bit, only. The installer is not code-signed, so Windows SmartScreen may warn before it runs.

## 0.3.0 - 2026-12-22

Minecraft 26.4, the game's natural features as a brush, and conversions that keep maps and what sets items apart. If you play 26.4, you need this version: 0.2.0 shows no land in such a world.

### Added

- Minecraft 26.4 and 26.4.1. 26.4 stores a biome for each block, where every version since 1.18 kept one for 4 x 4 x 4 blocks, and names how far a chunk is made differently: Cubit 0.2.0 took every chunk of such a world for one not generated yet, so it showed no land and changed nothing. Cubit reads and writes the new form, sets biomes block by block there, draws the 25 new blocks, lists the new items, and converts Bedrock worlds to 26.4.1. Checked with the 26.4.1 server, and against its own upgrade of a 26.3 world: 10,092 chunks without a difference.
- The brush places the game's natural features: 44 kinds, among them boulders, ice spikes, ore veins, geodes, coral, lakes, basalt columns and fallen trees, scattered under a stroke or over a selection (Terrain), or one at a click. Each goes where it belongs: on the ground, in the rock, under water or a roof. Their shapes were compared with thousands the game's own server placed. On the command line `features` and `feature`.
- Flood fill, a stroke of the brush: one click sets the block and every one of its kind joined to it, as far as the radius. On the command line `flood`.
- Copies hold their biomes. A paste, a stack, a move and the brush that stamps the copy set them where you ask for it, `.schem` files keep them, and those of WorldEdit's files are read. Checked with WorldEdit itself in both directions, on 26.3 and 26.4.1.
- Formulas have the rest of WorldEdit's language: the noise functions `perlin`, `voronoi` and `ridgedmulti`, the block numbers from before 1.13 (`type`, `data`, `query`, `queryAbs`, `queryRel`), and a memory (`megabuf`, `closest`). Six new examples use them, among them rolling land, caves and cells of coloured wool. Deform can take its blocks from the copy. WorldEdit and Cubit, given the same nine expressions, make the same blocks. Not included: `gmegabuf` and `gclosest`, which share memory between commands.
- Masks: `#region`, the selection as it was when the mask was set; `#dregion`, the selection there is now; `#clipboard`, the blocks that are still as they were copied.
- Restore from the seed works in worlds from 1.2 to 1.12: the game's own server of that version makes the land anew. A world started in an earlier Minecraft can have it made by that one, as 1.7 made other land than 1.6. Checked for eleven versions: block for block what the game first made, but for decoration whose order it does not repeat. These servers make land in the overworld only, up to 17 by 17 chunks at a time.
- Players of worlds from 1.2 to 1.12 can be changed in World data: place, health, game mode, respawn point, and what they carry, with the items and enchantments their Minecraft has. They are saved in its own form (items by number before 1.8), and what was not changed stays as it was. Before, they were shown only.
- Chunk data changes the chunks of worlds from 1.2 to 1.12: every tag as that Minecraft keeps it, and the blocks of a section by kind. A block set in the same chunk later keeps the changed tags. Checked with the servers of 1.6.4 and 1.12.2.
- Restoring a selection from a backup brings its biomes back too, by today's name where an update renamed them.
- Converting a world brings its maps along, between Java and Bedrock too: what each shows, its scale and place, and every map item in a chest, a frame or an inventory still shows its own map. Bedrock's worlds keep no marks of explorer maps or banners that Cubit could bring over; the report says so. Checked pixel by pixel with the servers of both games; how such a map looks to a Bedrock player nobody has seen yet.
- Converting to an older Java version keeps players' statistics, advancements and learned recipes, under the names that version has for them.
- Items keep what sets them apart between Java and Bedrock, in conversions, pastes and structure files: the kind of a potion or tipped arrow, a stew's effect, a goat horn's sound, an ominous bottle's strength, dyed leather, armour trims, banner patterns, a shield's banner, fireworks, signed books and what a bundle holds. Before, they arrived plain. Checked with the servers of both games, for six Java versions there and back. What the other game has no word for is named in the report.
- Item frames between Java and Bedrock, in conversions, pastes and structure files. Java has them as entities and Bedrock as blocks, and Cubit left them out. In Bedrock worlds, frames can be copied, moved and turned.
- Mobs and items lying about in Bedrock worlds from before 1.8, which tell their kind by number, are shown, copied and converted; Cubit passed over them. Villagers of that time keep their profession.
- `.litematic` files are now checked with Litematica itself, on 26.3 and 26.4.1: it reads each of the game's 1,511 structures from Cubit's files as the game reads the originals, and Cubit reads what Litematica saves.

### Fixed

- With more than a few saved places, the Places list ran out of the bottom of the window instead of scrolling.
- Going through the view's controls with Tab could push the whole window up, its toolbars out of sight, with no way to scroll back.
- When Mojang's server stopped answering while Cubit fetched the game's server or textures, the step hung for minutes and Cancel did nothing. Cancel works at every moment now, and a silent server is an error after seconds.
- The command line ended with a crash message when a program reading its output stopped early, as `cubit info <world> | head` does.
- Chunks a Paper server saved with a biome list beside a section of one biome could not be opened, shown or edited; a world played on such a server could have thousands. Cubit reads them as Minecraft does and writes them back unchanged.
- Worlds saved with the World Downloader mod: they name no version in `level.dat`, so Cubit took them for 1.8 or older. It goes by their chunks now, and edits the empty heights that mod leaves out.
- Worlds of a version's first releases, such as 1.16.1, 1.17 or 1.19, get that version's blocks, items and biomes; Cubit went by the version before and refused blackstone in a world of 1.16.1.
- Fences, glass panes, iron bars, walls, stairs, redstone and tripwire in Java worlds from before 1.13 and in Bedrock worlds are drawn joined as Minecraft joins them. Those worlds don't store how they join, so Cubit works it out from the blocks around them by the game's own rules. Checked against what the game makes of the same places in five worlds people built in: three Java worlds of 1.8 and before, and Bedrock worlds of 1.10 and 1.21.
- Chains as items keep their name between versions from before and after 1.21.9 (`chain` and `iron_chain`): a chest holding chains lost them when it was pasted or converted across that update.
- In a low window the map's biome legend stands beside the map; below it, a legend of four rows hung out of the view.
- Beds brought into a world of 26.2 or later (pasted, imported from a structure file, or copied from land an older version saved) no longer carry the data beds had before; Minecraft logged an error for each such bed as it loaded the chunk.
- Villagers from before 1.14 that never rose a level keep level 0 in newer versions, as Minecraft's upgrade leaves them; Cubit made them level 1.
- What a spawner of before 1.13 spawns is upgraded as an entity, as Minecraft does: a spawner of falling sand gets the sand's block state.
- Attributes of mods (Forge's `forge.swimSpeed`, say) keep their names when a world of before 1.16 is upgraded, as Minecraft keeps them; Cubit renamed them as if they were Minecraft's own.
- Worlds of 1.13's snapshots: wood bark, nether portals, spawners and coral wall fans by their snapshot names take the names Minecraft's upgrade gives them in copies and conversions; the view draws the bark, portals and spawners (a wall fan still shows as a fan on the floor there).
- Check world called a Bedrock world broken where a chunk's list named an entity that has no record; Minecraft drops such a name as it loads the chunk, so it is now counted, not a failure.
- Bedrock 1.18 left stray bits beside some chunks' biomes; such a chunk did not pass Check world, and is now written back exactly as it was.
- Signs and books from before 1.9 with a line in brackets, such as a protection sign's `[Private]`, take the form Minecraft's upgrade gives them, and get their brackets back in an old world. A bare number in brackets (`[26]`, `[5.00]`), which Minecraft's own upgrade loses, stays.
- Written books from before 1.20.5 without a title or pages come into newer versions with the content Minecraft gives them, and keep the text a server's chat filter left.
- Links and commands on signs and in books that 1.21.5 and later refuse, such as a link without `http`, are left out as Minecraft's upgrade leaves them out; before, the newer game could refuse the whole text over one.
- Chunk data and Raw data: a value being typed was lost without a word when the tags were read again at that moment, for example right after Apply or after going to the next chunk and back. It stays now.
- Text from before 1.16 that showed an item or a mob under the pointer comes into 1.21.5 and later as Minecraft's upgrade writes it; Cubit wrote a form the game does not take. Found in a 1.10.2 map.
- A spawner of a mob riding another: the rider's armour, attributes and drop chances are upgraded and brought back like those of the mob it rides. Found in a 1.9.4 map.
- Arrows monsters shot before 1.9 stay ones nobody can pick up when their world is upgraded; Cubit let players take them.
- Player heads from before 1.20.5 come into newer versions with the owner's name as Minecraft's own upgrade gives it: an empty name where none was stored, none where the stored one is no valid player name.

### Known limitations

- Java worlds from before 1.2 are shown, copied from and converted to Bedrock, but not changed. Paintings do not come along into Bedrock.
- Land from before 1.13 in a newer Java world is shown and not edited; Minecraft's Optimize World upgrades it.
- Conversions leave out scoreboards and data packs, and between Java and Bedrock also statistics, advancements, learned recipes and the effects a player has.
- Scripts for WorldEdit (CraftScripts) do not run as they are, as they use WorldEdit's own names.
- Windows 10 and 11, 64-bit, only. The installer is not code-signed, so Windows SmartScreen may warn before it runs.

## 0.2.0 - 2026-12-20

Many more worlds open and can be edited, scripts, and the repair of data that 0.1.0 lost between Minecraft versions. If you copied builds between worlds of different versions with 0.1.0, or converted a world with it, look through the list under Fixed.

### Added

- Scripts (Shift+Y): a script works on the selection as one step that can be undone, with settings of its own as a form. Six come with Cubit: a gradient, lights on every floor, a building aged, a maze, rolling hills and a list of what the chests hold. Others are written in the app or put into a folder, in JavaScript. A script reads and sets blocks, biomes, items, signs and entities, in every world Cubit edits, and reaches nothing else: no files, no network, no other programs. [The guide](docs/scripts.md) tells what one can do. On the command line `cubit script` and `cubit stage ... script`.
- Java worlds from 1.2 to 1.12 are edited: blocks, block data, entities, biomes, copies, schematics, restored backups, settings and game rules, undo and redo as in newer worlds. Cubit shows them by the block names of 1.13 and saves them the way their own Minecraft keeps them, its light with them, and leaves all that was not edited as it was, the blocks of mods too. What a world's Minecraft does not have yet is left out of an edit and named, before it is applied. Their chunks' tags and their players are shown, not changed, and regenerating from the seed needs a world of 1.13 or later.
- Bedrock worlds of every version open and are edited, where before they had to be from 1.18 on: 1.0 and later, and the older form of the Pocket Edition. A chunk no newer version has loaded keeps its form. Below y 0 the game has its land still to make, so nothing is set there, and Cubit says so. An edited chunk needs today's Bedrock.
- Chunk data works on Bedrock worlds: a chunk's chests, signs and other block data and its mobs and items tag by tag, its blocks and biomes by section, and the records the game keeps for itself, which are shown only.
- Every older Java world opens, from Alpha on. Those from before 1.2, which no later game writes, are read only: shown in 3D, searched, counted, copied from, exported and converted to Bedrock. Players and what they carry are shown for every old world, those kept by name up to 1.7.5 included. Land from before 1.12 in a newer world is no longer left blank, and Check world reads the blocks of old chunks too.
- Cubit tells when a newer version is out. It asks GitHub for the latest version number once a day as it starts; About asks at once and turns the daily question off.
- Converting a world from before 1.13 to Bedrock brings its player along.
- `cubit version`.

### Fixed

- Land of a world from before 1.18 that Optimize World or a server's `--forceUpgrade` upgraded and nobody has gone to since could not be edited: Cubit said it was not generated. Converting such a world left it out. It is edited and converted now; only below y 0, where the game has still to make the land, nothing is set, and Cubit says so.

Copies, schematics, restored selections and converted worlds between Minecraft versions lost or misplaced things. Compared with the upgrade of Minecraft itself, over nine real worlds and one of every kind of block, item and mob for each step:

- 1.13's stone slabs became the other kind of stone slab from 1.14 on; they are smooth stone slabs.
- Redstone wires from before 1.16 that ran straight on became dots that power nothing beside them.
- Spawners lost what they spawn across 1.18, player heads their face and beacons their effects across 1.20.5 and 1.20.2, beehives their bees, end gateways their exit and locked containers their lock.
- Items lost attribute modifiers, adventure mode rules, potion and stew effects, the fish in a bucket, a shield's colour, bees, loot tables and the state of their block.
- Mobs lost their attribute modifiers, the bonus they spawned with among them; cats their colour, paintings their picture, and bees, turtles, phantoms, sleeping villagers, thrown and shot things their places and owners.
- Text that does something when clicked or pointed at lost it across 1.21.5.
- Trapped chests of 1.13 and 1.13.1 came empty into later versions.

Bedrock worlds:

- Blocks and items a version before today's saved, in chunks nobody has been to since, read by their names of today: a wool with a colour is red wool. They showed as unknown blocks, and their items as missing.
- A chest filled over with the same chest kept its items, though the edit said they would go.
- `cubit biome-at` reads Bedrock worlds.
- Signs, heads, flower pots and spawners saved by older versions show their text, turn, plant and mob.

Also:

- The 3D view could start inside a tree, or in the Nether inside rock; it starts in the open.
- The player page of a world that is read only offered to change it.
- Attributes a server plugin wrote without `minecraft:`, an allay's range and a stopped record's place come through an upgrade as the game brings them.
- Check world called a healthy Bedrock world broken where the game had left an arrow in the lists of several chunks.

### Known limitations

- In Java worlds from before 1.13 and Bedrock worlds before the latest versions, fences, glass panes, iron bars, walls and redstone are drawn unjoined, as those worlds do not store how they join. Minecraft joins them as it loads the land; nothing is wrong in the world.
- Java worlds from before 1.2 are shown, copied from and converted to Bedrock, but not changed. Paintings do not come along into Bedrock.
- Land from before 1.13 in a newer Java world is shown and not edited; Minecraft's Optimize World upgrades it.
- Scripts for WorldEdit (CraftScripts) do not run as they are, as they use WorldEdit's own names.
- Windows 10 and 11, 64-bit, only. The installer is not code-signed, so Windows SmartScreen may warn before it runs.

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
