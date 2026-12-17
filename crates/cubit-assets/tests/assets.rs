use cubit_assets::{Archive, Assets, BlockKind, Dir, Layer, WorldgenIds};
use cubit_chunk::BlockState;

/// A zip of stored entries, enough for the archive reader.
fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in files {
        let mut crc = flate2::Crc::new();
        crc.update(data);
        let offset = u32::try_from(out.len()).unwrap();
        let len = u32::try_from(data.len()).unwrap();
        let name_len = u16::try_from(name.len()).unwrap();
        let header = |sig: u32| {
            let mut h = sig.to_le_bytes().to_vec();
            if sig == 0x0201_4b50 {
                h.extend_from_slice(&20u16.to_le_bytes());
            }
            h.extend_from_slice(&20u16.to_le_bytes()); // version needed
            h.extend_from_slice(&0u16.to_le_bytes()); // flags
            h.extend_from_slice(&0u16.to_le_bytes()); // stored
            h.extend_from_slice(&[0; 4]); // time and date
            h.extend_from_slice(&crc.sum().to_le_bytes());
            h.extend_from_slice(&len.to_le_bytes());
            h.extend_from_slice(&len.to_le_bytes());
            h.extend_from_slice(&name_len.to_le_bytes());
            h.extend_from_slice(&0u16.to_le_bytes()); // extra
            h
        };
        out.extend(header(0x0403_4b50));
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);
        let mut c = header(0x0201_4b50);
        c.extend_from_slice(&[0; 6]); // comment length, disk, internal attributes
        c.extend_from_slice(&[0; 4]);
        c.extend_from_slice(&offset.to_le_bytes());
        c.extend_from_slice(name.as_bytes());
        central.extend(c);
    }
    let cd_offset = u32::try_from(out.len()).unwrap();
    let count = u16::try_from(files.len()).unwrap();
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&u32::try_from(central.len()).unwrap().to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

/// A 2x2 RGBA PNG, stored without compression in its zlib stream.
fn png(alpha: u8) -> Vec<u8> {
    // Two rows, each a filter byte (none) and two pixels.
    let row = [0, 10, 20, 30, alpha, 10, 20, 30, alpha];
    let raw = [row, row].concat();
    let mut z = vec![0x78, 0x01, 0x01];
    let len = u16::try_from(raw.len()).unwrap();
    z.extend_from_slice(&len.to_le_bytes());
    z.extend_from_slice(&(!len).to_le_bytes());
    z.extend_from_slice(&raw);
    let adler = {
        let (mut a, mut b) = (1u32, 0u32);
        for &x in &raw {
            a = (a + u32::from(x)) % 65521;
            b = (b + a) % 65521;
        }
        (b << 16) | a
    };
    z.extend_from_slice(&adler.to_be_bytes());
    let chunk = |kind: &[u8], body: &[u8]| {
        let mut c = u32::try_from(body.len()).unwrap().to_be_bytes().to_vec();
        c.extend_from_slice(kind);
        c.extend_from_slice(body);
        let mut crc = flate2::Crc::new();
        crc.update(kind);
        crc.update(body);
        c.extend_from_slice(&crc.sum().to_be_bytes());
        c
    };
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    out.extend(chunk(b"IHDR", &[0, 0, 0, 2, 0, 0, 0, 2, 8, 6, 0, 0, 0]));
    out.extend(chunk(b"IDAT", &z));
    out.extend(chunk(b"IEND", &[]));
    out
}

fn assets() -> Assets {
    let opaque = png(255);
    let clear = png(128);
    let files: Vec<(&str, &[u8])> = vec![
        (
            "assets/minecraft/blockstates/test_stairs.json",
            br#"{"variants":{"facing=north":{"model":"block/test_cube"},"facing=east":{"model":"block/test_cube","y":90}}}"#,
        ),
        (
            "assets/minecraft/blockstates/test_fence.json",
            br#"{"multipart":[{"apply":{"model":"block/test_post"}},{"when":{"OR":[{"north":"true"},{"east":"true|side"}]},"apply":{"model":"block/test_post","y":90}}]}"#,
        ),
        ("assets/minecraft/blockstates/test_glass.json", br#"{"variants":{"":{"model":"block/test_glass"}}}"#),
        ("assets/minecraft/blockstates/test_broken.json", br#"{"variants":{"":{"model":"block/test_broken"}}}"#),
        (
            "assets/minecraft/models/block/test_parent.json",
            br##"{"elements":[{"from":[0,0,0],"to":[16,16,16],"shade_direction_override":"up","faces":{"north":{"texture":"#side","cullface":"north"},"up":{"texture":"side","cullface":"up"}}}]}"##,
        ),
        ("assets/minecraft/models/block/test_cube.json", br#"{"parent":"block/test_parent","textures":{"side":"block/opaque"}}"#),
        (
            "assets/minecraft/models/block/test_glass.json",
            br#"{"parent":"block/test_parent","textures":{"side":{"sprite":"block/opaque","force_translucent":true}}}"#,
        ),
        ("assets/minecraft/models/block/test_post.json", br#"{"parent":"block/test_parent","textures":{"side":"block/clear"}}"#),
        ("assets/minecraft/models/block/test_broken.json", br#"{"parent":"block/test_parent"}"#),
        // Shapes as the game's own models write them, for the pick boxes.
        (
            "assets/minecraft/blockstates/test_stair_shape.json",
            br#"{"variants":{"facing=east":{"model":"block/test_stair_shape"},"facing=south":{"model":"block/test_stair_shape","y":90}}}"#,
        ),
        (
            "assets/minecraft/models/block/test_stair_shape.json",
            br##"{"textures":{"all":"block/opaque"},"elements":[{"from":[0,0,0],"to":[16,8,16],"faces":{"up":{"texture":"#all"}}},{"from":[8,8,0],"to":[16,16,16],"faces":{"up":{"texture":"#all"}}}]}"##,
        ),
        ("assets/minecraft/blockstates/test_cross.json", br#"{"variants":{"":{"model":"block/test_cross"}}}"#),
        (
            "assets/minecraft/models/block/test_cross.json",
            br##"{"textures":{"cross":"block/clear"},"elements":[{"from":[0.8,0,8],"to":[15.2,16,8],"rotation":{"origin":[8,8,8],"axis":"y","angle":45,"rescale":true},"faces":{"north":{"texture":"#cross"}}}]}"##,
        ),
        ("assets/minecraft/blockstates/test_rail.json", br#"{"variants":{"":{"model":"block/test_rail"}}}"#),
        (
            "assets/minecraft/models/block/test_rail.json",
            br##"{"textures":{"rail":"block/clear"},"elements":[{"from":[0,1,0],"to":[16,1,16],"faces":{"up":{"texture":"#rail"}}},{"from":[0,0,0],"to":[16,16,16]}]}"##,
        ),
        ("assets/minecraft/textures/block/opaque.png", &opaque),
        ("assets/minecraft/textures/block/clear.png", &clear),
    ];
    Assets::with_archives(vec![Archive::from_bytes(zip(&files)).unwrap()])
}

fn state(text: &str) -> BlockState {
    text.parse().unwrap()
}

#[test]
fn variants_rotate_faces_and_their_cull_directions() {
    let assets = assets();
    let north = assets.bake(&state("test_stairs[facing=north]")).unwrap();
    let east = assets.bake(&state("test_stairs[facing=east]")).unwrap();
    assert_eq!((north.kind, north.layer), (BlockKind::Model, Layer::Solid));
    assert!(north.problems.is_empty(), "{:?}", north.problems);
    let face =
        |b: &cubit_assets::BakedBlock, d| b.parts[0][0].quads.iter().find(|q| q.dir == Some(d)).cloned();
    assert!(face(&north, Dir::North).is_some());
    let turned = face(&east, Dir::East).expect("y=90 turns the north face east");
    assert_eq!(turned.cullface, Some(Dir::East));
    // The 26.1 shade override is kept: the element shades as if facing up.
    assert_eq!(turned.shade_dir, Some(Dir::Up));
    assert!(north.occludes[Dir::North.index()] && north.occludes[Dir::Up.index()]);
    assert!(!north.occludes[Dir::South.index()]);
}

#[test]
fn multipart_conditions_and_layers_follow_the_textures() {
    let assets = assets();
    let post = assets.bake(&state("test_fence[north=false,east=false]")).unwrap();
    let both = assets.bake(&state("test_fence[north=false,east=side]")).unwrap();
    assert_eq!((post.parts.len(), both.parts.len()), (1, 2), "OR with a|b alternatives");
    assert_eq!(post.layer, Layer::Translucent, "half-transparent pixels");
    assert!(!post.occludes.iter().any(|&o| o), "see-through faces hide nothing");

    let glass = assets.bake(&state("test_glass")).unwrap();
    assert_eq!(glass.layer, Layer::Translucent, "26.1 force_translucent on an opaque texture");
}

#[test]
fn problems_are_reported_without_failing() {
    let assets = assets();
    let broken = assets.bake(&state("test_broken")).unwrap();
    assert!(broken.problems.iter().any(|p| p.contains("not defined")), "{:?}", broken.problems);
    assert!(broken.parts[0][0].quads.iter().all(|q| q.texture == 0), "the missing texture is layer 0");
    let unknown = assets.bake(&state("mymod:thing")).unwrap();
    assert!(unknown.problems.iter().any(|p| p.contains("no block state file")));
    assert_eq!(assets.bake(&state("air")).unwrap().kind, BlockKind::Air);
    assert_eq!(assets.bake(&state("water[level=0]")).unwrap().kind, BlockKind::Fluid);
    let textures = assets.texture_array();
    assert_eq!(textures.names[0], "cubit:missing");
    assert_eq!(textures.size, 16, "2x2 textures scale up to the 16 px missing texture");
}

#[test]
fn pick_boxes_follow_the_model_elements_and_their_rotations() {
    let assets = assets();
    let boxes = |text: &str| {
        let baked = assets.bake(&state(text)).unwrap();
        let mut b: Vec<[[f32; 3]; 2]> = baked.parts[0][0]
            .boxes
            .iter()
            .map(|b| b.map(|c| c.map(|v| (v * 16.0 * 100.0).round() / 100.0)))
            .collect();
        b.sort_by(|x, y| x.partial_cmp(y).unwrap());
        b
    };
    // A stair is its two steps, not a cube; turned south, the high step moves south.
    assert_eq!(
        boxes("test_stair_shape[facing=east]"),
        vec![[[0.0, 0.0, 0.0], [16.0, 8.0, 16.0]], [[8.0, 8.0, 0.0], [16.0, 16.0, 16.0]]]
    );
    assert_eq!(
        boxes("test_stair_shape[facing=south]"),
        vec![[[0.0, 0.0, 0.0], [16.0, 8.0, 16.0]], [[0.0, 8.0, 8.0], [16.0, 16.0, 16.0]]]
    );
    // A plane turned 45 degrees and rescaled spans the block's diagonal.
    let cross = boxes("test_cross");
    assert_eq!(cross.len(), 1);
    assert!(
        cross[0][0][0] < 1.0 && cross[0][1][0] > 15.0 && cross[0][0][2] < 1.0 && cross[0][1][2] > 15.0,
        "{cross:?}"
    );
    // A flat element gets a sixteenth of thickness; an element without faces adds no box.
    assert_eq!(boxes("test_rail"), vec![[[0.0, 0.5, 0.0], [16.0, 1.5, 16.0]]]);
}

/// Item icons: a flat item through `item/generated`, whose parent names
/// `builtin/generated` without a namespace; a block item; the 1.21.4 item
/// definition with a select model and a dye tint; and nothing to draw.
#[test]
fn item_icons_come_from_their_models() {
    let flat = br#"{"parent": "minecraft:item/generated", "textures": {"layer0": "minecraft:item/saddle"}}"#;
    let generated = br#"{"parent": "builtin/generated"}"#;
    let block_item =
        br#"{"parent": "minecraft:block/cube_all", "textures": {"all": "minecraft:block/stone"}}"#;
    let cube_all =
        br##"{"elements": [{"from": [0,0,0], "to": [16,16,16], "faces": {"up": {"texture": "#all"}}}]}"##;
    let helmet = br#"{"parent": "minecraft:item/generated", "textures": {"layer0": "minecraft:item/leather_helmet", "layer1": "minecraft:item/leather_helmet_overlay"}}"#;
    // As 1.21.4 writes them: the plain stack is a select's fallback, its first layer dyed by default.
    let helmet_def = br#"{"model": {"type": "minecraft:select", "property": "minecraft:trim_material", "cases": [], "fallback": {"type": "minecraft:model", "model": "minecraft:item/leather_helmet", "tints": [{"type": "minecraft:dye", "default": -6265536}]}}}"#;
    let texture = png(255);
    let assets = Assets::with_archives(vec![
        Archive::from_bytes(zip(&[
            ("assets/minecraft/models/item/saddle.json", flat),
            ("assets/minecraft/models/item/generated.json", generated),
            ("assets/minecraft/models/item/stone.json", block_item),
            ("assets/minecraft/models/block/cube_all.json", cube_all),
            ("assets/minecraft/models/item/leather_helmet.json", helmet),
            ("assets/minecraft/items/leather_helmet.json", helmet_def),
            ("assets/minecraft/textures/item/saddle.png", &texture),
            ("assets/minecraft/textures/item/leather_helmet.png", &texture),
            ("assets/minecraft/textures/item/leather_helmet_overlay.png", &texture),
            ("assets/minecraft/textures/block/stone.png", &texture),
        ]))
        .unwrap(),
    ]);
    let cubit_assets::ItemIcon::Layers(saddle) = assets.item_icon("minecraft:saddle").unwrap() else {
        panic!("the saddle is flat")
    };
    assert_eq!(saddle.len(), 1);
    assert_ne!(saddle[0].0, 0, "the saddle's own texture, not the missing one");
    assert_eq!(assets.item_icon("minecraft:stone").unwrap(), cubit_assets::ItemIcon::Block);
    let cubit_assets::ItemIcon::Layers(helmet) = assets.item_icon("minecraft:leather_helmet").unwrap() else {
        panic!("the helmet is flat")
    };
    assert_eq!(
        helmet.iter().map(|l| l.1).collect::<Vec<_>>(),
        [Some(0x00A0_6540), None],
        "dyed brown, its overlay not"
    );
    assert_eq!(assets.item_icon("minecraft:nothing").unwrap(), cubit_assets::ItemIcon::None);
}

#[test]
fn worldgen_ids_come_from_the_versions_data_pack_in_each_layout() {
    let files: [(&str, &[u8]); 9] = [
        ("data/minecraft/worldgen/configured_feature/oak.json", b"{}"),
        ("data/minecraft/worldgen/feature/pale_oak.json", b"{}"),
        ("data/minecraft/worldgen/configured_feature/ore_iron.json", b"{}"),
        ("data/minecraft/worldgen/structure/village_plains.json", b"{}"),
        ("data/minecraft/worldgen/configured_structure_feature/igloo.json", b"{}"),
        ("data/minecraft/structure/igloo/top.nbt", b""),
        ("data/minecraft/structures/shipwreck/rightsideup_full.nbt", b""),
        ("data/minecraft/worldgen/biome/plains.json", b"{}"),
        ("assets/minecraft/blockstates/stone.json", b"{}"),
    ];
    let assets = Assets::with_archives(vec![Archive::from_bytes(zip(&files)).unwrap()]);
    assert_eq!(
        assets.worldgen_ids(),
        WorldgenIds {
            features: vec!["minecraft:oak".into(), "minecraft:ore_iron".into(), "minecraft:pale_oak".into()],
            structures: vec!["minecraft:igloo".into(), "minecraft:village_plains".into()],
            templates: vec!["minecraft:igloo/top".into(), "minecraft:shipwreck/rightsideup_full".into()],
        }
    );
}
