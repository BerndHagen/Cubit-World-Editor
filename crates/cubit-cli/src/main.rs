//! `cubit`: command-line tools for Minecraft worlds.

use std::io::Write as _;
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;

use cubit_chunk::BlockState;
use cubit_session::{BackupStore, Session};
use cubit_world::clipboard::Clipboard;
use cubit_world::edit::set_block;
use cubit_world::expr::Expr;
use cubit_world::formula::{Formula, Frame, Origin, REVOLVE_MAX, Revolution};
use cubit_world::region::Region;
use cubit_world::shape::{LineStyle, SHAPE_MAX, Shape, ShapeKind, Shell, line};
use cubit_world::stage::{
    HOLE_MAX, Hole, Mask, OVERLAY_MAX, Operation, Pattern, Progress, Selection, Stage, Summary,
};
use cubit_world::structure;
use cubit_world::transform::{Mirror, Rotation, Transform};
use cubit_world::{Dimension, Layout};
use cubit_world::{Finding, VerifyReport, read_summary, verify_world};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const USAGE: &str = "\
Cubit, a world editor for Minecraft

Usage:
  cubit info <world-folder>     Show the world's name, version and size
                                (Java or Bedrock)
  cubit data <world-folder> [set <key> <value>]... [rule <id> <value>]...
                                Show the world's settings and game rules, or
                                change them in one commit, backed up first
  cubit player <world-folder> [<player>] [set <key> <value>]...
                                [remove inventory|ender_chest <slot>]...
                                [item inventory|ender_chest <slot> <id> <n>]...
                                [count inventory|ender_chest <slot> <n>]...
                                [name <container> <slot> <text> [style=<s>]]...
                                [unname <container> <slot>]...
                                [lore <container> <slot> <n> <line>...]...
                                [enchantments <container> <slot> <id>=<level>,...|-]...
                                [damage <container> <slot> <n>]...
                                [unbreakable <container> <slot> true|false]...
                                [respawn <x> <y> <z> <dimension> <yaw> <pitch> forced|bed]...
                                [respawn none]...
                                List the world's players, show one (by UUID,
                                name, or host), or change them in one commit,
                                backed up first. Slots are 0 to 35, head,
                                chest, legs, feet and offhand, or 0 to 26 in
                                the ender chest. item puts a new stack in a
                                slot; count changes a stack's count. Counts
                                are at most the item's stack size. name, lore,
                                enchantments, damage and unbreakable change a
                                stack's extra data; a style is a colour,
                                bold and noitalic, comma separated, such as
                                style=gold,bold. enchantments gives the whole
                                list (an enchanted book's to give), - none.
                                respawn sets where the player comes back
                                after dying: forced holds anywhere, as
                                /spawnpoint sets it; bed only while a bed or
                                charged respawn anchor is there. none: the
                                world spawn.
  cubit raw <world-folder> [<file>]
                                [set <file> <path> <snbt>]...
                                [add <file> <path> <key>|- <snbt>]...
                                [remove <file> <path>]...
                                List the world's data files, show every tag
                                of one, or change tags as they are stored, in
                                one commit, backed up first. A path is the
                                tags from the file's root joined by /, list
                                items by number, such as Data/GameRules or
                                Inventory/0/count; - adds at a list's end.
                                Values in the game's notation: 5b, 1.5f,
                                'text', {a: 1}, [I; 1, 2].
  cubit game-world <world-folder> <new-folder> <x1> <z1> <x2> <z2> [copy] [nether|end]
                                Make a world for the game's own server of
                                the world's version: its level.dat, world
                                generation settings and data packs, the spawn
                                in the middle of the box, time, weather,
                                random ticks and mob spawning stopped; with
                                copy, the box's chunks as staged now
  cubit game-world-waiting <game-world> <x1> <z1> <x2> <z2> [nether|end]
                                How many chunks of the box the server has not
                                yet saved whole there
  cubit chunk <world-folder> <cx> <cz> [nether|end]
                                Show everything the game keeps of one chunk
                                of a Java world, with what is staged: its
                                blocks, entities and points of interest, each
                                tag a line, then each section's kinds of
                                block and biome
  cubit script <file.js>       Show what a script is for and the settings it
                                takes, and whether it reads as a script
  cubit structure <file> count [blocks]
                                How many of each block the file holds
  cubit structure <file> [<out-file>]
                                Show what a structure file holds (.schem,
                                .nbt, .litematic, .mcstructure or .schematic,
                                MCEdit's before 1.13, read only); with an
                                out-file, save it in the format that file's
                                name ends in, converted between the editions
  cubit verify [--all] <world-folder>
                                Check that every chunk and data file reads and
                                writes back byte for byte. Never changes the world.
                                Lists the first 25 findings of each kind, or all
                                of them with --all. Bedrock worlds too: every
                                sub-chunk, biome record and NBT value.
  cubit block-at <world-folder> <x> <y> <z> [nether|end]
                                Show the block at a position of a Bedrock
                                world, with its second layer (such as the
                                water of a waterlogged block), its block
                                entity and that one's data, and its biome
  cubit entities <world-folder> [nether|end|all] [records]
                                List the entities of a Bedrock world, one a
                                line separated by tabs: the dimension, the
                                kind, x y z where it stands, the unique id,
                                the storage key, x y z as stored (higher for
                                boats, minecarts and items),
                                the chunk whose list holds it ('old form' for
                                its record 50), and its name tag; with
                                'records', each entity's whole record on the
                                line after it
  cubit block-entities <world-folder> [nether|end|all]
                                List the block entities of a Bedrock world,
                                one a line separated by tabs: the dimension,
                                x y z, and the whole record
  cubit structures <world-folder> [<export-folder>]
                                List the structures a Bedrock world keeps
                                (saved to disk by /structure or a structure
                                block): name, size, blocks, block entities
                                and entities; with a folder, write each there
                                as a .mcstructure file
  cubit block-at <world-folder> -
                                The same for every line 'x y z [nether|end]'
                                of standard input, one line each, separated by
                                tabs: the position, the block as commands write
                                it (or 'none' where no chunk is, or 'error: '
                                and why), the bits per block stored, the second
                                layer's block, and the height the chunk stores
                                for the column (the y above the highest block
                                the game counts there), and the biome there
                                (the game's number)
  cubit set-block <world-folder> <x> <y> <z> <block> [nether|end]
                                Set one block, such as stone or
                                oak_stairs[facing=east], at once. Backs the
                                world up first and refuses while the game has it
                                open. The game recalculates light and height
                                maps and fits the neighbours when it loads.
                                In a Bedrock world the block is given as in
                                Java and written as the Bedrock block the game
                                has for it; Cubit works out the height map.
  cubit set-block <world-folder> -
                                In a Bedrock world, every line 'x y z block
                                [nether|end]' of standard input, in one write
  cubit stage <world-folder> <command>
                                Edit in a stage: changes are kept apart from the
                                world, can be undone and redone, and are written
                                only by save. A <mask> is WorldEdit's mask
                                language, quoted when it has spaces: blocks
                                with properties (oak_log[axis=y]) separated by
                                commas, ##tags, !, #existing #solid #fullcube
                                #surface, >mask (above) <mask (below) ~mask
                                (beside), %50, $biome, ^[property=value],
                                ^=[property=value], #region (the command's
                                own box, as in !#region ~#region) and
                                =expression of x y z
                                (the rest of the text); masks separated by
                                spaces must all match. --mask <mask> holds
                                every edit of a command to a global mask.
                                Commands:
      fill <x1> <y1> <z1> <x2> <y2> <z2> <pattern> [nether|end]
      replace <x1> <y1> <z1> <x2> <y2> <z2> <mask> <pattern> [nether|end]
      paste <x1> <y1> <z1> <x2> <y2> <z2> <x> <y> <z> [turn] [mirror] [noair] [biomes] [nether|end]
                                copy the box and paste it with its lowest
                                corner at x y z: turned 0 to 3 quarters
                                clockwise, mirrored none, north_south or
                                east_west; noair leaves what is there where
                                the copy has air; biomes sets the copy's
                                biomes too
      count <x1> <y1> <z1> <x2> <y2> <z2> [blocks] [nether|end]
                                how many of each block the box holds as
                                the world stands with the staged edits, the
                                most first, with each one's share; blocks
                                counts each block once whatever its state
      blocks                    in a world from before 1.13, every block
                                state its Minecraft has
      trim <x1> <y1> <z1> <x2> <y2> <z2> [mask] [nether|end]
                                the smallest box holding the box's blocks
                                the mask matches, or every block but air
      generate <x1> <y1> <z1> <x2> <y2> <z2> <pattern> <expression>
               [raw|center|at=x,y,z] [hollow] [nether|end]
                                the blocks of the box for which WorldEdit's
                                expression is above 0; x, y and z run from -1
                                to 1 across the box, or are the world's own
                                (raw), or count from its center or a place
      generate-biome <x1> <y1> <z1> <x2> <y2> <z2> <biome> <expression>
               [raw|center|at=x,y,z] [hollow] [nether|end]
                                the same, for the biome
      deform <x1> <y1> <z1> <x2> <y2> <z2> <expression>
               [raw|center|at=x,y,z] [from=<file>] [nether|end]
                                each block taken from where the expression
                                leaves x, y and z, such as y-=0.2*sin(x*5);
                                with from, out of a structure file
      script <file.js> <x1> <y1> <z1> <x2> <y2> <z2> [<setting>=<value>]...
                             [seed=<n>] [nether|end]
                                run a script over the box and stage what it
                                sets as one operation; docs/scripts.md tells
                                what scripts can do. It reaches nothing but
                                the world
      revolve <x1> <y1> <z1> <x2> <y2> <z2> <count> <x> <z> [nether|end]
                                the box repeated to count copies evenly around
                                an upright axis; 10 is the middle of block 10,
                                10.5 its border to the next
      fill-hole <x> <y> <z> <pattern> <radius> [depth] [around] [nether|end]
                                fill the air of a hole from a block of air at
                                its top, straight down (a depth of 1 without
                                one), or with around under overhangs too and
                                as deep as it goes, never above the start
      find <mask> [nether|end]
                                find blocks as the world stands with the
                                staged edits: how many, and the nearest to
                                0 0 0, each with its state
      export <x1> <y1> <z1> <x2> <y2> <z2> <file> [nether|end]
                                save the box as a structure file: .schem
                                (Sponge, for WorldEdit), .nbt (the game's
                                structure blocks), .litematic (Litematica)
                                or .mcstructure (Bedrock); .schem keeps
                                the biomes too
      import <file> <x> <y> <z> [turn] [mirror] [noair] [biomes] [nether|end]
                                paste a structure file with its lowest corner
                                at x y z; blocks are translated to the world's
                                game version and those it lacks are named
      walls|faces <x1> <y1> <z1> <x2> <y2> <z2> <pattern> [thickness] [nether|end]
                                the box's four walls, or all six faces
      sphere <x> <y> <z> <r|rx,ry,rz> <pattern> [hollow] [nether|end]
      cyl|cone <x> <y> <z> <r|rx,rz> <height> <pattern> [hollow] [nether|end]
      pyramid <x> <y> <z> <size> <pattern> [hollow] [nether|end]
                                a shape centred on x y z (a cylinder, cone or
                                pyramid standing on it; down for a negative
                                height or size), with WorldEdit's blocks
      line <pattern> <thickness> <x1> <y1> <z1> <x2> <y2> <z2> [<x> <y> <z>...] [hollow] [nether|end]
                                a line through the points, thickness 0 for
                                one block; hollow keeps a thick line's
                                outside only
      curve <pattern> <thickness> <x1> <y1> <z1> <x2> <y2> <z2> [<x> <y> <z>...] [hollow] [nether|end]
                                a smooth curve through the points, as
                                WorldEdit's //curve
      overlay <x1> <y1> <z1> <x2> <y2> <z2> <pattern> [layers] [mask] [nether|end]
                                lay the pattern on the surface of each
                                column, only where it is in the mask when one
                                is given
      hollow <x1> <y1> <z1> <x2> <y2> <z2> [thickness] [pattern] [nether|end]
                                keep a shell of what is solid in the box,
                                1 block thick unless given, and set what it
                                encloses to the pattern (air unless given)
      delete-chunks <x1> <z1> <x2> <z2> [nether|end]
                                delete every chunk the area reaches, top to
                                bottom, with its entities and points of
                                interest: the game makes them anew
      objects <x1> <y1> <z1> <x2> <y2> <z2> [nether|end]
                                list the box's block entities (block, x y
                                z, kind, name, what it holds) and entities
                                (entity, UUID, x y z, kind, name)
      object <x> <y> <z> <change> [nether|end]
                                change the block entity at the block, one
                                change: name <text> | noname | item <slot>
                                <id> <count> | count <slot> <n> | take
                                <slot> | stackname <slot> <text> | lore
                                <slot> <n> <line>... | enchantments <slot>
                                <id>=<level>,...|- | damage <slot> <n> |
                                sign front|back <line1> <line2> <line3>
                                <line4> | color front|back <dye> | glow
                                front|back on|off | wax on|off; Bedrock
                                worlds too, chest minecarts and boats'
                                items through entity; mob <id> | spawner
                                <Delay|MinSpawnDelay|MaxSpawnDelay|
                                SpawnCount|MaxNearbyEntities|
                                RequiredPlayerRange|SpawnRange> <n> for a
                                spawner
      entity <uuid> <x> <y> <z> <change> [nether|end]
                                change the entity, looked for near x y z:
                                name <text> | noname | move <x> <y> <z> |
                                face <yaw> <pitch> | health <n>, what it
                                wears and holds as slots head, chest, legs,
                                feet, body, mainhand, offhand with item,
                                count, take, stackname, lore, enchantments,
                                damage, or a container's slots as object
                                does
      remove-entities <x1> <y1> <z1> <x2> <y2> <z2> [drops] [things]
            [nomobs] [named] [pets] [villagers] [only <id,...>] [nether|end]
                                remove the box's mobs, sparing named ones,
                                pets and villagers unless named; drops adds
                                items, experience and projectiles, things
                                armor stands, frames, paintings, vehicles
      regenerate <game-world> <x1> <y1> <z1> <x2> <y2> <z2> [nether|end]
                                put the box as the game generated it in a
                                game world (cubit game-world, then the
                                version's server): blocks, their data,
                                entities and biomes
      restore <backup> <x1> <y1> <z1> <x2> <y2> <z2> [nether|end]
                                put the box back as the backup holds it
                                (cubit backups lists them): blocks, their
                                data and the entities in it; chunks the
                                backup does not have stay as they are
      prune <x1> <z1> <x2> <z2> [inhabited <minutes>] [nether|end]
                                delete every chunk of the dimension outside
                                the area; with inhabited, keep those players
                                spent at least that many minutes in
      brush erode|dilate|raise|lower|gravity <x> <y> <z> <radius> [nether|end]
      brush morph <x> <y> <z> <radius> <erode faces> <erode passes>
            <dilate faces> <dilate passes> [nether|end]
      brush snow <x> <y> <z> <radius> [stack] [nether|end]
      brush thaw <x> <y> <z> <radius> [nether|end]
      brush green <x> <y> <z> <radius> [coarse] [nether|end]
      brush flora <x> <y> <z> <radius> <percent> [nether|end]
      brush forest <x> <y> <z> <radius> <kind>,<kind>... <percent> [<seed>] [nether|end]
      brush features <x> <y> <z> <radius> <kind>,<kind>... <percent> [<seed>] [nether|end]
      brush splatter <x> <y> <z> <radius> <decay> <seed> <pattern> [nether|end]
      brush heightmap <x> <y> <z> <size> <intensity> <picture.pgm>
            [erase] [flatten] [nether|end]
                                a terrain brush, as WorldEdit's brushes of
                                those names, on the sphere of the radius
                                around a block; a heightmap's picture is a
                                grey PGM laid over the square 2 x size + 1
                                wide around the block
      thaw <x1> <y1> <z1> <x2> <y2> <z2> [nether|end]
                                in each column of the box, the top snow
                                layer melts and ice turns to water, as
                                WorldEdit's //thaw
      green <x1> <y1> <z1> <x2> <y2> <z2> [coarse] [nether|end]
                                in each column of the box, the top dirt (and
                                with coarse, coarse dirt) turns to grass, as
                                WorldEdit's //green
      flora <x1> <y1> <z1> <x2> <y2> <z2> [<percent>] [nether|end]
                                in that share of the box's columns (5 unless
                                given), a plant on the ground: grass and
                                flowers on grass blocks, dead bushes and
                                cacti on sand, as WorldEdit's //flora
      flood <x> <y> <z> <radius> <pattern>
                                Sets the block there and every one of its kind
                                joined to it, that far around, as WorldEdit's
                                flood fill (overworld)
      features <x1> <y1> <z1> <x2> <y2> <z2> <kind>,<kind>... [<percent>] [<seed>] [nether|end]
      feature <x> <y> <z> <kind>,<kind>... [<seed>] [nether|end]
                                The game's natural features scattered over the
                                box, or one at a block: boulders, ice spikes,
                                ore veins, geodes, coral, lakes and more.
                                cubit feature-kinds lists them
      forest <x1> <y1> <z1> <x2> <y2> <z2> <kind>,<kind>... [<percent>] [<seed>] [nether|end]
                                trees as the game grows them, tried at that
                                share of the box's columns (5 unless given),
                                as WorldEdit's //forest
      tree <x> <y> <z> <kind>,<kind>... [<seed>] [nether|end]
                                one tree on that block, on any ground;
                                `cubit tree-kinds` lists the kinds
      chunk <cx> <cz> <change>... [nether|end]
                                change what is stored of one chunk, in one
                                step: set <part> <path> <snbt>, add <part>
                                <path>|- <key>|- <snbt>, remove <part> <path>
                                (parts blocks, entities, poi; paths as for
                                raw), block <section> <from> <to>, biome
                                <section> <from> <to>
      drain <x1> <y1> <z1> <x2> <y2> <z2> [water|lava|both] [waterlogged] [nether|end]
                                water (by default) or lava to air, with the
                                bubble columns, kelp and seagrass water holds;
                                waterlogged dries blocks that hold water
      settle <x1> <y1> <z1> <x2> <y2> <z2> [water|lava|both] [nether|end]
                                flowing water or lava made still: sources
      naturalize <x1> <y1> <z1> <x2> <y2> <z2> [nether|end]
                                make the grass, dirt and stone of each column
                                as the ground is: grass, three of dirt, stone
      move <x1> <y1> <z1> <x2> <y2> <z2> <dx> <dy> <dz> [noair] [biomes] [leave] [nether|end]
                                move the box, block data and entities, by dx
                                dy dz, leaving air or the pattern given; its
                                biomes come along with biomes
      biome <x1> <y1> <z1> <x2> <y2> <z2> <biome> [only <biomes>] [nether|end]
                                set the biome of every biome cell the box
                                reaches (4 x 4 x 4 blocks, a column before
                                1.15, one block since 26.4), only where it is one of the biomes
                                given, such as only plains,forest
      preview <command> ...     count what fill, replace, paste, import or
                                one of the commands above would change
      history | undo | redo
      save                      write the staged changes into the world
      discard                   drop them
                                A pattern is blocks with weights, such as
                                stone or 60%stone_bricks,40%cracked_stone_bricks.
  cubit biome-at <world-folder> <x> <y> <z> [nether|end]
                                Show the biome at a block, edits staged and
                                not saved included
  cubit convert <world-folder> <new-folder> <java-version|bedrock> [name]
                                [player=<player>] [account=<uuid>]
                                Make the world anew, in a folder that must not
                                exist, for an older Java version (from 1.14.4)
                                or the other edition: blocks, what they hold,
                                entities, biomes, settings and players. Blocks
                                the new game does not have become the closest
                                it has, each named. The other edition gets one
                                player, its host: the world's host or only
                                player, or the one named (none: nobody);
                                account is the Java account they play with,
                                else that of the Java worlds beside the new
                                one. The world itself is only read
  cubit recover <world-folder>  Finish or discard a change that was interrupted
  cubit backups <world-folder>  List the world's backups
  cubit restore <world-folder> <backup>
                                Put the world back to a backup. The current
                                state is backed up first.
  cubit help                    Show this text
  cubit version                 Show the version of this program

Backups are kept in CUBIT_BACKUPS, by default %LOCALAPPDATA%\\Cubit\\backups on
Windows and ~/.local/share/cubit/backups elsewhere; stages in CUBIT_STAGES, by
default next to them in stages.";

const MAX_LISTED: usize = 25;

/// Keeps quiet when whoever reads the output has stopped, as `cubit info | head`
/// does: `println!` panics then, which is no fault to report. It still
/// unwinds, so what was open is closed properly.
fn quiet_when_nobody_reads() {
    let report = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let unread = info
            .payload()
            .downcast_ref::<String>()
            .is_some_and(|m| m.starts_with("failed printing to stdout"));
        if !unread {
            report(info);
        }
    }));
}

fn main() -> ExitCode {
    quiet_when_nobody_reads();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["info", world] if cubit_bedrock::is_bedrock_world(Path::new(world)) => {
            bedrock_info(Path::new(world))
        }
        ["info", world] => info(Path::new(world)),
        ["verify", world] if cubit_bedrock::is_bedrock_world(Path::new(world)) => {
            bedrock_verify(Path::new(world), MAX_LISTED)
        }
        ["verify", "--all", world] if cubit_bedrock::is_bedrock_world(Path::new(world)) => {
            bedrock_verify(Path::new(world), usize::MAX)
        }
        ["block-at", world, "-"] => bedrock_blocks_listed(Path::new(world)),
        ["block-at", world, x, y, z, rest @ ..] if rest.len() <= 1 => {
            bedrock_block_at(Path::new(world), [x, y, z], rest.first().copied())
        }
        ["structures", world, rest @ ..] if rest.len() <= 1 => {
            bedrock_structures(Path::new(world), rest.first().map(Path::new))
        }
        ["block-entities", world, rest @ ..] if rest.len() <= 1 => {
            bedrock_block_entities(Path::new(world), rest.first().copied())
        }
        ["entities", world, rest @ ..] if rest.len() <= 2 => {
            bedrock_entities(Path::new(world), rest.first().copied(), rest.get(1) == Some(&"records"))
        }
        ["data", world, rest @ ..] => data_command(Path::new(world), rest),
        ["player", world, rest @ ..]
            if rest.len() <= 1 && cubit_bedrock::is_bedrock_world(Path::new(world)) =>
        {
            bedrock_players(Path::new(world), rest.first().copied())
        }
        ["player", world, rest @ ..] => player_command(Path::new(world), rest),
        ["raw", world, rest @ ..] => raw_command(Path::new(world), rest),
        ["biome-at", world, rest @ ..] if rest.len() == 3 || rest.len() == 4 => {
            biome_at(Path::new(world), rest)
        }
        ["structure", file, "count", rest @ ..] if rest.len() <= 1 && rest.iter().all(|w| *w == "blocks") => {
            structure_count(Path::new(file), !rest.is_empty())
        }
        ["script", file] => script_info(Path::new(file)),
        ["structure", file] => structure_info(Path::new(file)),
        ["structure", file, out] => structure_convert(Path::new(file), Path::new(out)),
        ["game-world", world, dest, rest @ ..] => game_world(Path::new(world), Path::new(dest), rest),
        ["game-world-waiting", dest, rest @ ..] => game_world_waiting(Path::new(dest), rest),
        ["chunk", world, cx, cz, rest @ ..] if rest.len() <= 1 => {
            show_chunk(Path::new(world), cx, cz, rest.first())
        }
        ["tree-kinds"] => {
            for k in &cubit_world::tree::KINDS {
                println!("{}\t{}", k.id, k.name);
            }
            Ok(true)
        }
        ["tree-samples", kind, count] => tree_samples(kind, count).map(|()| true),
        ["feature-kinds"] => {
            for k in &cubit_world::feature::KINDS {
                println!("{}\t{}\t{}", k.id, k.group, k.name);
            }
            Ok(true)
        }
        ["feature-samples", kind, count, ground, medium, rest @ ..] => {
            feature_samples(kind, count, ground, medium, rest.first().copied(), rest.get(1).copied())
                .map(|()| true)
        }
        ["verify", world] => verify(Path::new(world), MAX_LISTED),
        ["verify", "--all", world] => verify(Path::new(world), usize::MAX),
        ["set-block", world, "-"] if cubit_bedrock::is_bedrock_world(Path::new(world)) => {
            bedrock_set_blocks(Path::new(world), None)
        }
        ["set-block", world, x, y, z, block, rest @ ..]
            if rest.len() <= 1 && cubit_bedrock::is_bedrock_world(Path::new(world)) =>
        {
            bedrock_set_blocks(Path::new(world), Some(([x, y, z], block, rest.first().copied())))
        }
        ["set-block", world, x, y, z, block, rest @ ..] if rest.len() <= 1 => {
            set_block_command(Path::new(world), [x, y, z], block, rest.first().copied())
        }
        ["stage", world, rest @ ..] => stage_command(Path::new(world), rest),
        ["convert", world, out, target, rest @ ..] if rest.len() <= 3 => {
            convert_command(Path::new(world), Path::new(out), target, rest)
        }
        ["recover", world] => recover(Path::new(world)),
        ["backups", world] => backups(Path::new(world)),
        ["restore", world, id] => restore(Path::new(world), id),
        ["version" | "--version" | "-V"] => {
            println!("cubit {}", env!("CARGO_PKG_VERSION"));
            Ok(true)
        }
        [] | ["help" | "--help" | "-h"] => {
            println!("{USAGE}");
            Ok(true)
        }
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn info(world: &Path) -> Result<bool> {
    let s = read_summary(world)?;
    let unknown = || "unknown".to_owned();
    println!("Name          {}", s.name);
    println!("Version       {}", s.version.clone().unwrap_or_else(unknown));
    println!("DataVersion   {}", s.data_version.map_or_else(unknown, |v| v.to_string()));
    println!("Game mode     {}", s.game_mode.map_or_else(unknown, |m| m.label().to_owned()));
    println!("Seed          {}", s.seed.map_or_else(unknown, |v| v.to_string()));
    println!("Spawn         {}", s.spawn.map_or_else(unknown, |[x, y, z]| format!("{x} {y} {z}")));
    println!("Folder        {}", s.folder.display());
    println!("Size          {:.1} MB", s.size_bytes as f64 / 1_000_000.0);
    println!(
        "Regions       {} block ({} chunks), {} entity, {} POI",
        s.regions.block_files, s.regions.chunks, s.regions.entity_files, s.regions.poi_files
    );
    println!(
        "Dimensions    Overworld {} chunks, Nether {}, End {}",
        s.regions.overworld_chunks, s.regions.nether_chunks, s.regions.end_chunks
    );
    if !s.dimension_folders.is_empty() {
        let names: Vec<_> =
            s.dimension_folders.iter().filter_map(|p| p.file_name()).map(|n| n.to_string_lossy()).collect();
        println!("Kept beside   {} (the server's Nether and End)", names.join(", "));
    }
    Ok(true)
}

fn bedrock_info(folder: &Path) -> Result<bool> {
    let world = cubit_bedrock::World::open(folder)?;
    let s = world.summary();
    let unknown = || "unknown".to_owned();
    println!("Name          {}", s.name);
    println!("Edition       Bedrock (level.dat storage version {})", s.storage_version);
    println!("Version       {}", s.version.clone().unwrap_or_else(unknown));
    let mode =
        |m: i64| cubit_bedrock::game_mode_label(m).map_or_else(|| format!("game type {m}"), str::to_owned);
    println!("Game mode     {}", s.game_mode.map_or_else(unknown, mode));
    println!("Seed          {}", s.seed.map_or_else(unknown, |v| v.to_string()));
    // y 32767 is the game's mark for a spawn on the ground: the ground its chunk stores, if the chunk exists.
    let spawn = |[x, y, z]: [i64; 3]| match world.spawn() {
        Some([_, ground, _]) if y == 32767 => format!("{x} {ground} {z} (on the ground)"),
        _ if y == 32767 => format!("{x} (on the ground of a chunk not made yet) {z}"),
        _ => format!("{x} {y} {z}"),
    };
    println!("Spawn         {}", s.spawn.map_or_else(unknown, spawn));
    println!("Folder        {}", folder.display());
    println!("Size          {:.1} MB", s.size_bytes as f64 / 1_000_000.0);
    let dims: Vec<String> = s.chunks.iter().map(|(d, n)| format!("{} {n} chunks", d.name())).collect();
    println!("Dimensions    {}", if dims.is_empty() { "no chunks".to_owned() } else { dims.join(", ") });
    println!("Database      {} keys, {} sub-chunks", s.keys, s.sub_chunks);
    let all = world.actors()?;
    println!("Entities      {}", all.actors.len());
    Ok(true)
}

/// `cubit player` on a Bedrock world: its players, or one player's values
/// and items, one a line separated by tabs.
fn bedrock_players(folder: &Path, key: Option<&str>) -> Result<bool> {
    let world = open_bedrock(folder)?;
    let players = world.players()?;
    let xyz = |p: Option<[f64; 3]>| p.map_or_else(|| "? ? ?".to_owned(), |[x, y, z]| format!("{x} {y} {z}"));
    let Some(key) = key else {
        for p in &players {
            println!(
                "{}\t{}\t{}\tdimension {}\t{}",
                p.key,
                if p.host { "host" } else { "server player" },
                xyz(p.feet()),
                p.dimension().map_or_else(|| "?".to_owned(), |d| d.to_string()),
                p.accounts.join(" ")
            );
        }
        eprintln!("{} players", players.len());
        return Ok(true);
    };
    let Some(p) = players.iter().find(|p| p.key == key) else {
        return Err(format!("no player {key}: `cubit player <world>` lists them").into());
    };
    let n = |v: Option<f64>| v.map_or_else(|| "-".to_owned(), |v| v.to_string());
    // The id the game names them by, as a tamed animal's owner (`OwnerNew`).
    println!("unique_id\t{}", p.unique_id().map_or_else(|| "-".to_owned(), |u| u.to_string()));
    println!("feet\t{}", xyz(p.feet()));
    println!("stored\t{}", xyz(p.position()));
    println!("rotation\t{}", p.rotation().map_or_else(|| "-".to_owned(), |[a, b]| format!("{a} {b}")));
    println!("dimension\t{}", p.dimension().map_or_else(|| "-".to_owned(), |d| d.to_string()));
    println!("game_mode\t{}", p.game_mode().map_or_else(|| "-".to_owned(), |d| d.to_string()));
    for (label, name) in [
        ("health", "minecraft:health"),
        ("hunger", "minecraft:player.hunger"),
        ("saturation", "minecraft:player.saturation"),
        ("exhaustion", "minecraft:player.exhaustion"),
        ("level", "minecraft:player.level"),
        ("level_progress", "minecraft:player.experience"),
    ] {
        println!("{label}\t{}", n(p.attribute(name)));
    }
    let c = p.compound();
    println!(
        "selected_slot\t{}",
        c.and_then(|c| c.get_i64("SelectedInventorySlot")).map_or_else(|| "-".to_owned(), |v| v.to_string())
    );
    println!(
        "spawn\t{}",
        p.spawn()
            .map_or_else(|| "world spawn".to_owned(), |([x, y, z], d)| format!("{x} {y} {z} dimension {d}"))
    );
    for i in p.items() {
        let enchantments: Vec<String> = i
            .stack
            .enchantments
            .iter()
            .map(|(id, lvl)| {
                cubit_registry::bedrock::enchantment(*id)
                    .map_or_else(|| format!("#{id}:{lvl}"), |e| format!("{}:{lvl}", e.name))
            })
            .collect();
        println!(
            "item\t{}\t{}\t{}\t{}\twear {}\t{}\t{}\t{}",
            i.container.name(),
            i.slot,
            i.stack.id,
            i.stack.count,
            i.stack.wear.map_or_else(|| "-".to_owned(), |w| w.to_string()),
            enchantments.join(","),
            i.stack.custom_name.as_deref().unwrap_or(""),
            i.stack.lore.join("|")
        );
    }
    // The whole record, last: for gates that compare what else it keeps.
    println!("record\t{}", cubit_nbt::snbt::to_snbt(&p.nbt.tag));
    Ok(true)
}

/// `cubit structures`: the structures a Bedrock world keeps, one a line,
/// written as files into `export` where given.
fn bedrock_structures(folder: &Path, export: Option<&Path>) -> Result<bool> {
    let world = open_bedrock(folder)?;
    let saved = world.saved_structures()?;
    if let Some(dir) = export {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    for (name, bytes) in &saved {
        if let Some(dir) = export {
            // A name such as mystructure:house, as the game's Export names the file.
            let file = dir.join(format!("{}.mcstructure", name.rsplit(':').next().unwrap_or(name)));
            std::fs::write(&file, bytes).map_err(|e| format!("{}: {e}", file.display()))?;
        }
        match cubit_bedrock::structure::read(bytes) {
            Ok(s) => {
                let blocks = s.blocks.iter().filter(|b| b.is_some()).count();
                let [x, y, z] = s.size;
                println!(
                    "{name}\t{x} x {y} x {z}\t{blocks} blocks\t{} block entities\t{} entities",
                    s.block_entities.len(),
                    s.entities.len()
                );
            }
            Err(e) => println!("{name}\tdoes not read: {e}"),
        }
    }
    eprintln!("{} structures", saved.len());
    Ok(true)
}

/// `cubit block-entities`: each block entity of a Bedrock world, one a line.
fn bedrock_block_entities(folder: &Path, dimension: Option<&str>) -> Result<bool> {
    use cubit_bedrock::Dimension;
    let dimensions = match dimension {
        None | Some("overworld") => vec![Dimension::OVERWORLD],
        Some("nether") => vec![Dimension::NETHER],
        Some("end") => vec![Dimension::END],
        Some("all") => vec![Dimension::OVERWORLD, Dimension::NETHER, Dimension::END],
        Some(other) => return Err(format!("unknown dimension {other}: overworld, nether, end or all").into()),
    };
    let world = open_bedrock(folder)?;
    let mut shown = 0;
    for d in dimensions {
        for (cx, cz) in world.chunk_positions(d) {
            let Some(list) = world.block_entities(d, cx, cz)? else { continue };
            for (entity, _) in &list.entities {
                let at = cubit_bedrock::world::position_of(entity)
                    .map_or_else(|| "? ? ?".to_owned(), |[x, y, z]| format!("{x} {y} {z}"));
                println!("{}\t{at}\t{}", d.name(), cubit_nbt::snbt::to_snbt(&entity.tag));
                shown += 1;
            }
        }
    }
    eprintln!("{shown} block entities");
    Ok(true)
}

/// `cubit entities`: each entity of a Bedrock world, one a line.
fn bedrock_entities(folder: &Path, dimension: Option<&str>, records: bool) -> Result<bool> {
    use cubit_bedrock::{Dimension, Stored};
    let only = match dimension {
        None | Some("overworld") => Some(Dimension::OVERWORLD),
        Some("nether") => Some(Dimension::NETHER),
        Some("end") => Some(Dimension::END),
        Some("all") => None,
        Some(other) => return Err(format!("unknown dimension {other}: overworld, nether, end or all").into()),
    };
    let world = open_bedrock(folder)?;
    let all = world.actors()?;
    let mut shown = 0;
    for a in all.actors.iter().filter(|a| only.is_none_or(|d| a.dimension == d)) {
        let xyz =
            |p: Option<[f64; 3]>| p.map_or_else(|| "? ? ?".to_owned(), |[x, y, z]| format!("{x} {y} {z}"));
        let (feet, pos) = (xyz(a.feet()), xyz(a.position()));
        let (key, chunk) = match a.stored {
            Stored::Own(k) => (
                k.iter().map(|b| format!("{b:02x}")).collect::<String>(),
                format!("{} {}", a.chunk.0, a.chunk.1),
            ),
            Stored::InChunk(_) => ("-".to_owned(), format!("{} {} old form", a.chunk.0, a.chunk.1)),
        };
        println!(
            "{}\t{}\t{feet}\t{}\t{key}\t{pos}\t{chunk}\t{}",
            a.dimension.name(),
            a.identifier().as_deref().unwrap_or("(no identifier)"),
            a.unique_id().map_or_else(|| "-".to_owned(), |id| id.to_string()),
            a.name().unwrap_or("")
        );
        // With `records`, the whole record on the next line, for gates that compare what else it keeps.
        if records {
            println!("record\t{}", cubit_nbt::snbt::to_snbt(&a.nbt.tag));
        }
        shown += 1;
    }
    eprintln!("{shown} entities");
    for missing in &all.missing {
        eprintln!(
            "A chunk's list names entity {}, which has no record",
            missing.iter().map(|b| format!("{b:02x}")).collect::<String>()
        );
    }
    Ok(all.missing.is_empty())
}

fn bedrock_verify(folder: &Path, listed: usize) -> Result<bool> {
    let started = std::time::Instant::now();
    let world = cubit_bedrock::World::open(folder)?;
    let report = cubit_bedrock::verify(&world);
    println!("Verified {} in {:.2} s", folder.display(), started.elapsed().as_secs_f64());
    println!();
    for (kind, n) in &report.checked {
        println!("  {n:>8}  {kind}");
        if *kind == cubit_bedrock::verify::SUB_CHUNKS {
            println!("  {:>8}    of them with a second layer", report.two_layer_sub_chunks);
        }
    }
    if !report.unread.is_empty() {
        let kept: Vec<String> = report.unread.iter().map(|(k, n)| format!("{k} {n}")).collect();
        println!("Kept as they are, unread: {}", kept.join(", "));
    }
    println!();
    if !report.failures.is_empty() {
        println!("Failures ({}):", report.failures.len());
        for f in report.failures.iter().take(listed) {
            println!("  {f}");
        }
        if report.failures.len() > listed {
            println!("  ... and {} more (--all lists them)", report.failures.len() - listed);
        }
        println!();
        println!("Some records cannot be read or written back exactly.");
    } else {
        println!("Every record read and wrote back byte for byte.");
    }
    Ok(report.ok())
}

fn bedrock_position(
    x: &str,
    y: &str,
    z: &str,
    dimension: Option<&str>,
) -> Result<([i32; 3], cubit_bedrock::Dimension)> {
    let n = |v: &str| v.parse::<i32>().map_err(|_| format!("{v} is not a whole number"));
    let at = [n(x)?, n(y)?, n(z)?];
    let dimension = match dimension {
        None | Some("overworld") => cubit_bedrock::Dimension::OVERWORLD,
        Some("nether") => cubit_bedrock::Dimension::NETHER,
        Some("end") => cubit_bedrock::Dimension::END,
        Some(other) => return Err(format!("{other} is not overworld, nether or end").into()),
    };
    Ok((at, dimension))
}

fn open_bedrock(folder: &Path) -> Result<cubit_bedrock::World> {
    if !cubit_bedrock::is_bedrock_world(folder) {
        return Err(format!("{} is not a Bedrock world", folder.display()).into());
    }
    Ok(cubit_bedrock::World::open(folder)?)
}

/// Sets one block of a Bedrock world, or with none given every line
/// 'x y z block [nether|end]' of standard input, in one write: the world is
/// backed up first, and nothing is written while the game has it open.
fn bedrock_set_blocks(folder: &Path, one: Option<([&&str; 3], &str, Option<&str>)>) -> Result<bool> {
    let mut blocks = Vec::new();
    let mut add = |[x, y, z]: [&str; 3], block: &str, dimension: Option<&str>| -> Result<()> {
        let (at, dimension) = bedrock_position(x, y, z, dimension)?;
        blocks.push(cubit_bedrock::SetBlock { dimension, at, state: block.parse()? });
        Ok(())
    };
    match one {
        Some(([x, y, z], block, dimension)) => add([x, y, z], block, dimension)?,
        None => {
            for line in std::io::stdin().lines() {
                let line = line?;
                match line.split_whitespace().collect::<Vec<_>>().as_slice() {
                    [] => {}
                    [x, y, z, block] => add([x, y, z], block, None)?,
                    [x, y, z, block, d] => add([x, y, z], block, Some(d))?,
                    _ => return Err(format!("not x y z block [nether|end]: {line}").into()),
                }
            }
        }
    }
    let mut world = open_bedrock(folder)?;
    if cubit_bedrock::in_use(folder)? {
        return Err("The game has this world open; close it in the game first.".into());
    }
    let changes = world.set_blocks(&blocks)?;
    if changes.is_empty() {
        println!("Every block is as asked already; nothing to write.");
        return Ok(true);
    }
    let label = match one {
        Some(([x, y, z], block, _)) => format!("Set {x} {y} {z} to {block}"),
        None => format!("Set {} blocks", blocks.len()),
    };
    BackupStore::new(BackupStore::default_location())
        .snapshot(&cubit_session::WorldFolders::single(folder), &label)?;
    world.db.write(&changes)?;
    println!("{label}: {} records written.", changes.len());
    Ok(true)
}

fn bedrock_blocks_listed(folder: &Path) -> Result<bool> {
    let world = open_bedrock(folder)?;
    let mut all_read = true;
    for line in std::io::stdin().lines() {
        let line = line?;
        let words: Vec<&str> = line.split_whitespace().collect();
        let (at, dimension) = match words.as_slice() {
            [] => continue,
            [x, y, z] => bedrock_position(x, y, z, None)?,
            [x, y, z, d] => bedrock_position(x, y, z, Some(d))?,
            _ => return Err(format!("not x y z [nether|end]: {line}").into()),
        };
        let [x, y, z] = at;
        // A record that does not read is reported on its line; the other positions are still answered.
        let read = world.blocks_at(dimension, at).and_then(|l| {
            Ok((
                l,
                world.storage_at(dimension, at)?,
                world.height_at(dimension, x, z)?,
                world.biome_at(dimension, at)?,
            ))
        });
        match read {
            Ok((None, ..)) => {
                all_read = false;
                println!("{x} {y} {z}\tnone\t\t\t\t");
            }
            Ok((Some(layers), storage, height, biome)) => {
                let block =
                    layers.first().map_or_else(|| "minecraft:air".to_owned(), cubit_bedrock::state_command);
                let bits = storage.first().map_or_else(String::new, |(b, _)| b.to_string());
                let second = layers.get(1).map_or_else(String::new, cubit_bedrock::state_command);
                let height = height.map_or_else(String::new, |h| h.to_string());
                let biome = biome.map_or_else(String::new, |b| b.to_string());
                println!("{x} {y} {z}\t{block}\t{bits}\t{second}\t{height}\t{biome}");
            }
            Err(e) => {
                all_read = false;
                println!("{x} {y} {z}\terror: {e}\t\t\t\t");
            }
        }
    }
    Ok(all_read)
}

fn bedrock_block_at(folder: &Path, [x, y, z]: [&&str; 3], dimension: Option<&str>) -> Result<bool> {
    let (at, dimension) = bedrock_position(x, y, z, dimension)?;
    let world = open_bedrock(folder)?;
    match world.blocks_at(dimension, at)? {
        None => {
            println!("No chunk there: the game has not generated it.");
            return Ok(false);
        }
        Some(layers) if layers.is_empty() => println!("Block         minecraft:air (no sub-chunk stored)"),
        Some(layers) => {
            for (i, state) in layers.iter().enumerate() {
                println!(
                    "{:<14}{}",
                    if i == 0 { "Block" } else { "Layer 2" },
                    cubit_bedrock::state_text(state)
                );
            }
        }
    }
    for (i, (bits, palette)) in world.storage_at(dimension, at)?.into_iter().enumerate() {
        println!(
            "{:<14}{bits} bits per block, {palette} block states",
            if i == 0 { "Stored" } else { "Layer 2 stored" }
        );
    }
    if let Some(entity) = world.block_entity_at(dimension, at)? {
        let id = entity.tag.as_compound().and_then(|c| c.get_str("id")).unwrap_or("(no id)");
        println!("Block entity  {id}");
        println!("Its data      {}", cubit_nbt::snbt::to_snbt(&entity.tag));
    }
    match world.biome_at(dimension, at)? {
        Some(b) => println!("Biome         {b} (the game's number)"),
        None => println!("Biome         unknown"),
    }
    Ok(true)
}

/// `true`, `false`, a whole number, a number with a point, or text.
fn data_value(text: &str) -> cubit_world::world_data::Value {
    use cubit_world::world_data::Value;
    match text {
        "true" => Value::Bool(true),
        "false" => Value::Bool(false),
        _ => text
            .parse::<i64>()
            .map(Value::Int)
            .or_else(|_| text.parse::<f64>().map(Value::Float))
            .unwrap_or_else(|_| Value::Text(text.to_owned())),
    }
}

fn show_value(v: &cubit_world::world_data::Value) -> String {
    use cubit_world::world_data::Value;
    match v {
        Value::Bool(b) => b.to_string(),
        Value::Int(n) => n.to_string(),
        Value::Float(f) => f.to_string(),
        Value::Text(t) => t.clone(),
    }
}

/// Shows the world's settings and game rules, or writes the edits given:
/// `set <key> <value>` and `rule <id> <value>`, any number, in one commit.
fn data_command(world: &Path, args: &[&str]) -> Result<bool> {
    use cubit_world::world_data::{DataEdit, read_world_data, world_data_changes};
    let bedrock = cubit_bedrock::is_bedrock_world(world);
    if args.is_empty() {
        let data = if bedrock {
            cubit_world::bedrock_data::read_world_data(world)?
        } else {
            read_world_data(world)?
        };
        for s in &data.settings {
            println!("{:<20}{:<28}{}", s.key, show_value(&s.value), s.file);
        }
        println!();
        println!("Game rules ({}):", data.rules_file);
        for r in &data.rules {
            let default = r.info.map_or(String::new(), |i| {
                if i.default == show_value(&r.value) {
                    String::new()
                } else {
                    format!("  (default {})", i.default)
                }
            });
            let stored = if r.stored { "" } else { "  (not stored yet)" };
            println!("  {:<48}{}{default}{stored}", r.id, show_value(&r.value));
        }
        return Ok(true);
    }
    let mut edits = Vec::new();
    let mut rest = args;
    while let [kind, name, value, tail @ ..] = rest {
        let value = data_value(value);
        edits.push(match *kind {
            "set" => DataEdit::Setting { key: (*name).to_owned(), value },
            "rule" => DataEdit::Rule { id: (*name).to_owned(), value },
            other => return Err(format!("{other} is not set or rule").into()),
        });
        rest = tail;
    }
    if !rest.is_empty() || edits.is_empty() {
        return Err("give set <key> <value> or rule <id> <value>, any number of them".into());
    }
    if bedrock {
        let saved = cubit_world::bedrock_data::save(
            world,
            &edits,
            &BackupStore::new(BackupStore::default_location()),
        )?;
        println!("Wrote {} edit(s){}.", edits.len(), if saved.level { " into level.dat" } else { "" });
        return Ok(true);
    }
    let changes = world_data_changes(world, &edits)?;
    let mut session = edit_session(world)?;
    report_recovery(&session);
    session.commit(&changes, &format!("Changed {} world setting(s)", edits.len()))?;
    println!("Wrote {} edit(s) into {} file(s).", edits.len(), changes.len());
    Ok(true)
}

/// Lists the world's players, shows one, or writes edits to one:
/// `set <key> <value>` and `remove <container> <slot>`, in one commit.
fn player_command(world: &Path, args: &[&str]) -> Result<bool> {
    use cubit_world::player_data::read_player;
    use cubit_world::players::{format_uuid, read_players};
    use cubit_world::world_data::world_data_changes;
    if cubit_bedrock::is_bedrock_world(world) {
        // Listing and showing are bedrock_players'; here a record's edits.
        let [key, rest @ ..] = args else { return Err("name the player by their record's key".into()) };
        let edits = player_edits(key, rest)?;
        let saved = cubit_world::bedrock_data::save(
            world,
            &edits,
            &BackupStore::new(BackupStore::default_location()),
        )?;
        println!("Wrote {} edit(s) into {} player record(s).", edits.len(), saved.players);
        return Ok(true);
    }
    let players = read_players(world)?;
    let Some((who, rest)) = args.split_first() else {
        for p in &players.players {
            let uuid = p.uuid.map_or_else(|| "-".to_owned(), format_uuid);
            let name = p.name.as_deref().unwrap_or(if p.host { "host" } else { "" });
            println!("{uuid:<38}{name:<18}{}", p.file);
        }
        for f in &players.unreadable {
            println!("unreadable: {f}");
        }
        return Ok(true);
    };
    let player = players
        .players
        .iter()
        .find(|p| {
            (*who == "host" && p.host)
                || p.uuid.is_some_and(|u| format_uuid(u) == *who)
                || p.name.as_deref() == Some(*who)
        })
        .ok_or_else(|| format!("{world:?} has no player {who}", world = world.display()))?;
    if rest.is_empty() {
        let data = read_player(world, &player.file)?;
        println!("{}", data.file);
        for v in &data.values {
            println!(
                "{:<16}{:<24}{}",
                v.key,
                show_value(&v.value),
                if v.editable { "" } else { "shown only" }
            );
        }
        match &data.respawn {
            Some(r) => println!(
                "{:<16}{} {} {} {} yaw {} pitch {}{}",
                "respawn",
                r.pos[0],
                r.pos[1],
                r.pos[2],
                r.dimension,
                r.yaw,
                r.pitch,
                if r.forced { " forced" } else { " bed" }
            ),
            None => println!("{:<16}none", "respawn"),
        }
        println!();
        for i in &data.items {
            let extra =
                if i.extra.is_empty() { String::new() } else { format!("  [{}]", i.extra.join(", ")) };
            println!("{:<12}{:<9}{:<40}{}{extra}", i.container.name(), i.slot, i.id, i.count);
            let d = &i.details;
            if let Some(name) = &d.name {
                println!("{:<21}name {:?}{}", "", name.text, if d.name_rich { " (formatted)" } else { "" });
            }
            for line in &d.lore {
                println!("{:<21}lore {:?}", "", line.text);
            }
            if !d.enchantments.is_empty() {
                let list: Vec<String> = d.enchantments.iter().map(|(e, l)| format!("{e}={l}")).collect();
                println!("{:<21}enchantments {}", "", list.join(","));
            }
            if let Some(damage) = d.damage {
                println!("{:<21}damage {damage}", "");
            }
            if d.unbreakable {
                println!("{:<21}unbreakable", "");
            }
        }
        return Ok(true);
    }
    let edits = player_edits(&player.file, rest)?;
    let changes = world_data_changes(world, &edits)?;
    let mut session = edit_session(world)?;
    report_recovery(&session);
    session.commit(&changes, &format!("Changed {} player value(s)", edits.len()))?;
    println!("Wrote {} edit(s) into {} file(s).", edits.len(), changes.len());
    Ok(true)
}

/// The edits `args` give for the player `file` (their file, or a Bedrock
/// player's record): `set <key> <value>`, `remove <container> <slot>`,
/// `item <container> <slot> <id> <count>`, `count`, `name`, `unname`,
/// `lore`, `enchantments`, `damage`, `respawn` and `unbreakable`.
fn player_edits(file: &str, args: &[&str]) -> Result<Vec<cubit_world::world_data::DataEdit>> {
    use cubit_world::item_data::DetailsEdit;
    use cubit_world::player_data::Container;
    use cubit_world::world_data::DataEdit;
    let rest = args;
    let file = file.to_owned();
    let mut edits = Vec::new();
    let mut tail = rest;
    let container =
        |name: &str| Container::parse(name).ok_or_else(|| format!("{name} is not inventory or ender_chest"));
    let count = |n: &str| n.parse::<u8>().map_err(|_| format!("{n} is not a count"));
    loop {
        tail = match tail {
            ["set", key, value, more @ ..] => {
                edits.push(DataEdit::PlayerValue { file: file.clone(), key: (*key).to_owned(), value: data_value(value) });
                more
            }
            ["remove", c, slot, more @ ..] => {
                edits.push(DataEdit::PlayerRemoveItem { file: file.clone(), container: container(c)?, slot: (*slot).to_owned() });
                more
            }
            ["item", c, slot, id, n, more @ ..] => {
                // An id without its namespace is the game's own.
                let id = if id.contains(':') { (*id).to_owned() } else { format!("minecraft:{id}") };
                edits.push(DataEdit::PlayerSetItem {
                    file: file.clone(),
                    container: container(c)?,
                    slot: (*slot).to_owned(),
                    id,
                    count: count(n)?,
                });
                more
            }
            ["count", c, slot, n, more @ ..] => {
                edits.push(DataEdit::PlayerItemCount { file: file.clone(), container: container(c)?, slot: (*slot).to_owned(), count: count(n)? });
                more
            }
            ["name", c, slot, text, more @ ..] => {
                let (style, more) = match more {
                    [s, rest @ ..] if s.starts_with("style=") => (Some(&s["style=".len()..]), rest),
                    _ => (None, more),
                };
                let line = text_line(text, style)?;
                edits.push(details(&file, container(c)?, slot, DetailsEdit { name: Some(Some(line)), ..DetailsEdit::default() }));
                more
            }
            ["unname", c, slot, more @ ..] => {
                edits.push(details(&file, container(c)?, slot, DetailsEdit { name: Some(None), ..DetailsEdit::default() }));
                more
            }
            ["lore", c, slot, n, more @ ..] => {
                let n: usize = n.parse().map_err(|_| format!("{n} is not a number of lore lines"))?;
                if more.len() < n {
                    return Err(format!("lore gives {n} lines, and only {} follow", more.len()).into());
                }
                let lines = more[..n].iter().map(|l| text_line(l, None)).collect::<Result<Vec<_>>>()?;
                edits.push(details(&file, container(c)?, slot, DetailsEdit { lore: Some(lines), ..DetailsEdit::default() }));
                &more[n..]
            }
            ["enchantments", c, slot, list, more @ ..] => {
                let levels = enchantment_levels(list)?;
                edits.push(details(&file, container(c)?, slot, DetailsEdit { enchantments: Some(levels), ..DetailsEdit::default() }));
                more
            }
            ["damage", c, slot, n, more @ ..] => {
                let n: u32 = n.parse().map_err(|_| format!("{n} is not an amount of damage"))?;
                edits.push(details(&file, container(c)?, slot, DetailsEdit { damage: Some(n), ..DetailsEdit::default() }));
                more
            }
            ["respawn", "none", more @ ..] => {
                edits.push(DataEdit::PlayerRespawn { file: file.clone(), respawn: None });
                more
            }
            ["respawn", x, y, z, dimension, yaw, pitch, kind, more @ ..] => {
                let int = |s: &str| s.parse::<i32>().map_err(|_| format!("{s} is not a whole number"));
                let float = |s: &str| s.parse::<f32>().map_err(|_| format!("{s} is not a number"));
                let forced = match *kind {
                    "forced" => true,
                    "bed" => false,
                    other => return Err(format!("a respawn point is forced or bed, not {other}").into()),
                };
                let dimension = if dimension.contains(':') { (*dimension).to_owned() } else { format!("minecraft:{dimension}") };
                edits.push(DataEdit::PlayerRespawn {
                    file: file.clone(),
                    respawn: Some(cubit_world::respawn::Respawn {
                        pos: [int(x)?, int(y)?, int(z)?],
                        dimension,
                        yaw: float(yaw)?,
                        pitch: float(pitch)?,
                        forced,
                    }),
                });
                more
            }
            ["unbreakable", c, slot, on, more @ ..] => {
                let on = match *on {
                    "true" => true,
                    "false" => false,
                    other => return Err(format!("unbreakable is true or false, not {other}").into()),
                };
                edits.push(details(&file, container(c)?, slot, DetailsEdit { unbreakable: Some(on), ..DetailsEdit::default() }));
                more
            }
            [] => break,
            _ => return Err("give set <key> <value>, remove <container> <slot>, item <container> <slot> <id> <count>, count <container> <slot> <count>, name, unname, lore, enchantments, damage or unbreakable, any number of them".into()),
        };
    }
    if edits.is_empty() {
        return Err("give at least one change".into());
    }
    Ok(edits)
}

/// A change to the extra data of the stack in a player's slot.
fn details(
    file: &str,
    container: cubit_world::player_data::Container,
    slot: &str,
    details: cubit_world::item_data::DetailsEdit,
) -> cubit_world::world_data::DataEdit {
    cubit_world::world_data::DataEdit::PlayerItemDetails {
        file: file.to_owned(),
        container,
        slot: slot.to_owned(),
        details,
    }
}

/// A line of text with a style such as `gold,bold,noitalic`.
fn text_line(text: &str, style: Option<&str>) -> Result<cubit_world::item_data::TextLine> {
    let mut line = cubit_world::item_data::TextLine::plain(text);
    for part in style.unwrap_or("").split(',').filter(|p| !p.is_empty()) {
        match part {
            "bold" => line.bold = true,
            "noitalic" => line.italic = false,
            colour => line.color = Some(colour.to_owned()),
        }
    }
    Ok(line)
}

/// Lists the data files, prints one's tags, or writes raw changes:
/// `set`, `add` and `remove`, in one commit.
fn raw_command(world: &Path, args: &[&str]) -> Result<bool> {
    use cubit_world::raw_data::{RawEdit, RawNode, raw_files, read_raw};
    use cubit_world::world_data::{DataEdit, world_data_changes};
    fn print(node: &RawNode, path: &str) {
        let kind = cubit_nbt::snbt::kind_name(node.kind);
        let known = node.known.as_ref().map(|k| format!("  [{}]", k.code())).unwrap_or_default();
        match &node.value {
            Some(v) => println!("{path}\t{kind}\t{v}{known}"),
            None => println!("{path}\t{kind}\t{} item(s){known}", node.len),
        }
        for c in &node.children {
            print(c, &if path == "/" { c.name.clone() } else { format!("{path}/{}", c.name) });
        }
    }
    match args {
        [] => {
            for f in raw_files(world)? {
                println!("{:<56}{} bytes", f.file, f.bytes);
            }
            return Ok(true);
        }
        [file] => {
            print(&read_raw(world, file)?, "/");
            return Ok(true);
        }
        _ => {}
    }
    let path =
        |p: &str| -> Vec<String> { p.split('/').filter(|s| !s.is_empty()).map(str::to_owned).collect() };
    let value = |v: &str| cubit_nbt::snbt::parse(v).map_err(|e| format!("{v}: {e}"));
    let mut edits = Vec::new();
    let mut tail = args;
    loop {
        tail = match tail {
            ["set", file, p, v, more @ ..] => {
                edits.push(DataEdit::Raw(RawEdit::Set { file: (*file).to_owned(), path: path(p), value: value(v)? }));
                more
            }
            ["add", file, p, key, v, more @ ..] => {
                let key = (*key != "-").then(|| (*key).to_owned());
                edits.push(DataEdit::Raw(RawEdit::Add { file: (*file).to_owned(), path: path(p), key, value: value(v)? }));
                more
            }
            ["remove", file, p, more @ ..] => {
                edits.push(DataEdit::Raw(RawEdit::Remove { file: (*file).to_owned(), path: path(p) }));
                more
            }
            [] => break,
            _ => return Err("give set <file> <path> <value>, add <file> <path> <key>|- <value> or remove <file> <path>, any number of them".into()),
        };
    }
    let changes = world_data_changes(world, &edits)?;
    let mut session = edit_session(world)?;
    report_recovery(&session);
    session.commit(&changes, &format!("Changed {} tag(s) in Cubit", edits.len()))?;
    println!("Wrote {} edit(s) into {} file(s).", edits.len(), changes.len());
    Ok(true)
}

fn verify(world: &Path, listed: usize) -> Result<bool> {
    let report = verify_world(world, |_| true)?;
    print_report(world, &report, listed);
    Ok(report.passed())
}

fn print_list(title: &str, items: &[Finding], listed: usize) {
    if items.is_empty() {
        return;
    }
    println!("{title} ({}):", items.len());
    for item in items.iter().take(listed) {
        println!("  {item}");
    }
    if items.len() > listed {
        println!("  ... and {} more (--all lists them)", items.len() - listed);
    }
    println!();
}

fn print_report(world: &Path, report: &VerifyReport, listed: usize) {
    println!("Verified {} in {:.2} s", world.display(), report.duration.as_secs_f64());
    println!();
    println!("{:<16}{:>8}{:>10}{:>14}", "", "Files", "Items", "NBT bytes");
    for t in &report.tallies {
        println!("{:<16}{:>8}{:>10}{:>14}", t.label, t.files, t.items, t.bytes);
    }
    if report.empty_regions > 0 {
        println!("{} region files are empty, as the game leaves them.", report.empty_regions);
    }
    println!("{} block and entity chunks decoded by the chunk model.", report.decoded_chunks);
    println!();
    print_list("Warnings", &report.warnings, listed);
    print_list("Failures", &report.failures, listed);
    if report.passed() {
        println!("Every item read and wrote back byte for byte.");
    } else {
        println!("Some items cannot be read or written back exactly.");
    }
}

fn set_block_command(world: &Path, xyz: [&str; 3], block: &str, dimension: Option<&str>) -> Result<bool> {
    let mut position = [0i32; 3];
    for (slot, text) in position.iter_mut().zip(xyz) {
        *slot = text.parse().map_err(|_| format!("{text} is not a whole number"))?;
    }
    let state: BlockState = block.parse()?;
    let dimension = match dimension {
        None | Some("overworld") => Dimension::Overworld,
        Some("nether") => Dimension::Nether,
        Some("end") => Dimension::End,
        Some(other) => return Err(format!("{other} is not overworld, nether or end").into()),
    };
    let mut session = edit_session(world)?;
    report_recovery(&session);
    let changes = set_block(world, dimension, position, &state)?;
    let [x, y, z] = position;
    if changes.is_empty() {
        println!("{x} {y} {z} is {state} already; nothing to write.");
        return Ok(true);
    }
    session.commit(&changes, &format!("Set {x} {y} {z} to {state}"))?;
    println!("Set {x} {y} {z} to {state}.");
    Ok(true)
}

/// Splits on commas outside square brackets: `a[x=1,y=2],b` is two items.
fn split_list(text: &str) -> Vec<&str> {
    let (mut out, mut depth, mut start) = (Vec::new(), 0, 0);
    for (i, c) in text.char_indices() {
        match c {
            '[' => depth += 1,
            ']' => depth -= 1,
            ',' if depth == 0 => {
                out.push(text[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(text[start..].trim());
    out.into_iter().filter(|s| !s.is_empty()).collect()
}

/// A mask whose `#region` is the box the command names first, where it does.
fn mask_of(text: &str, stage: &Stage, args: &[&str]) -> Result<Mask> {
    let v: Vec<i32> = args.iter().take(6).filter_map(|a| a.parse().ok()).collect();
    let region = match v.as_slice() {
        &[x1, y1, z1, x2, y2, z2] => Some(Region::Box(Selection::between([x1, y1, z1], [x2, y2, z2]))),
        _ => None,
    };
    let named = cubit_world::mask::Named { region_now: region.clone(), region, clipboard: None };
    Ok(Mask::parse_with(text, stage.world_version(), &named).map_err(|e| e.to_string())?)
}

/// `stone` or `60%stone_bricks,40%cracked_stone_bricks`.
fn parse_pattern(text: &str) -> Result<Pattern> {
    let mut entries = Vec::new();
    for item in split_list(text) {
        let (weight, block) = match item.split_once('%') {
            Some((w, b)) => {
                (w.trim().parse::<u32>().map_err(|_| format!("{w} is not a whole-number weight"))?, b)
            }
            None => (1, item),
        };
        entries.push((block.trim().parse::<BlockState>()?, weight));
    }
    Ok(Pattern::weighted(entries)?)
}

fn parse_dimension(text: Option<&&str>) -> Result<Dimension> {
    match text.copied() {
        None | Some("overworld") => Ok(Dimension::Overworld),
        Some("nether") => Ok(Dimension::Nether),
        Some("end") => Ok(Dimension::End),
        Some(other) => Err(format!("{other} is not overworld, nether or end").into()),
    }
}

/// A fill or replace from its arguments, after the command word.
fn parse_operation(stage: &Stage, kind: &str, args: &[&str]) -> Result<Operation> {
    let corners = |args: &[&str]| -> Result<Selection> {
        let mut v = [0i32; 6];
        for (slot, text) in v.iter_mut().zip(args) {
            *slot = text.parse().map_err(|_| format!("{text} is not a whole number"))?;
        }
        Ok(Selection::between([v[0], v[1], v[2]], [v[3], v[4], v[5]]))
    };
    match (kind, args) {
        ("fill", _) if args.len() == 7 || args.len() == 8 => {
            let (coords, rest) = args.split_at(6);
            Ok(Operation::fill(
                format!("Fill {}", rest[0]),
                parse_dimension(rest.get(1))?,
                corners(coords)?,
                parse_pattern(rest[0])?,
                None,
            ))
        }
        ("replace", _) if args.len() == 8 || args.len() == 9 => {
            let (coords, rest) = args.split_at(6);
            let mask = mask_of(rest[0], stage, args)?;
            Ok(Operation::fill(
                format!("Replace {} with {}", rest[0], rest[1]),
                parse_dimension(rest.get(2))?,
                corners(coords)?,
                parse_pattern(rest[1])?,
                Some(mask),
            ))
        }
        _ => Err(format!(
            "{kind} needs two corners and {}; see cubit help",
            if kind == "replace" { "a mask and a pattern" } else { "a pattern" }
        )
        .into()),
    }
}

fn print_summary(verb: &str, s: &Summary) {
    let ungenerated = if s.ungenerated > 0 {
        format!(", {} chunks not generated and left alone", s.ungenerated)
    } else {
        String::new()
    };
    let awaiting = if s.awaiting > 0 {
        format!(", nothing below y 0 in {} chunks, where the game has still to make the land", s.awaiting)
    } else {
        String::new()
    };
    let biomes = if s.biomes > 0 { format!(", {} biome cells", s.biomes) } else { String::new() };
    let entities = match s.entities {
        0 => String::new(),
        1 => " and 1 entity".to_owned(),
        n => format!(" and {n} entities"),
    };
    let kept = if s.kept > 0 {
        format!(", {} kept as players spent long enough in them", s.kept)
    } else {
        String::new()
    };
    if s.deleted > 0 || s.kept > 0 {
        println!("{verb}: {} - {} chunks deleted{kept}{ungenerated} ({} ms).", s.name, s.deleted, s.millis);
    } else {
        println!(
            "{verb}: {} - {} blocks{entities}{biomes} in {} chunks{ungenerated}{awaiting} ({} ms).",
            s.name, s.blocks, s.chunks, s.millis
        );
    }
    if !s.removed.is_empty() {
        let list: Vec<String> = s.removed.iter().map(|(id, n)| format!("{n} {id}")).collect();
        println!("  Removes block data: {}.", list.join(", "));
    }
    if !s.absent.is_empty() {
        let list: Vec<String> = s.absent.iter().map(|(name, n)| format!("{n} {name}")).collect();
        println!("  Left out, as this world's Minecraft does not have it: {}.", list.join(", "));
    }
}

/// What a script says of itself.
fn script_info(file: &Path) -> Result<bool> {
    let source = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
    if let Some(e) = cubit_world::script::problem(&source) {
        eprintln!("{}: {e}", file.display());
        return Ok(false);
    }
    let head = cubit_script::Head::read(&source)?;
    println!("{}", head.name.as_deref().unwrap_or("No name"));
    if let Some(about) = &head.about {
        println!("{about}");
    }
    for s in &head.settings {
        println!("  {}={}\t{}\t{}", s.key, s.kind.first(), s.kind.name(), s.label);
    }
    Ok(true)
}

/// Runs a script over a box and prints what it prints; nothing where it changes nothing.
fn run_script(stage: &Stage, file: &Path, rest: &[&str]) -> Result<Option<Operation>> {
    let source = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let (corners, rest) =
        rest.split_at_checked(6).ok_or("script needs a file and a box: x1 y1 z1 x2 y2 z2")?;
    let v: [i32; 6] = whole_numbers(corners)?;
    let (mut settings, mut seed, mut dimension) = (Vec::new(), 1, None);
    for word in rest {
        match word.split_once('=') {
            Some(("seed", n)) => seed = n.parse().map_err(|_| format!("{n} is not a whole number"))?,
            Some((key, value)) => settings.push((key.to_owned(), value.to_owned())),
            None => dimension = Some(word),
        }
    }
    let region = Region::Box(Selection::between([v[0], v[1], v[2]], [v[3], v[4], v[5]]));
    let name = file.file_stem().map_or_else(|| "Script".to_owned(), |n| n.to_string_lossy().into_owned());
    let input = cubit_world::script::ScriptInput { source: &source, settings: &settings, seed, name: &name };
    let show = |lines: &[String]| lines.iter().for_each(|l| println!("{l}"));
    match stage.run_script(&input, parse_dimension(dimension)?, &region, &Progress::new()) {
        Ok(run) => {
            show(&run.lines);
            if run.more_lines > 0 {
                println!("... and {} more lines", run.more_lines);
            }
            if run.operation.is_none() {
                let missed = match run.ungenerated {
                    0 => String::new(),
                    n => format!("; the game has not generated {n} of the chunks it would change"),
                };
                println!("{name}: nothing changed{missed}.");
            }
            Ok(run.operation)
        }
        Err(e) => {
            if let cubit_world::script::ScriptFailure::Script { lines, .. } = &e {
                show(lines);
            }
            Err(format!("{}: {e}", file.display()).into())
        }
    }
}

/// How many found blocks `cubit stage ... find` lists.
const FOUND_SHOWN: usize = 50;

/// Makes a world anew for another version or edition and says what became of it.
fn convert_command(world: &Path, out: &Path, target: &str, rest: &[&str]) -> Result<bool> {
    use cubit_world::convert::{Options, Target, convert_world, java_targets};
    let version = |v: i32| cubit_registry::version_name(v).unwrap_or("?");
    let to = match target {
        "bedrock" => Target::Bedrock,
        v => Target::Java(java_targets().find(|t| version(*t) == v).ok_or_else(|| {
            let known: Vec<&str> = java_targets().map(version).collect();
            format!("{v} is not a version Cubit converts to: {} or bedrock", known.join(", "))
        })?),
    };
    let mut options = Options::default();
    for arg in rest {
        if let Some(who) = arg.strip_prefix("player=") {
            options.player = Some(who);
        } else if let Some(uuid) = arg.strip_prefix("account=") {
            let uuid =
                cubit_world::players::parse_uuid(uuid).ok_or_else(|| format!("{uuid} is not a UUID"))?;
            options.account = Some(uuid);
        } else if options.name.replace(arg).is_some() {
            return Err(format!("{arg}: a new world has one name").into());
        }
    }
    let started = std::time::Instant::now();
    let r = convert_world(world, out, to, &options, &cubit_world::stage::Progress::new())?;
    println!(
        "Converted to {}: {} chunks, {} block entities, {} entities, {} players ({} ms).",
        to.name(),
        r.chunks,
        r.block_entities,
        r.entities,
        r.players,
        started.elapsed().as_millis()
    );
    if r.shallow > 0 {
        println!("{} chunks have no land below y 0: the source's game had still to make it.", r.shallow);
    }
    if r.unfinished > 0 {
        println!("{} chunks the game had not finished are left for the new one to make.", r.unfinished);
    }
    if r.outside > 0 {
        println!("{} blocks lie above or below what it can hold and are left out.", r.outside);
    }
    for (from, with, n) in &r.replaced {
        println!("block\t{from}\t{with}\t{n}");
    }
    for (from, with) in &r.biomes {
        println!("biome\t{from}\t{with}");
    }
    for (what, n) in &r.lost {
        println!("left out\t{what}\t{n}");
    }
    for note in &r.notes {
        println!("{note}");
    }
    Ok(true)
}

fn stage_command(world: &Path, args: &[&str]) -> Result<bool> {
    // A save a power cut stopped is finished first; its staged edits go with it.
    match cubit_world::stage::finish_interrupted_save(world) {
        Ok(Some(recovery)) => report_recovered(recovery),
        Ok(None) => {}
        Err(e) => eprintln!("An interrupted save could not be finished: {e}"),
    }
    let dir = Stage::location_for(world)?;
    let mut stage = Stage::open(&dir, world)?;
    // `--mask <mask>`: the global mask every edit of the command is held to.
    let (args, global) = match args.iter().position(|a| *a == "--mask") {
        Some(i) => {
            let text = args.get(i + 1).ok_or("--mask needs a mask, such as \"=y<64\"")?;
            let rest: Vec<&str> = args[..i].iter().chain(&args[i + 2..]).copied().collect();
            let mask = mask_of(text, &stage, rest.get(1..).unwrap_or(&[]))?;
            (rest, Some(mask))
        }
        None => (args.to_vec(), None),
    };
    let args = args.as_slice();
    let global = &global;
    let apply = |stage: &mut Stage, op: Operation| stage.apply(&op.with_global_mask(global.clone()));
    let preview = |stage: &Stage, op: Operation| stage.preview(&op.with_global_mask(global.clone()));
    match args {
        ["fill" | "replace", ..] => {
            let op = parse_operation(&stage, args[0], &args[1..])?;
            print_summary("Staged", &apply(&mut stage, op)?);
        }
        ["preview", kind @ ("fill" | "replace"), rest @ ..] => {
            print_summary("Would change", &preview(&stage, parse_operation(&stage, kind, rest)?)?);
        }
        ["paste", rest @ ..] => {
            let op = parse_paste(&stage, rest)?;
            print_summary("Staged", &apply(&mut stage, op)?);
        }
        ["preview", "paste", rest @ ..] => {
            let op = parse_paste(&stage, rest)?;
            print_summary("Would change", &preview(&stage, op)?);
        }
        ["find", blocks, rest @ ..] if rest.len() <= 1 => {
            let mask = Mask::parse(blocks, stage.world_version()).map_err(|e| e.to_string())?;
            let found = stage.find(
                parse_dimension(rest.first())?,
                &mask,
                None,
                [0, 0, 0],
                &cubit_world::stage::Progress::new(),
            )?;
            for ([x, y, z], state) in found.positions.iter().take(FOUND_SHOWN) {
                println!("{x} {y} {z}\t{state}");
            }
            println!(
                "{} found in {} chunks{}",
                found.total,
                found.chunks,
                if found.total > FOUND_SHOWN as u64 {
                    format!("; the {FOUND_SHOWN} nearest to 0 0 0 shown")
                } else {
                    String::new()
                }
            );
        }
        ["count", x1, y1, z1, x2, y2, z2, rest @ ..] if rest.len() <= 2 => {
            let v: [i32; 6] = whole_numbers(&[x1, y1, z1, x2, y2, z2])?;
            let by_block = rest.contains(&"blocks");
            let dimension = parse_dimension(rest.iter().find(|w| **w != "blocks"))?;
            let region = Region::Box(Selection::between([v[0], v[1], v[2]], [v[3], v[4], v[5]]));
            let d = stage.distribution(dimension, &region, &cubit_world::stage::Progress::new())?;
            print_distribution(&d, by_block);
        }
        ["blocks"] => {
            let era = stage.era().ok_or("blocks is for worlds from before Minecraft 1.13")?;
            for state in era.blocks() {
                println!("{state}");
            }
        }
        ["trim", x1, y1, z1, x2, y2, z2, rest @ ..] if rest.len() <= 2 => {
            let v: [i32; 6] = whole_numbers(&[x1, y1, z1, x2, y2, z2])?;
            let blocks = rest.iter().find(|w| !matches!(**w, "nether" | "end"));
            let dimension = parse_dimension(rest.iter().find(|w| matches!(**w, "nether" | "end")))?;
            let mask = blocks
                .map(|b| Mask::parse(b, stage.world_version()).map_err(|e| e.to_string()))
                .transpose()?;
            let region = Region::Box(Selection::between([v[0], v[1], v[2]], [v[3], v[4], v[5]]));
            match stage.trimmed(dimension, &region, mask.as_ref(), &cubit_world::stage::Progress::new())? {
                Some(b) => {
                    println!("{} {} {} {} {} {}", b.min[0], b.min[1], b.min[2], b.max[0], b.max[1], b.max[2])
                }
                None => println!("no block to keep"),
            }
        }
        ["fill-hole", x, y, z, pattern, rest @ ..] => {
            let start: [i32; 3] = whole_numbers(&[x, y, z])?;
            let around = rest.contains(&"around");
            let is_dimension = |w: &str| matches!(w, "overworld" | "nether" | "end");
            let numbers: Vec<u32> = rest
                .iter()
                .filter(|w| **w != "around" && !is_dimension(w))
                .map(|w| w.parse().map_err(|_| format!("{w} is not understood here; see cubit help")))
                .collect::<std::result::Result<_, _>>()?;
            let (&radius, more) = numbers.split_first().ok_or("fill-hole needs a radius")?;
            if radius > HOLE_MAX || more.len() > 1 || more.contains(&0) {
                return Err(
                    format!("fill-hole takes a radius of 0 to {HOLE_MAX} and a depth of 1 or more").into()
                );
            }
            let depth = more.first().copied().unwrap_or(if around { 4096 } else { 1 });
            let dimension = parse_dimension(rest.iter().find(|w| is_dimension(w)))?;
            let hole = Hole { radius, depth, around };
            let (blocks, whole) = stage.hole(dimension, start, hole, &cubit_world::stage::Progress::new())?;
            let op = Operation::fill_region(
                format!("Fill the hole at {x} {y} {z} with {pattern}"),
                dimension,
                Region::Blocks(Arc::new(blocks)),
                parse_pattern(pattern)?,
                None,
            )
            .ok_or("the hole holds no air")?;
            print_summary("Staged", &apply(&mut stage, op)?);
            if !whole {
                println!("  It goes on past the radius.");
            }
        }
        ["export", x1, y1, z1, x2, y2, z2, file, rest @ ..] if rest.len() <= 1 => {
            export(&stage, [x1, y1, z1, x2, y2, z2], Path::new(file), rest.first())?;
        }
        ["import", file, rest @ ..] => {
            let op = parse_import(&stage, Path::new(file), rest)?;
            print_summary("Staged", &apply(&mut stage, op)?);
        }
        ["objects", rest @ ..] => {
            let v: [i32; 6] = whole_numbers(rest).map_err(|_| "objects needs the box: x1 y1 z1 x2 y2 z2")?;
            let dimension = parse_dimension(rest.get(6))?;
            let region = Region::Box(Selection::between([v[0], v[1], v[2]], [v[3], v[4], v[5]]));
            for o in stage.objects(dimension, &region, &cubit_world::stage::Progress::new())? {
                let name = o.name.unwrap_or_default();
                match o.key {
                    cubit_world::objects::ObjectKey::Block(p) => {
                        println!("block\t{} {} {}\t{}\t{name}\t{}", p[0], p[1], p[2], o.id, o.summary);
                    }
                    cubit_world::objects::ObjectKey::Entity(u) => println!(
                        "entity\t{}\t{:.2} {:.2} {:.2}\t{}\t{name}",
                        cubit_world::players::format_uuid(u),
                        o.position[0],
                        o.position[1],
                        o.position[2],
                        o.id
                    ),
                }
            }
        }
        ["object", x, y, z, change @ ..] => {
            let at: [i32; 3] = whole_numbers(&[x, y, z])?;
            let (edit, rest) = parse_object_edit(change)?;
            let dimension = parse_dimension(rest.first())?;
            let key = cubit_world::objects::ObjectKey::Block(at);
            let op = object_operation(&stage, dimension, key, at, &[edit])?;
            print_summary("Staged", &apply(&mut stage, op)?);
        }
        ["entity", uuid, x, y, z, change @ ..] => {
            let near: [i32; 3] = whole_numbers(&[x, y, z])?;
            let uuid =
                cubit_world::players::parse_uuid(uuid).ok_or_else(|| format!("{uuid} is not a UUID"))?;
            let (edit, rest) = parse_object_edit(change)?;
            let dimension = parse_dimension(rest.first())?;
            let op = object_operation(
                &stage,
                dimension,
                cubit_world::objects::ObjectKey::Entity(uuid),
                near,
                &[edit],
            )?;
            print_summary("Staged", &apply(&mut stage, op)?);
        }
        [kind @ ("remove-entities" | "preview-remove-entities"), rest @ ..] => {
            let v: [i32; 6] =
                whole_numbers(rest).map_err(|_| "remove-entities needs the box: x1 y1 z1 x2 y2 z2")?;
            let region = Region::Box(Selection::between([v[0], v[1], v[2]], [v[3], v[4], v[5]]));
            let mut filter = cubit_world::objects::RemoveFilter::default();
            let mut dimension = Dimension::Overworld;
            let mut words = rest[6..].iter();
            while let Some(w) = words.next() {
                match *w {
                    "drops" => filter.drops = true,
                    "things" => filter.things = true,
                    "nomobs" => filter.mobs = false,
                    "named" => filter.keep_named = false,
                    "pets" => filter.keep_tamed = false,
                    "villagers" => filter.keep_villagers = false,
                    "only" => {
                        let list = words
                            .next()
                            .ok_or("only names kinds, such as minecraft:zombie,minecraft:skeleton")?;
                        filter.kinds = Some(
                            list.split(',')
                                .map(
                                    |k| if k.contains(':') { k.to_owned() } else { format!("minecraft:{k}") },
                                )
                                .collect(),
                        );
                    }
                    d @ ("nether" | "end" | "overworld") => dimension = parse_dimension(Some(&d))?,
                    other => return Err(format!(
                        "{other:?} is not drops, things, nomobs, named, pets, villagers, only or a dimension"
                    )
                    .into()),
                }
            }
            let counts =
                stage.removal_counts(dimension, &region, &filter, &cubit_world::stage::Progress::new())?;
            for (id, n) in &counts {
                println!("{n}\t{id}");
            }
            let op = Operation::remove_entities("Remove entities", dimension, region, filter)
                .ok_or("the box holds no blocks")?;
            if kind == &"preview-remove-entities" {
                print_summary("Would change", &preview(&stage, op)?);
            } else {
                print_summary("Staged", &apply(&mut stage, op)?);
            }
        }
        ["regenerate", generated, rest @ ..] => {
            let op = parse_regenerate(&stage, Path::new(generated), rest)?;
            print_summary("Staged", &apply(&mut stage, op)?);
        }
        ["restore", id, rest @ ..] => {
            let op = parse_restore(&stage, world, id, rest)?;
            print_summary("Staged", &apply(&mut stage, op)?);
        }
        ["preview", "restore", id, rest @ ..] => {
            let op = parse_restore(&stage, world, id, rest)?;
            print_summary("Would change", &preview(&stage, op)?);
        }
        [
            kind @ ("walls" | "faces" | "sphere" | "cyl" | "cone" | "pyramid" | "line" | "curve" | "overlay"
            | "move" | "biome" | "hollow" | "naturalize" | "thaw" | "green" | "flora" | "forest"
            | "features" | "feature" | "tree" | "delete-chunks" | "prune" | "drain" | "settle"
            | "generate" | "generate-biome" | "deform" | "revolve"),
            rest @ ..,
        ] => {
            let op = parse_region_operation(&stage, kind, rest)?;
            print_summary("Staged", &apply(&mut stage, op)?);
        }
        ["chunk", cx, cz, rest @ ..] => {
            let (cx, cz) = (whole_number(cx)?, whole_number(cz)?);
            let (edits, rest) = parse_chunk_edits(rest)?;
            let name = format!("Chunk {cx} {cz}");
            let op = Operation::chunk_data(name, parse_dimension(rest.first())?, (cx, cz), edits);
            print_summary("Staged", &apply(&mut stage, op)?);
        }
        ["flood", x, y, z, radius, pattern] => {
            let at: [i32; 3] = whole_numbers(&[x, y, z])?;
            let radius: f64 = radius.parse().map_err(|_| "the radius is a number")?;
            let progress = cubit_world::stage::Progress::new();
            let (blocks, _) =
                stage.flood_near(Dimension::Overworld, at, false, Some(radius), 5_000_000, &progress)?;
            let region = Region::Blocks(std::sync::Arc::new(blocks));
            let pattern = parse_pattern(pattern)?;
            let op = Operation::fill_region("Flood fill", Dimension::Overworld, region, pattern, None)
                .ok_or("there is no block there")?;
            print_summary("Staged", &apply(&mut stage, op)?);
        }
        ["brush", kind, rest @ ..] => {
            let op = parse_brush(&stage, kind, rest)?;
            print_summary("Staged", &apply(&mut stage, op)?);
        }
        ["preview", "brush", kind, rest @ ..] => {
            let op = parse_brush(&stage, kind, rest)?;
            print_summary("Would change", &preview(&stage, op)?);
        }
        [
            "preview",
            kind @ ("walls" | "faces" | "sphere" | "cyl" | "cone" | "pyramid" | "line" | "curve" | "overlay"
            | "move" | "biome" | "hollow" | "naturalize" | "thaw" | "green" | "flora" | "forest"
            | "features" | "feature" | "tree" | "delete-chunks" | "prune" | "drain" | "settle"
            | "generate" | "generate-biome" | "deform" | "revolve"),
            rest @ ..,
        ] => {
            let op = parse_region_operation(&stage, kind, rest)?;
            print_summary("Would change", &preview(&stage, op)?);
        }
        ["script", file, rest @ ..] => {
            let Some(op) = run_script(&stage, Path::new(file), rest)? else { return Ok(true) };
            print_summary("Staged", &apply(&mut stage, op)?);
        }
        ["preview", "script", file, rest @ ..] => {
            let Some(op) = run_script(&stage, Path::new(file), rest)? else { return Ok(true) };
            print_summary("Would change", &preview(&stage, op)?);
        }
        ["preview", "import", file, rest @ ..] => {
            let op = parse_import(&stage, Path::new(file), rest)?;
            print_summary("Would change", &preview(&stage, op)?);
        }
        ["undo"] => match stage.undo()? {
            Some(s) => print_summary("Undone", &s),
            None => println!("Nothing to undo."),
        },
        ["redo"] => match stage.redo()? {
            Some(s) => print_summary("Redone", &s),
            None => println!("Nothing to redo."),
        },
        ["history"] => {
            if stage.history().is_empty() {
                println!("Nothing staged.");
            }
            for (i, r) in stage.history().iter().enumerate() {
                let state = if i < stage.applied() { "" } else { "  (undone)" };
                println!(
                    "{:>3}  {}  {} blocks, {} chunks{state}",
                    i + 1,
                    r.summary.name,
                    r.summary.blocks,
                    r.summary.chunks
                );
            }
        }
        ["save"] => {
            if !stage.has_changes() {
                println!("Nothing staged to save.");
                stage.close()?;
                return Ok(true);
            }
            if stage.is_bedrock() {
                let applied = stage.applied();
                let written = stage
                    .save_bedrock(&BackupStore::new(BackupStore::default_location()), &mut |_, _, _| {})?;
                stage.close()?;
                println!("Saved {applied} operation(s): {written} records of the world's database written.");
                return Ok(true);
            }
            let changes = match stage.changes() {
                Err(_) if stage.is_saved().unwrap_or(false) => {
                    stage.close()?;
                    println!("The staged edits are in the world already.");
                    return Ok(true);
                }
                other => other?,
            };
            let mut session = Session::edit_folders(
                stage.layout().folders(),
                BackupStore::new(BackupStore::default_location()),
            )?;
            report_recovery(&session);
            let applied = stage.applied();
            session.commit(&changes, &format!("Save {applied} staged operation(s)"))?;
            stage.close()?;
            println!("Saved {applied} operation(s): {} files written.", changes.len());
        }
        ["discard"] => {
            stage.close()?;
            println!("Discarded the staged changes.");
        }
        _ => {
            eprintln!("{USAGE}");
            return Ok(false);
        }
    }
    Ok(true)
}

/// `x1 y1 z1 x2 y2 z2 x y z [turn] [mirror] [noair] [biomes] [nether|end]`: the box
/// copied from the stage as it is, and the paste of it.
fn parse_paste(stage: &Stage, args: &[&str]) -> Result<Operation> {
    if args.len() < 9 {
        return Err("paste needs a box (two corners) and where to paste it; see cubit help".into());
    }
    let v: [i32; 9] = whole_numbers(args)?;
    let options = PasteOptions::parse(&args[9..])?;
    let selection = Selection::between([v[0], v[1], v[2]], [v[3], v[4], v[5]]);
    let (region, progress) = (Region::Box(selection), Progress::new());
    let clipboard = if options.biomes {
        stage.copy_with_biomes(options.dimension, &region, &progress)
    } else {
        stage.copy_region(options.dimension, &region, &progress)
    }
    .map_err(|e| e.to_string())?;
    Ok(options.paste("Paste", [v[6], v[7], v[8]], clipboard))
}

/// What may follow a paste's position: `[turn] [mirror] [noair] [biomes] [nether|end]`.
struct PasteOptions {
    transform: Transform,
    include_air: bool,
    biomes: bool,
    dimension: Dimension,
}

impl PasteOptions {
    fn parse(words: &[&str]) -> Result<Self> {
        let (mut quarters, mut mirror, mut include_air, mut dimension) = (0, Mirror::None, true, None);
        let mut biomes = false;
        for &word in words {
            match word {
                "0" | "1" | "2" | "3" => quarters = word.parse().unwrap_or(0),
                "none" => mirror = Mirror::None,
                "north_south" => mirror = Mirror::NorthSouth,
                "east_west" => mirror = Mirror::EastWest,
                "noair" => include_air = false,
                "biomes" => biomes = true,
                "nether" | "end" | "overworld" => dimension = Some(word),
                other => {
                    return Err(format!("{other} is not a turn, mirror, noair, biomes or dimension").into());
                }
            }
        }
        Ok(Self {
            transform: Transform::new(Rotation::from_quarters(quarters), mirror),
            include_air,
            biomes,
            dimension: parse_dimension(dimension.as_ref())?,
        })
    }

    fn paste(&self, verb: &str, at: [i32; 3], clipboard: Clipboard) -> Operation {
        let [x, y, z] = clipboard.size();
        Operation::paste(
            format!("{verb} {x}x{y}x{z}"),
            self.dimension,
            at,
            std::sync::Arc::new(clipboard),
            self.transform,
            self.include_air,
        )
        .with_biomes(self.biomes)
    }
}

/// Trees of a kind on open ground, one a line as JSON: `[[x, y, z, "state"], ...]`
/// around the foot, or `null` for one that did not grow. What `tools/gate/trees.mjs`
/// compares with the game's; not in the usage text.
fn tree_samples(kind: &str, count: &str) -> Result<()> {
    let kind = cubit_world::tree::Kind::parse(kind).ok_or_else(|| format!("{kind} is not a kind of tree"))?;
    let count: u64 = count.parse().map_err(|_| "how many trees is a whole number")?;
    let mut out = std::io::stdout().lock();
    for seed in 0..count {
        let Some(blocks) = cubit_world::tree::sample(kind, seed, 5023) else {
            writeln!(out, "null")?;
            continue;
        };
        let blocks: Vec<String> = blocks
            .iter()
            .map(|([x, y, z], s)| {
                format!("[{x},{y},{z},\"{}\"]", s.to_string().trim_start_matches("minecraft:"))
            })
            .collect();
        writeln!(out, "[{}]", blocks.join(","))?;
    }
    Ok(())
}

/// Features in the surroundings `tools/gate/feature-samples.mjs` gives the
/// game's, one a line as [`tree_samples`] prints trees; not in the usage text.
fn feature_samples(
    kind: &str,
    count: &str,
    ground: &str,
    medium: &str,
    roof: Option<&str>,
    ceiling: Option<&str>,
) -> Result<()> {
    let kind = &feature_kinds(kind)?[0];
    let count: u64 = count.parse().map_err(|_| "how many features is a whole number")?;
    let roof = roof.map(whole_number).transpose()?;
    let mut out = std::io::stdout().lock();
    for seed in 0..count {
        let Some(blocks) = cubit_world::feature::sample(kind, seed, 5141, ground, medium, roof, ceiling)
        else {
            writeln!(out, "null")?;
            continue;
        };
        let blocks: Vec<String> = blocks
            .iter()
            .map(|([x, y, z], s)| {
                format!("[{x},{y},{z},\"{}\"]", s.to_string().trim_start_matches("minecraft:"))
            })
            .collect();
        writeln!(out, "[{}]", blocks.join(","))?;
    }
    Ok(())
}

fn whole_number(word: &str) -> Result<i32> {
    word.parse().map_err(|_| format!("{word:?} is not a whole number").into())
}

/// Changes to a chunk's stored data, and the words after them.
fn parse_chunk_edits<'w, 'a>(
    mut words: &'w [&'a str],
) -> Result<(Vec<cubit_world::chunk_data::ChunkEdit>, &'w [&'a str])> {
    use cubit_world::chunk_data::{ChunkEdit, Part};
    use cubit_world::raw_data::RawEdit;
    let part =
        |w: &str| Part::from_name(w).ok_or_else(|| format!("{w} is not a part: blocks, entities or poi"));
    let path = |w: &str| -> Vec<String> {
        if w == "-" { Vec::new() } else { w.split('/').map(str::to_owned).collect() }
    };
    let value = |w: &str| cubit_nbt::snbt::parse(w).map_err(|e| format!("{w}: {e}"));
    let id = |w: &str| if w.contains(':') { w.to_owned() } else { format!("minecraft:{w}") };
    let file = String::new;
    let mut edits = Vec::new();
    loop {
        words = match words {
            ["set", p, at, v, rest @ ..] => {
                edits.push(ChunkEdit::Raw(
                    part(p)?,
                    RawEdit::Set { file: file(), path: path(at), value: value(v)? },
                ));
                rest
            }
            ["add", p, at, key, v, rest @ ..] => {
                let key = (*key != "-").then(|| (*key).to_owned());
                let edit = RawEdit::Add { file: file(), path: path(at), key, value: value(v)? };
                edits.push(ChunkEdit::Raw(part(p)?, edit));
                rest
            }
            ["remove", p, at, rest @ ..] => {
                edits.push(ChunkEdit::Raw(part(p)?, RawEdit::Remove { file: file(), path: path(at) }));
                rest
            }
            ["block", section, from, to, rest @ ..] => {
                let (from, to) = (from.parse()?, to.parse()?);
                edits.push(ChunkEdit::ReplaceBlock { section: whole_number(section)?, from, to });
                rest
            }
            ["biome", section, from, to, rest @ ..] => {
                let section = whole_number(section)?;
                edits.push(ChunkEdit::ReplaceBiome { section, from: id(from), to: id(to) });
                rest
            }
            _ => break,
        };
    }
    if edits.is_empty() {
        return Err("name a change: set, add, remove, block or biome; see cubit help".into());
    }
    Ok((edits, words))
}

fn show_chunk(world: &Path, cx: &str, cz: &str, dimension: Option<&&str>) -> Result<bool> {
    fn walk(node: &cubit_world::raw_data::RawNode, path: &str) {
        let known = node.known.as_ref().map(|k| format!("\t[{}]", k.code())).unwrap_or_default();
        let kind = cubit_nbt::snbt::kind_name(node.kind);
        match &node.value {
            Some(v) => println!("{path}\t{kind}\t{v}{known}"),
            None => println!("{path}\t{kind}\t{} item(s){known}", node.len),
        }
        for child in &node.children {
            walk(child, &format!("{path}/{}", child.name));
        }
    }
    let (cx, cz) = (whole_number(cx)?, whole_number(cz)?);
    let stage = Stage::open(&Stage::location_for(world)?, world)?;
    let data = stage
        .chunk_data(parse_dimension(dimension)?, cx, cz)?
        .ok_or_else(|| format!("the game has not generated chunk {cx}, {cz}"))?;
    for part in &data.parts {
        for child in &part.tree.children {
            walk(child, &format!("{}/{}", part.part.name(), child.name));
        }
    }
    for s in &data.sections {
        for (state, n) in &s.blocks {
            println!("section {}\t{n}\t{state}", s.y);
        }
        for (biome, n) in &s.biomes {
            println!("section {} biome\t{n}\t{biome}", s.y);
        }
    }
    if let Some(damage) = &data.damage {
        println!("Its blocks do not read: {damage}");
    }
    Ok(data.damage.is_none())
}

/// Kinds of tree by their ids, between commas.
fn tree_kinds(words: &str) -> Result<Vec<cubit_world::tree::Kind>> {
    words
        .split(',')
        .map(|id| {
            cubit_world::tree::Kind::parse(id)
                .ok_or_else(|| format!("{id} is no kind of tree; cubit tree-kinds lists them").into())
        })
        .collect()
}

fn feature_kinds(words: &str) -> Result<Vec<&'static cubit_world::feature::KindInfo>> {
    words
        .split(',')
        .map(|id| {
            cubit_world::feature::KindInfo::parse(id)
                .ok_or_else(|| format!("{id} is no kind of feature; cubit feature-kinds lists them").into())
        })
        .collect()
}

fn seed_of(word: &str) -> Result<u64> {
    word.parse().map_err(|_| "the seed is a whole number".into())
}

/// A share given in percent, 0 to 100, as a number from 0 to 1.
fn percent(word: Option<&str>) -> Result<f64> {
    let share = word.and_then(|w| w.trim_end_matches('%').parse::<f64>().ok());
    share
        .filter(|p| (0.0..=100.0).contains(p))
        .map(|p| p / 100.0)
        .ok_or_else(|| "the density is a share in percent, 0 to 100".into())
}

/// A terrain brush from its arguments after `brush`: see the usage text.
fn parse_brush(stage: &Stage, kind: &str, args: &[&str]) -> Result<Operation> {
    use cubit_world::region::BrushShape;
    use cubit_world::terrain::{Heightmap, Terrain};
    let is_dimension = |w: &str| matches!(w, "overworld" | "nether" | "end");
    let dimension = parse_dimension(args.iter().find(|w| is_dimension(w)))?;
    let words: Vec<&str> = args.iter().copied().filter(|w| !is_dimension(w)).collect();
    let at: [i32; 3] = whole_numbers(&words)?;
    let radius: f64 = words
        .get(3)
        .ok_or("a brush needs a block and a radius")?
        .parse()
        .map_err(|_| "the radius is a number")?;
    if !(0.5..=64.0).contains(&radius) {
        return Err("the radius is 0.5 to 64".into());
    }
    let rest = &words[4..];
    let small = |i: usize, what: &str| -> Result<u8> {
        rest.get(i)
            .ok_or_else(|| format!("{kind} needs its {what}"))?
            .parse::<u8>()
            .map_err(|_| format!("{what} is a small whole number").into())
    };
    let sphere = Region::Brush { points: vec![at], radius, shape: BrushShape::Sphere };
    let (name, region, terrain) = match kind {
        "erode" => (
            "Erode",
            sphere,
            Terrain::Morph { erode_faces: 2, erode_passes: 1, dilate_faces: 5, dilate_passes: 1 },
        ),
        "dilate" => (
            "Dilate",
            sphere,
            Terrain::Morph { erode_faces: 5, erode_passes: 1, dilate_faces: 2, dilate_passes: 1 },
        ),
        "morph" => (
            "Morph",
            sphere,
            Terrain::Morph {
                erode_faces: small(0, "erode faces")?.min(6),
                erode_passes: small(1, "erode passes")?,
                dilate_faces: small(2, "dilate faces")?.min(6),
                dilate_passes: small(3, "dilate passes")?,
            },
        ),
        "raise" => ("Raise", sphere, Terrain::Raise),
        "lower" => ("Lower", sphere, Terrain::Lower),
        "gravity" => ("Gravity", sphere, Terrain::Gravity),
        "snow" => ("Snow", sphere, Terrain::Snow { stack: rest.contains(&"stack") }),
        "thaw" => ("Thaw", sphere, Terrain::Thaw),
        "green" => ("Green", sphere, Terrain::Green { coarse: rest.contains(&"coarse") }),
        "flora" => ("Flora", sphere, Terrain::Flora { density: percent(rest.first().copied())? }),
        "forest" => {
            let kinds = tree_kinds(rest.first().ok_or("name the kinds of tree, such as oak,birch")?)?;
            let density = percent(rest.get(1).copied())?;
            let seed = rest.get(2).map_or(Ok(0), |s| seed_of(s))?;
            let name = format!("Forest, brush {radius}");
            return Operation::forest(name, dimension, sphere, kinds, density, seed, false)
                .ok_or_else(|| "the brush holds no blocks".into());
        }
        "features" => {
            let kinds =
                feature_kinds(rest.first().ok_or("name the kinds of feature, such as boulder,ice_spike")?)?;
            let density = percent(rest.get(1).copied())?;
            let seed = rest.get(2).map_or(Ok(0), |s| seed_of(s))?;
            return Operation::features(
                format!("Features, brush {radius}"),
                dimension,
                sphere,
                kinds,
                density,
                seed,
                false,
            )
            .ok_or_else(|| "the brush holds no blocks".into());
        }
        "splatter" => {
            let decay = small(0, "decay")?;
            if decay > 10 {
                return Err("the decay is 0 to 10".into());
            }
            let seed: u64 = rest
                .get(1)
                .ok_or("splatter needs a seed")?
                .parse()
                .map_err(|_| "the seed is a whole number")?;
            let pattern = parse_pattern(rest.get(2).ok_or("splatter needs a pattern")?)?;
            ("Splatter", sphere, Terrain::Splatter { pattern, decay, seed, points: vec![at], radius })
        }
        "heightmap" => {
            #[allow(clippy::cast_possible_truncation)] // Checked from 0.5 to 64 above.
            let size = radius.ceil() as i32;
            let intensity: f64 = rest
                .first()
                .ok_or("heightmap needs an intensity")?
                .parse()
                .map_err(|_| "the intensity is a number")?;
            let file = rest.get(1).ok_or("heightmap needs a picture")?;
            let (width, height, grey) = read_pgm(Path::new(file))?;
            let (bottom, top) = stage
                .height_range(dimension, at[0], at[2])?
                .ok_or("the game has not made the chunk of that block")?;
            let region = Region::Box(Selection::between(
                [at[0] - size, bottom, at[2] - size],
                [at[0] + size, top, at[2] + size],
            ));
            let map = Heightmap {
                grey: Arc::new(grey),
                width,
                height,
                intensity,
                erase: rest.contains(&"erase"),
                flatten: rest.contains(&"flatten"),
                centre: at,
                size,
            };
            ("Heightmap", region, Terrain::Heightmap(map))
        }
        other => return Err(format!("{other} is not a brush; see cubit help").into()),
    };
    Operation::terrain(format!("{name}, brush {radius}"), dimension, region, terrain)
        .ok_or_else(|| "the brush holds no blocks".into())
}

/// A grey picture in the PGM format (P5 bytes or P2 text, 8 bits): width, height, brightness row by row.
fn read_pgm(path: &Path) -> Result<(u32, u32, Vec<u8>)> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut fields: Vec<String> = Vec::new();
    let mut i = 0;
    // The header: the magic, width, height and the largest value, with comments.
    while fields.len() < 4 && i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if bytes.get(i) == Some(&b'#') {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        let start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        fields.push(String::from_utf8_lossy(&bytes[start..i]).into_owned());
    }
    let bad = || format!("{} is not an 8-bit grey PGM picture", path.display());
    let [magic, w, h, max] = fields.as_slice() else { return Err(bad().into()) };
    let (width, height, max): (u32, u32, u32) =
        (w.parse().map_err(|_| bad())?, h.parse().map_err(|_| bad())?, max.parse().map_err(|_| bad())?);
    if max == 0 || max > 255 || width == 0 || height == 0 {
        return Err(bad().into());
    }
    let n = (width as usize) * (height as usize);
    let raw: Vec<u8> = match magic.as_str() {
        "P5" => bytes.get(i + 1..i + 1 + n).ok_or_else(bad)?.to_vec(),
        "P2" => String::from_utf8_lossy(&bytes[i..])
            .split_ascii_whitespace()
            .map(|v| v.parse::<u8>().map_err(|_| bad()))
            .collect::<std::result::Result<Vec<_>, _>>()?,
        _ => return Err(bad().into()),
    };
    if raw.len() < n {
        return Err(bad().into());
    }
    #[allow(clippy::cast_possible_truncation)] // Scaled to at most 255.
    Ok((width, height, raw[..n].iter().map(|&v| (u32::from(v) * 255 / max) as u8).collect()))
}

/// A shape, the sides of a box, a line, an overlay or a move, from its
/// arguments after the command word; see the usage text.
fn parse_region_operation(stage: &Stage, kind: &str, args: &[&str]) -> Result<Operation> {
    let is_dimension = |w: &str| matches!(w, "overworld" | "nether" | "end");
    let dimension_in = |words: &[&str]| parse_dimension(words.iter().find(|w| is_dimension(w)));
    let radii = |text: &str| -> Result<Vec<f64>> {
        text.split(',')
            .map(|v| match v.trim().parse::<f64>() {
                Ok(r) if (0.0..=f64::from(SHAPE_MAX)).contains(&r) => Ok(r),
                _ => Err(format!("{v} is not a radius from 0 to {SHAPE_MAX}").into()),
            })
            .collect()
    };
    let none_left = |words: &[&str], allowed: &[&str]| -> Result<()> {
        match words.iter().find(|w| !is_dimension(w) && !allowed.contains(w)) {
            Some(w) => Err(format!("{w} is not understood here; see cubit help").into()),
            None => Ok(()),
        }
    };
    let shape_op = |name: String,
                    kind: ShapeKind,
                    at: [i32; 3],
                    pattern: &str,
                    rest: &[&str]|
     -> Result<Operation> {
        none_left(rest, &["hollow"])?;
        let shape = Shape { kind, at, hollow: rest.contains(&"hollow") };
        Operation::fill_region(name, dimension_in(rest)?, Region::Shape(shape), parse_pattern(pattern)?, None)
            .ok_or_else(|| "the shape holds no blocks".into())
    };
    match kind {
        "walls" | "faces" => {
            let v: [i32; 6] = whole_numbers(args)?;
            let pattern = args.get(6).ok_or("walls and faces need a pattern")?;
            let rest = &args[7..];
            let thickness = match rest.iter().find(|w| !is_dimension(w)) {
                Some(t) => t.parse::<u32>().map_err(|_| format!("{t} is not a thickness"))?,
                None => 1,
            };
            let selection = Selection::between([v[0], v[1], v[2]], [v[3], v[4], v[5]]);
            let shell = Shell { selection, faces: kind == "faces", thickness };
            let name = format!("{} of {pattern}", if kind == "faces" { "Faces" } else { "Walls" });
            Operation::fill_region(
                name,
                dimension_in(rest)?,
                Region::Shell(shell),
                parse_pattern(pattern)?,
                None,
            )
            .ok_or_else(|| "the box holds no blocks".into())
        }
        "sphere" => {
            let at: [i32; 3] = whole_numbers(args)?;
            let (Some(r), Some(pattern)) = (args.get(3), args.get(4)) else {
                return Err("sphere needs a centre, a radius and a pattern".into());
            };
            let r = radii(r)?;
            let radius = match r.as_slice() {
                [r] => [*r; 3],
                [x, y, z] => [*x, *y, *z],
                _ => return Err("a sphere has one radius or three (x, y, z)".into()),
            };
            shape_op(format!("Sphere of {pattern}"), ShapeKind::Ellipsoid { radius }, at, pattern, &args[5..])
        }
        "cyl" | "cone" => {
            let at: [i32; 3] = whole_numbers(args)?;
            let (Some(r), Some(h), Some(pattern)) = (args.get(3), args.get(4), args.get(5)) else {
                return Err(format!("{kind} needs a centre, a radius, a height and a pattern").into());
            };
            let r = radii(r)?;
            let radius = match r.as_slice() {
                [r] => [*r; 2],
                [x, z] => [*x, *z],
                _ => return Err(format!("a {kind} has one radius or two (x, z)").into()),
            };
            let height: i32 = h.parse().map_err(|_| format!("{h} is not a whole-number height"))?;
            if height == 0 || height.abs() > SHAPE_MAX {
                return Err(format!("the height is 1 to {SHAPE_MAX}, or negative to go down").into());
            }
            let (name, shape) = if kind == "cyl" {
                ("Cylinder", ShapeKind::Cylinder { radius, height })
            } else {
                ("Cone", ShapeKind::Cone { radius, height })
            };
            shape_op(format!("{name} of {pattern}"), shape, at, pattern, &args[6..])
        }
        "pyramid" => {
            let v: [i32; 4] = whole_numbers(args)?;
            let pattern = args.get(4).ok_or("pyramid needs a centre, a size and a pattern")?;
            if v[3] == 0 || v[3].abs() > SHAPE_MAX {
                return Err(format!("the size is 1 to {SHAPE_MAX}, or negative for upside down").into());
            }
            shape_op(
                format!("Pyramid of {pattern}"),
                ShapeKind::Pyramid { size: v[3] },
                [v[0], v[1], v[2]],
                pattern,
                &args[5..],
            )
        }
        "line" | "curve" => {
            let (Some(pattern), Some(thickness)) = (args.first(), args.get(1)) else {
                return Err(format!("{kind} needs a pattern, a thickness and two points or more").into());
            };
            let radius: f64 = thickness.parse().map_err(|_| format!("{thickness} is not a thickness"))?;
            if !(0.0..=16.0).contains(&radius) {
                return Err("a line's thickness is 0 to 16".into());
            }
            let hollow = args[2..].contains(&"hollow");
            let (numbers, rest): (Vec<&str>, Vec<&str>) =
                args[2..].iter().filter(|w| **w != "hollow").partition(|w| !is_dimension(w));
            if numbers.len() < 6 || numbers.len() % 3 != 0 {
                return Err(format!("a {kind} needs two points or more, each x y z").into());
            }
            let points = numbers.chunks(3).map(whole_numbers::<3>).collect::<Result<Vec<[i32; 3]>>>()?;
            let style = LineStyle { curved: kind == "curve", hollow };
            let blocks =
                line(&points, radius, style).ok_or("the line would take more than 4 million blocks")?;
            Operation::fill_region(
                format!("{} of {pattern}", if kind == "curve" { "Curve" } else { "Line" }),
                dimension_in(&rest)?,
                Region::Blocks(Arc::new(blocks)),
                parse_pattern(pattern)?,
                None,
            )
            .ok_or_else(|| "the line holds no blocks".into())
        }
        "generate" | "generate-biome" | "deform" => {
            let v: [i32; 6] = whole_numbers(args)?;
            let selection = Selection::between([v[0], v[1], v[2]], [v[3], v[4], v[5]]);
            let deform = kind == "deform";
            let (what, rest) =
                if deform { (None, &args[6..]) } else { (args.get(6), args.get(7..).unwrap_or(&[])) };
            let (Some((text, rest)), true) = (rest.split_first(), deform || what.is_some()) else {
                return Err(match kind {
                    "deform" => "deform needs a box and an expression",
                    "generate" => "generate needs a box, a pattern and an expression",
                    _ => "generate-biome needs a box, a biome and an expression",
                }
                .into());
            };
            let (mut origin, mut hollow, mut from) = (Origin::Scaled, false, None);
            for w in rest.iter().filter(|w| !is_dimension(w)) {
                match *w {
                    "raw" => origin = Origin::World,
                    "center" | "centre" => origin = Origin::Centre,
                    "hollow" if !deform => hollow = true,
                    w if deform && w.starts_with("from=") => from = w.strip_prefix("from="),
                    other => {
                        let at: Option<Vec<f64>> = other
                            .strip_prefix("at=")
                            .and_then(|t| t.split(',').map(|n| n.parse().ok()).collect());
                        match at.and_then(|v| <[f64; 3]>::try_from(v).ok()) {
                            Some(at) => origin = Origin::At(at),
                            None => {
                                return Err(format!("{other} is not understood here; see cubit help").into());
                            }
                        }
                    }
                }
            }
            let read = if kind == "generate" { Expr::parse_shape } else { Expr::parse };
            let expr = read(text).map_err(|e| e.to_string())?;
            let dimension = dimension_in(rest)?;
            let op = if deform {
                let made = Operation::deform(
                    format!("Deform by {text}"),
                    dimension,
                    Region::Box(selection),
                    expr,
                    origin,
                );
                match from {
                    None => made,
                    Some(file) => {
                        let (copy, _) = structure::read(&std::fs::read(file)?)?.for_world(
                            stage.world_version(),
                            stage.is_bedrock(),
                            None,
                        );
                        made.map(|m| m.taking_from(std::sync::Arc::new(copy), origin))
                    }
                }
            } else {
                let what = *what.ok_or("a pattern or biome is missing")?;
                let formula = Formula::new(expr, Frame::over(&selection, origin), hollow);
                let region = Region::Formula(formula, Box::new(Region::Box(selection)));
                let name = format!("Generate {what} where {text}");
                if kind == "generate" {
                    Operation::fill_region(name, dimension, region, parse_pattern(what)?, None)
                } else {
                    Operation::set_biome(name, dimension, region, what, None)
                }
            };
            op.ok_or_else(|| "the box holds no blocks".into())
        }
        "revolve" => {
            let v: [i32; 6] = whole_numbers(args)?;
            let (Some(count), Some(x), Some(z)) = (args.get(6), args.get(7), args.get(8)) else {
                return Err("revolve needs a box, how many copies, and the axis's x and z".into());
            };
            none_left(&args[9..], &[])?;
            let count: u32 = count.parse().map_err(|_| format!("{count} is not a number of copies"))?;
            let half = |t: &str| t.parse::<f64>().ok().filter(|v| (v * 2.0).fract() == 0.0);
            let (Some(ax), Some(az)) = (half(x), half(z)) else {
                return Err("the axis is at a whole block or a half one, such as 10 or 10.5".into());
            };
            let from = Region::Box(Selection::between([v[0], v[1], v[2]], [v[3], v[4], v[5]]));
            let turn = Revolution { count, axis: [ax, az] };
            Operation::revolve(
                format!("Revolve to {count} around {x} {z}"),
                dimension_in(&args[9..])?,
                from,
                turn,
            )
            .ok_or_else(|| format!("revolve makes 2 to {REVOLVE_MAX}").into())
        }
        "overlay" => {
            let v: [i32; 6] = whole_numbers(args)?;
            let pattern = args.get(6).ok_or("overlay needs a box and a pattern")?;
            let (mut layers, mut mask) = (1, None);
            for &w in &args[7..] {
                if is_dimension(w) {
                    continue;
                }
                if let Ok(n) = w.parse::<u32>() {
                    if !(1..=OVERLAY_MAX).contains(&n) {
                        return Err(format!("layers are 1 to {OVERLAY_MAX}").into());
                    }
                    layers = n;
                } else {
                    mask = Some(mask_of(w, stage, args)?);
                }
            }
            let region = Region::Box(Selection::between([v[0], v[1], v[2]], [v[3], v[4], v[5]]));
            Operation::overlay(
                format!("Overlay {pattern}"),
                dimension_in(&args[7..])?,
                region,
                parse_pattern(pattern)?,
                layers,
                mask,
            )
            .ok_or_else(|| "the box holds no blocks".into())
        }
        "hollow" => {
            let v: [i32; 6] = whole_numbers(args)?;
            let (mut thickness, mut pattern) = (1, Pattern::single(BlockState::new("minecraft:air")));
            let mut named = "air".to_owned();
            for &w in &args[6..] {
                if is_dimension(w) {
                    continue;
                }
                if let Ok(n) = w.parse::<u32>() {
                    if !(1..=cubit_world::hollow::THICKNESS_MAX).contains(&n) {
                        return Err(format!(
                            "the shell is 1 to {} blocks thick",
                            cubit_world::hollow::THICKNESS_MAX
                        )
                        .into());
                    }
                    thickness = n;
                } else {
                    pattern = parse_pattern(w)?;
                    w.clone_into(&mut named);
                }
            }
            let region = Region::Box(Selection::between([v[0], v[1], v[2]], [v[3], v[4], v[5]]));
            Operation::hollow(
                format!("Hollow with {named}"),
                dimension_in(&args[6..])?,
                region,
                thickness,
                pattern,
            )
            .ok_or_else(|| "the box holds no blocks".into())
        }
        "delete-chunks" => {
            let v: [i32; 4] = whole_numbers(args)?;
            let region = Region::Box(Selection::between([v[0], 0, v[1]], [v[2], 0, v[3]]));
            Operation::delete_chunks("Delete chunks", dimension_in(&args[4..])?, region)
                .ok_or_else(|| "the area holds no chunks".into())
        }
        "prune" => {
            let v: [i32; 4] = whole_numbers(args)?;
            let region = Region::Box(Selection::between([v[0], 0, v[1]], [v[2], 0, v[3]]));
            let (min_inhabited, rest) = match &args[4..] {
                ["inhabited", minutes, rest @ ..] => {
                    let m: i64 = minutes
                        .parse()
                        .map_err(|_| format!("{minutes:?} is not a whole number of minutes"))?;
                    // The game counts 20 ticks a second.
                    (Some(m.saturating_mul(1200)), rest)
                }
                rest => (None, rest),
            };
            Operation::prune("Prune chunks", dimension_in(rest)?, region, min_inhabited)
                .ok_or_else(|| "the area holds no chunks".into())
        }
        "thaw" | "green" => {
            let v: [i32; 6] = whole_numbers(args)?;
            let region = Region::Box(Selection::between([v[0], v[1], v[2]], [v[3], v[4], v[5]]));
            let (name, terrain) = if kind == "thaw" {
                ("Thaw", cubit_world::terrain::Terrain::Thaw)
            } else {
                ("Green", cubit_world::terrain::Terrain::Green { coarse: args[6..].contains(&"coarse") })
            };
            let rest: Vec<&str> = args[6..].iter().copied().filter(|w| *w != "coarse").collect();
            Operation::terrain(name, dimension_in(&rest)?, region, terrain)
                .ok_or_else(|| "the box holds no blocks".into())
        }
        "forest" | "tree" | "features" | "feature" => {
            let single = matches!(kind, "tree" | "feature");
            let of_game = matches!(kind, "features" | "feature");
            let region = if single {
                let at: [i32; 3] = whole_numbers(args)?;
                Region::Box(Selection::between(at, at))
            } else {
                let v: [i32; 6] = whole_numbers(args)?;
                Region::Box(Selection::between([v[0], v[1], v[2]], [v[3], v[4], v[5]]))
            };
            let words = &args[if single { 3 } else { 6 }..];
            let named = words.first().ok_or("name the kinds, such as oak,birch or boulder,ice_spike")?;
            let numbers: Vec<&str> = words[1..]
                .iter()
                .copied()
                .take_while(|w| !matches!(*w, "overworld" | "nether" | "end"))
                .collect();
            let (density, seed) = match (single, numbers.as_slice()) {
                (_, []) => (0.05, 0),
                (true, [s]) => (1.0, seed_of(s)?),
                (false, [d]) => (percent(Some(d))?, 0),
                (false, [d, s]) => (percent(Some(d))?, seed_of(s)?),
                _ => return Err("too many numbers; see cubit help".into()),
            };
            let dimension = dimension_in(&words[1 + numbers.len()..])?;
            let op = if of_game {
                let name = if single { "Feature" } else { "Features" };
                Operation::features(name, dimension, region, feature_kinds(named)?, density, seed, single)
            } else {
                let name = if single { "Tree" } else { "Forest" };
                Operation::forest(name, dimension, region, tree_kinds(named)?, density, seed, single)
            };
            op.ok_or_else(|| "the box holds no blocks".into())
        }
        "flora" => {
            let v: [i32; 6] = whole_numbers(args)?;
            let region = Region::Box(Selection::between([v[0], v[1], v[2]], [v[3], v[4], v[5]]));
            let share = args.get(6).copied().filter(|w| !matches!(*w, "overworld" | "nether" | "end"));
            let density = share.map_or(Ok(0.05), |w| percent(Some(w)))?;
            let rest = &args[6 + usize::from(share.is_some())..];
            let terrain = cubit_world::terrain::Terrain::Flora { density };
            Operation::terrain("Flora", dimension_in(rest)?, region, terrain)
                .ok_or_else(|| "the box holds no blocks".into())
        }
        "drain" | "settle" => {
            use cubit_world::stage::{FluidAction, Fluids};
            let v: [i32; 6] = whole_numbers(args)?;
            let region = Region::Box(Selection::between([v[0], v[1], v[2]], [v[3], v[4], v[5]]));
            let words = &args[6..];
            let (water, lava) = if words.contains(&"both") {
                (true, true)
            } else if words.contains(&"lava") {
                (false, true)
            } else {
                (true, false)
            };
            let action = if kind == "drain" {
                FluidAction::Drain { waterlogged: words.contains(&"waterlogged") }
            } else {
                FluidAction::Settle
            };
            let rest: Vec<&str> = words
                .iter()
                .copied()
                .filter(|w| !matches!(*w, "water" | "lava" | "both" | "waterlogged"))
                .collect();
            let name = if kind == "drain" { "Drain" } else { "Settle" };
            Operation::fluids(name, dimension_in(&rest)?, region, Fluids { action, water, lava })
                .ok_or_else(|| "the box holds no blocks".into())
        }
        "naturalize" => {
            let v: [i32; 6] = whole_numbers(args)?;
            let region = Region::Box(Selection::between([v[0], v[1], v[2]], [v[3], v[4], v[5]]));
            Operation::naturalize("Naturalize", dimension_in(&args[6..])?, region)
                .ok_or_else(|| "the box holds no blocks".into())
        }
        "move" => {
            let v: [i32; 9] = whole_numbers(args)?;
            let rest = &args[9..];
            let include_air = !rest.contains(&"noair");
            let biomes = rest.contains(&"biomes");
            let leave = match rest.iter().find(|w| !is_dimension(w) && !matches!(**w, "noair" | "biomes")) {
                Some(p) => parse_pattern(p)?,
                None => Pattern::single(BlockState::new("minecraft:air")),
            };
            let dimension = dimension_in(rest)?;
            let from = Region::Box(Selection::between([v[0], v[1], v[2]], [v[3], v[4], v[5]]));
            let clipboard = if biomes {
                stage.copy_with_biomes(dimension, &from, &Progress::new())?
            } else {
                stage.copy_region(dimension, &from, &Progress::new())?
            };
            let by = [v[6], v[7], v[8]];
            Operation::move_region(
                format!("Move by {} {} {}", by[0], by[1], by[2]),
                dimension,
                from,
                Arc::new(clipboard),
                by,
                include_air,
                leave,
            )
            .map(|op| op.with_biomes(biomes))
            .ok_or_else(|| "the box holds no blocks".into())
        }
        "biome" => {
            let v: [i32; 6] = whole_numbers(args)?;
            let biome = args.get(6).ok_or("biome needs a box and a biome")?;
            let rest = &args[7..];
            let only: Option<Vec<String>> = match rest.iter().position(|w| *w == "only") {
                Some(i) => Some(
                    split_list(rest.get(i + 1).ok_or("only needs the biomes to replace")?)
                        .into_iter()
                        .map(str::to_owned)
                        .collect(),
                ),
                None => None,
            };
            let words: Vec<&str> = rest.iter().copied().filter(|w| is_dimension(w)).collect();
            let region = Region::Box(Selection::between([v[0], v[1], v[2]], [v[3], v[4], v[5]]));
            let name = match &only {
                Some(o) => format!("Biome {biome} for {}", o.join(", ")),
                None => format!("Biome {biome}"),
            };
            Operation::set_biome(name, dimension_in(&words)?, region, biome, only)
                .ok_or_else(|| "the box holds no blocks".into())
        }
        _ => Err(format!("{kind} is not a command; see cubit help").into()),
    }
}

fn biome_at(world: &Path, args: &[&str]) -> Result<bool> {
    let at: [i32; 3] = whole_numbers(args)?;
    match cubit_world::stage::biome_at(world, parse_dimension(args.get(3))?, at)? {
        Some(biome) => println!("{biome}"),
        None => println!("No biome there: the chunk is not generated, or keeps none at that height."),
    }
    Ok(true)
}

fn whole_numbers<const N: usize>(texts: &[&str]) -> Result<[i32; N]> {
    let mut v = [0i32; N];
    if texts.len() < N {
        return Err(format!("{N} whole numbers are needed").into());
    }
    for (slot, text) in v.iter_mut().zip(texts) {
        *slot = text.parse().map_err(|_| format!("{text} is not a whole number"))?;
    }
    Ok(v)
}

/// `cubit structure <file> <out-file>`: the file saved again in the format
/// `out` names.
fn structure_convert(file: &Path, out: &Path) -> Result<bool> {
    let format = out
        .file_name()
        .and_then(|n| structure::Format::for_name(&n.to_string_lossy()))
        .ok_or("the out-file's name must end in .schem, .nbt, .litematic or .mcstructure")?;
    let clipboard = structure::read(&std::fs::read(file)?)?;
    let name = out.file_stem().map_or_else(|| "Cubit".to_owned(), |s| s.to_string_lossy().into_owned());
    std::fs::write(out, structure::write(&clipboard, format, &name)?)?;
    let [x, y, z] = clipboard.size();
    println!(
        "Saved {x}x{y}x{z} with {} block data and {} entities to {}.",
        clipboard.block_entity_count(),
        clipboard.entity_count(),
        out.display()
    );
    Ok(true)
}

/// A distribution, one block a line (`count`, tab, the state or block,
/// tab, its share of the blocks in percent), then the totals.
fn print_distribution(d: &cubit_world::distribution::Distribution, by_block: bool) {
    let shown = if by_block { d.by_block() } else { d.clone() };
    let blocks = shown.blocks().max(1) as f64;
    for (state, n) in &shown.counts {
        println!("{n}\t{state}\t{:.3}%", *n as f64 * 100.0 / blocks);
    }
    println!(
        "{} blocks of {} kinds; {} positions without a block",
        shown.blocks(),
        shown.counts.len(),
        shown.empty
    );
}

/// `cubit structure <file> count [blocks]`.
fn structure_count(file: &Path, by_block: bool) -> Result<bool> {
    let clip = structure::read(&std::fs::read(file)?)?;
    print_distribution(&clip.distribution(), by_block);
    Ok(true)
}

fn structure_info(file: &Path) -> Result<bool> {
    let clip = structure::read(&std::fs::read(file)?)?;
    let [x, y, z] = clip.size();
    let (solid, known) = clip.counts();
    println!("File          {}", file.display());
    println!("DataVersion   {}", clip.data_version());
    println!("Size          {x} x {y} x {z}");
    println!(
        "Blocks        {solid} (and {} air, {} positions left alone)",
        known - solid,
        u64::from(x) * u64::from(y) * u64::from(z) - known
    );
    println!("Kinds         {}", clip.palette().len());
    println!("Block data    {}", clip.block_entity_count());
    println!("Entities      {}", clip.entity_count());
    println!("Biomes        {}", if clip.has_biomes() { "yes" } else { "none" });
    Ok(true)
}

fn export(stage: &Stage, corners: [&&str; 6], file: &Path, dimension: Option<&&str>) -> Result<()> {
    let format = file
        .file_name()
        .and_then(|n| structure::Format::for_name(&n.to_string_lossy()))
        .ok_or("the file name must end in .schem, .nbt, .litematic or .mcstructure")?;
    let v: [i32; 6] = whole_numbers(&corners.map(|c| *c))?;
    let selection = Selection::between([v[0], v[1], v[2]], [v[3], v[4], v[5]]);
    let clipboard =
        stage.copy_with_biomes(parse_dimension(dimension)?, &Region::Box(selection), &Progress::new())?;
    let name = file.file_stem().map_or_else(|| "Cubit".to_owned(), |s| s.to_string_lossy().into_owned());
    std::fs::write(file, structure::write(&clipboard, format, &name)?)?;
    let [x, y, z] = clipboard.size();
    println!(
        "Exported {x}x{y}x{z} with {} block data and {} entities to {}.",
        clipboard.block_entity_count(),
        clipboard.entity_count(),
        file.display()
    );
    Ok(())
}

/// `file x y z [turn] [mirror] [noair] [biomes] [nether|end]`: the file translated to
/// the world's version, and the paste of it.
fn parse_import(stage: &Stage, file: &Path, args: &[&str]) -> Result<Operation> {
    let at: [i32; 3] =
        whole_numbers(args).map_err(|_| "import needs where to paste: x y z; see cubit help")?;
    let options = PasteOptions::parse(&args[3..])?;
    let read = structure::read(&std::fs::read(file)?)?;
    let (clipboard, translation) = read.for_world(stage.world_version(), stage.is_bedrock(), None);
    print_translation(read.data_version(), stage.world_version(), &translation);
    Ok(options.paste("Import", at, clipboard))
}

/// An enchantment list of the command line, `<id>=<level>,...`, `-` for none.
fn enchantment_levels(list: &str) -> Result<Vec<(String, u8)>> {
    let mut levels = Vec::new();
    for entry in list.split(',').filter(|e| !e.is_empty() && *e != "-") {
        let (id, level) = entry.split_once('=').ok_or_else(|| format!("{entry} is not <id>=<level>"))?;
        let id = if id.contains(':') { id.to_owned() } else { format!("minecraft:{id}") };
        let level: u8 = level.parse().map_err(|_| format!("{level} is not a level from 1 to 255"))?;
        levels.push((id, level));
    }
    Ok(levels)
}

/// One change to an object from the command line, and the words after it.
fn parse_object_edit<'a>(words: &'a [&'a str]) -> Result<(cubit_world::objects::ObjectEdit, &'a [&'a str])> {
    use cubit_world::item_data::{DetailsEdit, TextLine};
    use cubit_world::objects::ObjectEdit;
    let details =
        |slot: cubit_world::objects::Slot, d: DetailsEdit| ObjectEdit::ItemDetails { slot, details: d };
    let side = |w: &str| match w {
        "front" => Ok(false),
        "back" => Ok(true),
        other => Err(format!("{other:?} is not front or back")),
    };
    let on = |w: &str| match w {
        "on" => Ok(true),
        "off" => Ok(false),
        other => Err(format!("{other:?} is not on or off")),
    };
    let small = |w: &str| w.parse::<u8>().map_err(|_| format!("{w:?} is not a small whole number"));
    // A container's slot by number, or what an entity wears and holds by name.
    let slot = |w: &str| -> std::result::Result<cubit_world::objects::Slot, String> {
        use cubit_world::objects::{Gear, Slot};
        match w.parse::<u8>() {
            Ok(n) => Ok(Slot::Container(n)),
            Err(_) => Gear::from_name(w).map(Slot::Equipment).ok_or_else(|| {
                format!(
                    "{w:?} is not a slot: a number, or head, chest, legs, feet, body, mainhand or offhand"
                )
            }),
        }
    };
    Ok(match words {
        ["name", text, rest @ ..] => (ObjectEdit::Name(Some(TextLine::plain(*text))), rest),
        ["noname", rest @ ..] => (ObjectEdit::Name(None), rest),
        ["item", slot_word, id, count, rest @ ..] => {
            let id = if id.contains(':') { (*id).to_owned() } else { format!("minecraft:{id}") };
            (ObjectEdit::SetItem { slot: slot(slot_word)?, id, count: small(count)? }, rest)
        }
        ["count", w, n, rest @ ..] => (ObjectEdit::ItemCount { slot: slot(w)?, count: small(n)? }, rest),
        ["take", w, rest @ ..] => (ObjectEdit::RemoveItem { slot: slot(w)? }, rest),
        ["health", n, rest @ ..] => {
            let h: f32 = n.parse().map_err(|_| format!("{n:?} is not an amount of health"))?;
            (ObjectEdit::Health(h), rest)
        }
        ["mob", id, rest @ ..] => {
            let id = if id.contains(':') { (*id).to_owned() } else { format!("minecraft:{id}") };
            (ObjectEdit::SpawnerMob(id), rest)
        }
        ["spawner", key, n, rest @ ..] => {
            let key = cubit_world::objects::SpawnerKey::from_name(key).ok_or_else(|| {
                format!("{key:?} is not Delay, MinSpawnDelay, MaxSpawnDelay, SpawnCount, MaxNearbyEntities, RequiredPlayerRange or SpawnRange")
            })?;
            let value: i16 = n.parse().map_err(|_| format!("{n:?} is not a number from 0 to 32767"))?;
            (ObjectEdit::SpawnerValue { key, value }, rest)
        }
        ["stackname", w, text, rest @ ..] => {
            let d = DetailsEdit { name: Some(Some(TextLine::plain(*text))), ..DetailsEdit::default() };
            (details(slot(w)?, d), rest)
        }
        ["lore", w, n, rest @ ..] => {
            let n: usize = n.parse().map_err(|_| format!("{n} is not a number of lore lines"))?;
            if rest.len() < n {
                return Err(format!("lore gives {n} lines, and only {} follow", rest.len()).into());
            }
            let lines = rest[..n].iter().map(|l| TextLine::plain(*l)).collect();
            (details(slot(w)?, DetailsEdit { lore: Some(lines), ..DetailsEdit::default() }), &rest[n..])
        }
        ["enchantments", w, list, rest @ ..] => {
            let d = DetailsEdit { enchantments: Some(enchantment_levels(list)?), ..DetailsEdit::default() };
            (details(slot(w)?, d), rest)
        }
        ["damage", w, n, rest @ ..] => {
            let n: u32 = n.parse().map_err(|_| format!("{n} is not an amount of damage"))?;
            (details(slot(w)?, DetailsEdit { damage: Some(n), ..DetailsEdit::default() }), rest)
        }
        ["sign", s, a, b, c, d, rest @ ..] => {
            let lines = [a, b, c, d].iter().map(|l| TextLine::plain(**l)).collect();
            (ObjectEdit::SignLines { back: side(s)?, lines }, rest)
        }
        ["color", s, dye, rest @ ..] => (ObjectEdit::SignColor { back: side(s)?, color: (*dye).to_owned() }, rest),
        ["glow", s, v, rest @ ..] => (ObjectEdit::SignGlowing { back: side(s)?, glowing: on(v)? }, rest),
        ["wax", v, rest @ ..] => (ObjectEdit::SignWaxed(on(v)?), rest),
        ["move", x, y, z, rest @ ..] => {
            let p = [x, y, z].map(|v| v.parse::<f64>());
            let [Ok(a), Ok(b), Ok(c)] = p else { return Err("move needs x y z".into()) };
            (ObjectEdit::Position([a, b, c]), rest)
        }
        ["face", yaw, pitch, rest @ ..] => {
            let (Ok(a), Ok(b)) = (yaw.parse::<f32>(), pitch.parse::<f32>()) else { return Err("face needs yaw and pitch".into()) };
            (ObjectEdit::Rotation([a, b]), rest)
        }
        _ => return Err("the change is name, noname, item, count, take, stackname, lore, enchantments, damage, health, mob, spawner, sign, color, glow, wax, move or face; see cubit help".into()),
    })
}

/// The operation that gives an object its data with `edits` applied.
fn object_operation(
    stage: &Stage,
    dimension: Dimension,
    key: cubit_world::objects::ObjectKey,
    near: [i32; 3],
    edits: &[cubit_world::objects::ObjectEdit],
) -> Result<Operation> {
    let (mut data, dv) = stage.object(dimension, key, near)?.ok_or("there is no such object there")?;
    // A Bedrock block entity is named by its block, which its record does not give.
    let block = match key {
        cubit_world::objects::ObjectKey::Block(p) => stage.block_name(dimension, p)?,
        cubit_world::objects::ObjectKey::Entity(_) => None,
    };
    let kind = cubit_world::objects::kind_of(&data, block.as_deref());
    let id = kind.trim_start_matches("minecraft:").to_owned();
    cubit_world::objects::apply_edits(&mut data, edits, dv, stage.world_version())?;
    Ok(Operation::set_object(format!("Edit {id}"), dimension, key, near, data))
}

/// The chunks of a box of blocks x1 z1 x2 z2.
fn box_chunks([x1, z1, x2, z2]: [i32; 4]) -> Vec<(i32, i32)> {
    let (cx, cz) = (
        (x1.min(x2).div_euclid(16), x1.max(x2).div_euclid(16)),
        (z1.min(z2).div_euclid(16), z1.max(z2).div_euclid(16)),
    );
    (cx.0..=cx.1).flat_map(|x| (cz.0..=cz.1).map(move |z| (x, z))).collect()
}

/// `game-world <world> <new> x1 z1 x2 z2 [copy] [nether|end]`.
fn game_world(world: &Path, dest: &Path, args: &[&str]) -> Result<bool> {
    let v: [i32; 4] = whole_numbers(args)?;
    let copy = args.get(4) == Some(&"copy");
    let dimension = parse_dimension(args.get(if copy { 5 } else { 4 }))?;
    let stage = Stage::open(&Stage::location_for(world)?, world)?;
    let chunks = box_chunks(v);
    let centre = [(v[0] + v[2]).div_euclid(2), (v[1] + v[3]).div_euclid(2)];
    stage.prepare_game_world(dest, dimension, centre, if copy { &chunks } else { &[] })?;
    println!(
        "Made {}: {} chunks to generate{}",
        dest.display(),
        chunks.len(),
        if copy { ", copied as staged" } else { "" }
    );
    Ok(true)
}

/// `game-world-waiting <game-world> x1 z1 x2 z2 [nether|end]`.
fn game_world_waiting(dest: &Path, args: &[&str]) -> Result<bool> {
    let v: [i32; 4] = whole_numbers(args)?;
    let dimension = parse_dimension(args.get(4))?;
    let version = cubit_world::data_version(dest)?;
    let chunks = box_chunks(v);
    let waiting = cubit_world::game_world::chunks_waiting(dest, version, dimension, &chunks);
    println!("{} of {} chunks waiting", waiting.len(), chunks.len());
    Ok(true)
}

/// `regenerate <game-world> x1 y1 z1 x2 y2 z2 [nether|end]`: the box as the game generated it there.
fn parse_regenerate(stage: &Stage, generated: &Path, args: &[&str]) -> Result<Operation> {
    let v: [i32; 6] =
        whole_numbers(args).map_err(|_| "regenerate needs the box: x1 y1 z1 x2 y2 z2; see cubit help")?;
    let dimension = parse_dimension(args.get(6))?;
    let region = Region::Box(Selection::between([v[0], v[1], v[2]], [v[3], v[4], v[5]]));
    let copy =
        stage.copy_from_world(generated, dimension, &region, true, &cubit_world::stage::Progress::new())?;
    if !copy.absent.is_empty() {
        println!(
            "  {} chunks of the box were not generated there; they stay as they are.",
            copy.absent.len()
        );
    }
    Operation::restore("Regenerate", dimension, region, &copy).ok_or_else(|| "the box holds no blocks".into())
}

/// `backup x1 y1 z1 x2 y2 z2 [nether|end]`: the box copied from the backup,
/// and putting it back.
fn parse_restore(stage: &Stage, world: &Path, id: &str, args: &[&str]) -> Result<Operation> {
    let v: [i32; 6] =
        whole_numbers(args).map_err(|_| "restore needs the box: x1 y1 z1 x2 y2 z2; see cubit help")?;
    if args.len() > 7 {
        return Err("restore takes the backup, the box and a dimension; see cubit help".into());
    }
    let dimension = parse_dimension(args.get(6))?;
    let store = BackupStore::new(BackupStore::default_location());
    let snapshot = store
        .snapshots(&backup_folders(world)?)?
        .into_iter()
        .find(|s| s.id == id)
        .ok_or_else(|| format!("{id} is not a backup of this world; cubit backups lists them"))?;
    let region = Region::Box(Selection::between([v[0], v[1], v[2]], [v[3], v[4], v[5]]));
    let copy = stage.copy_from_backup(
        &store,
        &snapshot,
        dimension,
        &region,
        &cubit_world::stage::Progress::new(),
    )?;
    print_translation(copy.data_version, stage.world_version(), &copy.translation);
    if !copy.absent.is_empty() {
        println!(
            "  {} chunks of the box were not generated in the backup; they stay as they are.",
            copy.absent.len()
        );
    }
    Operation::restore(format!("Restore from {}", snapshot.label), dimension, region, &copy)
        .ok_or_else(|| "the box holds no blocks".into())
}

/// The folders a world's backups cover: a Bedrock world's one folder.
fn backup_folders(world: &Path) -> Result<cubit_session::WorldFolders> {
    if cubit_bedrock::is_bedrock_world(world) {
        return Ok(cubit_session::WorldFolders::single(world));
    }
    Ok(Layout::of(world)?.folders().clone())
}

/// What bringing a copy from data version `from` into `to` changed and lost.
fn print_translation(from: i32, to: i32, translation: &cubit_world::clipboard::Translation) {
    if from != to {
        println!(
            "Translated from data version {from} to {to}: {} kinds of block changed form.",
            translation.changed
        );
    }
    if translation.data_changed > 0 {
        println!(
            "  {} block entities and entities brought into this version's form.",
            translation.data_changed
        );
    }
    if !translation.data_lost.is_empty() {
        let list: Vec<String> =
            translation.data_lost.iter().map(|(what, n)| format!("{n} x {what}")).collect();
        println!("  Not carried over: {}.", list.join(", "));
    }
    if !translation.unknown.is_empty() {
        let list: Vec<String> = translation.unknown.iter().map(|(id, n)| format!("{n} {id}")).collect();
        println!("  Not in this version, left as the world has them: {}.", list.join(", "));
    }
}

fn report_recovery(session: &Session) {
    report_recovered(session.recovery());
}

fn report_recovered(r: cubit_session::Recovery) {
    if r.completed > 0 {
        println!("Finished {} change(s) that an earlier session had begun.", r.completed);
    }
    if r.discarded > 0 {
        println!("Discarded {} change(s) that never started writing.", r.discarded);
    }
    if r.superseded > 0 {
        println!(
            "Left {} interrupted change(s) unfinished: the world was changed since, and finishing would undo that.",
            r.superseded
        );
    }
}

/// Opens the world for editing in all of its folders: a server world's
/// Nether and End folders too.
fn edit_session(world: &Path) -> Result<Session> {
    Ok(Session::edit_folders(
        Layout::of(world)?.folders(),
        BackupStore::new(BackupStore::default_location()),
    )?)
}

fn recover(world: &Path) -> Result<bool> {
    let session = edit_session(world)?;
    report_recovery(&session);
    if session.recovery() == cubit_session::Recovery::default() {
        println!("Nothing to recover.");
    }
    Ok(true)
}

fn time_label(ms: u64) -> String {
    // Minutes since the epoch as UTC date and time, without a date library.
    let secs = ms / 1000;
    let (days, rest) = (secs / 86_400, secs % 86_400);
    let (mut year, mut day) = (1970u64, days);
    let leap = |y: u64| (y.is_multiple_of(4) && !y.is_multiple_of(100)) || y.is_multiple_of(400);
    while day >= if leap(year) { 366 } else { 365 } {
        day -= if leap(year) { 366 } else { 365 };
        year += 1;
    }
    let months = [31, if leap(year) { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let mut month = 0;
    while day >= months[month] {
        day -= months[month];
        month += 1;
    }
    format!("{year}-{:02}-{:02} {:02}:{:02} UTC", month + 1, day + 1, rest / 3600, rest % 3600 / 60)
}

fn backups(world: &Path) -> Result<bool> {
    let store = BackupStore::default_location();
    let snapshots = BackupStore::new(&store).snapshots(&backup_folders(world)?)?;
    if snapshots.is_empty() {
        println!("No backups of {} in {}.", world.display(), store.display());
    }
    for s in &snapshots {
        println!(
            "{}  {}  {:>8.1} MB  {}",
            s.id,
            time_label(s.created),
            s.size() as f64 / 1_000_000.0,
            s.label
        );
    }
    Ok(true)
}

fn restore(world: &Path, id: &str) -> Result<bool> {
    let layout = Layout::of(world)?;
    let store = BackupStore::new(BackupStore::default_location());
    let snapshot = store
        .snapshots(layout.folders())?
        .into_iter()
        .find(|s| s.id == id)
        .ok_or_else(|| format!("{id} is not a backup of this world; cubit backups lists them"))?;
    let mut session = Session::edit_folders(layout.folders(), store)?;
    report_recovery(&session);
    let written = session.restore(&snapshot)?;
    println!("Restored \"{}\" ({} files changed).", snapshot.label, written.len());
    Ok(true)
}
