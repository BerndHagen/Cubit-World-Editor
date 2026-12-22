//! The players of a converted world.
//!
//! To an older Java version every player goes along with all that version
//! can hold: where they are, their state, what they carry and wear, their
//! ender chest, their effects, respawn point, and the animal they ride. The
//! host goes where that version looks for them: `Data.Player` in
//! `level.dat` before 26.1 (and their own file beside it), the file
//! `singleplayer_uuid` names since.
//!
//! To the other edition one player does, as the host of the new world: the
//! source's host, its only player, or the one [`Options::player`] names. An
//! account of one edition says nothing of one of the other, so the rest
//! cannot be found again by whoever joins. Tamed animals are given to the
//! host. What the host rides, and the parrots on their shoulders, are
//! entities of their own in Bedrock and are put into the world there.
//!
//! A Java host made from a Bedrock one carries their account's UUID where it
//! is known ([`Options::account`], else the host of the other Java worlds
//! beside the new one). Without it they carry none: the game takes the UUID
//! in the data for the player's own but saves the account's in `level.dat`,
//! so a made-up one would lead to their data once, and never again.
//!
//! Who stood below what the new world holds stands on the nearest ground
//! above, or at the world's spawn.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use cubit_bedrock::players::{Container as Slots, put_sorted};
use cubit_bedrock::states::Owner;
use cubit_nbt::{Compound, Flavor, NamedTag, NbtString, Tag};

use super::{Conversion, Target, bedrock_error, compound_list, error, known, list, strip, write_gz};
use crate::entity::random_uuid;
use crate::layout::DIMENSIONS_FOLDER;
use crate::map_items::settle;
use crate::players::{Player, format_uuid, host_uuid, read_compound, read_players};
use crate::respawn::{Respawn, read_respawn, write_respawn};
use crate::stage::RegionCache;
use crate::world_data::{Value, WorldData};
use crate::{Dimension, Error, Result, bedrock_data};

const BEDROCK_PLAYER: &str = include_str!("../../data/templates/bedrock/player.snbt");

/// The first data version of 1.13: what was saved before numbers its items.
const FLATTENED: i32 = 1451;
/// The first data version with UUIDs as four ints, and dimensions by name.
const V1_16: i32 = 2566;

/// What a conversion is told besides its source and target.
#[derive(Clone, Copy, Debug, Default)]
pub struct Options<'a> {
    /// The new world's name; without one it keeps the source's.
    pub name: Option<&'a str>,
    /// Who becomes the host of a world of the other edition: a player's
    /// [`Player::file`], UUID or name, `host`, or `none` for nobody. Without
    /// it the source's host, else its only player.
    pub player: Option<&'a str>,
    /// The Java account that host plays with.
    pub account: Option<u128>,
}

/// The players as the new world keeps them.
enum Made {
    /// The files of a Java world, by their place in it, and what its `level.dat` says of the host.
    Java { files: Vec<(String, Compound)>, host: Option<(&'static str, Tag)> },
    /// The host of a Bedrock world.
    Bedrock(Box<cubit_bedrock::players::Player>),
}

/// What a conversion does with the source's players, worked out before its chunks are made.
#[derive(Default)]
pub(super) struct People {
    made: Option<Made>,
    pub count: u64,
    /// Whom the tamed animals of the other edition are given to.
    pub owner: Option<Owner>,
    /// The Java name of the one who comes along between the editions, where it is known.
    pub name: Option<String>,
    /// Their id in the Bedrock world.
    pub id: Option<i64>,
    /// What players had with them that the new world keeps in its chunks, by chunk.
    pub beside: HashMap<(Dimension, i32, i32), Vec<Compound>>,
    pub lost: BTreeMap<String, u64>,
    pub notes: Vec<String>,
}

impl People {
    fn lose(&mut self, what: impl IntoIterator<Item = String>) {
        for what in what {
            *self.lost.entry(what).or_default() += 1;
        }
    }

    /// `c` brought from one version's form to another's, what that loses noted.
    fn fix(&mut self, c: &mut Compound, from: i32, to: i32) {
        let mut report = cubit_datafix::Report::default();
        cubit_datafix::player(c, from, to, &mut report);
        for (what, n) in report.lost {
            *self.lost.entry(what).or_default() += n;
        }
    }
}

#[allow(clippy::cast_possible_truncation)] // The four words of the number.
fn ints(uuid: u128) -> [i32; 4] {
    [96, 64, 32, 0].map(|shift| ((uuid >> shift) as u32).cast_signed())
}

/// Gives a compound of data version `version` the UUID.
fn put_uuid(c: &mut Compound, uuid: u128, version: i32) {
    for key in ["UUID", "UUIDMost", "UUIDLeast"] {
        c.remove(key);
    }
    if version >= V1_16 {
        c.insert("UUID", Tag::IntArray(ints(uuid).to_vec()));
    } else {
        #[allow(clippy::cast_possible_truncation)] // The two halves of the number.
        let half = |shift: u32| Tag::Long(((uuid >> shift) as u64).cast_signed());
        c.insert("UUIDMost", half(64));
        c.insert("UUIDLeast", half(0));
    }
}

#[allow(clippy::cast_possible_truncation)] // Places within the world's border.
fn block(v: f64) -> i32 {
    v.floor() as i32
}

fn int(c: &Compound, key: &str) -> Option<i32> {
    c.get_i64(key).and_then(|n| i32::try_from(n).ok())
}

/// One of the three dimensions by its name.
fn dimension_of(name: &str) -> Option<Dimension> {
    match name {
        "minecraft:overworld" => Some(Dimension::Overworld),
        "minecraft:the_nether" => Some(Dimension::Nether),
        "minecraft:the_end" => Some(Dimension::End),
        _ => None,
    }
}

/// A player as a note names them.
fn named(p: &Player) -> String {
    match (&p.name, p.uuid) {
        (Some(name), _) => name.clone(),
        (None, _) if p.host => "the host".to_owned(),
        (None, Some(uuid)) => format!("the player {}", format_uuid(uuid)),
        (None, None) => format!("the player {}", p.file),
    }
}

/// The account that hosts most of the Java worlds in `folder`, of as many
/// the one whose world was played last.
fn account_beside(folder: &Path) -> Option<u128> {
    let mut hosts: HashMap<u128, (usize, i64)> = HashMap::new();
    for entry in std::fs::read_dir(folder).ok()?.flatten() {
        let Ok(level) = crate::level_data(&entry.path()) else { continue };
        if let Some(uuid) = host_uuid(&level) {
            let (worlds, last) = hosts.entry(uuid).or_default();
            *worlds += 1;
            *last = (*last).max(level.get_i64("LastPlayed").unwrap_or(0));
        }
    }
    hosts.into_iter().max_by_key(|(_, rank)| *rank).map(|(uuid, _)| uuid)
}

/// The name an account plays under, as the game wrote it down beside its
/// worlds: a server's own folder, or that of the game for one played alone.
fn name_beside(folder: &Path, uuid: u128) -> Option<String> {
    folder.ancestors().take(2).find_map(|dir| {
        let names = cubit_json::parse(&std::fs::read(dir.join("usercache.json")).ok()?).ok()?;
        names.as_array()?.iter().find_map(|e| {
            let of = e.get("uuid")?.as_str().and_then(crate::players::parse_uuid)?;
            e.get("name")?.as_str().filter(|_| of == uuid).map(str::to_owned)
        })
    })
}

/// The player who becomes the host of a world of the other edition.
fn chosen<'p>(players: &'p [Player], wanted: Option<&str>) -> Result<Option<&'p Player>> {
    let host = || players.iter().find(|p| p.host);
    match wanted {
        None => Ok(host().or_else(|| players.first().filter(|_| players.len() == 1))),
        Some("none") => Ok(None),
        Some(wanted) => {
            let is = |p: &&Player| {
                p.file == wanted
                    || p.name.as_deref() == Some(wanted)
                    || p.uuid.is_some_and(|u| format_uuid(u) == wanted)
            };
            let found = players.iter().find(is).or_else(|| host().filter(|_| wanted == "host"));
            found.map(Some).ok_or_else(|| error(format!("{wanted} is no player of this world")))
        }
    }
}

/// Whether standing in or on the block does harm.
fn harms(name: &str) -> bool {
    const HARMFUL: [&str; 10] = [
        "lava",
        "water",
        "fire",
        "magma",
        "cactus",
        "bubble_column",
        "powder_snow",
        "berry_bush",
        "wither_rose",
        "portal",
    ];
    HARMFUL.iter().any(|h| name.contains(h))
}

impl Conversion<'_> {
    /// The source's players in the target's form.
    pub(super) fn people(
        &self,
        source: &Path,
        settings: &WorldData,
        out: &Path,
        options: &Options<'_>,
    ) -> Result<People> {
        let mut people = People::default();
        let regions = self.stage.cache()?;
        if let (true, Target::Java(version)) = (self.stage.is_bedrock(), self.target) {
            let found = bedrock_data::read_players(source)?.players;
            if let Some(host) = self.host_of(&found, options, &mut people) {
                let host = host?;
                let account = options.account.or_else(|| account_beside(out.parent()?));
                people.owner = account.map(|u| Owner::Java(ints(u)));
                people.name = account.and_then(|u| name_beside(out.parent()?, u));
                people.notes.push(match account {
                    Some(u) if options.account.is_some() => {
                        format!("Tamed animals belong to {}, as chosen.", format_uuid(u))
                    }
                    Some(u) => format!(
                        "Tamed animals belong to {}, the host of the other Java worlds there.",
                        format_uuid(u)
                    ),
                    None => {
                        "Tamed animals that need an owner are wild: no other Java world there has a host."
                            .to_owned()
                    }
                });
                self.to_java(source, settings, host, account, version, &regions, &mut people)?;
            }
            return Ok(people);
        }
        let found = read_players(source)?;
        for file in &found.unreadable {
            people.notes.push(format!("{file} could not be read; that player is not converted."));
        }
        match self.target {
            Target::Java(version) => {
                self.to_older(source, settings, &found.players, version, &regions, &mut people)?;
            }
            Target::Bedrock => {
                if let Some(host) = self.host_of(&found.players, options, &mut people) {
                    let host = host?;
                    let (doc, from) = self.saved(source, host)?;
                    let beside = || name_beside(source.parent()?, host.uuid?);
                    people.name = host.name.clone().or_else(beside);
                    self.to_bedrock(settings, host, doc, from, &regions, &mut people)?;
                }
            }
        }
        Ok(people)
    }

    /// Who becomes the one player, with notes on that and on those who do not.
    fn host_of<'p>(
        &self,
        players: &'p [Player],
        options: &Options<'_>,
        people: &mut People,
    ) -> Option<Result<&'p Player>> {
        let host = match chosen(players, options.player) {
            Ok(host) => host,
            Err(e) => return Some(Err(e)),
        };
        let rest = players.len() - usize::from(host.is_some());
        let Some(p) = host else {
            if options.player.is_none() && rest > 0 {
                people.notes.push(format!(
                    "None of the {rest} players is converted: the world has no host, and nobody was chosen."
                ));
            }
            return None;
        };
        people.notes.push(format!(
            "The new world's player is {}, with what they carry.",
            named(p).trim_start_matches("the player ")
        ));
        if rest > 0 {
            people.notes.push(format!(
                "{rest} more {} converted: {} knows players by accounts this world does not name.",
                if rest == 1 { "player is not" } else { "players are not" },
                if self.target == Target::Bedrock { "Bedrock" } else { "Java" }
            ));
        }
        Some(Ok(p))
    }

    /// A Java player's data as saved, with its data version; one who last
    /// played before 1.13 as 1.13.2 has them.
    fn saved(&self, source: &Path, player: &Player) -> Result<(Compound, i32)> {
        let doc = if player.file == "level.dat" {
            crate::level_data(source)?.get_compound("Player").cloned()
        } else {
            read_compound(&source.join(&player.file))
        };
        let mut doc = doc.ok_or_else(|| error(format!("{} could not be read", player.file)))?;
        let of_world = if self.stage.is_flattened() { 0 } else { self.stage.world_version() };
        let from = int(&doc, "DataVersion").unwrap_or(of_world);
        if from < FLATTENED {
            let mut report = cubit_datafix::Report::default();
            cubit_datafix::legacy::player(&mut doc, from, &mut report);
            return Ok((doc, cubit_datafix::legacy::FLATTENED));
        }
        Ok((doc, from))
    }

    // ----- Where they stand

    /// Whether the block at a place of the source stops a player, and
    /// whether it harms them; `None` where the source has no chunk.
    fn block_at(
        &self,
        dimension: Dimension,
        [x, y, z]: [i32; 3],
        regions: &RegionCache,
    ) -> Option<(bool, bool)> {
        let chunk =
            self.stage.current_chunk(dimension, x.div_euclid(16), z.div_euclid(16), regions).ok()??;
        let local = |v: i32| usize::try_from(v.rem_euclid(16)).unwrap_or(0);
        let Some(state) = chunk.block(local(x), y, local(z)) else { return Some((false, false)) };
        let solid = cubit_registry::collision(state, chunk.data_version()).blocks_movement();
        Some((solid, harms(&state.name) || state.property("waterlogged") == Some("true")))
    }

    /// Whether a player can stand with their feet in this block.
    fn stands(&self, dimension: Dimension, [x, y, z]: [i32; 3], regions: &RegionCache) -> bool {
        let is = |y: i32| self.block_at(dimension, [x, y, z], regions);
        let free = Some((false, false));
        is(y - 1) == Some((true, false)) && is(y) == free && is(y + 1) == free
    }

    /// The world's spawn, on the ground there.
    fn spawn(&self, settings: &WorldData, regions: &RegionCache) -> [f64; 3] {
        let value = |key: &str| match settings.setting(key).map(|s| &s.value) {
            Some(Value::Int(n)) => i32::try_from(*n).unwrap_or(0),
            _ => 0,
        };
        let [x, y, z] = ["spawn_x", "spawn_y", "spawn_z"].map(value);
        let (low, high) = self.target.heights(Dimension::Overworld);
        let stands = |y: &i32| self.stands(Dimension::Overworld, [x, *y, z], regions);
        let y = Some(y)
            .filter(stands)
            .or_else(|| (low + 1..high).rev().find(stands))
            .unwrap_or_else(|| y.clamp(low, high));
        [f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5]
    }

    /// Where a player goes: where they were, or where that is nowhere in
    /// the new world the nearest ground above, or its spawn. With it,
    /// whether they stayed.
    fn place(&self, p: &Player, settings: &WorldData, regions: &RegionCache) -> (Dimension, [f64; 3], bool) {
        let spawn = || (Dimension::Overworld, self.spawn(settings, regions), false);
        let (Some(dimension), Some([x, y, z])) = (p.dimension.as_deref().and_then(dimension_of), p.position)
        else {
            return spawn();
        };
        let (low, high) = self.target.heights(dimension);
        if y >= f64::from(low) {
            return (dimension, [x, y, z], true);
        }
        match (low + 1..high).find(|y| self.stands(dimension, [block(x), *y, block(z)], regions)) {
            Some(y) => (dimension, [x, f64::from(y), z], false),
            None => spawn(),
        }
    }

    /// The respawn point, where the new world can have it.
    fn respawn(&self, r: Option<Respawn>, people: &mut People) -> Option<Respawn> {
        let r = r?;
        let within = dimension_of(&r.dimension).is_some_and(|d| {
            let (low, high) = self.target.heights(d);
            (low..=high).contains(&r.pos[1])
        });
        // Before 1.16 it is always in the Overworld.
        if within && (self.target.form() >= V1_16 || r.dimension == "minecraft:overworld") {
            return Some(r);
        }
        people.lose(["respawn point of a player, where the new world has no such place".to_owned()]);
        None
    }

    // ----- Java players in an older version

    fn to_older(
        &self,
        source: &Path,
        settings: &WorldData,
        players: &[Player],
        version: i32,
        regions: &RegionCache,
        people: &mut People,
    ) -> Result<()> {
        let split = version >= DIMENSIONS_FOLDER;
        let (mut files, mut host, mut moved) = (Vec::new(), None, Vec::new());
        for p in players {
            let (mut c, from) = self.saved(source, p)?;
            let (dimension, at, stayed) = self.place(p, settings, regions);
            if !stayed {
                moved.push(named(p));
                put_place(&mut c, dimension, at, from)?;
            }
            let respawn = self.respawn(read_respawn(&c), people);
            write_respawn(&mut c, None, from)?;
            let book = c.remove("recipeBook");
            people.fix(&mut c, from, version);
            carried(&mut c, version, &mut people.lost);
            strip(&mut c, version, &mut people.lost);
            if let Some(Tag::Compound(book)) = book {
                let book = super::progress::recipe_book(book, from, version, &mut people.lost)?;
                c.insert("recipeBook", Tag::Compound(book));
            }
            write_respawn(&mut c, respawn.as_ref(), version)?;
            c.insert("DataVersion", Tag::Int(version));
            people.count += 1;
            // Since 26.1 the game looks for the host by a UUID, whoever they are.
            let uuid = p.uuid.or_else(|| split.then(random_uuid));
            if p.host {
                host = Some(match uuid {
                    Some(uuid) if split => ("singleplayer_uuid", Tag::IntArray(ints(uuid).to_vec())),
                    _ => ("Player", Tag::Compound(c.clone())),
                });
            }
            files.extend(uuid.map(|uuid| (player_file(uuid, version), c)));
        }
        if !moved.is_empty() {
            people.notes.push(moved_note(&moved));
        }
        people.made = Some(Made::Java { files, host });
        Ok(())
    }

    // ----- A Java player as the host of a Bedrock world

    fn to_bedrock(
        &self,
        settings: &WorldData,
        host: &Player,
        mut c: Compound,
        from: i32,
        regions: &RegionCache,
        people: &mut People,
    ) -> Result<()> {
        let (dimension, at, stayed) = self.place(host, settings, regions);
        if !stayed {
            people.notes.push(moved_note(&[named(host)]));
        }
        self.leave_beside(&mut c, from, (dimension, at, stayed), regions, people)?;
        let respawn = self.respawn(read_respawn(&c), people);
        let book = c.remove("recipeBook");
        // Since that form items only gained kinds, which Bedrock may have.
        let form = cubit_bedrock::JAVA_DOCUMENT_VERSION;
        people.fix(&mut c, from.min(form), form);

        let tag = cubit_nbt::snbt::parse(BEDROCK_PLAYER.trim()).map_err(|e| error(e.to_string()))?;
        let mut p = cubit_bedrock::players::Player {
            key: cubit_bedrock::players::LOCAL_PLAYER.to_owned(),
            host: true,
            accounts: Vec::new(),
            nbt: NamedTag::new(tag),
        };
        let id = p.unique_id().ok_or_else(|| error("the form of a Bedrock player has no id"))?;
        people.owner = Some(Owner::Bedrock(id));
        people.id = Some(id);

        let mode = match c.get_i64("playerGameType") {
            Some(3) => 6,
            Some(n @ 0..=2) => n,
            _ => 5,
        };
        let mut set = |key: &str, value: Value| bedrock_data::set_value(&mut p, key, &value);
        set("game_mode", Value::Int(mode))?;
        for (key, v) in ["pos_x", "pos_y", "pos_z"].into_iter().zip(at) {
            set(key, Value::Float(v))?;
        }
        let [yaw, pitch] = host.rotation.unwrap_or_default().map(f64::from);
        set("yaw", Value::Float((yaw + 180.0).rem_euclid(360.0) - 180.0))?;
        set("pitch", Value::Float(pitch.clamp(-90.0, 90.0)))?;
        for (key, stored, most) in [
            ("health", "Health", 20.0),
            ("food", "foodLevel", 20.0),
            ("saturation", "foodSaturationLevel", 20.0),
            ("xp_level", "XpLevel", 24_791.0),
            ("xp_progress", "XpP", 0.999_999),
        ] {
            let n = match c.get(stored) {
                Some(Tag::Float(f)) => Some(f64::from(*f)),
                _ => int(&c, stored).map(f64::from),
            };
            if let Some(n) = n.filter(|n| n.is_finite()) {
                set(key, Value::Float(n.clamp(0.0, most)))?;
            }
        }
        let slot = c.get_i64("SelectedItemSlot").filter(|n| (0..9).contains(n)).unwrap_or(0);
        set("selected_slot", Value::Int(slot))?;

        let record = p.compound_mut().ok_or_else(|| error("a Bedrock player is a compound"))?;
        let number = match dimension {
            Dimension::Overworld => 0,
            Dimension::Nether => 1,
            Dimension::End => 2,
        };
        record.insert("DimensionId", Tag::Int(number));
        record.insert("Motion", list(vec![Tag::Float(0.0); 3])?);
        if let Some(seed) = int(&c, "XpSeed") {
            record.insert("EnchantmentSeed", Tag::Int(seed));
        }
        record.insert("HasSeenCredits", Tag::Byte(i8::from(c.get_i64("seenCredits") == Some(1))));
        let plays = if mode == 5 { world_mode(settings) } else { mode };
        let flying = c.get_compound("abilities").and_then(|a| a.get_i64("flying")) == Some(1);
        if let Some(Tag::Compound(abilities)) = record.get_mut("abilities") {
            let (creative, spectator) = (plays == 1, plays == 6);
            for (key, on) in [
                ("mayfly", creative || spectator),
                ("flying", spectator || (creative && flying)),
                ("instabuild", creative),
                ("invulnerable", creative || spectator),
                ("build", plays < 2),
                ("mine", plays < 2),
            ] {
                abilities.insert(key, Tag::Byte(i8::from(on)));
            }
        }
        // The key the game keeps the player's entity under follows from its id.
        let mut storage = Compound::new();
        let key = cubit_bedrock::actors::storage_key_of(id).to_vec();
        storage.insert("StorageKey", Tag::String(NbtString::from_raw(key)));
        let mut internal = Compound::new();
        internal.insert("EntityStorageKeyComponent", Tag::Compound(storage));
        put_sorted(record, "internalComponents", Tag::Compound(internal));

        let mut stacks: Vec<(Slots, u8, &Compound)> = Vec::new();
        for (key, container) in [("Inventory", Slots::Inventory), ("EnderItems", Slots::EnderChest)] {
            for stack in compound_list(&c, key) {
                if let Some(slot) = stack.get_i64("Slot").and_then(|s| u8::try_from(s).ok()) {
                    stacks.push((container, slot, stack));
                }
            }
        }
        if let Some(equipment) = c.get_compound("equipment") {
            for (key, container, slot) in [
                ("head", Slots::Armor, 0),
                ("chest", Slots::Armor, 1),
                ("legs", Slots::Armor, 2),
                ("feet", Slots::Armor, 3),
                ("offhand", Slots::Offhand, 0),
            ] {
                stacks.extend(equipment.get_compound(key).map(|stack| (container, slot, stack)));
            }
        }
        let mut left_out = Vec::new();
        if let Some(Tag::Compound(book)) = &book {
            let known = super::progress::bedrock_recipes(book, from, &mut left_out);
            if let Some(Tag::Compound(recipes)) = p.compound_mut().and_then(|r| r.get_mut("recipe_unlocking"))
            {
                // Those of the form are what everyone knows from the start.
                let mut all: Vec<Tag> = recipes
                    .get_list("unlocked_recipes")
                    .into_iter()
                    .flat_map(|l| l.iter().cloned())
                    .collect();
                for name in known {
                    let name = Tag::String(name.into());
                    if !all.contains(&name) {
                        all.push(name);
                    }
                }
                recipes.insert("unlocked_recipes", list(all)?);
            }
        }
        for (container, slot, stack) in stacks {
            if slot < container.size()
                && let Some(stack) = cubit_bedrock::convert::bedrock_stack(stack, &mut left_out)
            {
                bedrock_error(p.put_stack(container, slot, Some(stack)))?;
            }
        }
        // As /spawnpoint keeps one: where they get out of the bed, or beside the anchor.
        if let Some(record) = p.compound_mut() {
            cubit_bedrock::effects::to_bedrock(&c, record, &mut left_out);
            settle(record, self.maps.numbers.as_ref(), &mut left_out);
        }
        people.lose(left_out);
        let respawn = respawn.map(|r| Respawn { pos: self.beside_bed(&r, regions), forced: true, ..r });
        bedrock_data::set_respawn(&mut p, respawn.as_ref())?;
        people.count = 1;
        people.made = Some(Made::Bedrock(Box::new(p)));
        Ok(())
    }

    /// The place nearest a bed or anchor a player can stand at; where the
    /// point belongs to no block, the point itself.
    fn beside_bed(&self, r: &Respawn, regions: &RegionCache) -> [i32; 3] {
        let (false, Some(dimension)) = (r.forced, dimension_of(&r.dimension)) else { return r.pos };
        let [x, y, z] = r.pos;
        (-1..=1)
            .flat_map(|dy| (-2..=2).flat_map(move |dx| (-2..=2).map(move |dz| [dx, dy, dz])))
            .filter(|[dx, dy, dz]| {
                (*dx, *dz) != (0, 0) && self.stands(dimension, [x + dx, y + dy, z + dz], regions)
            })
            .min_by_key(|[dx, dy, dz]| dx * dx + dz * dz + 4 * dy * dy)
            .map_or(r.pos, |[dx, dy, dz]| [x + dx, y + dy, z + dz])
    }

    /// Takes the vehicle a Java player rides and the parrots on their
    /// shoulders out of their data, to be put into the chunk they are in.
    fn leave_beside(
        &self,
        c: &mut Compound,
        from: i32,
        (dimension, at, stayed): (Dimension, [f64; 3], bool),
        regions: &RegionCache,
        people: &mut People,
    ) -> Result<()> {
        let vehicle = c.remove("RootVehicle").and_then(|v| v.as_compound()?.get_compound("Entity").cloned());
        let mut with: Vec<(Compound, bool)> = vehicle.into_iter().map(|v| (v, stayed)).collect();
        for key in ["ShoulderEntityLeft", "ShoulderEntityRight"] {
            with.extend(c.remove(key).and_then(|v| v.as_compound().cloned()).map(|parrot| (parrot, false)));
        }
        let world = self.stage.world_version();
        for (mut e, where_it_says) in with {
            let Some(id) = e.get_str("id").map(str::to_owned) else { continue };
            let mut report = cubit_datafix::Report::default();
            cubit_datafix::entity(&mut e, from, world, &mut report);
            let own = e.get_list("Pos").and_then(|l| match l.items() {
                [Tag::Double(x), Tag::Double(_), Tag::Double(z)] if where_it_says => Some([*x, *z]),
                _ => None,
            });
            if own.is_none() {
                e.insert("Pos", list(at.map(Tag::Double).to_vec())?);
            }
            // One no other entity has, as the game gives whoever comes off a shoulder.
            put_uuid(&mut e, random_uuid(), world);
            let [cx, cz] = own.unwrap_or([at[0], at[2]]).map(|v| block(v).div_euclid(16));
            if self.stage.current_chunk(dimension, cx, cz, regions)?.is_some_and(|c| c.is_finished()) {
                people.beside.entry((dimension, cx, cz)).or_default().push(e);
            } else {
                people.lose([format!("{id} with a player, outside the chunks there are")]);
            }
        }
        Ok(())
    }

    // ----- A Bedrock player as the host of a Java world

    #[allow(clippy::too_many_arguments)] // All of it is the conversion's; nothing groups it further.
    fn to_java(
        &self,
        source: &Path,
        settings: &WorldData,
        host: &Player,
        account: Option<u128>,
        version: i32,
        regions: &RegionCache,
        people: &mut People,
    ) -> Result<()> {
        let world = bedrock_error(cubit_bedrock::World::open(source))?;
        let p = bedrock_error(world.player(&host.file))?;
        let p = p.ok_or_else(|| error(format!("{} could not be read", host.file)))?;
        let record = p.compound().ok_or_else(|| error("a Bedrock player is a compound"))?;
        let form = cubit_bedrock::JAVA_DOCUMENT_VERSION;
        people.id = p.unique_id();

        let mode = match p.game_mode().filter(|m| *m != 5).unwrap_or_else(|| world_mode(settings)) {
            6 => 3,
            n @ 0..=2 => n,
            _ => 0,
        };
        let attribute = |name: &str, usual: f64| p.attribute(name).filter(|n| n.is_finite()).unwrap_or(usual);
        // The game's floats, and whole numbers within its ranges.
        #[allow(clippy::cast_possible_truncation)]
        let (float, whole) = (|n: f64| Tag::Float(n as f32), |n: f64| Tag::Int(n as i32));
        let byte = |on: bool| Tag::Byte(i8::from(on));
        let mut c = Compound::new();
        let (dimension, at, stayed) = self.place(host, settings, regions);
        if !stayed {
            people.notes.push(moved_note(&[named(host)]));
        }
        put_place(&mut c, dimension, at, form)?;
        let slot = record.get_i64("SelectedInventorySlot").filter(|n| (0..9).contains(n)).unwrap_or(0);
        for (key, value) in [
            ("Rotation", list(host.rotation.unwrap_or_default().map(Tag::Float).to_vec())?),
            ("Motion", list(vec![Tag::Double(0.0); 3])?),
            ("OnGround", Tag::Byte(1)),
            ("fall_distance", Tag::Double(0.0)),
            ("Air", Tag::Short(300)),
            ("Health", float(attribute("minecraft:health", 20.0).min(20.0))),
            ("foodLevel", whole(attribute("minecraft:player.hunger", 20.0))),
            ("foodSaturationLevel", float(attribute("minecraft:player.saturation", 5.0))),
            ("foodExhaustionLevel", float(attribute("minecraft:player.exhaustion", 0.0))),
            ("foodTickTimer", Tag::Int(0)),
            ("XpLevel", whole(attribute("minecraft:player.level", 0.0))),
            ("XpP", float(attribute("minecraft:player.experience", 0.0))),
            ("XpSeed", Tag::Int(int(record, "EnchantmentSeed").unwrap_or(0))),
            ("playerGameType", Tag::Int(i32::try_from(mode).unwrap_or(0))),
            ("seenCredits", byte(record.get_i64("HasSeenCredits") == Some(1))),
            ("SelectedItemSlot", Tag::Int(i32::try_from(slot).unwrap_or(0))),
        ] {
            c.insert(key, value);
        }
        let flying = record.get_compound("abilities").and_then(|a| a.get_i64("flying")) == Some(1);
        let mut abilities = Compound::new();
        for (key, value) in [
            ("invulnerable", byte(mode == 1 || mode == 3)),
            ("flying", byte(mode == 3 || (mode == 1 && flying))),
            ("mayfly", byte(mode == 1 || mode == 3)),
            ("instabuild", byte(mode == 1)),
            ("mayBuild", byte(mode < 2)),
            ("flySpeed", Tag::Float(0.05)),
            ("walkSpeed", Tag::Float(0.1)),
        ] {
            abilities.insert(key, value);
        }
        c.insert("abilities", Tag::Compound(abilities));

        let mut left_out = Vec::new();
        let mut stacks = |container: Slots| -> Vec<(u8, Compound)> {
            let mut java = |slot: u8| {
                cubit_bedrock::convert::java_stack(p.stack(container, slot)?, &mut left_out)
                    .map(|stack| (slot, stack))
            };
            (0..container.size()).filter_map(&mut java).collect()
        };
        for (key, container) in [("Inventory", Slots::Inventory), ("EnderItems", Slots::EnderChest)] {
            let numbered = stacks(container).into_iter().map(|(slot, mut stack)| {
                stack.insert("Slot", Tag::Byte(i8::try_from(slot).unwrap_or(0)));
                Tag::Compound(stack)
            });
            c.insert(key, list(numbered.collect())?);
        }
        let mut equipment = Compound::new();
        for (slot, stack) in stacks(Slots::Armor) {
            if let Some(name) = ["head", "chest", "legs", "feet"].get(usize::from(slot)) {
                equipment.insert(*name, Tag::Compound(stack));
            }
        }
        for (_, stack) in stacks(Slots::Offhand) {
            equipment.insert("offhand", Tag::Compound(stack));
        }
        c.insert("equipment", Tag::Compound(equipment));
        cubit_bedrock::effects::to_java(record, &mut c, &mut left_out);
        left_out.extend(
            compound_list(record, "PlayerUIItems")
                .filter(|i| i.get_i64("Count").is_some_and(|n| n > 0))
                .map(|i| format!("item {} in the player's crafting grid", i.get_str("Name").unwrap_or("?"))),
        );
        settle(&mut c, self.maps.numbers.as_ref(), &mut left_out);
        people.lose(left_out);
        // Bedrock's items may be of kinds newer than the form between.
        if version < cubit_chunk::BLOCK_BIOMES {
            people.fix(&mut c, cubit_chunk::BLOCK_BIOMES, form);
        }
        people.fix(&mut c, form, version);
        strip(&mut c, version, &mut people.lost);
        let known: Vec<&str> = record
            .get_compound("recipe_unlocking")
            .and_then(|r| r.get_list("unlocked_recipes"))
            .into_iter()
            .flat_map(|l| l.iter().filter_map(Tag::as_str))
            .collect();
        c.insert("recipeBook", Tag::Compound(super::progress::java_book(&known, version)?));
        let respawn = self.respawn(self.slept(&p, regions), people);
        write_respawn(&mut c, respawn.as_ref(), version)?;
        c.insert("DataVersion", Tag::Int(version));
        if let Some(uuid) = account {
            put_uuid(&mut c, uuid, version);
        }
        people.count = 1;
        let (uuid, host) = if version >= DIMENSIONS_FOLDER {
            let uuid = account.unwrap_or_else(random_uuid);
            (Some(uuid), ("singleplayer_uuid", Tag::IntArray(ints(uuid).to_vec())))
        } else {
            (account, ("Player", Tag::Compound(c.clone())))
        };
        let files = uuid.map(|uuid| (player_file(uuid, version), c)).into_iter().collect();
        people.made = Some(Made::Java { files, host: Some(host) });
        Ok(())
    }

    /// A Bedrock player's respawn point: the bed or anchor it belongs to
    /// where there still is one, else the place itself.
    fn slept(&self, p: &cubit_bedrock::players::Player, regions: &RegionCache) -> Option<Respawn> {
        let (pos, number) = p.spawn()?;
        let [x, y, z] = pos.map(|v| i32::try_from(v).ok());
        let pos = [x?, y?, z?];
        let name = bedrock_data::dimension_name(number);
        let dimension = dimension_of(&name)?;
        let bed = || {
            let of = |axis: &str| int(p.compound()?, &format!("SpawnBlockPosition{axis}"));
            let at = [of("X")?, of("Y")?, of("Z")?];
            let [x, y, z] = at;
            let chunk =
                self.stage.current_chunk(dimension, x.div_euclid(16), z.div_euclid(16), regions).ok()??;
            let local = |v: i32| usize::try_from(v.rem_euclid(16)).unwrap_or(0);
            let state = chunk.block(local(x), y, local(z))?;
            (state.name.ends_with("_bed") || state.name == "minecraft:respawn_anchor").then_some(at)
        };
        let bed = bed();
        Some(Respawn {
            pos: bed.unwrap_or(pos),
            dimension: name,
            yaw: 0.0,
            pitch: 0.0,
            forced: bed.is_none(),
        })
    }
}

impl People {
    /// Writes the players into the new world, its settings and chunks being there.
    pub(super) fn write(&self, world: &Path) -> Result<()> {
        match &self.made {
            None => Ok(()),
            Some(Made::Java { files, host }) => {
                for (file, c) in files {
                    write_gz(&world.join(file), &NamedTag::new(Tag::Compound(c.clone())))?;
                }
                let Some((key, tag)) = host else { return Ok(()) };
                let path = world.join("level.dat");
                let bytes = crate::read_nbt_bytes(&path)?;
                let mut doc = cubit_nbt::from_slice_prefix(&bytes, Flavor::Java)
                    .map_err(|source| Error::Nbt { path: path.clone(), source })?
                    .0;
                let Some(Tag::Compound(data)) = doc.tag.as_compound_mut().and_then(|c| c.get_mut("Data"))
                else {
                    return Err(error("the new level.dat has no Data"));
                };
                data.insert(*key, tag.clone());
                write_gz(&path, &doc)
            }
            Some(Made::Bedrock(p)) => {
                let mut made = bedrock_error(cubit_bedrock::World::open(world))?;
                let change = bedrock_error(p.change())?;
                bedrock_error(made.db.write(&[change]))
            }
        }
    }
}

/// Where a Java world keeps a player's data.
fn player_file(uuid: u128, version: i32) -> String {
    let folder = if version >= DIMENSIONS_FOLDER { "players/data" } else { "playerdata" };
    format!("{folder}/{}.dat", format_uuid(uuid))
}

/// The mode of players who have the world's.
fn world_mode(settings: &WorldData) -> i64 {
    match settings.setting("game_mode").map(|s| &s.value) {
        Some(Value::Int(n)) => *n,
        _ => 0,
    }
}

/// Puts a Java player of data version `version` at a place, with what they ride.
fn put_place(c: &mut Compound, dimension: Dimension, at: [f64; 3], version: i32) -> Result<()> {
    let (name, number) = match dimension {
        Dimension::Overworld => ("minecraft:overworld", 0),
        Dimension::Nether => ("minecraft:the_nether", -1),
        Dimension::End => ("minecraft:the_end", 1),
    };
    c.insert("Dimension", if version >= V1_16 { Tag::String(name.into()) } else { Tag::Int(number) });
    let pos = list(at.map(Tag::Double).to_vec())?;
    let vehicle = c.get_mut("RootVehicle").and_then(|v| v.as_compound_mut()?.get_mut("Entity"));
    if let Some(Tag::Compound(vehicle)) = vehicle {
        vehicle.insert("Pos", pos.clone());
    }
    c.insert("Pos", pos);
    Ok(())
}

/// The vehicle and the parrots a Java player has with them, without what the version has not.
fn carried(c: &mut Compound, version: i32, lost: &mut BTreeMap<String, u64>) {
    for key in ["ShoulderEntityLeft", "ShoulderEntityRight"] {
        if let Some(Tag::Compound(e)) = c.remove(key)
            && let Some(e) = known(e, true, version, lost)
        {
            c.insert(key, Tag::Compound(e));
        }
    }
    if let Some(Tag::Compound(mut v)) = c.remove("RootVehicle")
        && let Some(Tag::Compound(e)) = v.remove("Entity")
        && let Some(e) = known(e, true, version, lost)
    {
        v.insert("Entity", Tag::Compound(e));
        c.insert("RootVehicle", Tag::Compound(v));
    }
}

fn moved_note(who: &[String]) -> String {
    let (who, were) = match who {
        [one] => (one.clone(), "was"),
        many => (format!("{} players", many.len()), "were"),
    };
    let start = if were == "was" { "starts" } else { "start" };
    format!(
        "{who} {were} below what the new world holds, and {start} on the nearest ground above or at the spawn."
    )
}
