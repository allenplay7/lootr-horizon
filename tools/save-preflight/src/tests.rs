use super::*;
use flate2::{
    Compression,
    write::{GzEncoder, ZlibEncoder},
};
use horizon_core::nbt::{NamedTag, write_named};
use std::sync::atomic::{AtomicU64, Ordering};

const ID: u128 = 0xf001_0000_0000_0000_0000_0000_0000_0001;
const POS: [i32; 3] = [-17, 61, -1];
const TABLE: &str = "minecraft:chests/simple_dungeon";
const SEED: i64 = -4_000_000_000;

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "lootr-preflight-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => panic!("{e}"),
            }
        }
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn tag_uuid(n: u128) -> Tag {
    Tag::IntArray([96, 64, 32, 0].map(|shift| (n >> shift) as i32).to_vec())
}

fn text(s: &str) -> Tag {
    Tag::String(s.into())
}

fn payload(tag: Tag) -> Vec<u8> {
    write_named(
        &NamedTag {
            name: Default::default(),
            tag,
        },
        Limits::default(),
    )
    .unwrap()
}

fn gzip(path: &Path, tag: Tag) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut w = GzEncoder::new(File::create(path).unwrap(), Compression::fast());
    w.write_all(&payload(tag)).unwrap();
    w.finish().unwrap();
}

fn inventory(owner: u128, items: Option<Vec<Tag>>) -> Tag {
    Tag::compound([
        ("uuid", tag_uuid(owner)),
        (
            "chest",
            items.map_or_else(
                || Tag::compound([] as [(&str, Tag); 0]),
                |items| Tag::compound([("Items", Tag::List(items))]),
            ),
        ),
    ])
}

fn item(slot: i8) -> Tag {
    Tag::compound([
        ("Slot", Tag::Byte(slot)),
        ("id", text("minecraft:diamond_pickaxe")),
        ("count", Tag::Int(1)),
        (
            "components",
            Tag::compound([("minecraft:damage", Tag::Int(37))]),
        ),
    ])
}

fn claim_file(inventories: Vec<Tag>) -> Tag {
    Tag::compound([
        ("DataVersion", Tag::Int(VERSION)),
        (
            "data",
            Tag::compound([
                ("newType", text("lootr:chest")),
                ("dimension", text("minecraft:overworld")),
                ("position", Tag::IntArray(POS.to_vec())),
                ("uuid", tag_uuid(ID)),
                ("key", text(&format!("lootr/{}", uuid_key(ID)))),
                ("size", Tag::Int(27)),
                ("table", text(TABLE)),
                ("seed", Tag::Long(SEED)),
                ("inventories", Tag::List(inventories)),
            ]),
        ),
    ])
}

fn block(kind: &str, id: u128, seed: i64) -> Tag {
    Tag::compound([
        ("id", text(kind)),
        ("LootrId", tag_uuid(id)),
        ("x", Tag::Int(POS[0])),
        ("y", Tag::Int(POS[1])),
        ("z", Tag::Int(POS[2])),
        ("LootTable", text(TABLE)),
        ("LootTableSeed", Tag::Long(seed)),
    ])
}

fn chunk_tag(blocks: Vec<Tag>) -> Tag {
    Tag::compound([
        ("DataVersion", Tag::Int(VERSION)),
        ("xPos", Tag::Int(POS[0].div_euclid(16))),
        ("zPos", Tag::Int(POS[2].div_euclid(16))),
        ("block_entities", Tag::List(blocks)),
    ])
}

fn write_region(path: &Path, tag: Tag) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut encoded = ZlibEncoder::new(Vec::new(), Compression::fast());
    encoded.write_all(&payload(tag)).unwrap();
    let encoded = encoded.finish().unwrap();
    let mut region = vec![0; 12288];
    let x = POS[0].div_euclid(16).rem_euclid(32);
    let z = POS[2].div_euclid(16).rem_euclid(32);
    let offset = ((x + 32 * z) * 4) as usize;
    region[offset..offset + 4].copy_from_slice(&[0, 0, 2, 1]);
    region[8192..8196].copy_from_slice(&(encoded.len() as u32 + 1).to_be_bytes());
    region[8196] = 2;
    region[8197..8197 + encoded.len()].copy_from_slice(&encoded);
    fs::write(path, region).unwrap();
}

#[test]
fn two_player_dry_run_joins_the_anvil_block_and_does_not_write() {
    let world = Scratch::new();
    let level = world.0.join("level.dat");
    let claim = world.0.join(format!("data/lootr/{}.dat", uuid_key(ID)));
    let timer = world.0.join("data/lootr/ticking/refresh/f0.dat");
    let region = world.0.join("region/r.-1.-1.mca");
    gzip(
        &level,
        Tag::compound([("Data", Tag::compound([("DataVersion", Tag::Int(VERSION))]))]),
    );
    gzip(
        &claim,
        claim_file(vec![
            inventory(11, None),
            inventory(22, Some(vec![item(7)])),
        ]),
    );
    write_region(
        &region,
        chunk_tag(vec![block("lootr:lootr_chest", ID, SEED)]),
    );
    assert!(audit(&world.0, io::sink()).unwrap());
    gzip(&timer, Tag::compound([("DataVersion", Tag::Int(VERSION))]));
    let paths = [&level, &claim, &region, &timer];
    let before = paths.map(|p| fs::read(p).unwrap());
    let mut output = Vec::new();
    assert!(
        !audit(&world.0, &mut output).unwrap(),
        "timers still block import"
    );
    assert_eq!(paths.map(|p| fs::read(p).unwrap()), before);
    let output = String::from_utf8(output).unwrap();
    assert!(
        output.contains("seed=-4000000000 claims=2 empty=1 stacks=1"),
        "{output}"
    );
    assert!(
        output.contains("matched=1 blocked=0 timer_files=1"),
        "{output}"
    );
    assert!(!output.contains("diamond_pickaxe"), "{output}");
}

#[test]
fn refuses_duplicate_owners_slots_wrong_version_and_wrong_key() {
    let path = format!("{}.dat", uuid_key(ID));
    for (rows, error) in [
        (
            vec![inventory(11, None), inventory(11, None)],
            "duplicate private claim UUID",
        ),
        (
            vec![inventory(11, Some(vec![item(4), item(4)]))],
            "duplicate private slot",
        ),
        (
            vec![inventory(11, Some(vec![item(27)]))],
            "unsupported private slot",
        ),
    ] {
        assert_eq!(
            parse_claim(&claim_file(rows), Path::new(&path)).unwrap_err(),
            error
        );
    }
    let source = claim_file(vec![]);
    assert!(
        parse_claim(&source, Path::new("wrong.dat"))
            .unwrap_err()
            .contains("UUID")
    );
    let mut future = source;
    *future.get_mut("DataVersion").unwrap() = Tag::Int(VERSION + 1);
    assert!(
        parse_claim(&future, Path::new(&path))
            .unwrap_err()
            .contains("not Java 1.21.1")
    );
}

#[test]
fn rejects_already_ported_or_stale_or_ambiguous_block_entities() {
    let path = format!("{}.dat", uuid_key(ID));
    let claim = parse_claim(&claim_file(vec![]), Path::new(&path)).unwrap();
    let check = |rows, error: &str| {
        assert!(
            verify_block(&chunk_tag(rows), &claim)
                .unwrap_err()
                .contains(error)
        )
    };
    check(vec![block("lootr:personal_loot", ID, SEED)], "already");
    check(
        vec![block("lootr:lootr_chest", ID + 1, SEED)],
        "UUID mismatch",
    );
    check(
        vec![block("lootr:lootr_chest", ID, SEED + 1)],
        "seed mismatch",
    );
    check(
        vec![block("lootr:lootr_chest", ID, SEED); 2],
        "duplicate block entities",
    );
    check(vec![], "no block entity");
    let mut shared = block("lootr:lootr_chest", ID, SEED);
    let Tag::Compound(ref mut data) = shared else {
        unreachable!()
    };
    data.insert("Items".into(), Tag::List(vec![item(0)]));
    check(vec![shared], "shared items");
}
