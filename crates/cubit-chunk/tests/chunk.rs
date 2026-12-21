use cubit_chunk::packed::{Packing, pack};
use cubit_chunk::{BlockState, Chunk, ChunkError, Encode, EntityChunk, Layout};
use cubit_nbt::{Compound, Flavor, List, NamedTag, Tag};

fn string(s: &str) -> Tag {
    Tag::String(s.into())
}

fn list(items: Vec<Tag>) -> Tag {
    Tag::List(List::from_items(items).unwrap())
}

/// A palette entry in the given key order.
fn entry(name: &str, props: &[(&str, &str)], name_first: bool) -> Tag {
    let mut c = Compound::new();
    let mut p = Compound::new();
    for (k, v) in props {
        p.insert(*k, string(v));
    }
    if name_first {
        c.insert("Name", string(name));
    }
    if !props.is_empty() {
        c.insert("Properties", Tag::Compound(p));
    }
    if !name_first {
        c.insert("Name", string(name));
    }
    Tag::Compound(c)
}

fn compound(entries: Vec<(&str, Tag)>) -> Compound {
    let mut c = Compound::new();
    for (k, v) in entries {
        c.insert(k, v);
    }
    c
}

/// A 1.21 chunk at 3, -2: section -4 is stone with a floor of bedrock at y = -64,
/// section -3 is all air, and a WORLD_SURFACE height map.
fn flat_chunk() -> NamedTag {
    let mut indices = vec![0u16; 4096];
    indices[..256].fill(1); // y = 0 within the section: bedrock.
    let low = compound(vec![
        ("Y", Tag::Byte(-4)),
        (
            "block_states",
            Tag::Compound(compound(vec![
                ("data", Tag::LongArray(pack(&indices, 4, Packing::Aligned).unwrap())),
                (
                    "palette",
                    list(vec![entry("minecraft:stone", &[], false), entry("minecraft:bedrock", &[], false)]),
                ),
            ])),
        ),
        ("biomes", Tag::Compound(compound(vec![("palette", list(vec![string("minecraft:plains")]))]))),
    ]);
    let air = compound(vec![
        ("Y", Tag::Byte(-3)),
        (
            "block_states",
            Tag::Compound(compound(vec![("palette", list(vec![entry("minecraft:air", &[], false)]))])),
        ),
        (
            "biomes",
            Tag::Compound(compound(vec![(
                "palette",
                list(vec![string("minecraft:plains"), string("minecraft:river")]),
            )])),
        ),
    ]);
    // Biomes with two entries need data: 64 one-bit values, river in the upper half.
    let mut biome_indices = vec![0u16; 64];
    biome_indices[32..].fill(1);
    let mut air = air;
    air.get_mut("biomes")
        .and_then(Tag::as_compound_mut)
        .unwrap()
        .insert("data", Tag::LongArray(pack(&biome_indices, 1, Packing::Aligned).unwrap()));
    let surface = pack(&vec![16u16; 256], 9, Packing::Aligned).unwrap();
    NamedTag::new(Tag::Compound(compound(vec![
        ("DataVersion", Tag::Int(4671)),
        ("xPos", Tag::Int(3)),
        ("zPos", Tag::Int(-2)),
        ("yPos", Tag::Int(-4)),
        ("Status", string("minecraft:full")),
        ("sections", list(vec![Tag::Compound(low), Tag::Compound(air)])),
        ("Heightmaps", Tag::Compound(compound(vec![("WORLD_SURFACE", Tag::LongArray(surface))]))),
        (
            "block_entities",
            list(vec![Tag::Compound(compound(vec![
                ("id", string("minecraft:chest")),
                ("x", Tag::Int(48)),
                ("y", Tag::Int(-60)),
                ("z", Tag::Int(-32)),
            ]))]),
        ),
        ("modded_field", string("kept")),
    ])))
}

fn bytes(doc: &NamedTag) -> Vec<u8> {
    cubit_nbt::to_vec(doc, Flavor::Java).unwrap()
}

#[test]
fn flat_chunks_decode_blocks_biomes_and_height_maps() {
    let chunk = Chunk::from_nbt(flat_chunk()).unwrap();
    assert_eq!(
        (chunk.layout(), chunk.position(), chunk.status()),
        (Layout::Flat, (3, -2), Some("minecraft:full"))
    );
    assert_eq!(chunk.block(0, -64, 0).unwrap().name, "minecraft:bedrock");
    assert_eq!(chunk.block(15, -63, 15).unwrap().name, "minecraft:stone");
    assert_eq!(chunk.block(5, -40, 5).unwrap().name, "minecraft:air");
    assert!(chunk.block(5, 100, 5).is_none(), "no section there");
    assert!(chunk.block(16, -64, 0).is_none());
    assert_eq!(chunk.biome(0, -48, 0), Some("minecraft:plains"));
    assert_eq!(chunk.biome(0, -40, 0), Some("minecraft:river"));
    assert_eq!(chunk.heightmap("WORLD_SURFACE").unwrap().values()[0], 16);
    let chest: Vec<_> = chunk.block_entities().collect();
    assert_eq!((chest[0].id(), chest[0].position()), (Some("minecraft:chest"), Some([48, -60, -32])));
}

#[test]
fn unchanged_chunks_encode_to_the_same_bytes() {
    let doc = flat_chunk();
    let chunk = Chunk::from_nbt(doc.clone()).unwrap();
    for encode in [Encode::Changed, Encode::All] {
        assert_eq!(bytes(&chunk.to_nbt(encode).unwrap()), bytes(&doc), "{encode:?}");
    }
}

#[test]
fn edits_are_written_and_read_back() {
    let mut chunk = Chunk::from_nbt(flat_chunk()).unwrap();
    let stairs = BlockState {
        name: "minecraft:oak_stairs".into(),
        properties: vec![("facing".into(), "east".into()), ("half".into(), "top".into())],
    };
    // The single-entry air section gains a block, so it now needs data.
    let air = chunk.section_mut(-3).unwrap().blocks.as_mut().unwrap();
    air.set(0, stairs.clone());
    let doc = chunk.to_nbt(Encode::Changed).unwrap();

    let reread = Chunk::from_nbt(doc.clone()).unwrap();
    assert_eq!(reread.block(0, -48, 0), Some(&stairs));
    assert_eq!(reread.block(1, -48, 0).unwrap().name, "minecraft:air");
    let root = doc.tag.as_compound().unwrap();
    assert_eq!(root.get_str("modded_field"), Some("kept"));
    let section = &root.get_list("sections").unwrap().items()[1];
    let states = section.as_compound().unwrap().get_compound("block_states").unwrap();
    assert!(matches!(states.get("data"), Some(Tag::LongArray(d)) if d.len() == 256), "4 bits per block");
    // A new entry is written in the game's order.
    let palette = states.get_list("palette").unwrap();
    let keys: Vec<_> = palette.items()[1].as_compound().unwrap().iter().map(|(k, _)| k.to_string()).collect();
    assert_eq!(keys, ["Properties", "Name"]);
}

/// Paper writes a section of one biome with a long of zeros beside it; the
/// game ignores it. Read as one biome, written back as it was until changed.
#[test]
fn data_beside_a_single_entry_is_ignored_and_kept() {
    let mut doc = flat_chunk();
    let sections = doc.tag.as_compound_mut().unwrap().get_mut("sections").unwrap();
    let Tag::List(list) = sections else { panic!() };
    let mut items = list.items().to_vec();
    let low = items[0].as_compound_mut().unwrap();
    low.get_mut("biomes").and_then(Tag::as_compound_mut).unwrap().insert("data", Tag::LongArray(vec![0]));
    *sections = Tag::List(List::from_items(items).unwrap());
    let mut chunk = Chunk::from_nbt(doc.clone()).unwrap();
    assert_eq!(chunk.biome(0, -64, 0), Some("minecraft:plains"));
    for encode in [Encode::Changed, Encode::All] {
        assert_eq!(bytes(&chunk.to_nbt(encode).unwrap()), bytes(&doc), "{encode:?}");
    }
    let biomes = chunk.section_mut(-4).unwrap().biomes.as_mut().unwrap();
    biomes.set(0, "minecraft:plains".to_owned());
    biomes.set(1, "minecraft:river".to_owned());
    biomes.set(1, "minecraft:plains".to_owned());
    biomes.compact();
    let written = chunk.to_nbt(Encode::Changed).unwrap();
    let section = &written.tag.as_compound().unwrap().get_list("sections").unwrap().items()[0];
    let stored = section.as_compound().unwrap().get_compound("biomes").unwrap();
    assert!(stored.get("data").is_none(), "changed, it is written as the game writes it");
}

#[test]
fn a_section_back_to_one_block_drops_its_data() {
    let mut chunk = Chunk::from_nbt(flat_chunk()).unwrap();
    let low = chunk.section_mut(-4).unwrap().blocks.as_mut().unwrap();
    for i in 0..4096 {
        low.set(i, BlockState::new("minecraft:stone"));
    }
    low.compact();
    let doc = chunk.to_nbt(Encode::Changed).unwrap();
    let section = &doc.tag.as_compound().unwrap().get_list("sections").unwrap().items()[0];
    let states = section.as_compound().unwrap().get_compound("block_states").unwrap();
    assert!(states.get("data").is_none());
    assert_eq!(states.get_list("palette").unwrap().len(), 1);
}

#[test]
fn palettes_grow_to_more_bits() {
    let mut chunk = Chunk::from_nbt(flat_chunk()).unwrap();
    let low = chunk.section_mut(-4).unwrap().blocks.as_mut().unwrap();
    for i in 0..20 {
        low.set(i, BlockState::new(format!("cubit:block_{i}")));
    }
    let doc = chunk.to_nbt(Encode::Changed).unwrap();
    let reread = Chunk::from_nbt(doc).unwrap();
    for i in 0..20 {
        assert_eq!(reread.block(i % 16, -64, i / 16).unwrap().name, format!("cubit:block_{i}"));
    }
    let blocks = reread.section(-4).unwrap().blocks.as_ref().unwrap();
    assert!(blocks.palette().len() > 16, "5 bits per block");
}

#[test]
fn stored_palette_entries_keep_their_key_order() {
    // Some tools write Name before Properties; an unchanged entry must stay that way.
    let mut doc = flat_chunk();
    let root = doc.tag.as_compound_mut().unwrap();
    let Some(Tag::List(sections)) = root.get_mut("sections") else { panic!() };
    let mut low = sections.get_mut(0).unwrap();
    let states =
        low.as_compound_mut().unwrap().get_mut("block_states").and_then(Tag::as_compound_mut).unwrap();
    states.insert(
        "palette",
        list(vec![
            entry("minecraft:stone", &[], true),
            entry("minecraft:furnace", &[("lit", "false")], true),
        ]),
    );
    let chunk = Chunk::from_nbt(doc.clone()).unwrap();
    assert_eq!(bytes(&chunk.to_nbt(Encode::All).unwrap()), bytes(&doc));
}

/// A 1.15 chunk: Level compound, 5 bits per block spanning longs, 9-bit height maps.
fn level_chunk(data_version: i32) -> NamedTag {
    let palette: Vec<Tag> = (0..17).map(|i| entry(&format!("minecraft:b{i}"), &[], false)).collect();
    let indices: Vec<u16> = (0..4096).map(|i| u16::try_from(i % 17).unwrap()).collect();
    let packing = Packing::for_data_version(data_version);
    let section = compound(vec![
        ("Y", Tag::Byte(2)),
        ("Palette", list(palette)),
        ("BlockStates", Tag::LongArray(pack(&indices, 5, packing).unwrap())),
    ]);
    let level = compound(vec![
        ("xPos", Tag::Int(-1)),
        ("zPos", Tag::Int(7)),
        ("Status", string("full")),
        ("Biomes", Tag::IntArray(vec![1; 1024])),
        ("Sections", list(vec![Tag::Compound(section)])),
        (
            "Heightmaps",
            Tag::Compound(compound(vec![(
                "WORLD_SURFACE",
                Tag::LongArray(pack(&[48; 256], 9, packing).unwrap()),
            )])),
        ),
    ]);
    NamedTag::new(Tag::Compound(compound(vec![
        ("Level", Tag::Compound(level)),
        ("DataVersion", Tag::Int(data_version)),
    ])))
}

#[test]
fn level_chunks_decode_in_both_packings() {
    for data_version in [2230, 2586] {
        let doc = level_chunk(data_version);
        let chunk = Chunk::from_nbt(doc.clone()).unwrap();
        assert_eq!(chunk.layout(), Layout::Level);
        assert_eq!(chunk.position(), (-1, 7));
        // Index 37 is y = 32, z = 2, x = 5 in section 2.
        assert_eq!(chunk.block(5, 32, 2).unwrap().name, format!("minecraft:b{}", 37 % 17));
        assert_eq!(chunk.legacy_biomes().map(<[i32]>::len), Some(1024));
        assert_eq!(chunk.heightmap("WORLD_SURFACE").unwrap().values()[255], 48);
        assert_eq!(bytes(&chunk.to_nbt(Encode::All).unwrap()), bytes(&doc), "data version {data_version}");
    }
}

#[test]
fn old_and_damaged_chunks_are_reported() {
    let mut old = level_chunk(2230);
    old.tag.as_compound_mut().unwrap().insert("DataVersion", Tag::Int(1343));
    assert!(matches!(Chunk::from_nbt(old), Err(ChunkError::Unsupported { .. })));

    let mut short = level_chunk(2230);
    let level = short.tag.as_compound_mut().unwrap().get_mut("Level").and_then(Tag::as_compound_mut).unwrap();
    let Some(Tag::List(sections)) = level.get_mut("Sections") else { panic!() };
    sections
        .get_mut(0)
        .unwrap()
        .as_compound_mut()
        .unwrap()
        .insert("BlockStates", Tag::LongArray(vec![0; 10]));
    let error = Chunk::from_nbt(short).unwrap_err();
    assert!(matches!(error, ChunkError::Malformed { .. }));
    assert!(error.to_string().starts_with("section 2:"), "{error}");
}

#[test]
fn entity_chunks_list_their_entities() {
    let villager = compound(vec![
        ("id", string("minecraft:villager")),
        ("Pos", list(vec![Tag::Double(1.5), Tag::Double(64.0), Tag::Double(-3.5)])),
        ("UUID", Tag::IntArray(vec![1, 2, 3, 4])),
    ]);
    let doc = NamedTag::new(Tag::Compound(compound(vec![
        ("DataVersion", Tag::Int(4671)),
        ("Position", Tag::IntArray(vec![0, -1])),
        ("Entities", list(vec![Tag::Compound(villager)])),
    ])));
    let chunk = EntityChunk::from_nbt(doc).unwrap();
    assert_eq!(chunk.position(), (0, -1));
    let e: Vec<_> = chunk.entities().collect();
    assert_eq!(
        (e[0].id(), e[0].position(), e[0].uuid()),
        (Some("minecraft:villager"), Some([1.5, 64.0, -3.5]), Some([1, 2, 3, 4]))
    );
}

/// The flat chunk as 26.3 saves it: default states by their id alone.
fn chunk_26_3() -> NamedTag {
    let mut doc = flat_chunk();
    let root = doc.tag.as_compound_mut().unwrap();
    root.insert("DataVersion", Tag::Int(5023));
    let Some(Tag::List(sections)) = root.get_mut("sections") else { panic!() };
    for (i, ids) in
        [vec!["minecraft:stone", "minecraft:bedrock"], vec!["minecraft:air"]].into_iter().enumerate()
    {
        let mut section = sections.get_mut(i).unwrap();
        let states = section
            .as_compound_mut()
            .unwrap()
            .get_mut("block_states")
            .and_then(Tag::as_compound_mut)
            .unwrap();
        states.insert("palette", list(ids.into_iter().map(string).collect()));
    }
    doc
}

fn block_palette(doc: &NamedTag, section: usize) -> List {
    let root = doc.tag.as_compound().unwrap();
    let section = &root.get_list("sections").unwrap().items()[section];
    section.as_compound().unwrap().get_compound("block_states").unwrap().get_list("palette").unwrap().clone()
}

#[test]
fn palettes_of_26_3_switch_between_ids_and_wrapped_compounds_as_the_game_does() {
    let doc = chunk_26_3();
    let chunk = Chunk::from_nbt(doc.clone()).unwrap();
    assert_eq!(chunk.block(0, -64, 0).unwrap().name, "minecraft:bedrock");
    for encode in [Encode::Changed, Encode::All] {
        assert_eq!(bytes(&chunk.to_nbt(encode).unwrap()), bytes(&doc), "{encode:?}");
    }

    // A state that is not the default joins: the list becomes compounds and wraps the ids.
    let mut chunk = chunk;
    let stairs = BlockState {
        name: "minecraft:oak_stairs".into(),
        properties: vec![("facing".into(), "east".into()), ("half".into(), "top".into())],
    };
    chunk.section_mut(-3).unwrap().blocks.as_mut().unwrap().set(0, stairs.clone());
    let edited = chunk.to_nbt(Encode::Changed).unwrap();
    let palette = block_palette(&edited, 1);
    let props = compound(vec![("facing", string("east")), ("half", string("top"))]);
    assert_eq!(
        palette.items(),
        [
            Tag::Compound(compound(vec![("", string("minecraft:air"))])),
            Tag::Compound(compound(vec![
                ("id", string("minecraft:oak_stairs")),
                ("properties", Tag::Compound(props))
            ])),
        ]
    );
    // That mixed list is read back, and written back unchanged.
    let reread = Chunk::from_nbt(edited.clone()).unwrap();
    assert_eq!(reread.block(0, -48, 0), Some(&stairs));
    assert_eq!(reread.block(1, -48, 0).unwrap().name, "minecraft:air");
    assert_eq!(bytes(&reread.to_nbt(Encode::All).unwrap()), bytes(&edited));

    // Back to default states only: a list of ids again.
    let mut reread = reread;
    let air = reread.section_mut(-3).unwrap().blocks.as_mut().unwrap();
    air.set(0, BlockState::new("minecraft:air"));
    air.compact();
    let palette = block_palette(&reread.to_nbt(Encode::Changed).unwrap(), 1);
    assert_eq!(palette.items(), [string("minecraft:air")]);
}

#[test]
fn chunks_before_26_3_keep_the_old_entry_form_for_new_states() {
    let mut chunk = Chunk::from_nbt(flat_chunk()).unwrap();
    chunk.section_mut(-3).unwrap().blocks.as_mut().unwrap().set(0, BlockState::new("minecraft:glass"));
    let palette = block_palette(&chunk.to_nbt(Encode::Changed).unwrap(), 1);
    assert_eq!(palette.items()[1], Tag::Compound(compound(vec![("Name", string("minecraft:glass"))])));
}

/// The Y of each stored section, in list order.
fn stored_section_ys(doc: &NamedTag, key: &str, level: bool) -> Vec<i8> {
    let root = doc.tag.as_compound().unwrap();
    let parent = if level { root.get_compound("Level").unwrap() } else { root };
    parent
        .get_list(key)
        .unwrap()
        .iter()
        .map(|s| match s.as_compound().unwrap().get("Y") {
            Some(Tag::Byte(y)) => *y,
            other => panic!("{other:?}"),
        })
        .collect()
}

#[test]
fn sections_before_1_18_are_added_where_the_game_leaves_them_out() {
    // Section 2 has blocks; add a light-only section 5, as the game stores air with light.
    let mut doc = level_chunk(2586);
    let level = doc.tag.as_compound_mut().unwrap().get_mut("Level").and_then(Tag::as_compound_mut).unwrap();
    let Some(Tag::List(sections)) = level.get_mut("Sections") else { panic!() };
    sections
        .push(Tag::Compound(compound(vec![
            ("Y", Tag::Byte(5)),
            ("SkyLight", Tag::ByteArray(vec![15; 2048])),
        ])))
        .unwrap();
    let mut chunk = Chunk::from_nbt(doc).unwrap();

    let glass = BlockState::new("minecraft:glass");
    for y in [200, 80, 0] {
        chunk.blocks_mut(y).unwrap().set(((y.rem_euclid(16) as usize) * 16 + 4) * 16 + 3, glass.clone());
    }
    let written = chunk.to_nbt(Encode::Changed).unwrap();
    // New sections 0 and 12 sit in height order; section 5 kept its light and gained blocks.
    assert_eq!(stored_section_ys(&written, "Sections", true), [0, 2, 5, 12]);
    let reread = Chunk::from_nbt(written.clone()).unwrap();
    for y in [200, 80, 0] {
        assert_eq!(reread.block(3, y, 4), Some(&glass), "y {y}");
        assert_eq!(reread.block(4, y, 4).unwrap().name, "minecraft:air", "y {y}");
    }
    assert_eq!(
        reread.block(5, 32, 2).unwrap().name,
        format!("minecraft:b{}", 37 % 17),
        "section 2 unchanged"
    );
    let level = written.tag.as_compound().unwrap().get_compound("Level").unwrap();
    let five = level.get_list("Sections").unwrap().items()[2].as_compound().unwrap().clone();
    assert!(
        five.contains_key("SkyLight") && five.contains_key("Palette") && five.contains_key("BlockStates")
    );
    assert_eq!(bytes(&reread.to_nbt(Encode::All).unwrap()), bytes(&written), "a stable round trip");

    // Outside the vanilla height, and the chunk's own, nothing is added.
    for y in [-1, 256, 1000] {
        assert_eq!(chunk.blocks_mut(y).err(), Some(ChunkError::OutsideBuildHeight { y }), "y {y}");
    }
}

#[test]
fn sections_since_1_18_are_never_added() {
    let mut chunk = Chunk::from_nbt(flat_chunk()).unwrap();
    // The fixture stores sections -4 and -3 only; -2 would be inside a real world, but the
    // game always stores it, so a chunk without it is not one Cubit adds sections to.
    assert!(chunk.blocks_mut(-64).is_ok());
    assert_eq!(chunk.blocks_mut(-17).err(), Some(ChunkError::OutsideBuildHeight { y: -17 }));
    assert_eq!(chunk.blocks_mut(-65).err(), Some(ChunkError::OutsideBuildHeight { y: -65 }));
}

/// World Downloader leaves out empty sections and `yPos`; the game fills
/// them in as it loads the chunk.
#[test]
fn sections_another_program_left_out_are_added() {
    let mut doc = flat_chunk();
    let Tag::Compound(root) = &mut doc.tag else { panic!() };
    root.remove("yPos");
    let mut chunk = Chunk::from_nbt(doc).unwrap();
    assert_eq!(chunk.section_range(), Some((-4, 19)));
    let glass = BlockState::new("minecraft:glass");
    chunk.blocks_mut(100).unwrap().set(0, glass.clone());
    assert_eq!(chunk.blocks_mut(320).err(), Some(ChunkError::OutsideBuildHeight { y: 320 }));
    let reread = Chunk::from_nbt(chunk.to_nbt(Encode::Changed).unwrap()).unwrap();
    assert_eq!(reread.block(0, 96, 0), Some(&glass));
    assert_eq!(reread.block(1, 96, 0).unwrap().name, "minecraft:air");
}

#[test]
fn dropped_height_maps_are_left_out_for_the_game_to_compute() {
    let mut chunk = Chunk::from_nbt(flat_chunk()).unwrap();
    chunk.drop_heightmaps();
    assert!(chunk.heightmaps().is_empty());
    let written = chunk.to_nbt(Encode::Changed).unwrap();
    let maps = written.tag.as_compound().unwrap().get_compound("Heightmaps").unwrap();
    assert!(maps.is_empty(), "the compound stays, empty");
    assert!(Chunk::from_nbt(written).unwrap().heightmaps().is_empty());
}

/// The section with the given Y as stored, from a Level-layout document.
fn stored_section(doc: &NamedTag, y: i8) -> Compound {
    let level = doc.tag.as_compound().unwrap().get_compound("Level").unwrap();
    level
        .get_list("Sections")
        .unwrap()
        .iter()
        .map(|s| s.as_compound().unwrap().clone())
        .find(|s| s.get("Y") == Some(&Tag::Byte(y)))
        .unwrap()
}

fn nibble(light: &[i8], x: usize, y: usize, z: usize) -> u8 {
    let i = (y * 16 + z) * 16 + x;
    (light[i / 2].cast_unsigned() >> ((i % 2) * 4)) & 0x0f
}

#[test]
fn new_sections_of_1_13_get_the_light_arrays_the_game_requires() {
    // 1.13: no isLightOn; section 2 keeps sky light, 15 in column 0 and 10 in column 1 at its bottom.
    let mut doc = level_chunk(1631);
    let level = doc.tag.as_compound_mut().unwrap().get_mut("Level").and_then(Tag::as_compound_mut).unwrap();
    let Some(Tag::List(sections)) = level.get_mut("Sections") else { panic!() };
    let mut sky = vec![0i8; 2048];
    sky[0] = 0xAF_u8.cast_signed(); // index 0: 15, index 1: 10
    let mut section = sections.get_mut(0).unwrap();
    let c = section.as_compound_mut().unwrap();
    c.insert("SkyLight", Tag::ByteArray(sky));
    c.insert("BlockLight", Tag::ByteArray(vec![0; 2048]));
    let mut chunk = Chunk::from_nbt(doc).unwrap();
    chunk.blocks_mut(0).unwrap(); // section 0, below section 2
    chunk.blocks_mut(100).unwrap(); // section 6, open sky
    let written = chunk.to_nbt(Encode::Changed).unwrap();

    let array = |c: &Compound, key: &str| match c.get(key) {
        Some(Tag::ByteArray(a)) => a.clone(),
        other => panic!("{key}: {other:?}"),
    };
    let low = stored_section(&written, 0);
    assert!(array(&low, "BlockLight").iter().all(|&b| b == 0) && array(&low, "BlockLight").len() == 2048);
    let low_sky = array(&low, "SkyLight");
    assert_eq!(low_sky.len(), 2048);
    // Column 0 carries 15 all the way down; column 1 loses one level per block from 10.
    assert!((0..16).all(|y| nibble(&low_sky, 0, y, 0) == 15));
    assert_eq!(
        (0..16).rev().map(|y| nibble(&low_sky, 1, y, 0)).collect::<Vec<_>>(),
        [9, 8, 7, 6, 5, 4, 3, 2, 1, 0, 0, 0, 0, 0, 0, 0]
    );
    assert_eq!(nibble(&low_sky, 5, 3, 7), 0, "dark below a dark column");
    let high = array(&stored_section(&written, 6), "SkyLight");
    assert!(high.iter().all(|&b| b.cast_unsigned() == 0xff), "open sky above everything");
}

#[test]
fn new_sections_of_relit_chunks_leave_light_to_the_game() {
    let mut doc = level_chunk(2586);
    let level = doc.tag.as_compound_mut().unwrap().get_mut("Level").and_then(Tag::as_compound_mut).unwrap();
    level.insert("isLightOn", Tag::Byte(1));
    let mut chunk = Chunk::from_nbt(doc).unwrap();
    chunk.blocks_mut(100).unwrap();
    chunk.request_relight();
    let written = chunk.to_nbt(Encode::Changed).unwrap();
    let section = stored_section(&written, 6);
    assert!(!section.contains_key("BlockLight") && !section.contains_key("SkyLight"));
    let level = written.tag.as_compound().unwrap().get_compound("Level").unwrap();
    assert_eq!(level.get("isLightOn"), Some(&Tag::Byte(0)));
}

fn chest_at(x: i32, y: i32, z: i32) -> Compound {
    compound(vec![
        ("id", string("minecraft:chest")),
        ("x", Tag::Int(x)),
        ("y", Tag::Int(y)),
        ("z", Tag::Int(z)),
    ])
}

#[test]
fn block_entities_are_removed_and_put_by_position() {
    // The flat fixture holds a chest at 48 -60 -32.
    let mut chunk = Chunk::from_nbt(flat_chunk()).unwrap();
    assert!(chunk.block_entity_at([48, -60, -32]).is_some());
    assert!(!chunk.remove_block_entity([48, -60, -31]).unwrap(), "nothing there");
    assert!(chunk.remove_block_entity([48, -60, -32]).unwrap());
    assert!(chunk.block_entity_at([48, -60, -32]).is_none());

    chunk.put_block_entity(chest_at(50, -60, -30)).unwrap();
    let mut replacement = chest_at(50, -60, -30);
    replacement.insert("CustomName", string("\"Loot\""));
    chunk.put_block_entity(replacement).unwrap();
    let at: Vec<_> = chunk.block_entities().filter(|b| b.position() == Some([50, -60, -30])).collect();
    assert_eq!(at.len(), 1, "one block entity per position");
    assert!(at[0].nbt().contains_key("CustomName"));

    // Outside the chunk, or without an id, nothing is added.
    assert!(chunk.put_block_entity(chest_at(64, -60, -30)).is_err());
    let mut nameless = chest_at(50, -59, -30);
    nameless.remove("id");
    assert!(chunk.put_block_entity(nameless).is_err());

    let reread = Chunk::from_nbt(chunk.to_nbt(Encode::Changed).unwrap()).unwrap();
    assert_eq!(reread.block_entities().count(), 1);
}

#[test]
fn chunks_without_a_block_entity_list_get_one() {
    let mut chunk = Chunk::from_nbt(level_chunk(2586)).unwrap();
    chunk.put_block_entity(chest_at(-16, 70, 112)).unwrap();
    let written = chunk.to_nbt(Encode::Changed).unwrap();
    let level = written.tag.as_compound().unwrap().get_compound("Level").unwrap();
    assert_eq!(level.get_list("TileEntities").map(List::len), Some(1));
    assert_eq!(Chunk::from_nbt(written).unwrap().block_entities().count(), 1);
}

#[test]
fn biomes_are_set_in_each_storage_and_written_back() {
    use cubit_chunk::{BiomeStorage, StoredBiome};
    // Since 1.18: names in the section's cells.
    let mut chunk = Chunk::from_nbt(flat_chunk()).unwrap();
    assert_eq!(chunk.biome_storage(), Some(BiomeStorage::Sections));
    assert!(chunk.set_biome(5, -40, 9, StoredBiome::Name("minecraft:desert")));
    assert!(
        !chunk.set_biome(4, -40, 8, StoredBiome::Name("minecraft:desert")),
        "the same 4 x 4 x 4 cell, already desert"
    );
    assert!(!chunk.set_biome(5, -40, 9, StoredBiome::Id(2)), "a number does not go into a 1.18 chunk");
    assert!(!chunk.set_biome(5, 200, 9, StoredBiome::Name("minecraft:desert")), "no section there");
    let back = Chunk::from_nbt(chunk.to_nbt(Encode::Changed).unwrap()).unwrap();
    assert_eq!(back.biome(7, -37, 11), Some("minecraft:desert"));
    assert_eq!(back.biome(8, -40, 9), Some("minecraft:river"), "the next cell is as it was");
    assert_eq!(back.biome(0, -48, 0), Some("minecraft:plains"));
    assert_eq!(back.stored_biome(5, -40, 9), Some(StoredBiome::Name("minecraft:desert")));

    // Since 26.4: a name for each block, and `status` for `Status`.
    let mut doc = flat_chunk();
    let root = doc.tag.as_compound_mut().unwrap();
    root.insert("DataVersion", Tag::Int(5141));
    root.remove("Status");
    root.insert("status", string("minecraft:full"));
    let Some(Tag::List(sections)) = root.get_mut("sections") else { panic!() };
    let mut section = sections.get_mut(1).unwrap();
    let mut by_block = vec![0u16; 4096];
    by_block[(3 * 16 + 9) * 16 + 5] = 1;
    section
        .as_compound_mut()
        .unwrap()
        .get_mut("biomes")
        .and_then(Tag::as_compound_mut)
        .unwrap()
        .insert("data", Tag::LongArray(pack(&by_block, 1, Packing::Aligned).unwrap()));
    let mut blocks = Chunk::from_nbt(doc.clone()).unwrap();
    assert_eq!((blocks.biome_storage(), blocks.is_finished()), (Some(BiomeStorage::Blocks), true));
    assert_eq!(bytes(&blocks.to_nbt(Encode::All).unwrap()), bytes(&doc));
    assert_eq!(blocks.stored_biome(5, -45, 9), Some(StoredBiome::Name("minecraft:river")));
    assert_eq!(blocks.biome(4, -45, 9), Some("minecraft:plains"));
    // A section of one biome has no data to tell its form by; its version does.
    assert!(blocks.set_biome(5, -62, 9, StoredBiome::Name("minecraft:desert")));
    let back = Chunk::from_nbt(blocks.to_nbt(Encode::Changed).unwrap()).unwrap();
    assert_eq!(back.biome(5, -62, 9), Some("minecraft:desert"));
    for (x, y, z) in [(4, -62, 9), (6, -62, 9), (5, -63, 9), (5, -61, 9), (5, -62, 8), (5, -62, 10)] {
        assert_eq!(back.biome(x, y, z), Some("minecraft:plains"), "{x} {y} {z}");
    }
    // A snapshot of 26.4, whose number says nothing of it, is told by its data.
    doc.tag.as_compound_mut().unwrap().insert("DataVersion", Tag::Int(5100));
    assert_eq!(Chunk::from_nbt(doc).unwrap().biome_storage(), Some(BiomeStorage::Blocks));

    // 1.15 to 1.17: numbers in cells from height 0.
    let mut cells = Chunk::from_nbt(level_chunk(2230)).unwrap();
    assert_eq!(cells.biome_storage(), Some(BiomeStorage::Cells));
    assert!(cells.set_biome(6, 33, 13, StoredBiome::Id(14)));
    assert!(!cells.set_biome(6, -1, 13, StoredBiome::Id(14)), "below height 0 there are no cells");
    let back = Chunk::from_nbt(cells.to_nbt(Encode::Changed).unwrap()).unwrap();
    // Cell x 1, z 3, y 8: 8 * 16 + 3 * 4 + 1.
    assert_eq!(back.legacy_biomes().unwrap()[8 * 16 + 3 * 4 + 1], 14);
    assert_eq!(back.legacy_biomes().unwrap().iter().filter(|&&b| b == 14).count(), 1);
    assert_eq!(back.stored_biome(7, 35, 12), Some(StoredBiome::Id(14)));

    // 1.13 and 1.14: a number per column.
    let mut doc = level_chunk(1631);
    doc.tag
        .as_compound_mut()
        .unwrap()
        .get_mut("Level")
        .and_then(Tag::as_compound_mut)
        .unwrap()
        .insert("Biomes", Tag::IntArray(vec![1; 256]));
    let mut columns = Chunk::from_nbt(doc).unwrap();
    assert_eq!(columns.biome_storage(), Some(BiomeStorage::Columns));
    assert!(columns.set_biome(3, 70, 10, StoredBiome::Id(2)));
    let back = Chunk::from_nbt(columns.to_nbt(Encode::Changed).unwrap()).unwrap();
    assert_eq!(back.legacy_biomes().unwrap()[10 * 16 + 3], 2);
    assert_eq!(back.stored_biome(3, -20, 10), Some(StoredBiome::Id(2)), "a column at every height");
}
