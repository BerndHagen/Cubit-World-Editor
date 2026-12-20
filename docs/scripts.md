# Writing scripts

A script works on a selection: it reads the world, sets blocks and biomes, fills chests, writes signs and removes mobs. Everything one run makes is a single step that Undo takes back, and nothing reaches the world until you save.

- [Where scripts are](#where-scripts-are)
- [A first script](#a-first-script)
- [Settings](#settings)
- [The selection](#the-selection)
- [The world](#the-world)
- [The language](#the-language)
- [What a script cannot do](#what-a-script-cannot-do)
- [On the command line](#on-the-command-line)

## Where scripts are

Select something, then choose **Script** (Shift+Y) in the toolbar. The list holds the scripts that come with Cubit and, under **Yours**, the `.js` files of your scripts folder. **New** starts a script, **Edit** opens the chosen one, and **Open folder** shows the folder, where you can put scripts from other people.

**Preview** runs the script and counts what it would change. **Apply** runs it and stages the result.

The [scripts that come with Cubit](../app/src/scripts) are good ones to start from: **Edit a copy** opens any of them.

## A first script

```js
// @name Torch posts
// @about Sets up fence posts with a torch on each.
// @setting apart integer 6 2..32 Blocks between them
// @setting post block oak_fence The post

const { min } = selection;

for (const { x, z } of selection.columns) {
  if ((x - min.x) % settings.apart || (z - min.z) % settings.apart) continue;
  const ground = world.highest(x, z);
  if (ground === null) continue;
  world.set(x, ground + 1, z, settings.post);
  world.set(x, ground + 2, z, 'torch');
}
```

## Settings

The comments at the top tell Cubit what the script is called, what it does and what to ask for. The settings become a form in the app.

```js
// @name The name in the list
// @about What it does. More @about lines go on with the text.
// @setting key kind first least..most Words for the form
```

The script finds each under its key: `settings.key`. A first value with blanks stands in quotes.

| Kind | Example | In the script |
|---|---|---|
| `integer` | `// @setting high integer 5 1..64 Height` | a whole number |
| `number` | `// @setting share number 0.5 0..1 Share` | a number |
| `text` | `// @setting name text "a b" Name` | a text |
| `yesno` | `// @setting roof yesno yes With a roof` | `true` or `false` |
| `choice` | `// @setting how choice rows\|random How` | one of the choices, the first at first |
| `block` | `// @setting wall block stone Wall` | a block, as a text |
| `blocks` | `// @setting mix blocks "3 stone, dirt" Mix` | blocks with their shares, as a text |
| `biome` | `// @setting biome biome plains Biome` | a biome, as a text |

The range `least..most` may leave out either end (`1..`) or be left out.

## The selection

| | |
|---|---|
| `for (const { x, y, z } of selection)` | every block of it, from the bottom up, whatever its shape |
| `for (const { x, z } of selection.columns)` | every column |
| `selection.min`, `selection.max`, `selection.size` | its box, each with `x`, `y` and `z` |
| `selection.blocks` | how many blocks the box holds |
| `selection.contains(x, y, z)` | whether it holds a block |

A script may also change blocks outside the selection.

## The world

Coordinates are the world's. A number with a fraction means the block it lies in. A script sees its own changes at once.

### Blocks

| | |
|---|---|
| `world.get(x, y, z)` | the block with its properties, such as `oak_log[axis=y]`; `null` where there is none |
| `world.name(x, y, z)` | its name alone, such as `oak_log` |
| `world.is(x, y, z, mask)` | whether it matches a mask: `'stone, dirt'`, `'##logs'`, `'#solid !##leaves'`, the same as in the app |
| `world.set(x, y, z, blocks)` | sets a block: `'stone'`, `'oak_stairs[facing=east]'`, or by shares `'3 stone, dirt'`. Gives `false` where there can be none |
| `world.property(x, y, z, name)` | one property, such as `'east'` for `'facing'` |
| `world.setProperty(x, y, z, name, value)` | changes one property and leaves the rest |
| `world.highest(x, z)` | the height of a column's highest block that is not air; `null` without one |
| `world.highest(x, z, mask)` | the height of its highest block that matches |
| `world.copy(x, y, z, toX, toY, toZ)` | copies a block with what it holds |

A block's name is that of the world's version. Minecraft's own blocks need no `minecraft:`. In a Java world from before 1.13 and in a Bedrock world, blocks go by the names Cubit shows.

### Biomes

| | |
|---|---|
| `world.biome(x, y, z)` | the biome, such as `plains` |
| `world.setBiome(x, y, z, biome)` | sets it for the cell of 4 x 4 x 4 blocks around (for the whole column before 1.15) |

### What blocks hold

| | |
|---|---|
| `world.setItem(x, y, z, slot, item, count)` | puts items in a slot, counted from 0; `null` as the item empties it |
| `world.setName(x, y, z, name)` | names a chest or another block that can have a name |
| `world.setSign(x, y, z, lines)` | writes a sign: a list of up to four lines. A fifth argument `true` writes its back |
| `world.data(x, y, z)` | all of a block's data as an object, such as `world.data(x, y, z).Items`; `null` without any |
| `world.setData(x, y, z, text)` | sets tags as the game writes them, such as `'{LootTable: "minecraft:chests/igloo_chest"}'`. Java worlds only |

### Entities

| | |
|---|---|
| `world.entities()` | the mobs and things in the selection: a list, each with `type`, `x`, `y`, `z`, `name`, `tamed`, `villager` and `id` |
| `world.entityData(entity)` | all of one's data as an object |
| `world.removeEntity(entity)` | removes it |
| `world.summon(x, y, z, type, text)` | puts one in; the text, its data as the game writes it, may be left out |

### About it

`world.edition` is `'java'` or `'bedrock'`, `world.version` such as `'1.21.4'` (empty for Bedrock), `world.dimension` is `'overworld'`, `'nether'` or `'end'`. `world.bottom` and `world.top` are the world's lowest and highest block.

The data of chests, signs and mobs is named by the game, and differently in older versions and in Bedrock. `setItem`, `setName` and `setSign` work the same everywhere.

### Printing and chance

| | |
|---|---|
| `print(...)` | shows a line under **Printed** |
| `Math.random()` | a chance number from 0 to 1. A run repeated gives the same ones, so Apply makes what Preview counted; **Draw other random numbers** changes them |
| `noise(x, y, z, seed)` | smooth chance, -1 to 1, for hills and patches: near places get near numbers. Divide the coordinates by how wide the patches are to be |

## The language

Scripts are JavaScript: `const` and `let`, functions, `if`, `for`, `while`, `switch`, `try`, lists, objects, `Map`, `Set`, template texts, destructuring, `Math` and `JSON`.

Left out are classes, regular expressions, `import`, generators and `async`, which a script has no need of. Cubit names them where it meets one. Scripts for WorldEdit (CraftScripts) use WorldEdit's own names and do not run in Cubit as they are.

Where a script stops, Cubit says the line and what is wrong there, and nothing is changed. `throw new Error('Select more.')` stops it with words of your own.

## What a script cannot do

Scripts run in an interpreter of Cubit's own. They have no files, no network and no other programs, only the world they are run on, and they can always be cancelled. So a script from somebody else can spoil nothing but your staged changes, and Undo takes those back.

One run may take 512 MB of memory and change 32 million blocks.

A `.js` file is only safe in Cubit. Double-clicking one in Windows runs it as a program, so do not do that with files from the internet.

## On the command line

```
cubit script maze.js
cubit stage <world> preview script maze.js 0 64 0 40 67 40 way=3
cubit stage <world> script maze.js 0 64 0 40 67 40 way=3 seed=7
cubit stage <world> save
```

The first shows what a script is for, its settings, and whether it reads as a script.
