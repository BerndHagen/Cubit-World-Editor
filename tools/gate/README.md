# Server gates

Each gate stages edits with Cubit on a fresh copy of a corpus world, saves
them, and has that version's own server check the result: every edit where
it belongs (`execute if block`, `execute if data`, entity selectors), no
warnings or errors in the server log, and `cubit verify` reading every chunk
back exactly before and after the game saved the world.

| Gate | What it stages |
|---|---|
| `stage.mjs` | Fills with a weighted pattern, a replace, undo and redo, fences that must join (1.14 on) |
| `paste.mjs` | A copy pasted turned and mirrored across a region border, block entities included |
| `entities.mjs` | A copy with an armor stand, item frame and painting the game placed, pasted turned and mirrored both ways |
| `tools.mjs` | Brush, lasso, magic wand, stack and smoothing, through the app's native module |
| `regions.mjs` | A sphere, a hollow sphere, a cylinder, a cone, a hollow pyramid, walls, faces two thick, a line, a curve through three points (its middle and end points' blocks found), a hollow line three thick (its inside empty) and an overlay, each of its own wool, counted by the game; a chest with diamonds and an armor stand moved |
| `datafix.mjs` | Block entities, entities and items an older version built, exported, imported into the world after the newer server upgraded it, and compared with the game's own upgrade of the same box (pairs such as `1.16.5:26.3`, from `1.13.2`): among them a villager, a zombie villager and a tamed ocelot (1.14's villager data and cats), lore and block items' data (1.14), and an explorer map (decorations by name in 1.20.5, its own item in 26.3). The donkey's chest from 1.19.4 to 1.20.6 differs: the game moves its slots twice and loses what that puts below the first, as the note in the file says of 1.21.5 |
| `mixed.mjs` | A world whose chunks two versions saved, as every world played since an update is (pairs such as `1.19.4:1.21.11`, the older from 1.14): land the newer version went to and land it did not, copied into each other and into itself; the newer server finds 23 diamonds and a named, enchanted sword in each chest, the sign's text, a plant renamed in 1.20.3, a wall's sides, and a minecart taken out of the old land gone; negative: discarded |
| `biomes.mjs` | Biomes set, and replaced only where they are one biome; the game says which is where (`execute if biome` from 1.19.3, a data pack's predicates from 1.15), and before 1.15 Cubit reads back what the game wrote |
| `structures.mjs` | The game's igloo and end city ship imported from its jar and compared with the game's own placement; Cubit's `.nbt` loaded by a structure block; each version's export translated into the others (blocks required, chest contents and entities across versions reported) |
| `brushes.mjs` | One scene per terrain brush through `cubit stage brush`: erode takes a spike off thick ground and leaves the ground, dilate fills a pit, raise and lower move the ground's top by one, gravity drops a floating gold block onto the ground, snow lays a layer and freezes still water, splatter with decay 0 fills its sphere and with decay 10 its centre, a white heightmap raises 9 columns by two |
| `terrain.mjs` | A stone cube hollowed (inside not stone, walls and roof kept) and one hollowed two thick with glass inside; a stone block naturalized, with snow on one column (snowy grass) and glass on another (kept); thawed: snow on snowy grass melts (the grass bare), ice turns to water, snow under a slab stays; greened: open dirt, dirt under a flower and under snow (snowy) turn to grass, dirt under stone and coarse dirt stay, coarse dirt turning with `coarse`; flora at 100% on a meadow and a desert: every grass block planted, each plant counted by the server and all still there after it updated them, an update that breaks two cacti set side by side |
| `trees.mjs` | With `--shapes`, 25 kinds of tree against 192 of each the 26.3 server grows (`tree-samples.mjs`, read by `mca.mjs` without Cubit): how often each block is at each place, how many a tree has, how many find no room; negative: each kind against the next. For each version named, a saved forest whose logs and leaves the server counts before and after 12 s of leaf decay at 3,000 times the pace, all still there and a loose leaf gone; negative: discarded |
| `features.mjs` | 23 kinds of natural feature against 192 of each the 26.3 server places (`feature-samples.mjs`, read by `mca.mjs` without Cubit): how often each block is at each place, how many a feature has and how that spreads, how many find no place; negative: each kind against the next |
| `feature-worlds.mjs` | Every kind a version has scattered over land with water, sand and a roof, saved: the version's server loads it without a complaint and keeps what stands still |
| `upgrade.mjs` | What Cubit makes of older data in a newer version's form, tag by tag against the newer server's own `--forceUpgrade` (pairs such as `1.16.5:26.3`): a block of every kind that keeps data, items with every tag Cubit carries, some eighty entities, and the corpus world's own land and mobs (`examples/upgrade_check.rs`, which compares any world with an upgraded copy of it) |
| `world-fix.mjs` | Every chunk of a real world, and since 1.17 its entity files, upgraded by the DataFixer in the 26.3 jar, called directly (`WorldFix.java`), against Cubit; a minute or two where `--forceUpgrade` takes an hour, and on past chunks over which that gives up. A zombie villager from before 1.9 without a profession gets a random one from the game, which makes one in six a plain zombie: four differences each, others in the next run. Needs `cargo build --release -p cubit-world --example upgrade_check` |
| `text-fix.mjs` | Lines of signs and written books of random texts from before 1.9, 1.12.2, 1.13.2 and 1.20.4, in 26.3's form against the DataFixer in the 26.3 jar, called directly (`DataFix.java`); no server runs. Needs `cargo build --release -p cubit-datafix --example fix` |
| `lenient-json.mjs` | Random texts, such as an old sign's `[Private]`, read by Cubit and by the Gson the 26.3 server ships. Needs `cargo build --release -p cubit-json --example lenient` |
| `old-chunks.mjs` | Chunks as 1.8, 1.9.4, 1.10.2 and 1.11.2 stored them, written by the gate (every potion and spawn egg by number, signs, spawners, each kind of horse, zombie and minecart, riders), read by Cubit and compared with 26.3's own upgrade; `--world <folder>` does it with a copy of a real world |
| `old-edit.mjs` | Worlds of before 1.13 edited (`1.2.5` to `1.12.2`): every block state the version has that stays by itself, a lit room, and a structure with a chest of items, a sign, a skull, a banner, a spawner, a named pig, an armoured zombie and a rider imported; outside the box nothing but light may change; the version's server loads, runs and saves it with nothing to complain of, and keeps the blocks, what they hold, the entities and the light; from 1.7 on 26.3 upgrades the result as Cubit reads it; what the version lacks must be named. Negative: discarded, no block there |
| `depths.mjs` | Land of before 1.18 that a newer version upgraded (Optimize World, `--forceUpgrade`) and nobody has gone to since, whose part below y 0 the game has still to make (pairs such as `1.16.5:26.3`): filled, given a chest and copied by Cubit, then loaded by the server, which keeps every block from y 0 up and makes the land below |
| `fire.mjs` | 400 fires the server lights between blocks chosen at random: `joins_check` works out what each clings to from the blocks around it, as the view does for worlds that do not store it |
| `flatten.mjs` | The corpus's 1.12.2 world, read by Cubit, against the 1.13.2 server's own `--forceUpgrade` of a copy (stopped as it is done, before any tick): every block, block entity, entity and the biomes of each chunk the same (`examples/upgrade_check.rs`), chunks the game empties to make anew counted apart, and Cubit's copy byte for byte as it was; negative: each chunk against the one east of it |
| `chunk-data.mjs` | One chunk's stored data changed in one step through `cubit stage chunk`, as the Chunk data page does it: section 7's oak planks replaced by spruce planks, `InhabitedTime` set (in `Level` before 1.18), an armor stand set invisible and given `Glowing` (in `Level` before 1.17), from 1.14 a bed's point of interest given no free place, from 1.18 the section's biome replaced; the server finds the planks, the marker kept (the chunk not made anew) and the stand changed, from 1.20 the biome by `execute if biome`, and after it saved the time, the point of interest and the biome are as Cubit wrote them (from 26.x the game leaves a point's `free_tickets` out where it is 0); negative: discarded, none of it on disk and the marker kept |
| `chunks.mjs` | A chunk given a gold floor over its bedrock and a marker, saved, then deleted: gone from its region on disk while the marker in the chunk beside it stays, and the game makes it anew (bedrock back, marker gone) |
| `fluids.mjs` | Walled-in cells of flowing water and flowing lava settled (both sources), a water source, kelp and a waterlogged slab drained with `waterlogged` (air, air, a dry slab) beside a lava source the water drain leaves; negative: the cells saved but neither settled nor drained |
| `convert.mjs` | A 26.3 world converted to an older version and loaded by that version's server: in three boxes each block counted as often as in the source, under the name the conversion gave it; a chest's items, a sign, a named animal; the sky bright, a closed room dark, a torch's lit; the settings the source's after the server saved |
| `convert-editions.mjs` | The same world converted to Bedrock and judged by its server, a double chest across a chunk border included, and a world Bedrock made converted to Java versions |
| `convert-items.mjs` | Every potion and tipped arrow, stews, goat horns, ominous bottles, dyed leather, a trim, banners, a shield, fireworks, a signed book and a bundle, made by the Bedrock server: each Java server finds in every slot the item it was; converted back, the Bedrock server says the same of every potion and saves the same stacks; negative: plain items only |
| `convert-details.mjs` | A room a 26.3 server furnishes, to Bedrock and back: the 47 paintings on each of four walls at the block and facing they had in both games, copies of one turned and mirrored in the Bedrock world; a bookshelf with gaps, hives whose bees come out when their time is up, a pot's patterns, an unseen armour stand, a cow's effects, chests, a dispenser and a cart nobody opened with their loot, styled signs, names and lore; negative: paintings looked for one block aside |
| `convert-maps.mjs` | A map painted with every colour, in a turned frame and in a chest, from a 26.4.1 server to Bedrock: its server marks the frame on the map and a comparator reads the turn. Then, with maps that server drew, to Java versions: the client gets every pixel, each item shows its own map. Explorer maps of every kind and a map with banners: Bedrock's records hold each mark, and back in Java each item has its kind and mark |
| `convert-progress.mjs` | Maps, statistics, advancements, single steps of them and learned recipes of a 26.4.1 player converted to older versions: each server sends the map, tells what is done and known, and keeps the counts under its own names |
| `convert-players.mjs` | Players of a 26.3 server, one riding a horse with a full inventory, one at y -40, converted to older versions and told by each version's server; the host as a world played alone loads them, by the game's own code in a copy of the server that takes whoever joins for the owner (`OwnerPatch.java`); to Bedrock and back, learned recipes included |
| `convert-scores.mjs` | Objectives, scores, a team and places of display a 26.4.1 server made: older versions' servers and Bedrock's tell the same, find an armour stand by its score and add to it; what Bedrock saved, converted back, tells the same in Java |
| `convert-commands.mjs` | A row of command blocks run by both games: the same scores and the same blocks; with `--words` Bedrock's server is given a command for every item, block, effect, enchantment, entity, recipe and rule and must know each; negative: Bedrock is given Java's commands |
| `convert-packs.mjs` | Data packs in a folder and a zip, on, off and not made for the version, and command storage: older versions' servers have on what fits, run its functions and read what was stored; the report names a boss bar and a saved structure as left out |
| `formula.mjs` | WorldEdit's torus generated solid and hollow, each counted by the server's `clone ... filtered` against the expression computed in JavaScript; a floor and a filled chest shifted and a wall turned by deforming, the chest's items found; a stair and a filled chest revolved to four, each turned; a biome generated in half a box |
| `script.mjs` | Cubit's script interpreter against Node.js: a script for each part of the language and random programs (`--programs`, `--seed`), run by both, their output the same line by line; those that grow past Cubit's memory limit counted apart. Needs no server; negative: each compared with the next script's output |
| `world-script.mjs` | A script's work found by each version's server: a floor of two blocks by shares with nothing else in it, stairs turned by a property, a named chest with diamonds and its copy in the next chunk, a sign, a block placed where a mask finds it, a pyramid crowned by what the script reads back, a biome (told from 1.19.3), an armor stand summoned and one an earlier script saved gone; negative: discarded |
| `bedrock-world-script.mjs` | The same on a Bedrock world, judged by the Bedrock Dedicated Server's Script API and its saved records |
| `hole.mjs` | Two shafts in stone, each with a room off its bottom under an overhang across a chunk border: filled straight down the room stays air, filled all around it is glass; nothing above changes |
| `masks.mjs` | Replaces with each kind of mask: a row of blocks turned to gold where `##logs` (and where `!##planks`) matches, the game's own tags agreeing at every position of an untouched copy of the row; glass above, below and beside chosen blocks, one face across a chunk border; a cube's surface only; half of 500 stones, counted by the server; a chequered floor by an expression; one biome's cells; logs by axis; lists; a fill stopped by the global mask. Negative: everything staged, then discarded |
| `count.mjs` | Cubit counts each block of a 31 x 32 x 31 box across the ground, its surface and the air above (sections the game does not keep before 1.18 counted as air); for each, the server's `clone ... filtered <block>` clones exactly as many |
| `prune.mjs` | A player (`bot.mjs`) plays 75 seconds where it logged in, and the server marks its chunk; Cubit marks a kept area and a far chunk, then prunes the dimension down to the kept area, keeping chunks played in for a minute (`cubit stage ... prune ... inhabited 1`): the kept area's and the played-in chunk's markers stay, the far chunk is gone from disk and the game makes it anew without its marker. The bot answers play keep-alives on 1.16.5 and from 1.20.6 only |
| `objects.mjs` | The game builds a chest holding stone, a sign and six mobs without AI (a plain zombie, a named one, a wolf with an owner, a villager, an armor stand and a zombie to move); Cubit names the chest, puts 12 diamonds in slot 4 and takes the stone out, writes both sides of the sign in red and waxes it (from 1.20), moves the zombie 20 blocks east into another chunk and names it, puts horse armour on a tamed horse's body and a carpet on a tamed llama's (`ArmorItem` and `DecorItem` before 1.20.5, `body_armor_item`, then `equipment.body`), then removes the area's entities with the defaults; the server finds every change, the plain zombie gone and the named one, the pet, the villager and the stand still there; the sign and the chest's name read back as written |
| `bedrock-objects.mjs` | The Bedrock Dedicated Server builds a chest with stone, a sign, an armor stand, a chest minecart and penned cows and a villager; Cubit names the chest, puts ender pearls and a named, enchanted, worn sword in it and takes the stone out, writes both sides of the sign in red, glowing and waxed, moves and turns and names the stand into the next chunk, fills the minecart's slot, and removes the area's entities with the defaults; the server's Script API finds every change, the plain cow gone and the named cow, the villager, the stand and the minecart there, and its saved records keep the chest's name and the sign's glow; also a zombie's equipment and health and a spawner's mob and numbers, its display fields equal to those of a spawner the game made |
| `bedrock-spawner-egg.mjs` | With the world's Beta APIs experiment on, a GameTest simulated player uses a skeleton's, a chicken's and a ghast's spawn egg on spawners, as a person would; Cubit gives a second spawner of each pair the same mob; after the server saves, each pair's records are the same but for the place and the countdown (`Delay`): the mob and the display fields |
| `bedrock-old-entities.mjs` | Mobs of a real Bedrock world from before 1.8, told by number: the server saves them by name, each the one Cubit read; negative: each against another's kind |
| `restore.mjs` | The game builds a chest of diamonds and three tagged armor stands; Cubit backs the world up; the game breaks the chest, kills one stand and moves one out (with a pair such as `1.20.6:26.3`, after upgrading the world); Cubit restores the area from the backup: the game finds the chest with its diamonds, the stand that stayed once with its UUID, the killed one back, the moved one twice with different UUIDs, and no warning |
| `regenerate.mjs` | A box of 2 by 2 chunks filled with stone and given the desert biome, saved; `cubit game-world` makes a world for the version's own server beside it (spawn in the box, time and mobs stopped), the server generates the box there (forceload; 1.13 as its spawn area), `cubit stage regenerate` puts it back, saved: every block and block entity what the server generated, the biomes what they first were, the server loading it without a warning, and against the land first generated only what the game decides by the order it decorates chunks (ores, plants, trees, dungeons and the mineshaft pieces they clear, flowing fluids; under 0.5 % of the box); negative: discarded |
| `data.mjs` | Settings and game rules written with `cubit data`: the server says Keep inventory is on, random tick speed is 10 and the night has begun (`time query daytime`, since 26.1 the day's timeline); rain is still on after it saved; the difficulty is read back before it starts, as a dedicated server sets difficulty and game mode from server.properties |
| `players.mjs` | A player (a bot that logs in, `bot.mjs`, with the packet ids of the version's own report) is given diamonds, a diamond sword, a helmet and emeralds in the ender chest; `cubit player` changes their game mode, health, food, saturation, experience, position, facing, abilities, speed and selected slot, takes the helmet and emeralds out, puts new stacks in, and gives the sword a styled name, lore, Sharpness V and Unbreaking III, damage and Unbreakable, the new elytra damage and a new enchanted book Mending to give, and sets their respawn point (each version's form: SpawnX/Y/Z, with SpawnDimension and SpawnAngle from 1.16, the `respawn` compound from 1.21.5, yaw and pitch from 1.21.9); `cubit raw` then takes a tag out of their Tags, adds another and sets their score in the scoreboard's file; the server, as they log in again, says it loaded each (`data get entity`) refuses Smite on the sword because it reads the Sharpness, and answers `tag Cubit list` and `scoreboard players get`, and after it saved them Cubit reads them back. Stacks over their size and damage over the item's durability are refused. The host in `level.dat` is not loaded by a dedicated server: the core's tests cover that form |
| `worldedit.mjs` | The WorldEdit plugin on Paper (from Modrinth, its hash checked) copies a scene the server built, with a filled chest, a sign, a banner, a head, a spawner, a lectern, a pot, a barrel, an armor stand and an item frame, and saves it as Sponge versions 2 and 3; Cubit imports both, and WorldEdit pastes what Cubit exported: each copy must equal the scene, block data included, its entities and its biomes there |
| `worldedit-formulas.mjs` | Nine expressions given to WorldEdit on Paper and to Cubit, over boxes with the same ground: noise, blocks chosen and asked for by their old numbers, `megabuf`, hollow shapes, a deformation of the land and one of a copy with a chest; the server's `execute if blocks` must find each pair of boxes equal. Negative: Cubit's side discarded |
| `litematica.mjs` | Litematica's own classes, without a game window on the client jar, read each structure Mojang ships (1,511 in 26.3) from the `.litematic` Cubit made of it: every block, block data and entity as the game reads them from the original; what Litematica saves, made `.nbt` again by Cubit, is compared the same way |
| `bukkit.mjs` | Paper makes the world (its own build per version from fill.papermc.io, SHA-256 checked): before 26.1 the Nether and End in `world_nether/DIM-1` and `world_the_end/DIM1`. A fill in each dimension is saved in one commit, nothing lands in the main world's own `DIM-1` or `DIM1`, and Paper finds each fill; from 26.1 it checks that Paper keeps the game's layout |

```
node tools/gate/tools.mjs 1.13.2 1.16.5 1.21.11 26.3
node tools/gate/tools.mjs 26.3 --negative
```

`--negative` stages the same edits but discards them instead of saving, so
every check that something is there must fail: the control that the checks
see the edits rather than what the world already held. `--out <folder>`
puts the scratch folders (world, server log `run.log`, stage and backups)
somewhere other than the system's temporary folder. They are deleted when
the gate passes, as each holds a whole server; a gate that fails keeps them,
and `--keep` keeps them always. A gate exits non-zero when a version fails.

Needs the corpus (`node tools/corpus/build.mjs`, which accepts the Minecraft
EULA for its local servers; `structures.mjs` also the structures from
`node tools/structures/fetch.mjs`), `cargo build --release -p cubit-cli`, and for
`tools.mjs` the native module (`npm run native` in `app/`). Servers listen
on 127.0.0.1 only, offline.

## Bedrock

`bedrock-db.mjs` checks `crates/cubit-leveldb` with the Bedrock Dedicated
Server in `corpus/bedrock/servers` (downloaded by hand from Mojang's links;
running it accepts the Minecraft EULA and Privacy Policy). The server makes a
world with ten ticking areas, so its database has tables and a log; Cubit
reads every key and checksum, then in one write batch adds a ticking area,
deletes another and puts a 100 KiB value spread over four log blocks. The
server lists the added area and not the deleted one; while it runs Cubit
refuses to write; after it took Cubit's log into its own files Cubit reads
the large value back byte for byte; and a server started while Cubit holds
the database opens it without repairing it. `--negative` writes nothing, so
the three checks of Cubit's changes must fail. Needs
`cargo build --release -p cubit-leveldb --examples`.

`bedrock-chunks.mjs` checks `crates/cubit-bedrock`. The server makes a world
and places 400 block states, more than 256 of them in one sub-chunk (16 bits
per block), 96 in another (8 bits) and 40 in a third (6 bits). Cubit reads
the world from disk: `cubit verify` writes every record back byte for byte,
two-layer sub-chunks among them; Cubit reads each placed block with the
states it was given and those storage widths; and the server, started
again, finds each placed block and 400 random positions of the terrain as
Cubit read them, every state (`testforblock`). `--negative` places nothing
and asks the server about the block above each position, so Cubit's reading
of the placed blocks, the widths and the server's answers at the random
positions must fail. Needs `cargo build --release -p cubit-cli`.

`bedrock-old.mjs` opens the worlds Mojang's servers of 1.6.1 to 1.18.2 made
(`tools/corpus/bedrock-old.mjs`): today's server upgrades a copy of each, and
Cubit must read the old one as it reads that; Cubit edits another copy, and
the server finds every edit, the mob removed gone and the one copied there.
`bedrock-upgrade.mjs` has the server load every block state of 17 older
versions beside what Cubit makes of each, and `bedrock-old-items.mjs` old
item stacks in barrels and old block entities. Each has a `--negative`.

`bedrock-write.mjs` checks what `crates/cubit-bedrock` writes (`cubit
set-block` on a Bedrock world). The server makes a world, loads the chunks of
its ticking areas and changes each, as it saves a chunk it generated only once
something in it changed. Cubit then writes, in two writes, every Java 26.3
state: those not in water on a stone floor; each waterlogged block, kelp,
seagrass and bubble columns, water and lava floating, apart; 400 blocks over
the terrain; stone over a chest the server filled; and 500 states on a floor
at y 300. `cubit verify` reads every record back byte for byte, and Cubit
reads each written block as the Bedrock state the game has for its Java
state, with water in the second layer where it belongs. The server opens the
world without repairing its database and finds each written block, every
state (`testforblock`); a state it does not find counts against Cubit unless
the server, placing the same state in the same place itself over what was
there before, saving and
loading again, does not keep it either (it fits it to its neighbours or its
block entity: redstone wire, repeaters, shelves, chiseled bookshelves). It
places the 500 states itself beside Cubit's: every column's height must be
the one Cubit wrote. The chest's block entity must be gone, and a state
whose Bedrock block the game does not have (`tools/registry/bedrock-known.mjs`)
must be refused with nothing written; an answer that is a syntax error always
counts against Cubit. `--negative` asks
about the block above each written one and has the server place its 500 one
higher, so the three checks of what was written must fail. `--every <n>`
takes every nth state for a quick run; a full run takes about 40 minutes.

`tools/registry/bedrock-heights.mjs` asks the same server which blocks the
height map passes over (it places every Bedrock state on a floor and reads
each column's height), for the table Cubit's writer uses.

```
node tools/gate/bedrock-db.mjs
node tools/gate/bedrock-db.mjs --negative
node tools/gate/bedrock-chunks.mjs
node tools/gate/bedrock-chunks.mjs --negative
node tools/gate/bedrock-write.mjs
node tools/gate/bedrock-write.mjs --negative --every 20
```

`bedrock-world-data.mjs` checks what `crates/cubit-world/src/bedrock_data.rs`
writes into a world's `level.dat` (`cubit data`): the server reopens the world
and tells the spawn, the time, the weather and every game rule as Cubit set
them; the server takes its game mode and difficulty from server.properties,
so for those (and the rest) the game makes the same changes by command in a
world of its own, and Cubit's `level.dat` must hold the same keys, kinds and
values, read with `bedrock-nbt.mjs`, not Cubit's reader.
`bedrock-player-edit.mjs` checks what it writes into a player's record
(`cubit player <world> <record> ...`), and needs a person who joins twice:
the game dresses them, Cubit changes their values, items, enchantments and
respawn point, and the game tells each as they join again. Both take
`--negative` (Cubit writes nothing). The tables they use are the game's:
`tools/registry/bedrock-items.mjs` has the server make a stack of every item
and tell which enchantments each takes and which exclude each other.

`bedrock-delete.mjs` checks Delete chunks on a Bedrock world (`cubit stage
<world> delete-chunks ...`, `save`): the game makes the deleted chunks anew,
without the blocks, chest and entity marked in them, keeps the chunk beside
them as it was, and the new land is the land of a fresh world of the seed.

`bedrock-entity-convert.mjs` checks entities converted between the editions:
the Java 26.3 server makes entities of many kinds, Cubit copies them into a
Bedrock world through the app's native module (`convert-paste.mjs`), and the
Bedrock server finds each as it was; then the other way, the Java server
judging. The type table it relies on is the game's:
`tools/registry/bedrock-entity-types.mjs`.

`bedrock-entity-looks.mjs` checks entities' looks and ages converted between
the editions (variants, colours, sizes, climates, voices, young ones) and
riders Bedrock does not seat: the Java server makes 26 entities, the Bedrock
server tells each one's components and properties through its Script API
and drops the sheep's wool by its colour, then the Java server finds each
as it was after Bedrock saved it, and finds the looks of 22 mobs the Bedrock
server chose. The groups and properties it relies on are the game's:
`tools/registry/bedrock-entity-groups.mjs`.

`bedrock-entity-states.mjs` checks entities' states converted between the
editions: tamed animals given to a chosen player, saddles, chests and the
items in their slots, horse armour, llama strength, villagers' professions,
biomes, levels, experience, trades and pockets, a wandering trader's trades,
slimes' sizes, a goat's horns. The Java server makes them, Cubit pastes them
into the world the Bedrock game made (its host the owner), the Bedrock
server tells each through its Script API and what it saves is read back;
the other way, the Java server judges. The states it relies on are the
game's: `tools/registry/bedrock-entity-states.mjs`.

```
node tools/gate/bedrock-entity-convert.mjs
node tools/gate/bedrock-entity-convert.mjs --negative
node tools/gate/bedrock-entity-looks.mjs
node tools/gate/bedrock-entity-looks.mjs --negative
node tools/gate/bedrock-entity-states.mjs
node tools/gate/bedrock-entity-states.mjs --negative
node tools/gate/bedrock-delete.mjs
node tools/gate/bedrock-delete.mjs --negative
node tools/gate/bedrock-world-data.mjs
node tools/gate/bedrock-world-data.mjs --negative
node tools/gate/bedrock-player-edit.mjs
```

They set up the server with `bedrock.mjs`, which also sends commands one
at a time and waits for each answer: the server drops the answers of
commands typed faster than it runs them.

The Bedrock server cannot bind its game port to localhost: the gate keeps its
allow list on and empty (so nobody can join, which needs online mode on),
hides it from the LAN and binds its signaling to 127.0.0.1.
