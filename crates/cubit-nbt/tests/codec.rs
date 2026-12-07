use cubit_nbt::{
    Compound, Error, Flavor, List, MAX_DEPTH, NamedTag, NbtString, Tag, TagKind, from_slice,
    from_slice_prefix, to_vec,
};

fn round_trip(bytes: &[u8], flavor: Flavor) -> NamedTag {
    let doc = from_slice(bytes, flavor).expect("document reads");
    assert_eq!(to_vec(&doc, flavor).expect("document writes"), bytes, "bytes differ after round trip");
    doc
}

/// A compound holding one value of every kind, built by hand.
fn every_kind() -> NamedTag {
    let mut inner = Compound::new();
    inner.insert("nested", Tag::String("yes".into()));
    let mut root = Compound::new();
    root.insert("byte", Tag::Byte(-7));
    root.insert("short", Tag::Short(-300));
    root.insert("int", Tag::Int(123_456_789));
    root.insert("long", Tag::Long(-9_000_000_000));
    root.insert("float", Tag::Float(f32::from_bits(0x7FC0_0001)));
    root.insert("double", Tag::Double(-0.0));
    root.insert("bytes", Tag::ByteArray(vec![-128, 0, 127]));
    root.insert("text", Tag::String("Grüße \0 \u{1F600}".into()));
    root.insert("ints", Tag::List(List::from_items(vec![Tag::Int(1), Tag::Int(2)]).unwrap()));
    root.insert("empty_compounds", Tag::List(List::empty(TagKind::Compound)));
    root.insert("empty_end", Tag::List(List::empty(TagKind::End)));
    root.insert("inner", Tag::Compound(inner));
    root.insert("int_array", Tag::IntArray(vec![i32::MIN, 0, i32::MAX]));
    root.insert("long_array", Tag::LongArray(vec![i64::MIN, 1, i64::MAX]));
    NamedTag { name: "root".into(), tag: Tag::Compound(root) }
}

#[test]
fn hello_world_from_the_specification() {
    let bytes = b"\x0a\x00\x0bhello world\x08\x00\x04name\x00\x09Bananrama\x00";
    let doc = round_trip(bytes, Flavor::Java);
    assert_eq!(doc.name, "hello world");
    assert_eq!(doc.tag.as_compound().unwrap().get_str("name"), Some("Bananrama"));
}

#[test]
fn every_kind_round_trips_in_both_flavors() {
    for flavor in [Flavor::Java, Flavor::Bedrock] {
        let doc = every_kind();
        let bytes = to_vec(&doc, flavor).unwrap();
        let back = round_trip(&bytes, flavor);
        let root = back.tag.as_compound().unwrap();
        assert_eq!(root.get_str("text"), Some("Grüße \0 \u{1F600}"));
        assert_eq!(root.get_list("empty_compounds").unwrap().kind(), TagKind::Compound);
        let Some(Tag::Float(f)) = root.get("float") else { panic!("float missing") };
        assert_eq!(f.to_bits(), 0x7FC0_0001, "NaN payload must survive");
        let Some(Tag::Double(d)) = root.get("double") else { panic!("double missing") };
        assert!(d.is_sign_negative(), "negative zero must survive");
    }
}

#[test]
fn bedrock_numbers_are_little_endian() {
    let mut root = Compound::new();
    root.insert("a", Tag::Int(1));
    let bytes = to_vec(&NamedTag::new(Tag::Compound(root)), Flavor::Bedrock).unwrap();
    assert_eq!(bytes, [10, 0, 0, 3, 1, 0, b'a', 1, 0, 0, 0, 0]);
}

#[test]
fn non_canonical_java_strings_are_kept_as_raw_bytes() {
    // Standard four-byte UTF-8 and a raw zero byte are not what Java writes,
    // but third-party tools produce them. They must come back unchanged.
    for raw in [vec![0xF0, 0x9F, 0x98, 0x80], vec![b'a', 0x00, b'b'], vec![0xFF]] {
        let mut bytes = vec![8, 0, 0];
        bytes.extend_from_slice(&u16::try_from(raw.len()).unwrap().to_be_bytes());
        bytes.extend_from_slice(&raw);
        let doc = round_trip(&bytes, Flavor::Java);
        let Tag::String(s) = &doc.tag else { panic!("string expected") };
        assert!(s.is_raw());
    }
}

#[test]
fn invalid_bedrock_utf8_is_kept_as_raw_bytes() {
    let bytes = [8, 0, 0, 2, 0, 0xC3, 0x28];
    let doc = round_trip(&bytes, Flavor::Bedrock);
    assert!(matches!(&doc.tag, Tag::String(s) if s.is_raw()));
}

#[test]
fn compound_order_and_duplicate_keys_are_preserved() {
    // Keys "b", "a", "b": the game keeps the last "b".
    let bytes = b"\x0a\x00\x00\x01\x00\x01b\x01\x01\x00\x01a\x02\x01\x00\x01b\x03\x00";
    let doc = round_trip(bytes, Flavor::Java);
    let root = doc.tag.as_compound().unwrap();
    assert_eq!(root.len(), 3);
    assert_eq!(root.get_i64("b"), Some(3));
    let keys: Vec<String> = root.iter().map(|(k, _)| k.to_string()).collect();
    assert_eq!(keys, ["b", "a", "b"]);
}

#[test]
fn insert_keeps_position_and_remove_drops_duplicates() {
    let mut c = Compound::new();
    c.insert("x", Tag::Int(1));
    c.insert("y", Tag::Int(2));
    assert_eq!(c.insert("x", Tag::Int(3)), Some(Tag::Int(1)));
    let keys: Vec<String> = c.iter().map(|(k, _)| k.to_string()).collect();
    assert_eq!(keys, ["x", "y"]);
    assert_eq!(c.remove("x"), Some(Tag::Int(3)));
    assert!(!c.contains_key("x"));
}

#[test]
fn list_rejects_mixed_kinds() {
    assert_eq!(
        List::from_items(vec![Tag::Int(1), Tag::Byte(1)]),
        Err(Error::ListKindMismatch { expected: TagKind::Int, found: TagKind::Byte })
    );
    let mut list = List::empty(TagKind::End);
    list.push(Tag::Short(1)).unwrap();
    assert_eq!(list.kind(), TagKind::Short);
    assert!(list.push(Tag::Int(1)).is_err());
    let mut item = list.get_mut(0).unwrap();
    assert!(item.set(Tag::Long(1)).is_err());
    assert_eq!(item.set(Tag::Short(5)), Ok(Tag::Short(1)));
}

#[test]
fn list_insert_keeps_one_kind() {
    let mut list = List::empty(TagKind::End);
    list.insert(0, Tag::Int(3)).unwrap();
    list.insert(0, Tag::Int(1)).unwrap();
    list.insert(1, Tag::Int(2)).unwrap();
    assert_eq!(list.items(), [Tag::Int(1), Tag::Int(2), Tag::Int(3)]);
    assert_eq!(
        list.insert(0, Tag::Byte(0)),
        Err(Error::ListKindMismatch { expected: TagKind::Int, found: TagKind::Byte })
    );
    assert_eq!(list.len(), 3);
}

#[test]
fn malformed_input_is_rejected_without_panicking() {
    type Case<'a> = (&'a [u8], fn(&Error) -> bool);
    let cases: &[Case] = &[
        (b"", |e| matches!(e, Error::UnexpectedEof { .. })),
        (b"\x0a\x00\x00", |e| matches!(e, Error::UnexpectedEof { .. })),
        (b"\x0d\x00\x00", |e| matches!(e, Error::UnknownTag { id: 13, .. })),
        (b"\x00", |e| *e == Error::RootIsEnd),
        (b"\x07\x00\x00\xff\xff\xff\xff", |e| matches!(e, Error::NegativeLength { length: -1, .. })),
        (b"\x0b\x00\x00\x7f\xff\xff\xff", |e| matches!(e, Error::LengthExceedsInput { .. })),
        (b"\x09\x00\x00\x00\x00\x00\x00\x02", |e| matches!(e, Error::EndListWithItems { length: 2, .. })),
        (b"\x09\x00\x00\x0a\x7f\xff\xff\xff", |e| matches!(e, Error::LengthExceedsInput { .. })),
        (b"\x01\x00\x00\x05\x99", |e| matches!(e, Error::TrailingBytes { remaining: 1, .. })),
    ];
    for (bytes, expected) in cases {
        let err = from_slice(bytes, Flavor::Java).expect_err("input must be rejected");
        assert!(expected(&err), "unexpected error {err:?} for {bytes:02x?}");
    }
}

#[test]
fn prefix_read_reports_bytes_used() {
    let (doc, used) = from_slice_prefix(b"\x01\x00\x00\x05\x99\x99", Flavor::Java).unwrap();
    assert_eq!(doc.tag, Tag::Byte(5));
    assert_eq!(used, 4);
}

/// `levels` nested lists, each holding the next, ending in an empty list.
fn nested_lists(levels: usize) -> Vec<u8> {
    let mut bytes = vec![9, 0, 0];
    for _ in 1..levels {
        bytes.extend_from_slice(&[9, 0, 0, 0, 1]);
    }
    bytes.extend_from_slice(&[0, 0, 0, 0, 0]);
    bytes
}

#[test]
fn nesting_is_limited_to_the_game_maximum() {
    round_trip(&nested_lists(MAX_DEPTH), Flavor::Java);
    let err = from_slice(&nested_lists(MAX_DEPTH + 1), Flavor::Java).unwrap_err();
    assert!(matches!(err, Error::DepthLimit { .. }));
}

#[test]
fn writer_refuses_values_the_format_cannot_hold() {
    let long = NamedTag::new(Tag::String(NbtString::new("x".repeat(70_000))));
    assert_eq!(to_vec(&long, Flavor::Java), Err(Error::StringTooLong { length: 70_000 }));
}
