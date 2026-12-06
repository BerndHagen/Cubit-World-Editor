use std::borrow::Cow;
use std::path::PathBuf;

use cubit_anvil::{
    ChunkIndex, Compression, Error, Region, RegionBuilder, SECTOR_BYTES, StoredChunk, parse_region_name,
};

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("cubit-anvil-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn stored(compression: Compression, raw: &[u8], timestamp: u32) -> StoredChunk<'static> {
    let data = compression.compress(raw).unwrap();
    StoredChunk { compression, external: false, data: Cow::Owned(data), timestamp }
}

/// Bytes that do not compress, so the chunk really needs its size on disk.
fn noise(len: usize) -> Vec<u8> {
    let mut state = 0x2545_F491_u32;
    (0..len)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state.to_le_bytes()[0]
        })
        .collect()
}

#[test]
fn chunk_index_maps_local_coordinates() {
    let c = ChunkIndex::new(5, 7).unwrap();
    assert_eq!((c.x(), c.z(), c.slot()), (5, 7, 5 + 7 * 32));
    assert!(ChunkIndex::new(32, 0).is_none());
    assert_eq!(ChunkIndex::all().count(), 1024);
}

#[test]
fn region_names_parse() {
    assert_eq!(parse_region_name("r.-1.2.mca".as_ref()), Some((-1, 2)));
    assert_eq!(parse_region_name("r.0.0.mcr".as_ref()), None);
    assert_eq!(parse_region_name("r.1.2.3.mca".as_ref()), None);
}

#[test]
fn built_region_reads_back_byte_for_byte_including_external_chunks() {
    let dir = TempDir::new("roundtrip");
    let mut builder = RegionBuilder::new();
    let a = ChunkIndex::new(0, 0).unwrap();
    let b = ChunkIndex::new(31, 31).unwrap();
    let c = ChunkIndex::new(5, 7).unwrap();
    let big = ChunkIndex::new(9, 1).unwrap();
    builder.insert(a, stored(Compression::Zlib, &[7; 10_000], 1_700_000_000));
    builder.insert(b, stored(Compression::Gzip, b"tiny", 42));
    builder.insert(c, stored(Compression::None, &noise(SECTOR_BYTES * 3), 7));
    builder.insert(big, stored(Compression::None, &noise(1_100_000), 9));

    let built = builder.build().unwrap();
    assert_eq!(built.region.len() % SECTOR_BYTES, 0);
    assert_eq!(built.external.len(), 1, "the 1.1 MB chunk must be stored externally");
    let region_path = dir.0.join("r.-1.2.mca");
    std::fs::write(&region_path, &built.region).unwrap();
    for (index, data) in &built.external {
        let x = -32 + i32::try_from(index.x()).unwrap();
        let z = 64 + i32::try_from(index.z()).unwrap();
        std::fs::write(dir.0.join(format!("c.{x}.{z}.mcc")), data).unwrap();
    }

    let region = Region::open(&region_path).unwrap();
    assert_eq!(region.chunks().collect::<Vec<_>>(), [a, big, c, b], "header order is slot order: z * 32 + x");
    for index in [a, b, c, big] {
        let expected = builder.remove(index).unwrap();
        let mut actual = region.chunk(index).unwrap().unwrap().into_owned();
        assert_eq!(actual.data, expected.data, "chunk {index} bytes");
        assert_eq!(actual.timestamp, expected.timestamp);
        assert_eq!(actual.compression, expected.compression);
        actual.external = false;
        assert!(actual.decompress().is_ok());
    }
    assert!(region.chunk(ChunkIndex::new(1, 1).unwrap()).unwrap().is_none());
}

#[test]
fn rebuilding_a_region_from_its_own_chunks_is_stable() {
    let mut builder = RegionBuilder::new();
    for (i, index) in ChunkIndex::all().step_by(37).enumerate() {
        builder.insert(index, stored(Compression::Zlib, &noise(500 + i * 300), u32::try_from(i).unwrap()));
    }
    let first = builder.build().unwrap().region;
    let region = Region::from_bytes(first.clone()).unwrap();
    let mut again = RegionBuilder::new();
    for index in region.chunks() {
        again.insert(index, region.chunk(index).unwrap().unwrap().into_owned());
    }
    assert_eq!(again.build().unwrap().region, first);
}

fn header_with(slot: usize, location: u32) -> Vec<u8> {
    let mut bytes = vec![0u8; 3 * SECTOR_BYTES];
    bytes[slot * 4..slot * 4 + 4].copy_from_slice(&location.to_be_bytes());
    bytes
}

#[test]
fn damaged_regions_report_errors_instead_of_panicking() {
    let short = Region::from_bytes(vec![0; 100]).unwrap();
    assert!(short.header_truncated());
    assert_eq!(short.chunks().count(), 0);
    let empty = Region::from_bytes(Vec::new()).unwrap();
    assert!(!empty.header_truncated());
    assert_eq!((empty.stored_len(), empty.chunks().count()), (0, 0));
    let index = ChunkIndex::new(0, 0).unwrap();

    let into_header = Region::from_bytes(header_with(0, (1 << 8) | 1)).unwrap();
    assert!(matches!(into_header.chunk(index), Err(Error::BadLocation { .. })));

    let past_end = Region::from_bytes(header_with(0, (9 << 8) | 1)).unwrap();
    assert!(matches!(past_end.chunk(index), Err(Error::BadLocation { .. })));

    let mut too_long = header_with(0, (2 << 8) | 1);
    too_long[2 * SECTOR_BYTES..2 * SECTOR_BYTES + 4].copy_from_slice(&5000u32.to_be_bytes());
    let too_long = Region::from_bytes(too_long).unwrap();
    assert!(matches!(too_long.chunk(index), Err(Error::BadLength { length: 5000, .. })));

    // One byte of data: a cut-off LZ4 stream, then a mod's named algorithm.
    let chunk_with = |id: u8| {
        let mut bytes = header_with(0, (2 << 8) | 1);
        bytes[2 * SECTOR_BYTES..2 * SECTOR_BYTES + 6].copy_from_slice(&[0, 0, 0, 2, id, 0x4C]);
        Region::from_bytes(bytes).unwrap()
    };
    let lz4 = chunk_with(4);
    assert!(matches!(lz4.chunk(index).unwrap().unwrap().decompress(), Err(Error::Codec { .. })));
    let custom = chunk_with(127);
    assert!(matches!(
        custom.chunk(index).unwrap().unwrap().decompress(),
        Err(Error::UnsupportedCompression { id: 127 })
    ));
}
