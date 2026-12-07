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
