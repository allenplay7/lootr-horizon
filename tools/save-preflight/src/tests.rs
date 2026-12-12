use super::*;
use flate2::{
    Compression,
    write::{GzEncoder, ZlibEncoder},
};
use horizon_core::nbt::{Compound, NamedTag, read_named, write_named};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};

const ID: u128 = 0xf001_0000_0000_0000_0000_0000_0000_0001;
const POS: [i32; 3] = [-17, 61, -1];
const TABLE: &str = "minecraft:chests/simple_dungeon";
const SEED: i64 = -4_000_000_000;
const SOURCE_TIME: i64 = 9_000_000_000;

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

const BOTTLE: &str = "minecraft:ominous_bottle";
const AMPLIFIER: &str = "minecraft:ominous_bottle_amplifier";

fn ominous_bottle(amplifier: Tag, count: i32) -> Tag {
    Tag::compound([
        ("id", text(BOTTLE)),
        ("count", Tag::Int(count)),
        ("components", Tag::compound([(AMPLIFIER, amplifier)])),
    ])
}

#[test]
fn ominous_bottles_preserve_all_vanilla_levels_and_refuse_lossy_patches() {
    for amplifier in 0..=4 {
        for count in [1, 3, 64] {
            let bottle = ominous_bottle(Tag::Int(amplifier), count);
            assert_eq!(stage::portable_stack(&bottle), Ok(bottle));
        }
    }
    for invalid in [Tag::Int(-1), Tag::Int(5), Tag::Byte(3), text("3")] {
        assert!(stage::portable_stack(&ominous_bottle(invalid, 1)).is_err());
    }
    assert!(stage::portable_stack(&ominous_bottle(Tag::Int(3), 65)).is_err());
    let unknown = Tag::compound([
        ("id", text(BOTTLE)),
        ("count", Tag::Int(1)),
        (
            "components",
            Tag::compound([
                (AMPLIFIER, Tag::Int(3)),
                ("minecraft:custom_data", Tag::Int(0)),
            ]),
        ),
    ]);
    assert!(stage::portable_stack(&unknown).is_err());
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

fn state(kind: &str, properties: &[(&str, &str)]) -> Tag {
    Tag::compound([
        ("Name", text(kind)),
        (
            "Properties",
            Tag::compound(properties.iter().map(|&(k, v)| (k, text(v)))),
        ),
    ])
}

fn chest_state(kind: &str, pairing: &str) -> Tag {
    state(
        kind,
        &[
            ("facing", "east"),
            ("type", pairing),
            ("waterlogged", "true"),
        ],
    )
}

fn section(palette: Vec<Tag>, data: Option<Vec<i64>>) -> Tag {
    let mut entries = vec![("palette", Tag::List(palette))];
    if let Some(data) = data {
        entries.push(("data", Tag::LongArray(data)));
    }
    Tag::compound([
        ("Y", Tag::Byte(POS[1].div_euclid(16) as i8)),
        ("block_states", Tag::compound(entries)),
    ])
}

fn chunk_tag(blocks: Vec<Tag>) -> Tag {
    let ordinary = state("minecraft:chest", &[]);
    let mut words = vec![0_i64; 256];
    // Only the saved cell contains Lootr. A uniform Lootr section would
    // represent 4096 containers, not the single holder in this test.
    let lootr_at_target = blocks.iter().any(|row| {
        row.get("LootrId").is_some()
            && ["x", "y", "z"]
                .into_iter()
                .zip(POS)
                .all(|(field, n)| int(row, field) == Ok(n))
    });
    words[223] = i64::from(lootr_at_target) << 60;
    Tag::compound([
        ("DataVersion", Tag::Int(VERSION)),
        ("xPos", Tag::Int(POS[0].div_euclid(16))),
        ("zPos", Tag::Int(POS[2].div_euclid(16))),
        ("block_entities", Tag::List(blocks)),
        (
            "sections",
            Tag::List(vec![section(
                vec![ordinary, chest_state("lootr:lootr_chest", "single")],
                Some(words),
            )]),
        ),
    ])
}

fn write_region(path: &Path, tag: Tag) {
    write_region_at(path, tag, [POS[0].div_euclid(16), POS[2].div_euclid(16)]);
}

fn write_region_at(path: &Path, tag: Tag, [x, z]: [i32; 2]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut encoded = ZlibEncoder::new(Vec::new(), Compression::fast());
    encoded.write_all(&payload(tag)).unwrap();
    let encoded = encoded.finish().unwrap();
    let sectors = (encoded.len() + 5).div_ceil(4096);
    let mut region = vec![0; 8192 + sectors * 4096];
    let offset = ((x.rem_euclid(32) + 32 * z.rem_euclid(32)) * 4) as usize;
    region[offset..offset + 4].copy_from_slice(&[0, 0, 2, u8::try_from(sectors).unwrap()]);
    region[8192..8196].copy_from_slice(&(encoded.len() as u32 + 1).to_be_bytes());
    region[8196] = 2;
    region[8197..8197 + encoded.len()].copy_from_slice(&encoded);
    fs::write(path, region).unwrap();
}

fn level_data() -> Tag {
    Tag::compound([
        ("DataVersion", Tag::Int(VERSION)),
        ("Time", Tag::Long(SOURCE_TIME)),
        (
            "WorldGenSettings",
            Tag::compound([
                ("seed", Tag::Long(FIXTURE_WORLD_SEED)),
                ("generate_features", Tag::Byte(1)),
            ]),
        ),
    ])
}

const FIXTURE_WORLD_SEED: i64 = -9172836450123;
const FIXTURE_GENERATOR: &str = "data/minecraft/world_gen_settings.dat";

fn write_fixture_generator(world: &Path, seed: i64, structures: bool) {
    gzip(
        &world.join(FIXTURE_GENERATOR),
        Tag::compound([
            ("DataVersion", Tag::Int(horizon_core::version::DATA_VERSION)),
            (
                "data",
                Tag::compound([
                    ("seed", Tag::Long(seed)),
                    ("generate_structures", Tag::Byte(i8::from(structures))),
                ]),
            ),
        ]),
    );
}

fn timer_row(id: u128, value: Tag) -> Tag {
    Tag::compound([("id", tag_uuid(id)), ("value", value)])
}

fn timer_file(name: Option<&str>, rows: Vec<Tag>) -> Tag {
    let mut data = vec![("result", Tag::List(rows))];
    if let Some(name) = name {
        data.push(("cachedName", text(name)));
    }
    Tag::compound([
        ("DataVersion", Tag::Int(VERSION)),
        ("data", Tag::compound(data)),
    ])
}

#[test]
fn two_player_dry_run_joins_the_anvil_block_and_does_not_write() {
    let world = Scratch::new();
    let level = world.0.join("level.dat");
    let claim = world.0.join(format!("data/lootr/{}.dat", uuid_key(ID)));
    let refresh = world.0.join("data/lootr/ticking/refresh/f0.dat");
    let decay = world.0.join("data/lootr/ticking/decay/f0.dat");
    let region = world.0.join("region/r.-1.-1.mca");
    gzip(&level, Tag::compound([("Data", level_data())]));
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
    gzip(
        &refresh,
        timer_file(
            Some("f0"),
            vec![
                timer_row(ID, Tag::Long(SOURCE_TIME + 250)),
                timer_row(ID + 1, Tag::Long(-1)),
            ],
        ),
    );
    gzip(
        &decay,
        timer_file(
            Some("f0"),
            vec![timer_row(ID, Tag::Long(SOURCE_TIME - 100))],
        ),
    );
    let paths = [&level, &claim, &region, &refresh, &decay];
    let before = paths.map(|p| fs::read(p).unwrap());
    let mut output = Vec::new();
    assert!(audit(&world.0, &mut output).unwrap());
    assert_eq!(paths.map(|p| fs::read(p).unwrap()), before);
    let output = String::from_utf8(output).unwrap();
    assert!(
        output.contains("seed=-4000000000 claims=2 empty=1 stacks=1"),
        "{output}"
    );
    assert!(
        output.contains("matched=1 blocked=0 timer_files=2 planned_timers=2"),
        "{output}"
    );
    assert!(output.contains("state=lootr:lootr_chest[facing=east,type=single,waterlogged=true]"));
    assert!(output.contains("refresh_in=250 decay_in=0"), "{output}");
    assert!(!output.contains("diamond_pickaxe"), "{output}");
    assert!(!output.contains(&format!("{ID:032x}")), "{output}");

    // A live timer with no matching accepted container must not silently drop.
    gzip(
        &decay,
        timer_file(Some("f0"), vec![timer_row(ID + 1, Tag::Long(SOURCE_TIME))]),
    );
    let mut output = Vec::new();
    assert!(!audit(&world.0, &mut output).unwrap());
    let output = String::from_utf8(output).unwrap();
    assert!(output.contains("1 active timer record(s) have no matched Lootr container"));
    assert!(output.contains("matched=1 blocked=1 timer_files=2 planned_timers=1"));
}

fn staging_world(inventories: Vec<Tag>, entity: Tag) -> Scratch {
    let world = Scratch::new();
    gzip(
        &world.0.join("level.dat"),
        Tag::compound([("Data", level_data())]),
    );
    gzip(
        &world.0.join(format!("data/lootr/{}.dat", uuid_key(ID))),
        claim_file(inventories),
    );
    write_region(&world.0.join("region/r.-1.-1.mca"), chunk_tag(vec![entity]));
    world
}

fn extend_owner_record(owner: &mut Tag) {
    let Tag::Compound(fields) = owner else {
        unreachable!();
    };
    // Even with a valid UUID and known chest, a field at the owner layer
    // may contain claims that this exporter does not know how to represent.
    assert!(
        fields
            .insert("alternateInventory".into(), text("private test sentinel"))
            .is_none()
    );
}

fn assert_redacted_sidecar_refusal(source: &Path, dest: &Path, reason: &str, field: &str) {
    let bytes = |path: &Path| {
        let mut files = BTreeMap::new();
        fixture_files(path, path, &mut files);
        files
    };
    let source_before = bytes(source);
    let dest_before = bytes(dest);
    let scratch = Scratch::new();
    let bundle = scratch.0.join("refused.lootr-stage");
    let overlay = scratch.0.join("refused-overlay");
    let mut report = Vec::new();
    assert!(!audit(source, &mut report).unwrap());
    assert!(!stage_claims(source, &bundle, &mut report).unwrap());
    assert!(!build_region_overlay(source, dest, &overlay, &mut report).unwrap());
    let report = String::from_utf8(report).unwrap();
    assert!(report.contains(reason), "{report}");
    assert!(!report.contains("private test sentinel"));
    assert!(!report.contains(field));
    assert!(!bundle.exists() && !overlay.exists());
    assert_eq!(bytes(source), source_before);
    assert_eq!(bytes(dest), dest_before);
}

#[test]
fn unknown_owner_record_never_produces_a_partial_export() {
    let holder = block("lootr:lootr_chest", ID, SEED);
    let mut stocked = inventory(22, Some(vec![item(7)]));
    extend_owner_record(&mut stocked);
    let world = staging_world(vec![inventory(11, None), stocked], holder.clone());
    let dest = upgraded_world(vec![holder], 1230);
    copy_java_sidecars(&world.0, &dest.0);
    assert_redacted_sidecar_refusal(
        &world.0,
        &dest.0,
        "unsupported private owner record",
        "alternateInventory",
    );
}

#[test]
fn reference_inventory_markers_are_refused_without_exposing_payloads() {
    let expected = "Java reference inventory requires separate migration";
    let name = format!("{}.dat", uuid_key(ID));
    let baseline = claim_file(vec![
        inventory(11, None),
        inventory(22, Some(vec![item(7)])),
    ]);
    assert!(parse_claim(&baseline, Path::new(&name)).is_ok());
    for (key, value) in [
        ("newType", text("lootr:inventory")),
        ("reference", text("not a public claim")),
        ("referenceSize", Tag::Int(27)),
    ] {
        let mut file = baseline.clone();
        let Some(Tag::Compound(data)) = file.get_mut("data") else {
            unreachable!()
        };
        data.insert(key.into(), value);
        assert_eq!(
            parse_claim(&file, Path::new(&name)).err().as_deref(),
            Some(expected)
        );
    }
    let mut other = baseline;
    *other.get_mut("data").unwrap().get_mut("size").unwrap() = Tag::Int(54);
    assert_eq!(
        parse_claim(&other, Path::new(&name)).err().as_deref(),
        Some("unsupported Java inventory size"),
    );
}

#[test]
fn claim_envelope_refuses_unrecognized_or_conflicting_metadata_without_writing() {
    let holder = block("lootr:lootr_chest", ID, SEED);
    for (at_root, field, value, expected) in [
        (
            true,
            "ExtraWrapper",
            text("private envelope sentinel"),
            "unsupported Java claim envelope",
        ),
        (
            false,
            "ExtraOwnerData",
            text("private envelope sentinel"),
            "unsupported Java claim metadata",
        ),
        (false, "type", Tag::Int(1), "conflicting legacy claim type"),
        (
            false,
            "blockType",
            Tag::Int(2),
            "conflicting legacy claim type",
        ),
        (
            false,
            "hasBeenOpened",
            Tag::Byte(2),
            "invalid Java claim metadata shape",
        ),
        (
            false,
            "name",
            Tag::Int(9),
            "invalid Java claim metadata shape",
        ),
        (
            false,
            "openers",
            Tag::List(vec![text("private envelope sentinel")]),
            "invalid Java claim metadata shape",
        ),
    ] {
        let world = staging_world(
            vec![inventory(11, None), inventory(22, Some(vec![item(7)]))],
            holder.clone(),
        );
        let path = world.0.join(format!("data/lootr/{}.dat", uuid_key(ID)));
        let mut claim = claim_file(vec![
            inventory(11, None),
            inventory(22, Some(vec![item(7)])),
        ]);
        let target = if at_root {
            &mut claim
        } else {
            claim.get_mut("data").unwrap()
        };
        let Tag::Compound(fields) = target else {
            unreachable!()
        };
        fields.insert(field.into(), value);
        gzip(&path, claim);
        let dest = upgraded_world(vec![holder.clone()], 1230);
        copy_java_sidecars(&world.0, &dest.0);
        let scratch = Scratch::new();
        let bundle = scratch.0.join("refused.lootr-stage");
        let overlay = scratch.0.join("refused-overlay");
        let bytes = fs::read(&path).unwrap();
        let mut report = Vec::new();
        assert!(!audit(&world.0, &mut report).unwrap(), "{field}");
        assert!(
            !stage_claims(&world.0, &bundle, &mut report).unwrap(),
            "{field}"
        );
        assert!(
            !build_region_overlay(&world.0, &dest.0, &overlay, &mut report).unwrap(),
            "{field}"
        );
        let report = String::from_utf8(report).unwrap();
        assert!(report.contains(expected), "{report}");
        if field.starts_with("Extra") {
            assert!(!report.contains(field), "{report}");
        }
        assert!(!report.contains("private envelope sentinel"), "{report}");
        assert!(!bundle.exists() && !overlay.exists());
        assert_eq!(fs::read(&path).unwrap(), bytes);
        assert_eq!(
            fs::read(dest.0.join(path.strip_prefix(&world.0).unwrap())).unwrap(),
            bytes
        );
    }
}

fn entity_chunk(position: [i32; 2], rows: Vec<Tag>) -> Tag {
    Tag::compound([
        ("DataVersion", Tag::Int(VERSION)),
        ("Position", Tag::IntArray(position.to_vec())),
        ("Entities", Tag::List(rows)),
    ])
}

#[test]
fn orphaned_lootr_state_blocks_both_exports_but_unused_palette_does_not() {
    let holder = block("lootr:lootr_chest", ID, SEED);
    let world = staging_world(vec![inventory(11, None)], holder.clone());
    let destination = upgraded_world(vec![holder.clone()], 1230);
    copy_java_sidecars(&world.0, &destination.0);
    let root = Scratch::new();
    let custom = world
        .0
        .join("dimensions/fixture/ruins/storage/region/r.-1.-1.mca");
    let mut chunk = chunk_tag(vec![]);
    // An unused Lootr palette entry does not place a block. The ordinary
    // terrain consists entirely of palette index zero.
    write_region(&custom, chunk.clone());
    assert!(stage_claims(&world.0, &root.0.join("control.lootr-stage"), io::sink()).unwrap());

    // Reuse the authentic packed layout with a set cell but no BE list.
    // The equally positioned verified Overworld claim must not mask it.
    let Tag::Compound(fields) = &mut chunk else {
        unreachable!()
    };
    fields.remove(&"block_entities".into());
    fields.insert(
        "sections".into(),
        chunk_tag(vec![holder]).get("sections").unwrap().clone(),
    );
    write_region(&custom, chunk);
    let before = fs::read(&custom).unwrap();
    let stage = root.0.join("orphan.lootr-stage");
    let overlay = root.0.join("orphan-overlay");
    let mut report = Vec::new();
    assert!(!stage_claims(&world.0, &stage, &mut report).unwrap());
    assert!(!build_region_overlay(&world.0, &destination.0, &overlay, io::sink()).unwrap());
    assert!(!stage.exists() && !overlay.exists());
    assert_eq!(fs::read(&custom).unwrap(), before);
    let report = String::from_utf8(report).unwrap();
    assert!(
        report.contains("Lootr block state at [-17, 61, -1] has no Lootr block entity"),
        "{report}"
    );
    assert!(report.contains("matched=1 blocked=1"), "{report}");
}

#[test]
fn lootr_palette_audit_handles_uniform_sections_and_rejects_bad_indices() {
    let pos = [POS[0].div_euclid(16), POS[2].div_euclid(16)];
    let kind = chest_state("lootr:lootr_chest", "single");
    let mut chunk = chunk_tag(vec![]);
    *chunk.get_mut("sections").unwrap() = Tag::List(vec![section(vec![kind.clone()], None)]);
    assert_eq!(
        block_state::first_orphan(&chunk, pos, &Default::default()),
        Ok(Some([-32, 48, -16])),
    );
    let mut data = vec![0; 256];
    data[0] = 15;
    *chunk.get_mut("sections").unwrap() = Tag::List(vec![section(
        vec![state("minecraft:air", &[]), kind],
        Some(data),
    )]);
    assert_eq!(
        block_state::first_orphan(&chunk, pos, &Default::default()),
        Err("block-state index outside palette".into()),
    );
}

#[test]
fn nested_custom_dimension_audit_refuses_lootr_blocks_and_entity_passengers() {
    let world = staging_world(
        vec![inventory(11, None), inventory(22, Some(vec![item(7)]))],
        block("lootr:lootr_chest", ID, SEED),
    );
    // "region" can also be a component of a Java dimension's namespaced ID.
    let custom = world.0.join("dimensions/fixture/caves/region/deep");
    let region = custom.join("region/r.-1.-1.mca");
    let entities = custom.join("entities/r.-1.-1.mca");
    let chunk_pos = [POS[0].div_euclid(16), POS[2].div_euclid(16)];
    let ordinary = Tag::compound([("id", text("minecraft:chest"))]);
    let boat = Tag::compound([("id", text("minecraft:oak_boat"))]);
    write_region(&region, chunk_tag(vec![ordinary]));
    write_region(&entities, entity_chunk(chunk_pos, vec![boat]));
    assert!(
        audit(&world.0, io::sink()).unwrap(),
        "ordinary custom storage must not block"
    );

    // An otherwise exact match to the Overworld record must never cover a
    // saved copy at the same coordinates in a different dimension.
    write_region(
        &region,
        chunk_tag(vec![block("lootr:lootr_chest", ID, SEED)]),
    );
    let frame = Tag::compound([("id", text("lootr:item_frame"))]);
    let boat = Tag::compound([
        ("id", text("minecraft:oak_boat")),
        ("Passengers", Tag::List(vec![frame])),
    ]);
    write_region(&entities, entity_chunk(chunk_pos, vec![boat]));
    let before = [fs::read(&region).unwrap(), fs::read(&entities).unwrap()];
    let output = Scratch::new();
    let path = output.0.join("claims.lootr-stage");
    let mut report = Vec::new();
    assert!(!stage_claims(&world.0, &path, &mut report).unwrap());
    assert!(!path.exists());
    assert_eq!(
        [fs::read(region).unwrap(), fs::read(entities).unwrap()],
        before
    );
    let report = String::from_utf8(report).unwrap();
    assert!(report.contains("Lootr block entity in a custom dimension needs separate migration"));
    assert!(report.contains("Lootr entity needs separate migration"));
    assert!(report.contains("matched=1 blocked=2"), "{report}");
    assert!(!report.contains(&format!("{ID:032x}")), "{report}");
    assert!(!report.contains("item_frame"), "{report}");
}

#[cfg(unix)]
#[test]
fn custom_dimension_links_are_refused_without_following_them() {
    let world = staging_world(vec![], block("lootr:lootr_chest", ID, SEED));
    let other = Scratch::new();
    let namespace = world.0.join("dimensions/fixture");
    fs::create_dir_all(&namespace).unwrap();
    std::os::unix::fs::symlink(&other.0, namespace.join("borrowed")).unwrap();
    let mut report = Vec::new();
    assert!(!audit(&world.0, &mut report).unwrap());
    let report = String::from_utf8(report).unwrap();
    assert!(report.contains("linked entry inside the custom dimension tree"));
    assert!(!report.contains(other.0.to_str().unwrap()));
}

#[test]
fn unclaimed_java_entities_block_staging_even_as_passengers() {
    let world = staging_world(
        vec![inventory(11, None), inventory(22, Some(vec![item(7)]))],
        block("lootr:lootr_chest", ID, SEED),
    );
    let position = [POS[0].div_euclid(16), POS[2].div_euclid(16)];
    let path = world.0.join("DIM-1/entities/r.-1.-1.mca");
    let entity = |kind| Tag::compound([("id", text(kind))]);
    write_region(
        &path,
        entity_chunk(position, vec![entity("minecraft:chest_minecart")]),
    );
    assert!(
        audit(&world.0, io::sink()).unwrap(),
        "ordinary cart should not block"
    );

    let passengers = Tag::compound([
        ("id", text("minecraft:oak_boat")),
        ("Passengers", Tag::List(vec![entity("lootr:item_frame")])),
    ]);
    write_region(
        &path,
        entity_chunk(position, vec![entity("lootr:lootr_minecart"), passengers]),
    );
    let before = fs::read(&path).unwrap();
    let output = Scratch::new();
    let stage = output.0.join("claims.lootr-stage");
    let mut report = Vec::new();
    assert!(!stage_claims(&world.0, &stage, &mut report).unwrap());
    assert!(!stage.exists());
    assert_eq!(fs::read(path).unwrap(), before);
    let report = String::from_utf8(report).unwrap();
    assert!(report.contains("matched=1 blocked=2"), "{report}");
    assert!(
        report.contains("2 unsupported Lootr entity record(s)"),
        "{report}"
    );
}

#[test]
fn invalid_entity_chunk_locations_and_unreadable_lists_do_not_pass() {
    let world = staging_world(
        vec![inventory(11, None)],
        block("lootr:lootr_chest", ID, SEED),
    );
    let path = world.0.join("DIM1/entities/r.-1.-1.mca");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, []).unwrap();
    assert!(
        audit(&world.0, io::sink()).unwrap(),
        "empty Java file has no entities"
    );
    fs::write(&path, [0; 40]).unwrap();
    let mut report = Vec::new();
    assert!(!audit(&world.0, &mut report).unwrap());
    assert!(
        String::from_utf8(report)
            .unwrap()
            .contains("truncated region header")
    );

    write_region(&path, entity_chunk([0, 0], vec![]));
    let mut report = Vec::new();
    assert!(!audit(&world.0, &mut report).unwrap());
    assert!(
        String::from_utf8(report)
            .unwrap()
            .contains("entity chunk position mismatch")
    );

    let mut invalid = entity_chunk([POS[0].div_euclid(16), POS[2].div_euclid(16)], vec![]);
    *invalid.get_mut("Entities").unwrap() = Tag::Int(1);
    write_region(&path, invalid);
    let mut report = Vec::new();
    assert!(!audit(&world.0, &mut report).unwrap());
    assert!(String::from_utf8(report).unwrap().contains("Entities"));
}

fn copy_java_sidecars(source: &Path, clone: &Path) {
    let mut files = BTreeMap::new();
    fixture_files(source, &source.join("data/lootr"), &mut files);
    for (relative, bytes) in files {
        let destination = clone.join(relative);
        fs::create_dir_all(destination.parent().unwrap()).unwrap();
        fs::write(destination, bytes).unwrap();
    }
}

fn upgraded_world(mut entities: Vec<Tag>, clock: i64) -> Scratch {
    let world = Scratch::new();
    let version = horizon_core::version::DATA_VERSION;
    gzip(
        &world.0.join("level.dat"),
        Tag::compound([(
            "Data",
            Tag::compound([
                ("DataVersion", Tag::Int(version)),
                ("Time", Tag::Long(clock)),
            ]),
        )]),
    );
    write_fixture_generator(&world.0, FIXTURE_WORLD_SEED, true);
    let mut vanilla = block("minecraft:chest", ID + 1, 0);
    *vanilla.get_mut("x").unwrap() = Tag::Int(POS[0] - 1);
    let Tag::Compound(fields) = &mut vanilla else {
        unreachable!()
    };
    for key in ["LootrId", "LootTable", "LootTableSeed"] {
        fields.remove(&key.into());
    }
    fields.insert("Items".into(), Tag::List(vec![item(2)]));
    entities.push(vanilla);
    let mut chunk = chunk_tag(entities);
    *chunk.get_mut("DataVersion").unwrap() = Tag::Int(version);
    let Tag::Compound(fields) = &mut chunk else {
        unreachable!()
    };
    fields.insert("Status".into(), text("minecraft:full"));
    let target = Tag::compound([
        ("id", text("lootr:lootr_chest")),
        (
            "properties",
            Tag::compound([
                ("facing", text("east")),
                ("type", text("single")),
                ("waterlogged", text("true")),
            ]),
        ),
    ]);
    // The exact target is cell 3583 in a four-bit palette. The neighbor
    // and every other cell remains the vanilla/default name form.
    let mut words = vec![0_i64; 256];
    words[223] = 1_i64 << 60;
    fields.insert(
        "sections".into(),
        Tag::List(vec![section(
            vec![text("minecraft:chest"), target],
            Some(words),
        )]),
    );
    write_region(
        &world
            .0
            .join("dimensions/minecraft/overworld/region/r.-1.-1.mca"),
        chunk,
    );
    world
}

fn upgraded_barrel(facing: &str, open: Option<&str>) -> Tag {
    let mut properties = vec![("facing", text(facing))];
    if let Some(open) = open {
        properties.push(("open", text(open)));
    }
    Tag::compound([
        ("id", text("lootr:lootr_barrel")),
        ("properties", Tag::compound(properties)),
    ])
}

#[test]
fn rewriting_a_shared_barrel_state_grows_a_full_four_bit_palette_without_touching_neighbors() {
    let original = upgraded_barrel("down", Some("true"));
    let mut palette = (0..15)
        .map(|n| text(&format!("synthetic:block_{n}")))
        .collect::<Vec<_>>();
    palette.push(original.clone());
    // The target is cell 3583. Its neighbor at cell 3582 uses the
    // exact same palette index, so modifying that entry would be wrong.
    let mut words = vec![0_i64; 256];
    words[223] = ((15_u64 << 60) | (15_u64 << 56)) as i64;
    let mut chunk = chunk_tag(vec![]);
    *chunk.get_mut("sections").unwrap() = Tag::List(vec![section(palette, Some(words))]);
    block_state::normalize_barrel(&mut chunk, POS).unwrap();
    let neighbor = [POS[0] - 1, POS[1], POS[2]];
    assert_eq!(
        block_state::at(&chunk, POS).unwrap(),
        &upgraded_barrel("down", None)
    );
    assert_eq!(block_state::at(&chunk, neighbor).unwrap(), &original);
    let states = list(&chunk, "sections").unwrap()[0]
        .get("block_states")
        .unwrap();
    assert_eq!(list(states, "palette").unwrap().len(), 17);
    assert!(matches!(states.get("data"), Some(Tag::LongArray(words)) if words.len() == 342));
}

#[test]
fn barrel_rewrite_rejects_corrupt_neighbor_indices_without_mutating_the_section() {
    let palette = vec![
        text("minecraft:stone"),
        upgraded_barrel("north", Some("false")),
        text("minecraft:air"),
    ];
    let mut words = vec![0_i64; 256];
    words[0] = 15;
    words[223] = 1_i64 << 60;
    let mut chunk = chunk_tag(vec![]);
    *chunk.get_mut("sections").unwrap() = Tag::List(vec![section(palette, Some(words))]);
    let original = chunk.clone();
    assert!(
        block_state::normalize_barrel(&mut chunk, POS)
            .unwrap_err()
            .contains("outside palette")
    );
    assert_eq!(chunk, original);
}

#[test]
fn barrel_rewrite_does_not_accept_a_missing_or_non_boolean_java_open_state() {
    for value in [None, Some("yes"), Some("False")] {
        let mut chunk = chunk_tag(vec![]);
        *chunk.get_mut("sections").unwrap() =
            Tag::List(vec![section(vec![upgraded_barrel("down", value)], None)]);
        let original = chunk.clone();
        let problem = block_state::normalize_barrel(&mut chunk, POS).unwrap_err();
        assert!(
            problem.contains("barrel block-state properties")
                || problem.contains("invalid block-state open")
        );
        assert_eq!(chunk, original);
    }
}

#[test]
fn region_overlay_migrates_a_barrel_with_its_facing_and_private_claims() {
    let holder = block("lootr:lootr_barrel", ID, SEED);
    let owners = vec![inventory(11, None), inventory(22, Some(vec![item(5)]))];
    let source = staging_world(owners.clone(), holder.clone());
    let mut claim = claim_file(owners);
    *claim.get_mut("data").unwrap().get_mut("newType").unwrap() = text("lootr:barrel");
    gzip(
        &source.0.join(format!("data/lootr/{}.dat", uuid_key(ID))),
        claim,
    );
    let mut source_chunk = chunk_tag(vec![holder.clone()]);
    let mut words = vec![0_i64; 256];
    words[223] = 1_i64 << 60;
    *source_chunk.get_mut("sections").unwrap() = Tag::List(vec![section(
        vec![
            state("minecraft:chest", &[]),
            state(
                "lootr:lootr_barrel",
                &[("facing", "down"), ("open", "true")],
            ),
        ],
        Some(words),
    )]);
    write_region(&source.0.join("region/r.-1.-1.mca"), source_chunk);

    let dest = upgraded_world(vec![holder], 1230);
    copy_java_sidecars(&source.0, &dest.0);
    let (relative, index) = region::upgraded_address("minecraft:overworld", POS).unwrap();
    let path = dest.0.join(&relative);
    let dest_root = dest.0.canonicalize().unwrap();
    let version = horizon_core::version::DATA_VERSION;
    let mut chunk = region::Region::open(&dest_root, &path)
        .unwrap()
        .chunk_version(index, version)
        .unwrap();
    let Some(Tag::List(sections)) = chunk.get_mut("sections") else {
        unreachable!()
    };
    let Some(Tag::List(palette)) = sections[0]
        .get_mut("block_states")
        .unwrap()
        .get_mut("palette")
    else {
        unreachable!()
    };
    palette[1] = upgraded_barrel("down", Some("true"));
    write_region(&path, chunk);
    let original = fs::read(&path).unwrap();

    let tmp = Scratch::new();
    let output = tmp.0.join("overlay");
    assert!(build_region_overlay(&source.0, &dest.0, &output, io::sink()).unwrap());
    let upgraded = region::Region::open(&output.canonicalize().unwrap(), &output.join(relative))
        .unwrap()
        .chunk_version(index, version)
        .unwrap();
    assert_eq!(
        block_state::at(&upgraded, POS).unwrap(),
        &upgraded_barrel("down", None)
    );
    let barrel = block_entity(&upgraded, POS).unwrap();
    assert_eq!(string(barrel, "id").unwrap(), "lootr:personal_loot");
    assert_eq!(
        barrel.get(&format!("lootr_player_{:032x}", 11)),
        Some(&Tag::compound([] as [(&str, Tag); 0]))
    );
    assert_eq!(
        string(
            barrel
                .get(&format!("lootr_player_{:032x}", 22))
                .unwrap()
                .get("5")
                .unwrap(),
            "id"
        )
        .unwrap(),
        "minecraft:diamond_pickaxe"
    );
    assert_eq!(fs::read(&path).unwrap(), original);
    let neighbor = [POS[0] - 1, POS[1], POS[2]];
    assert_eq!(
        block_state::at(&upgraded, neighbor).unwrap(),
        &text("minecraft:chest")
    );
    assert_eq!(
        list(block_entity(&upgraded, neighbor).unwrap(), "Items").unwrap(),
        &[item(2)]
    );
}

#[test]
fn region_overlay_refuses_absolute_timer_overflow_without_publishing_partial_regions() {
    for (directory, absolute) in [("refresh", SOURCE_TIME + 1), ("decay", SOURCE_TIME + 1)] {
        let holder = block("lootr:lootr_chest", ID, SEED);
        let source = staging_world(
            vec![inventory(11, None), inventory(22, Some(vec![item(7)]))],
            holder.clone(),
        );
        let dest = upgraded_world(vec![holder], i64::MAX);
        let timer = source
            .0
            .join(format!("data/lootr/ticking/{directory}/f0.dat"));
        gzip(
            &timer,
            timer_file(Some("f0"), vec![timer_row(ID, Tag::Long(absolute))]),
        );
        // A legitimate due timer of the other kind must not publish an
        // incomplete payload while this future deadline is unrepresentable.
        let due = if directory == "decay" {
            "refresh"
        } else {
            "decay"
        };
        gzip(
            &source.0.join(format!("data/lootr/ticking/{due}/f0.dat")),
            timer_file(Some("f0"), vec![timer_row(ID, Tag::Long(SOURCE_TIME))]),
        );
        copy_java_sidecars(&source.0, &dest.0);
        let (relative, _) = region::upgraded_address("minecraft:overworld", POS).unwrap();
        let destination_region = dest.0.join(relative);
        let before_clock = fs::read(dest.0.join("level.dat")).unwrap();
        let before_region = fs::read(&destination_region).unwrap();
        let before_timer = fs::read(&timer).unwrap();
        let output = Scratch::new();
        let overlay = output.0.join("overflow");
        let err = build_region_overlay(&source.0, &dest.0, &overlay, io::sink()).unwrap_err();
        assert!(err.contains("destination timer would overflow"), "{err}");
        assert!(!overlay.exists());
        assert_eq!(fs::read(dest.0.join("level.dat")).unwrap(), before_clock);
        assert_eq!(fs::read(destination_region).unwrap(), before_region);
        assert_eq!(fs::read(timer).unwrap(), before_timer);
    }
}

#[test]
fn region_overlay_rebases_deadlines_and_leaves_vanilla_and_both_inputs_unchanged() {
    let holder = block("lootr:lootr_chest", ID, SEED);
    let source = staging_world(
        vec![inventory(11, None), inventory(22, Some(vec![item(7)]))],
        holder.clone(),
    );
    let dest = upgraded_world(vec![holder], 1230);
    let refresh = source.0.join("data/lootr/ticking/refresh/f0.dat");
    let decay = source.0.join("data/lootr/ticking/decay/f0.dat");
    gzip(
        &refresh,
        timer_file(
            Some("f0"),
            vec![timer_row(ID, Tag::Long(SOURCE_TIME + 250))],
        ),
    );
    gzip(
        &decay,
        timer_file(Some("f0"), vec![timer_row(ID, Tag::Long(SOURCE_TIME - 9))]),
    );
    copy_java_sidecars(&source.0, &dest.0);
    let (source_relative, index) = region::address("minecraft:overworld", POS).unwrap();
    let (relative, upgraded_index) = region::upgraded_address("minecraft:overworld", POS).unwrap();
    assert_eq!(index, upgraded_index);
    assert_ne!(source_relative, relative);
    let inputs = [
        source.0.join(source_relative),
        source.0.join(format!("data/lootr/{}.dat", uuid_key(ID))),
        source.0.join("level.dat"),
        dest.0.join(&relative),
        dest.0.join("level.dat"),
    ];
    let before = inputs.clone().map(|p| fs::read(p).unwrap());
    let temp = Scratch::new();
    let output = temp.0.join("overlay");
    assert!(build_region_overlay(&source.0, &dest.0, &output, io::sink()).unwrap());
    assert_eq!(inputs.map(|p| fs::read(p).unwrap()), before);
    assert!(!output.join("level.dat").exists());
    let bytes = fs::read(output.join(&relative)).unwrap();
    assert_eq!(&bytes[..index * 4], &before[3][..index * 4]);
    assert_eq!(
        &bytes[index * 4 + 4..before[3].len()],
        &before[3][index * 4 + 4..]
    );
    let patched = region::Region::open(&output.canonicalize().unwrap(), &output.join(&relative))
        .unwrap()
        .chunk_version(index, horizon_core::version::DATA_VERSION)
        .unwrap();
    let updated = block_entity(&patched, POS).unwrap();
    assert_eq!(string(updated, "id").unwrap(), "lootr:personal_loot");
    assert_eq!(updated.get("lootr_table_seed"), Some(&Tag::Long(SEED)));
    assert_eq!(updated.get("lootr_refresh_at"), Some(&Tag::Long(1480)));
    assert_eq!(updated.get("lootr_decay_at"), Some(&Tag::Long(1230)));
    assert!(updated.get("Items").is_none());
    let owner = |id| updated.get(&format!("lootr_player_{id:032x}")).unwrap();
    assert_eq!(owner(11), &Tag::compound([] as [(&str, Tag); 0]));
    assert_eq!(
        int(
            owner(22).get("7").unwrap().get("components").unwrap(),
            "minecraft:damage"
        ),
        Ok(37)
    );
    let neighbor = [POS[0] - 1, POS[1], POS[2]];
    assert_eq!(
        block_state::at(&patched, neighbor).unwrap(),
        &text("minecraft:chest")
    );
    assert_eq!(
        list(block_entity(&patched, neighbor).unwrap(), "Items").unwrap(),
        &[item(2)]
    );
    assert!(build_region_overlay(&source.0, &dest.0, &output, io::sink()).is_err());
    assert_eq!(fs::read(output.join(&relative)).unwrap(), bytes);
}

#[test]
fn overlay_only_patches_the_saved_dimension_at_shared_coordinates() {
    let version = horizon_core::version::DATA_VERSION;
    let holder = block("lootr:lootr_chest", ID, SEED);
    let owners = vec![inventory(11, None), inventory(22, Some(vec![item(7)]))];
    let (overworld, _) = region::upgraded_address("minecraft:overworld", POS).unwrap();
    for (dimension, old_root, new_root) in [
        (
            "minecraft:the_nether",
            "DIM-1/region",
            "dimensions/minecraft/the_nether/region",
        ),
        (
            "minecraft:the_end",
            "DIM1/region",
            "dimensions/minecraft/the_end/region",
        ),
    ] {
        let source = staging_world(owners.clone(), holder.clone());
        let mut saved_claim = claim_file(owners.clone());
        *saved_claim
            .get_mut("data")
            .unwrap()
            .get_mut("dimension")
            .unwrap() = text(dimension);
        gzip(
            &source.0.join(format!("data/lootr/{}.dat", uuid_key(ID))),
            saved_claim,
        );
        let (java_region, index) = region::address(dimension, POS).unwrap();
        assert_eq!(java_region.parent(), Some(Path::new(old_root)));
        let source_path = source.0.join(&java_region);
        fs::create_dir_all(source_path.parent().unwrap()).unwrap();
        fs::rename(
            source
                .0
                .join("region")
                .join(java_region.file_name().unwrap()),
            source_path,
        )
        .unwrap();

        let destination = upgraded_world(vec![holder.clone()], 1230);
        let (target, slot) = region::upgraded_address(dimension, POS).unwrap();
        assert_eq!(index, slot);
        assert_eq!(target.parent(), Some(Path::new(new_root)));
        let destination_path = destination.0.join(&target);
        fs::create_dir_all(destination_path.parent().unwrap()).unwrap();
        fs::rename(destination.0.join(&overworld), &destination_path).unwrap();

        // Put an ordinary chest in the Overworld at the very same position.
        let coordinates = [POS[0].div_euclid(16), POS[2].div_euclid(16)];
        let mut control = upgraded_neighbor(coordinates, None);
        let Some(Tag::List(rows)) = control.get_mut("block_entities") else {
            unreachable!();
        };
        rows.push(Tag::compound([
            ("id", text("minecraft:chest")),
            ("x", Tag::Int(POS[0])),
            ("y", Tag::Int(POS[1])),
            ("z", Tag::Int(POS[2])),
            ("Items", Tag::List(vec![item(2)])),
        ]));
        write_region(&destination.0.join(&overworld), control);
        let vanilla = fs::read(destination.0.join(&overworld)).unwrap();
        let original = fs::read(&destination_path).unwrap();
        copy_java_sidecars(&source.0, &destination.0);
        let scratch = Scratch::new();
        let overlay = scratch.0.join("overlay");
        let fixture = scratch.0.join("fixture");
        assert!(build_region_overlay(&source.0, &destination.0, &overlay, io::sink()).unwrap());
        assert!(!overlay.join(&overworld).exists());
        assert_eq!(
            fixture_copy::create(&destination.0, &overlay, &fixture),
            Ok(1)
        );
        assert_eq!(fs::read(fixture.join(&overworld)).unwrap(), vanilla);
        assert_eq!(fs::read(destination_path).unwrap(), original);
        let root = fixture.canonicalize().unwrap();
        let chunk = region::Region::open(&root, &root.join(target))
            .unwrap()
            .chunk_version(slot, version)
            .unwrap();
        let entity = block_entity(&chunk, POS).unwrap();
        assert_eq!(string(entity, "id").as_deref(), Ok("lootr:personal_loot"));
        assert_eq!(entity.get("lootr_table_seed"), Some(&Tag::Long(SEED)));
        assert_eq!(
            entity.get(&format!("lootr_player_{:032x}", 11)),
            Some(&Tag::compound([] as [(&str, Tag); 0]))
        );
        assert_eq!(
            string(
                entity
                    .get(&format!("lootr_player_{:032x}", 22))
                    .unwrap()
                    .get("7")
                    .unwrap(),
                "id"
            )
            .as_deref(),
            Ok("minecraft:diamond_pickaxe")
        );
        assert!(
            entity.get("Items").is_none(),
            "private stock must not be copied into the shared inventory"
        );
        assert!(!fixture.join("data/lootr").exists());
    }
}

#[test]
fn overlay_verifies_exact_base_and_refuses_stale_replayed_or_damaged_inputs() {
    let holder = block("lootr:lootr_chest", ID, SEED);
    let source = staging_world(vec![inventory(11, Some(vec![item(7)]))], holder.clone());
    let dest = upgraded_world(vec![holder], 1230);
    let tmp = Scratch::new();
    let output = tmp.0.join("overlay");
    copy_java_sidecars(&source.0, &dest.0);
    assert!(build_region_overlay(&source.0, &dest.0, &output, io::sink()).unwrap());
    let (relative, _) = region::upgraded_address("minecraft:overworld", POS).unwrap();
    let base_level = fs::read(dest.0.join("level.dat")).unwrap();
    let base_region = fs::read(dest.0.join(&relative)).unwrap();
    let patched = output.join(&relative);
    let replacement = fs::read(&patched).unwrap();
    let manifest = output.join("OVERLAY.txt");
    let full_manifest = fs::read_to_string(&manifest).unwrap();

    let clone = Scratch::new();
    let level = clone.0.join("level.dat");
    let region = clone.0.join(&relative);
    fs::create_dir_all(region.parent().unwrap()).unwrap();
    fs::write(&level, &base_level).unwrap();
    fs::write(&region, &base_region).unwrap();
    fs::create_dir_all(clone.0.join(FIXTURE_GENERATOR).parent().unwrap()).unwrap();
    fs::copy(
        dest.0.join(FIXTURE_GENERATOR),
        clone.0.join(FIXTURE_GENERATOR),
    )
    .unwrap();
    copy_java_sidecars(&dest.0, &clone.0);
    let verify = || overlay_manifest::verify(&clone.0, &output);
    assert_eq!(verify(), Ok(1));
    assert_eq!(fs::read(&level).unwrap(), base_level);
    assert_eq!(fs::read(&region).unwrap(), base_region);
    assert_eq!(fs::read(&patched).unwrap(), replacement);

    fs::write(&level, [&base_level[..], &[0]].concat()).unwrap();
    assert!(verify().unwrap_err().contains("level.dat differs"));
    fs::write(&level, &base_level).unwrap();
    fs::write(&region, [&base_region[..], &[0]].concat()).unwrap();
    assert!(verify().unwrap_err().contains("base region differs"));
    fs::write(&region, &replacement).unwrap();
    assert!(verify().unwrap_err().contains("base region differs"));
    fs::write(&region, &base_region).unwrap();
    fs::write(&patched, &base_region).unwrap();
    assert!(verify().unwrap_err().contains("replacement region differs"));
    fs::remove_file(&patched).unwrap();
    assert!(verify().unwrap_err().contains("missing manifest-listed"));
    fs::write(&patched, &replacement).unwrap();
    let extra = patched.with_file_name("r.0.0.mca");
    fs::write(&extra, &replacement).unwrap();
    assert!(verify().unwrap_err().contains("unlisted path"));
    fs::remove_file(extra).unwrap();
    fs::write(&manifest, full_manifest.strip_suffix("end 1\n").unwrap()).unwrap();
    assert!(verify().unwrap_err().contains("incomplete"));
    fs::write(&manifest, full_manifest).unwrap();
    assert_eq!(verify(), Ok(1));
    #[cfg(unix)]
    {
        let alias_target = clone.0.join("level-original.dat");
        fs::rename(&level, &alias_target).unwrap();
        std::os::unix::fs::symlink(&alias_target, &level).unwrap();
        assert!(verify().unwrap_err().contains("aliased overlay target"));
    }
}

#[test]
fn staged_title_must_remain_the_same_literal_after_upgrade() {
    let named = |title: Tag| {
        let Tag::Compound(mut holder) = block("lootr:lootr_chest", ID, SEED) else {
            unreachable!()
        };
        holder.insert("CustomName".into(), title);
        Tag::Compound(holder)
    };
    let source_title = "Supply cache — Δ";
    let source_holder = named(text(r#"{"text":"Supply cache — Δ"}"#));
    let source = staging_world(
        vec![inventory(11, None), inventory(22, Some(vec![item(7)]))],
        source_holder,
    );
    let scratch = Scratch::new();

    for (label, holder) in [
        ("missing", block("lootr:lootr_chest", ID, SEED)),
        ("changed", named(text(r#"{"text":"Other cache"}"#))),
        (
            "styled",
            named(text(r#"{"text":"Supply cache — Δ","color":"gold"}"#)),
        ),
    ] {
        let dest = upgraded_world(vec![holder], 1230);
        copy_java_sidecars(&source.0, &dest.0);
        let output = scratch.0.join(label);
        let error = build_region_overlay(&source.0, &dest.0, &output, io::sink()).unwrap_err();
        assert!(error.contains("container title"), "{label}: {error}");
        assert!(!output.exists(), "{label}");
    }

    let dest = upgraded_world(vec![named(text(r#""Supply cache — \u0394""#))], 1230);
    copy_java_sidecars(&source.0, &dest.0);
    let output = scratch.0.join("valid");
    assert!(build_region_overlay(&source.0, &dest.0, &output, io::sink()).unwrap());
    let (region_path, index) = region::upgraded_address("minecraft:overworld", POS).unwrap();
    let patched = region::Region::open(&output.canonicalize().unwrap(), &output.join(region_path))
        .unwrap()
        .chunk_version(index, horizon_core::version::DATA_VERSION)
        .unwrap();
    let entity = block_entity(&patched, POS).unwrap();
    assert_eq!(entity.get("lootr_title"), Some(&text(source_title)));
    assert!(entity.get("CustomName").is_none());
}

#[test]
fn structured_or_ambiguous_java_names_are_not_flattened() {
    use horizon_core::nbt::JavaString;
    for json in [
        r#"{"text":"original","text":"override"}"#,
        r#"{"text":"plain","extra":[]}"#,
        r#"{"text":"plain","bold":true}"#,
        r#"{"translate":"container.chest"}"#,
        r#"{"selector":"@s"}"#,
        r#"{"text":7}"#,
        r#"["two","parts"]"#,
        r#""line\nbreak""#,
        r#"not json"#,
    ] {
        let Tag::Compound(mut holder) = block("lootr:lootr_chest", ID, SEED) else {
            unreachable!()
        };
        holder.insert("CustomName".into(), text(json));
        assert!(
            stage::validate_block(&Tag::Compound(holder)).is_err(),
            "{json}"
        );
    }
    let Tag::Compound(mut holder) = block("lootr:lootr_chest", ID, SEED) else {
        unreachable!()
    };
    holder.insert("CustomName".into(), Tag::String(JavaString(vec![0xd800])));
    assert!(stage::validate_block(&Tag::Compound(holder.clone())).is_err());
    let too_long = format!("\"{}\"", "Δ".repeat(257));
    holder.insert("CustomName".into(), text(&too_long));
    let world = staging_world(vec![inventory(11, None)], Tag::Compound(holder));
    let scratch = Scratch::new();
    let output = scratch.0.join("named.lootr-stage");
    let mut report = Vec::new();
    assert!(!stage_claims(&world.0, &output, &mut report).unwrap());
    assert!(!output.exists());
    assert!(!String::from_utf8_lossy(&report).contains('Δ'));
}

#[test]
fn overlay_rejects_changed_claims_and_timer_paths_before_writing_a_new_world() {
    let holder = block("lootr:lootr_chest", ID, SEED);
    let source = staging_world(
        vec![inventory(11, None), inventory(22, Some(vec![item(7)]))],
        holder.clone(),
    );
    let dest = upgraded_world(vec![holder], 1230);
    let scratch = Scratch::new();
    let overlay = scratch.0.join("overlay");
    let materialized = scratch.0.join("copied");
    let claim = format!("data/lootr/{}.dat", uuid_key(ID));
    let valid_claim = fs::read(source.0.join(&claim)).unwrap();
    let timer = "data/lootr/ticking/refresh/f0.dat";
    gzip(
        &source.0.join(timer),
        timer_file(Some("f0"), vec![timer_row(ID, Tag::Long(SOURCE_TIME + 12))]),
    );
    copy_java_sidecars(&source.0, &dest.0);

    // The block, region and level headers are still identical. Only the
    // personal claim in the purported offline upgrade changed.
    gzip(
        &dest.0.join(&claim),
        claim_file(vec![inventory(11, None), inventory(22, None)]),
    );
    let spent = fs::read(dest.0.join(&claim)).unwrap();
    assert!(
        build_region_overlay(&source.0, &dest.0, &overlay, io::sink())
            .unwrap_err()
            .contains("different Lootr sidecars")
    );
    assert!(!overlay.exists());
    assert_eq!(fs::read(dest.0.join(&claim)).unwrap(), spent);
    fs::write(dest.0.join(&claim), &valid_claim).unwrap();
    assert!(build_region_overlay(&source.0, &dest.0, &overlay, io::sink()).unwrap());
    assert_eq!(overlay_manifest::verify(&dest.0, &overlay), Ok(1));

    // Moving identical bytes between two relative paths changes the digest.
    let timer_path = dest.0.join(timer);
    let moved = timer_path.with_file_name("ff.dat");
    fs::rename(&timer_path, &moved).unwrap();
    assert!(
        overlay_manifest::verify(&dest.0, &overlay)
            .unwrap_err()
            .contains("sidecars differ")
    );
    assert!(
        fixture_copy::create(&dest.0, &overlay, &materialized)
            .unwrap_err()
            .contains("sidecars differ")
    );
    assert!(!materialized.exists());
    fs::rename(moved, timer_path).unwrap();
    assert_eq!(
        fixture_copy::create(&dest.0, &overlay, &materialized),
        Ok(1)
    );
    assert!(!materialized.join("data/lootr").exists());
    assert_eq!(fs::read(dest.0.join(&claim)).unwrap(), valid_claim);
}

#[test]
fn overlay_binds_the_upgraded_generator_even_when_claims_and_terrain_match() {
    let holder = block("lootr:lootr_chest", ID, SEED);
    let source = staging_world(vec![inventory(11, Some(vec![item(7)]))], holder.clone());
    let base = upgraded_world(vec![holder], 1230);
    copy_java_sidecars(&source.0, &base.0);
    let output = Scratch::new();
    let overlay = output.0.join("overlay");
    let fixture = output.0.join("fixture");
    let file = base.0.join(FIXTURE_GENERATOR);
    let original = fs::read(&file).unwrap();

    write_fixture_generator(&base.0, 17, true);
    let wrong = fs::read(&file).unwrap();
    assert_eq!(
        build_region_overlay(&source.0, &base.0, &overlay, io::sink()),
        Err("Java source and upgraded world have different generator seeds".into()),
    );
    assert!(!overlay.exists());
    assert_eq!(fs::read(&file).unwrap(), wrong);

    write_fixture_generator(&base.0, FIXTURE_WORLD_SEED, false);
    let wrong = fs::read(&file).unwrap();
    assert_eq!(
        build_region_overlay(&source.0, &base.0, &overlay, io::sink()),
        Err("Java source and upgraded world disagree on structure generation".into()),
    );
    assert!(!overlay.exists());
    assert_eq!(fs::read(&file).unwrap(), wrong);

    fs::write(&file, &original).unwrap();
    assert!(build_region_overlay(&source.0, &base.0, &overlay, io::sink()).unwrap());
    assert_eq!(overlay_manifest::verify(&base.0, &overlay), Ok(1));

    // Keep the seed unchanged but alter another generation setting. Its
    // exact upgraded file must be bound independently of level.dat.
    write_fixture_generator(&base.0, FIXTURE_WORLD_SEED, false);
    let modified = fs::read(&file).unwrap();
    assert_eq!(
        overlay_manifest::verify(&base.0, &overlay),
        Err("stopped base generator settings differ from the overlay input".into()),
    );
    assert!(fixture_copy::create(&base.0, &overlay, &fixture).is_err());
    assert!(!fixture.exists());
    assert_eq!(fs::read(&file).unwrap(), modified);

    fs::write(&file, &original).unwrap();
    assert_eq!(fixture_copy::create(&base.0, &overlay, &fixture), Ok(1));
    assert_eq!(fs::read(fixture.join(FIXTURE_GENERATOR)).unwrap(), original);

    let manifest = overlay.join("OVERLAY.txt");
    let current = fs::read_to_string(&manifest).unwrap();
    let legacy = current
        .lines()
        .filter(|line| !line.starts_with("generator "))
        .collect::<Vec<_>>()
        .join("\n")
        .replacen("overlay v4", "overlay v3", 1);
    fs::write(manifest, legacy).unwrap();
    assert_eq!(overlay_manifest::verify(&base.0, &overlay), Ok(1));
    let refused = output.0.join("legacy-fixture");
    assert_eq!(
        fixture_copy::create(&base.0, &overlay, &refused),
        Err("rebuild the overlay with a bound generator before materializing".into())
    );
    assert!(!refused.exists());
}

#[test]
fn overlay_accepts_structures_disabled_on_both_sides_and_refuses_ambiguous_settings() {
    let holder = block("lootr:lootr_chest", ID, SEED);
    let source = staging_world(vec![inventory(11, Some(vec![item(7)]))], holder.clone());
    let base = upgraded_world(vec![holder], 1230);
    copy_java_sidecars(&source.0, &base.0);
    let output = Scratch::new();
    let overlay = output.0.join("overlay");
    let file = source.0.join("level.dat");
    let world = source.0.canonicalize().unwrap();
    let original = saved(&world, &file).unwrap();
    write_fixture_generator(&base.0, FIXTURE_WORLD_SEED, false);

    for (key, value) in [
        ("generate_features", Tag::Byte(2)),
        ("generate_features", Tag::String("false".into())),
        ("generate_structures", Tag::Byte(0)),
    ] {
        let mut bad = original.clone();
        let Some(Tag::Compound(settings)) =
            bad.get_mut("Data").unwrap().get_mut("WorldGenSettings")
        else {
            panic!("missing synthetic Java generator settings");
        };
        settings.insert(key.into(), value);
        gzip(&file, bad);
        let unchanged = fs::read(&file).unwrap();
        assert!(
            build_region_overlay(&source.0, &base.0, &overlay, io::sink())
                .unwrap_err()
                .contains(key)
        );
        assert!(!overlay.exists());
        assert_eq!(fs::read(&file).unwrap(), unchanged);
    }
    let mut original = original;
    let setting = original
        .get_mut("Data")
        .unwrap()
        .get_mut("WorldGenSettings")
        .unwrap()
        .get_mut("generate_features")
        .unwrap();
    *setting = Tag::Byte(0);
    gzip(&file, original);
    assert_eq!(
        build_region_overlay(&source.0, &base.0, &overlay, io::sink()),
        Ok(true)
    );
    assert_eq!(overlay_manifest::verify(&base.0, &overlay), Ok(1));
}

#[test]
fn overlay_reads_the_hashed_snapshot_and_refuses_a_changed_input_before_publication() {
    let holder = block("lootr:lootr_chest", ID, SEED);
    let dest = upgraded_world(vec![holder], 1230);
    let base = dest.0.canonicalize().unwrap();
    let scratch = Scratch::new();
    let (relative, index) = region::upgraded_address("minecraft:overworld", POS).unwrap();
    let level = base.join("level.dat");
    let region_file = base.join(&relative);
    let original_level = fs::read(&level).unwrap();
    let (clock, base_level) = overlay::snapshot_clock(&base).unwrap();
    assert_eq!(clock, 1230);
    let (copy, mut snapshot, base_region) =
        overlay::snapshot_region(&base, &relative, &scratch.0.join("snapshot.mca")).unwrap();
    drop(copy);
    let manifest = overlay_manifest::Manifest {
        base_level,
        base_lootr: overlay_manifest::claim_tree(&base).unwrap(),
        base_generator: Some(
            overlay_manifest::fingerprint(File::open(base.join(FIXTURE_GENERATOR)).unwrap())
                .unwrap(),
        ),
        maps: None,
        regions: BTreeMap::from([(relative.clone(), (base_region, String::new()))]),
    };
    assert_eq!(manifest.verify_base(&base), Ok(()));

    let mut changed_level = saved(&base, &level).unwrap();
    *changed_level
        .get_mut("Data")
        .unwrap()
        .get_mut("Time")
        .unwrap() = Tag::Long(1270);
    gzip(&level, changed_level);
    let error = manifest.publish(&base, &scratch.0).unwrap_err();
    assert!(error.contains("level.dat differs"), "{error}");
    assert!(!scratch.0.join("OVERLAY.txt").exists());
    fs::write(&level, original_level).unwrap();

    let version = horizon_core::version::DATA_VERSION;
    let mut changed = region::Region::open(&base, &region_file)
        .unwrap()
        .chunk_version(index, version)
        .unwrap();
    let neighbor = [POS[0] - 1, POS[1], POS[2]];
    let Some(Tag::List(rows)) = changed.get_mut("block_entities") else {
        panic!("expected block entities");
    };
    let ordinary = rows
        .iter_mut()
        .find(|b| int(b, "x") == Ok(neighbor[0]))
        .unwrap();
    *ordinary.get_mut("Items").unwrap() = Tag::List(vec![item(1)]);
    write_region(&region_file, changed);

    let captured = snapshot.chunk_version(index, version).unwrap();
    assert_eq!(
        list(block_entity(&captured, neighbor).unwrap(), "Items").unwrap(),
        &[item(2)],
        "changed vanilla inventory must not enter the overlay's earlier snapshot"
    );
    let error = manifest.publish(&base, &scratch.0).unwrap_err();
    assert!(error.contains("base region differs"), "{error}");
    assert!(!scratch.0.join("OVERLAY.txt").exists());
}

#[test]
fn materialized_fixture_has_independent_vanilla_files_and_no_stale_claim_data() {
    let holder = block("lootr:lootr_chest", ID, SEED);
    let source = staging_world(vec![inventory(11, Some(vec![item(7)]))], holder.clone());
    let base = upgraded_world(vec![holder], 1230);
    let temp = Scratch::new();
    let overlay = temp.0.join("overlay");
    let output = temp.0.join("fixture");
    let (relative, _) = region::upgraded_address("minecraft:overworld", POS).unwrap();
    let ordinary = relative.with_file_name("r.1.1.mca");
    write_region_at(
        &base.0.join(&ordinary),
        upgraded_neighbor([32, 32], None),
        [32, 32],
    );
    copy_java_sidecars(&source.0, &base.0);
    fs::write(base.0.join("data/map_0.dat"), b"ordinary map").unwrap();
    fs::write(base.0.join("level.dat_old"), b"old level").unwrap();
    fs::write(base.0.join("session.lock"), b"stale lock").unwrap();
    assert!(build_region_overlay(&source.0, &base.0, &overlay, io::sink()).unwrap());

    let bytes = |root| {
        let mut all = BTreeMap::new();
        fixture_files(root, root, &mut all);
        all
    };
    let before = bytes(&base.0);
    let before_overlay = bytes(&overlay);
    assert!(fixture_copy::create(&base.0, &overlay, &source.0.join("nested")).is_err());
    assert!(!source.0.join("nested").exists());
    assert!(fixture_copy::create(&base.0, &overlay, &overlay.join("nested")).is_err());
    assert_eq!(fixture_copy::create(&base.0, &overlay, &output), Ok(1));
    let mut want = before.clone();
    for omitted in [
        format!("data/lootr/{}.dat", uuid_key(ID)),
        "level.dat_old".into(),
        "session.lock".into(),
    ] {
        assert!(want.remove(Path::new(&omitted)).is_some());
    }
    want.insert(relative.clone(), before_overlay[&relative].clone());
    assert_eq!(bytes(&output), want);
    assert!(fixture_copy::create(&base.0, &overlay, &output).is_err());
    assert_eq!(bytes(&output), want);
    assert!(fixture_copy::create(&output, &overlay, &temp.0.join("replayed")).is_err());
    assert!(!temp.0.join("replayed").exists());

    fs::write(output.join(&ordinary), b"changed after copy").unwrap();
    assert_eq!(bytes(&base.0), before);
    assert_eq!(bytes(&overlay), before_overlay);

    let collision = base.0.join(".lootr-level.dat.tmp");
    fs::write(&collision, b"ordinary source file").unwrap();
    let late_failure = temp.0.join("late-failure");
    assert!(fixture_copy::create(&base.0, &overlay, &late_failure).is_err());
    assert!(!late_failure.exists());
    assert_eq!(fs::read(&collision).unwrap(), b"ordinary source file");
    fs::remove_file(collision).unwrap();

    #[cfg(unix)]
    {
        let link = base.0.join("outside-link");
        std::os::unix::fs::symlink(&overlay, &link).unwrap();
        let failed = temp.0.join("failed");
        assert!(fixture_copy::create(&base.0, &overlay, &failed).is_err());
        assert!(!failed.exists());
    }
}

#[test]
fn all_outputs_refuse_to_write_inside_a_backup_only_world() {
    let holder = block("lootr:lootr_chest", ID, SEED);
    let source = staging_world(vec![inventory(11, Some(vec![item(7)]))], holder.clone());
    let base = upgraded_world(vec![holder], 1230);
    copy_java_sidecars(&source.0, &base.0);
    let temp = Scratch::new();
    let overlay = temp.0.join("overlay");
    assert!(build_region_overlay(&source.0, &base.0, &overlay, io::sink()).unwrap());

    let recovering = upgraded_world(vec![], 1200);
    let backup = recovering.0.join("level.dat_old");
    fs::rename(recovering.0.join("level.dat"), &backup).unwrap();
    let old = fs::read(&backup).unwrap();
    let nested = recovering.0.join("nested");
    fs::create_dir(&nested).unwrap();

    let stage = stage_claims(&source.0, &nested.join("claims.lootr-stage"), io::sink());
    let replacement = build_region_overlay(&source.0, &base.0, &nested.join("overlay"), io::sink());
    let playable = fixture_copy::create(&base.0, &overlay, &nested.join("fixture"));
    assert!(stage.is_err(), "{stage:?}");
    assert!(replacement.is_err(), "{replacement:?}");
    assert!(playable.is_err(), "{playable:?}");
    assert_eq!(fs::read_dir(&nested).unwrap().count(), 0);
    assert_eq!(fs::read(&backup).unwrap(), old);
    assert!(!recovering.0.join("level.dat").exists());
}

#[test]
fn sidecar_root_aliases_refuse_exports_and_verification_without_mutating_inputs() {
    let holder = block("lootr:lootr_chest", ID, SEED);
    let source = staging_world(vec![inventory(11, Some(vec![item(7)]))], holder.clone());
    let base = upgraded_world(vec![holder], 1230);
    copy_java_sidecars(&source.0, &base.0);
    let temp = Scratch::new();
    let overlay = temp.0.join("overlay");
    assert!(build_region_overlay(&source.0, &base.0, &overlay, io::sink()).unwrap());
    for (relative, alias) in [("data", "DATA"), ("data/lootr", "data/LOOTR")] {
        for world in [&source.0, &base.0] {
            let canonical = world.join(relative);
            let intermediate = canonical.with_extension("temporary");
            fs::rename(&canonical, &intermediate).unwrap();
            fs::rename(&intermediate, world.join(alias)).unwrap();
        }
        let snapshot = |path: &Path| {
            let mut files = BTreeMap::new();
            fixture_files(path, path, &mut files);
            files
        };
        let before = (snapshot(&source.0), snapshot(&base.0));
        let stage = temp.0.join("stage");
        let bad_overlay = temp.0.join("bad-overlay");
        let fixture = temp.0.join("fixture");
        for attempt in [
            audit(&source.0, io::sink()).map(|_| ()),
            stage_claims(&source.0, &stage, io::sink()).map(|_| ()),
            build_region_overlay(&source.0, &base.0, &bad_overlay, io::sink()).map(|_| ()),
            overlay_manifest::checked(&base.0, &overlay).map(|_| ()),
            fixture_copy::create(&base.0, &overlay, &fixture).map(|_| ()),
        ] {
            assert_eq!(
                attempt,
                Err("noncanonical Java Lootr sidecar directory".into())
            );
        }
        assert!(!stage.exists() && !bad_overlay.exists() && !fixture.exists());
        assert_eq!((snapshot(&source.0), snapshot(&base.0)), before);
        for world in [&source.0, &base.0] {
            let canonical = world.join(relative);
            let intermediate = canonical.with_extension("temporary");
            fs::rename(world.join(alias), &intermediate).unwrap();
            fs::rename(&intermediate, canonical).unwrap();
        }
    }
    assert_eq!(
        fixture_copy::create(&base.0, &overlay, &temp.0.join("clean")),
        Ok(1)
    );
}

#[cfg(unix)]
#[test]
fn an_added_windows_alias_cannot_hide_beside_the_exact_sidecar_directory() {
    let holder = block("lootr:lootr_chest", ID, SEED);
    let source = staging_world(vec![inventory(11, Some(vec![item(7)]))], holder.clone());
    let base = upgraded_world(vec![holder], 1230);
    copy_java_sidecars(&source.0, &base.0);
    let temp = Scratch::new();
    let overlay = temp.0.join("overlay");
    assert!(build_region_overlay(&source.0, &base.0, &overlay, io::sink()).unwrap());
    let alias = base.0.join("data/LOOTR. ");
    fs::create_dir(&alias).unwrap();
    fs::write(alias.join("owner.dat"), b"private sentinel").unwrap();
    let output = temp.0.join("fixture");
    assert_eq!(
        fixture_copy::create(&base.0, &overlay, &output),
        Err("noncanonical Java Lootr sidecar directory".into())
    );
    assert!(!output.exists());
    assert_eq!(
        fs::read(alias.join("owner.dat")).unwrap(),
        b"private sentinel"
    );
}

#[test]
fn materializer_never_copies_case_variants_of_backup_or_session_files() {
    let holder = block("lootr:lootr_chest", ID, SEED);
    let source = staging_world(vec![inventory(11, Some(vec![item(7)]))], holder.clone());
    let base = upgraded_world(vec![holder], 1230);
    copy_java_sidecars(&source.0, &base.0);
    let temp = Scratch::new();
    let overlay = temp.0.join("overlay");
    let output = temp.0.join("fixture");
    let backup = base.0.join("LEVEL.DAT_OLD");
    fs::copy(base.0.join("level.dat"), &backup).unwrap();
    fs::write(base.0.join("SESSION.LOCK"), b"input lock").unwrap();
    fs::write(base.0.join("ordinary.txt"), b"vanilla control").unwrap();
    assert!(build_region_overlay(&source.0, &base.0, &overlay, io::sink()).unwrap());
    assert_eq!(fixture_copy::create(&base.0, &overlay, &output), Ok(1));
    assert!(output.join("level.dat").is_file());
    assert!(!output.join("LEVEL.DAT_OLD").exists());
    assert!(!output.join("SESSION.LOCK").exists());
    assert_eq!(
        fs::read(output.join("ordinary.txt")).unwrap(),
        b"vanilla control"
    );
    assert_eq!(
        fs::read(&backup).unwrap(),
        fs::read(base.0.join("level.dat")).unwrap()
    );
    assert_eq!(
        fs::read(base.0.join("SESSION.LOCK")).unwrap(),
        b"input lock"
    );
}

fn upgraded_neighbor([x, z]: [i32; 2], unexpected: Option<&str>) -> Tag {
    let blocks = unexpected
        .filter(|&kind| kind != "orphan")
        .map(|kind| {
            let mut holder = block(kind, ID + 2, SEED);
            *holder.get_mut("x").unwrap() = Tag::Int(x * 16);
            *holder.get_mut("z").unwrap() = Tag::Int(z * 16);
            holder
        })
        .into_iter()
        .collect();
    let state = if unexpected.is_some() {
        "lootr:lootr_chest"
    } else {
        "minecraft:chest"
    };
    Tag::compound([
        ("DataVersion", Tag::Int(horizon_core::version::DATA_VERSION)),
        ("xPos", Tag::Int(x)),
        ("zPos", Tag::Int(z)),
        ("block_entities", Tag::List(blocks)),
        (
            "sections",
            Tag::List(vec![section(vec![text(state)], None)]),
        ),
    ])
}

#[test]
fn overlay_refuses_unverified_holders_in_unselected_chunks_and_dimensions() {
    let holder = block("lootr:lootr_chest", ID, SEED);
    let source = staging_world(vec![inventory(11, None)], holder.clone());
    let scratch = Scratch::new();
    let (relative, _) = region::upgraded_address("minecraft:overworld", POS).unwrap();
    for (location, kind) in [
        (relative.clone(), "lootr:personal_loot"),
        (relative.with_file_name("r.0.0.mca"), "orphan"),
        (
            PathBuf::from("dimensions/fixture/ruins/side/region/r.0.0.mca"),
            "lootr:lootr_chest",
        ),
    ] {
        let base = upgraded_world(vec![holder.clone()], 1230);
        copy_java_sidecars(&source.0, &base.0);
        let path = base.0.join(&location);
        if location == relative {
            let [x, z] = [POS[0].div_euclid(16) - 1, POS[2].div_euclid(16)];
            let index = (x.rem_euclid(32) + 32 * z.rem_euclid(32)) as usize;
            let mut file = fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&path)
                .unwrap();
            overlay::append_chunk(&mut file, index, &upgraded_neighbor([x, z], Some(kind)))
                .unwrap();
        } else {
            write_region_at(&path, upgraded_neighbor([0, 0], Some(kind)), [0, 0]);
        }
        let before = fs::read(&path).unwrap();
        let output = scratch.0.join("refused-overlay");
        let error = build_region_overlay(&source.0, &base.0, &output, io::sink())
            .expect_err("an orphan or extra holder outside staged chunks must refuse the overlay");
        assert!(error.contains("unverified Lootr"), "{error}");
        assert!(!output.exists());
        assert_eq!(fs::read(path).unwrap(), before);
    }
}

#[test]
fn materializer_refuses_unverified_terrain_added_after_overlay_publication() {
    let holder = block("lootr:lootr_chest", ID, SEED);
    let source = staging_world(vec![inventory(11, None)], holder.clone());
    let base = upgraded_world(vec![holder], 1230);
    copy_java_sidecars(&source.0, &base.0);
    let scratch = Scratch::new();
    let overlay = scratch.0.join("overlay");
    assert!(build_region_overlay(&source.0, &base.0, &overlay, io::sink()).unwrap());
    let extra = base.0.join("dimensions/minecraft/the_end/region/r.0.0.mca");
    write_region_at(
        &extra,
        upgraded_neighbor([0, 0], Some("lootr:lootr_chest")),
        [0, 0],
    );
    let before = fs::read(&extra).unwrap();
    let output = scratch.0.join("refused-fixture");
    let error = fixture_copy::create(&base.0, &overlay, &output)
        .expect_err("an unverified holder in the copied terrain must refuse a playable fixture");
    assert!(error.contains("unverified Lootr"), "{error}");
    assert!(!output.exists());
    assert_eq!(fs::read(extra).unwrap(), before);
}

#[test]
fn upgraded_entity_regions_refuse_lootr_passengers_but_copy_vanilla_storage() {
    let holder = block("lootr:lootr_chest", ID, SEED);
    let source = staging_world(vec![inventory(11, None)], holder.clone());
    let base = upgraded_world(vec![holder], 1230);
    copy_java_sidecars(&source.0, &base.0);
    let scratch = Scratch::new();
    let good_overlay = scratch.0.join("overlay");
    let (terrain, _) = region::upgraded_address("minecraft:overworld", POS).unwrap();
    let relative =
        Path::new("dimensions/lootr_qa/nested/test/entities").join(terrain.file_name().unwrap());
    let path = base.0.join(&relative);
    let chunk_pos = [POS[0].div_euclid(16), POS[2].div_euclid(16)];
    let ordinary = Tag::compound([
        ("id", text("minecraft:chest_minecart")),
        ("Items", Tag::List(vec![item(2)])),
    ]);
    let write = |actor| {
        let mut chunk = entity_chunk(chunk_pos, vec![actor]);
        *chunk.get_mut("DataVersion").unwrap() = Tag::Int(horizon_core::version::DATA_VERSION);
        write_region_at(&path, chunk, chunk_pos);
    };
    write(ordinary.clone());
    let ordinary_bytes = fs::read(&path).unwrap();
    assert!(build_region_overlay(&source.0, &base.0, &good_overlay, io::sink()).unwrap());
    let clean = scratch.0.join("clean-fixture");
    assert_eq!(fixture_copy::create(&base.0, &good_overlay, &clean), Ok(1));
    assert_eq!(fs::read(clean.join(relative)).unwrap(), ordinary_bytes);

    write(Tag::compound([
        ("id", text("minecraft:pig")),
        (
            "Passengers",
            Tag::List(vec![Tag::compound([
                ("id", text("minecraft:item_frame")),
                ("LootrId", tag_uuid(ID + 1)),
            ])]),
        ),
    ]));
    let stale_bytes = fs::read(&path).unwrap();
    let refused_overlay = scratch.0.join("refused-overlay");
    let refused_copy = scratch.0.join("refused-fixture");
    for result in [
        build_region_overlay(&source.0, &base.0, &refused_overlay, io::sink()).map(|_| ()),
        fixture_copy::create(&base.0, &good_overlay, &refused_copy).map(|_| ()),
    ] {
        let error =
            result.expect_err("an unexpected entity cannot pass as retained vanilla content");
        assert!(
            error.contains("Lootr entity needs separate migration"),
            "{error}"
        );
    }
    assert!(!refused_overlay.exists() && !refused_copy.exists());
    assert_eq!(fs::read(&path).unwrap(), stale_bytes);
}

#[test]
fn upgraded_terrain_refuses_a_lootr_entity_in_the_legacy_inline_list() {
    let holder = block("lootr:lootr_chest", ID, SEED);
    let source = staging_world(vec![inventory(11, None)], holder.clone());
    let base = upgraded_world(vec![holder], 1230);
    copy_java_sidecars(&source.0, &base.0);
    let scratch = Scratch::new();
    let (path, index) = region::upgraded_address("minecraft:overworld", POS).unwrap();
    let path = base.0.join(path);
    let root = base.0.canonicalize().unwrap();
    let mut chunk = region::Region::open(&root, &path)
        .unwrap()
        .chunk_version(index, horizon_core::version::DATA_VERSION)
        .unwrap();
    let Tag::Compound(fields) = &mut chunk else {
        unreachable!()
    };
    fields.insert(
        "entities".into(),
        Tag::List(vec![Tag::compound([("id", text("lootr:lootr_minecart"))])]),
    );
    write_region(&path, chunk);
    let output = scratch.0.join("overlay");
    let error = build_region_overlay(&source.0, &base.0, &output, io::sink()).unwrap_err();
    assert!(
        error.contains("Lootr entity needs separate migration"),
        "{error}"
    );
    assert!(!output.exists());
}

#[test]
fn materializer_checks_unchanged_slots_in_an_older_overlay_with_matching_hashes() {
    let holder = block("lootr:lootr_chest", ID, SEED);
    let source = staging_world(vec![inventory(11, None)], holder.clone());
    let base = upgraded_world(vec![holder], 1230);
    copy_java_sidecars(&source.0, &base.0);
    let scratch = Scratch::new();
    let overlay_dir = scratch.0.join("overlay");
    assert!(build_region_overlay(&source.0, &base.0, &overlay_dir, io::sink()).unwrap());
    let (base_root, overlay_root, mut manifest) =
        overlay_manifest::checked(&base.0, &overlay_dir).unwrap();
    let (relative, selected) = region::upgraded_address("minecraft:overworld", POS).unwrap();
    let replacement_path = overlay_root.join(&relative);
    let selected_chunk = region::Region::open(&overlay_root, &replacement_path)
        .unwrap()
        .chunk_version(selected, horizon_core::version::DATA_VERSION)
        .unwrap();

    // Reconstruct the old writer result: both files have the same retained
    // slot and only the selected slot points to a new record. The manifest
    // honestly hashes them, so hash validation alone cannot catch the holder.
    let [x, z] = [POS[0].div_euclid(16) - 1, POS[2].div_euclid(16)];
    let retained = (x.rem_euclid(32) + 32 * z.rem_euclid(32)) as usize;
    let path = base_root.join(&relative);
    let mut base_file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path)
        .unwrap();
    overlay::append_chunk(
        &mut base_file,
        retained,
        &upgraded_neighbor([x, z], Some("lootr:personal_loot")),
    )
    .unwrap();
    drop(base_file);
    fs::remove_file(&replacement_path).unwrap();
    let (mut file, _, original) =
        overlay::snapshot_region(&base_root, &relative, &replacement_path).unwrap();
    overlay::append_chunk(&mut file, selected, &selected_chunk).unwrap();
    drop(file);
    let replacement =
        overlay_manifest::fingerprint(fs::File::open(&replacement_path).unwrap()).unwrap();
    manifest.regions.insert(relative, (original, replacement));
    fs::remove_file(overlay_root.join("OVERLAY.txt")).unwrap();
    manifest.publish(&base_root, &overlay_root).unwrap();
    assert_eq!(overlay_manifest::verify(&base_root, &overlay_root), Ok(1));

    let output = scratch.0.join("refused-fixture");
    let error = fixture_copy::create(&base_root, &overlay_root, &output).unwrap_err();
    assert!(error.contains("unverified Lootr"), "{error}");
    assert!(!output.exists());
}

#[test]
fn materializer_refuses_non_lootr_changes_even_with_matching_overlay_hashes() {
    use std::io::{Seek, SeekFrom};
    let holder = block("lootr:lootr_chest", ID, SEED);
    let source = staging_world(
        vec![inventory(11, None), inventory(22, Some(vec![item(7)]))],
        holder.clone(),
    );
    let base = upgraded_world(vec![holder], 1230);
    copy_java_sidecars(&source.0, &base.0);
    let work = Scratch::new();
    let (relative, selected) = region::upgraded_address("minecraft:overworld", POS).unwrap();
    let ordinary_pos = [POS[0] - 1, POS[1], POS[2]];
    let ordinary_chunk = [POS[0].div_euclid(16) - 1, POS[2].div_euclid(16)];
    let ordinary_slot =
        (ordinary_chunk[0].rem_euclid(32) + 32 * ordinary_chunk[1].rem_euclid(32)) as usize;
    let base_path = base.0.join(&relative);
    let edit = |path: &Path| {
        fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .unwrap()
    };
    overlay::append_chunk(
        &mut edit(&base_path),
        ordinary_slot,
        &upgraded_neighbor(ordinary_chunk, None),
    )
    .unwrap();
    let base_bytes = fs::read(&base_path).unwrap();

    let clean_overlay = work.0.join("clean-overlay");
    assert_eq!(
        build_region_overlay(&source.0, &base.0, &clean_overlay, io::sink()),
        Ok(true)
    );
    let clean_world = work.0.join("clean-world");
    assert_eq!(
        fixture_copy::create(&base.0, &clean_overlay, &clean_world),
        Ok(1)
    );

    for (case, why) in [
        ("ordinary-items", "changed an ordinary block entity"),
        ("dropped-chunk", "existing chunk slots only"),
        ("rewritten-root", "changed non-Lootr terrain or metadata"),
        ("rewritten-timestamp", "rewrote original region timestamps"),
    ] {
        let path = work.0.join(case);
        assert_eq!(
            build_region_overlay(&source.0, &base.0, &path, io::sink()),
            Ok(true)
        );
        let (base_root, overlay_root, mut manifest) =
            overlay_manifest::checked(&base.0, &path).unwrap();
        let region_path = overlay_root.join(&relative);
        if case == "dropped-chunk" {
            let mut file = edit(&region_path);
            file.seek(SeekFrom::Start((ordinary_slot * 4) as u64))
                .unwrap();
            file.write_all(&[0; 4]).unwrap();
        } else if case == "rewritten-timestamp" {
            let mut file = edit(&region_path);
            file.seek(SeekFrom::Start(4096)).unwrap();
            file.write_all(&[base_bytes[4096] ^ 1]).unwrap();
        } else {
            let mut chunk = region::Region::open(&overlay_root, &region_path)
                .unwrap()
                .chunk_version(selected, horizon_core::version::DATA_VERSION)
                .unwrap();
            if case == "ordinary-items" {
                let Some(Tag::List(rows)) = chunk.get_mut("block_entities") else {
                    unreachable!()
                };
                let chest = rows
                    .iter_mut()
                    .find(|row| string(row, "id").as_deref() == Ok("minecraft:chest"))
                    .unwrap();
                assert_eq!(
                    ["x", "y", "z"].map(|axis| int(chest, axis).unwrap()),
                    ordinary_pos
                );
                *chest.get_mut("Items").unwrap() = Tag::List(vec![item(3)]);
            } else {
                let Tag::Compound(fields) = &mut chunk else {
                    unreachable!()
                };
                fields.insert("LastUpdate".into(), Tag::Long(1234));
            }
            // Reproduce the writer's region layout from the original base.
            fs::remove_file(&region_path).unwrap();
            let (mut file, _, _) =
                overlay::snapshot_region(&base_root, &relative, &region_path).unwrap();
            overlay::append_chunk(&mut file, selected, &chunk).unwrap();
        }
        manifest.regions.get_mut(&relative).unwrap().1 =
            overlay_manifest::fingerprint(File::open(&region_path).unwrap()).unwrap();
        fs::remove_file(path.join("OVERLAY.txt")).unwrap();
        manifest.publish(&base_root, &overlay_root).unwrap();
        assert_eq!(overlay_manifest::verify(&base_root, &overlay_root), Ok(1));
        let output = work.0.join(format!("refused-{case}"));
        let error = fixture_copy::create(&base_root, &overlay_root, &output).unwrap_err();
        assert!(error.contains(why), "{case}: {error}");
        assert!(!output.exists());
        assert_eq!(fs::read(&base_path).unwrap(), base_bytes);
    }
}

#[test]
fn overlay_refuses_unverified_lootr_holders_in_a_touched_destination_chunk() {
    let holder = block("lootr:lootr_chest", ID, SEED);
    let source = staging_world(vec![inventory(11, None)], holder.clone());
    let scratch = Scratch::new();
    let output = scratch.0.join("overlay");
    let (relative, index) = region::upgraded_address("minecraft:overworld", POS).unwrap();
    let version = horizon_core::version::DATA_VERSION;

    for unexpected in [Some("lootr:personal_loot"), Some("lootr:lootr_chest"), None] {
        let mut entities = vec![holder.clone()];
        if let Some(kind) = unexpected {
            let mut other = block(kind, ID + 2, SEED);
            *other.get_mut("x").unwrap() = Tag::Int(POS[0] - 2);
            entities.push(other);
        }
        let destination = upgraded_world(entities, 1230);
        copy_java_sidecars(&source.0, &destination.0);
        let path = destination.0.join(&relative);
        if unexpected.is_none() {
            let world = destination.0.canonicalize().unwrap();
            let mut region = region::Region::open(&world, &path).unwrap();
            let mut chunk = region.chunk_version(index, version).unwrap();
            let Some(Tag::List(sections)) = chunk.get_mut("sections") else {
                panic!("expected sections");
            };
            let Some(Tag::LongArray(data)) =
                sections[0].get_mut("block_states").unwrap().get_mut("data")
            else {
                panic!("expected packed palette");
            };
            // Place a second Lootr state next to the target without adding a
            // block entity or sidecar for it.
            data[223] |= 1_i64 << 52;
            write_region(&path, chunk);
        }

        let before = fs::read(&path).unwrap();
        let error = build_region_overlay(&source.0, &destination.0, &output, io::sink())
            .expect_err("a mixed or orphaned destination must not publish an overlay");
        assert!(error.contains("unverified Lootr"), "{error}");
        assert!(!output.exists());
        assert_eq!(fs::read(path).unwrap(), before);
    }
}

#[test]
fn region_overlay_refuses_the_wrong_or_already_migrated_destination() {
    let holder = block("lootr:lootr_chest", ID, SEED);
    let source = staging_world(vec![inventory(11, None)], holder.clone());
    let temp = Scratch::new();
    for (wrong, error) in [
        (block("lootr:lootr_chest", ID + 2, SEED), "UUID mismatch"),
        (block("lootr:personal_loot", ID, SEED), "already contains"),
        (block("minecraft:chest", ID, SEED), "UUID mismatch"),
    ] {
        let world = upgraded_world(vec![wrong], 1230);
        copy_java_sidecars(&source.0, &world.0);
        let output = temp.0.join("overlay");
        let error_actual =
            build_region_overlay(&source.0, &world.0, &output, io::sink()).unwrap_err();
        assert!(error_actual.contains(error), "{error_actual}");
        assert!(!output.exists());
    }
    let dest = upgraded_world(vec![holder], 1230);
    assert!(build_region_overlay(&source.0, &dest.0, &dest.0.join("overlay"), io::sink()).is_err());
    assert!(!dest.0.join("overlay").exists());
    assert!(
        build_region_overlay(&source.0, &source.0, &temp.0.join("overlay"), io::sink()).is_err()
    );
    copy_java_sidecars(&source.0, &dest.0);
    let unrelated_world = upgraded_world(vec![], 1230);
    let nested_output = unrelated_world.0.join("overlay");
    assert!(
        build_region_overlay(&source.0, &dest.0, &nested_output, io::sink())
            .unwrap_err()
            .contains("outside all world directories")
    );
    assert!(!nested_output.exists());
}

#[test]
#[ignore = "requires an executable linked to the pinned Horizon DataFixer"]
fn pinned_offline_datafix_then_lootr_overlay() {
    let executable =
        std::env::var_os("LOOTR_FIXTURE_DATAFIXER").expect("set LOOTR_FIXTURE_DATAFIXER");
    let holder = block("lootr:lootr_chest", ID, SEED);
    let expected_bottles = ominous_bottle(Tag::Int(3), 3);
    let Tag::Compound(mut java_bottles) = expected_bottles.clone() else {
        unreachable!()
    };
    java_bottles.insert("Slot".into(), Tag::Byte(13));
    let source = staging_world(
        vec![
            inventory(11, None),
            inventory(
                22,
                Some(vec![
                    item(7),
                    treasure_map(17, 192.0, -64.0),
                    Tag::Compound(java_bottles),
                ]),
            ),
        ],
        holder.clone(),
    );
    let mut chunk = chunk_tag(vec![holder]);
    let Tag::Compound(fields) = &mut chunk else {
        unreachable!()
    };
    fields.insert("Status".into(), text("minecraft:full"));
    fields.insert("yPos".into(), Tag::Int(-4));
    fields.insert("InhabitedTime".into(), Tag::Long(0));
    fields.insert("LastUpdate".into(), Tag::Long(SOURCE_TIME));

    // A mixed palette makes the real DataFixer handle both a Java Lootr
    // state and an ordinary state. No hand-written 26.3 fixture is used.
    let mut words = vec![0_i64; 256];
    words[223] = 1_i64 << 60;
    fields.insert(
        "sections".into(),
        Tag::List(vec![section(
            vec![
                state("minecraft:stone", &[]),
                chest_state("lootr:lootr_chest", "single"),
            ],
            Some(words),
        )]),
    );
    let (source_region, _) = region::address("minecraft:overworld", POS).unwrap();
    write_region(&source.0.join(&source_region), chunk);
    gzip(&source.0.join("data/map_17.dat"), map_data(VERSION, 31));
    gzip(
        &source.0.join("data/idcounts.dat"),
        map_counter(VERSION, 19),
    );
    let input_files = [
        source.0.join("level.dat"),
        source.0.join("data/map_17.dat"),
        source.0.join("data/idcounts.dat"),
        source.0.join(&source_region),
        source.0.join(format!("data/lootr/{}.dat", uuid_key(ID))),
    ];
    let before = input_files.clone().map(|p| fs::read(p).unwrap());

    let upgraded = Scratch::new();
    for file in &input_files {
        let dest = upgraded.0.join(file.strip_prefix(&source.0).unwrap());
        fs::create_dir_all(dest.parent().unwrap()).unwrap();
        fs::copy(file, dest).unwrap();
    }
    let result = std::process::Command::new(executable)
        .arg(&upgraded.0)
        .output()
        .expect("start the pinned offline DataFixer");
    assert!(
        result.status.success(),
        "offline DataFixer failed: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    println!("{}", String::from_utf8_lossy(&result.stdout));
    assert_eq!(input_files.map(|p| fs::read(p).unwrap()), before);

    let (relative, index) = region::upgraded_address("minecraft:overworld", POS).unwrap();
    let fixed_region = upgraded.0.join(&relative);
    let fixed_bytes = fs::read(&fixed_region).unwrap();
    let fixed = region::Region::open(&upgraded.0.canonicalize().unwrap(), &fixed_region)
        .unwrap()
        .chunk_version(index, horizon_core::version::DATA_VERSION)
        .unwrap();
    let scratch = Scratch::new();
    let output = scratch.0.join("overlay");
    let mut report = Vec::new();
    let completed = build_region_overlay(&source.0, &upgraded.0, &output, &mut report);
    assert_eq!(completed, Ok(true), "{}", String::from_utf8_lossy(&report));
    assert_eq!(fs::read(fixed_region).unwrap(), fixed_bytes);
    let patched = region::Region::open(&output.canonicalize().unwrap(), &output.join(relative))
        .unwrap()
        .chunk_version(index, horizon_core::version::DATA_VERSION)
        .unwrap();
    let entity = block_entity(&patched, POS).unwrap();
    assert_eq!(string(entity, "id").unwrap(), "lootr:personal_loot");
    let one = entity.get(&format!("lootr_player_{:032x}", 11)).unwrap();
    let two = entity.get(&format!("lootr_player_{:032x}", 22)).unwrap();
    assert_eq!(one, &Tag::compound([] as [(&str, Tag); 0]));
    assert!(entity.get("Items").is_none());
    assert_eq!(
        int(
            two.get("12").unwrap().get("components").unwrap(),
            "minecraft:map_id"
        ),
        Ok(17)
    );
    assert_eq!(
        string(two.get("12").unwrap(), "id"),
        Ok("minecraft:buried_treasure_map".into())
    );
    assert_eq!(overlay_manifest::verify(&upgraded.0, &output), Ok(1));
    assert_eq!(
        saved_map(&upgraded.0, Path::new("data/minecraft/maps/17.dat")),
        map_data(VERSION, 31).get("data").unwrap().clone()
    );
    assert_eq!(two.get("13"), Some(&expected_bottles));
    let migrated_bottles = two.get("13").unwrap();
    println!(
        "LOOTR_FIXTURE_OMINOUS={},{},{}",
        string(migrated_bottles, "id").unwrap(),
        int(migrated_bottles, "count").unwrap(),
        int(migrated_bottles.get("components").unwrap(), AMPLIFIER).unwrap()
    );
    let stack = two.get("7").unwrap();
    assert_eq!(string(stack, "id").unwrap(), "minecraft:diamond_pickaxe");
    assert_eq!(
        int(stack.get("components").unwrap(), "minecraft:damage"),
        Ok(37)
    );
    let neighbor = [POS[0] - 1, POS[1], POS[2]];
    let before_overlay = block_state::at(&fixed, neighbor).unwrap();
    assert!(
        before_overlay == &text("minecraft:stone")
            || string(before_overlay, "id") == Ok("minecraft:stone".into())
    );
    assert_eq!(block_state::at(&patched, neighbor).unwrap(), before_overlay);
}

#[test]
fn portable_items_use_their_specific_stack_bounds() {
    let mut seen = std::collections::BTreeSet::new();
    for &(name, cap) in stage::PORTABLE_STACK_LIMITS {
        assert!(seen.insert(name));
        for count in [0, 1, cap, cap + 1] {
            let tag = Tag::compound([("id", text(name)), ("count", Tag::Int(count))]);
            assert_eq!(
                stage::portable_stack(&tag).is_ok(),
                (1..=cap).contains(&count),
                "{name}"
            );
        }
    }
}

const MINESHAFT_SAMPLE: &[(&str, i32)] = &[
    ("minecraft:activator_rail", 64),
    ("minecraft:detector_rail", 64),
    ("minecraft:glow_berries", 64),
    ("minecraft:iron_pickaxe", 1),
    ("minecraft:lapis_lazuli", 64),
    ("minecraft:powered_rail", 64),
    ("minecraft:rail", 64),
    ("minecraft:torch", 64),
];

const DESERT_PYRAMID_SAMPLE: &[(&str, i32)] = &[
    ("minecraft:dune_armor_trim_smithing_template", 64),
    ("minecraft:sand", 64),
    ("minecraft:spider_eye", 64),
];
const BURIED_TREASURE_SAMPLE: &[(&str, i32)] = &[
    ("minecraft:cooked_cod", 64),
    ("minecraft:cooked_salmon", 64),
    ("minecraft:heart_of_the_sea", 64),
    ("minecraft:iron_sword", 1),
    ("minecraft:leather_chestplate", 1),
    ("minecraft:potion", 1),
    ("minecraft:prismarine_crystals", 64),
    ("minecraft:tnt", 64),
];
const SHIPWRECK_MAP_SAMPLE: &[(&str, i32)] = &[
    ("minecraft:compass", 64),
    ("minecraft:map", 64),
    ("minecraft:clock", 64),
    ("minecraft:paper", 64),
    ("minecraft:feather", 64),
    ("minecraft:book", 64),
    ("minecraft:coast_armor_trim_smithing_template", 64),
];

const SHIPWRECK_SUPPLY_SAMPLE: &[(&str, i32)] = &[
    ("minecraft:bamboo", 64),
    ("minecraft:carrot", 64),
    ("minecraft:coast_armor_trim_smithing_template", 64),
    ("minecraft:moss_block", 64),
    ("minecraft:paper", 64),
    ("minecraft:poisonous_potato", 64),
    ("minecraft:potato", 64),
    ("minecraft:pumpkin", 64),
    ("minecraft:suspicious_stew", 1),
    ("minecraft:leather_helmet", 1),
    ("minecraft:leather_chestplate", 1),
    ("minecraft:leather_leggings", 1),
    ("minecraft:leather_boots", 1),
];

const SHIPWRECK_ARMOR_ENCHANTS: &[(&str, &str, i32, bool)] = &[
    (
        "minecraft:leather_helmet",
        "minecraft:aqua_affinity",
        1,
        false,
    ),
    ("minecraft:leather_chestplate", "minecraft:thorns", 3, true),
    (
        "minecraft:leather_leggings",
        "minecraft:projectile_protection",
        4,
        false,
    ),
    (
        "minecraft:leather_boots",
        "minecraft:feather_falling",
        4,
        false,
    ),
];

fn java_applied_enchant_stack(id: &str, enchantments: &[(&str, i32)], hidden: bool) -> Tag {
    Tag::compound([
        ("id", text(id)),
        ("count", Tag::Int(1)),
        (
            "components",
            Tag::compound([(
                "minecraft:enchantments",
                Tag::compound([
                    (
                        "levels",
                        Tag::Compound(
                            enchantments
                                .iter()
                                .map(|&(key, level)| (key.into(), Tag::Int(level)))
                                .collect(),
                        ),
                    ),
                    ("show_in_tooltip", Tag::Byte(i8::from(!hidden))),
                ]),
            )]),
        ),
    ])
}

fn horizon_single_enchant_stack(id: &str, enchantment: &str, level: i32, hidden: bool) -> Tag {
    let mut stack = plain_stack(id, 1);
    let mut parts = Compound::from([(
        "minecraft:enchantments".into(),
        Tag::compound([(enchantment, Tag::Int(level))]),
    )]);
    if hidden {
        parts.insert(
            "minecraft:tooltip_display".into(),
            Tag::compound([
                ("hide_tooltip", Tag::Byte(0)),
                (
                    "hidden_components",
                    Tag::List(vec![text("minecraft:enchantments")]),
                ),
            ]),
        );
    }
    let Tag::Compound(fields) = &mut stack else {
        unreachable!();
    };
    fields.insert("components".into(), Tag::Compound(parts));
    stack
}

#[test]
fn shipwreck_leather_preserves_compatible_single_enchantments_only() {
    for (id, enchantment, level, hidden) in [
        (
            "minecraft:leather_helmet",
            "minecraft:aqua_affinity",
            1,
            false,
        ),
        ("minecraft:leather_chestplate", "minecraft:thorns", 3, true),
        (
            "minecraft:leather_leggings",
            "minecraft:projectile_protection",
            4,
            false,
        ),
        (
            "minecraft:leather_boots",
            "minecraft:feather_falling",
            4,
            false,
        ),
        (
            "minecraft:leather_boots",
            "minecraft:frost_walker",
            2,
            false,
        ),
        (
            "minecraft:leather_leggings",
            "minecraft:binding_curse",
            1,
            false,
        ),
    ] {
        let plain = plain_stack(id, 1);
        assert_eq!(stage::portable_stack(&plain), Ok(plain));
        let valid = java_applied_enchant_stack(id, &[(enchantment, level)], hidden);
        assert_eq!(
            stage::portable_stack(&valid),
            Ok(horizon_single_enchant_stack(id, enchantment, level, hidden)),
            "{id}: {enchantment}"
        );
        let mut stacked = valid.clone();
        *stacked.get_mut("count").unwrap() = Tag::Int(2);
        assert!(stage::portable_stack(&stacked).is_err());
    }
    let chestplate = "minecraft:leather_chestplate";
    for enchantments in [
        &[("minecraft:feather_falling", 1)][..],
        &[("minecraft:respiration", 1)],
        &[("minecraft:thorns", 4)],
        &[("fixture:thorns", 1)],
        &[("minecraft:sharpness", 1)],
        &[("minecraft:thorns", 1), ("minecraft:protection", 1)],
    ] {
        assert!(
            stage::portable_stack(&java_applied_enchant_stack(chestplate, enchantments, false))
                .is_err()
        );
    }
    assert!(
        stage::portable_stack(&java_applied_enchant_stack(
            "minecraft:leather_boots",
            &[("minecraft:soul_speed", 1)],
            false
        ))
        .is_err()
    );
    let mut altered = java_applied_enchant_stack(chestplate, &[("minecraft:thorns", 1)], false);
    let Some(Tag::Compound(components)) = altered.get_mut("components") else {
        unreachable!();
    };
    components.insert("minecraft:dyed_color".into(), Tag::Int(0x01336699));
    assert!(stage::portable_stack(&altered).is_err());
}

const DYED_CHESTPLATE: &str = "minecraft:leather_chestplate";
const DYE_RGB: i32 = 0x336699;

fn dyed_chestplate(java: bool, dye_hidden: bool, enchant_hidden: bool) -> Tag {
    let mut armor = if java {
        java_applied_enchant_stack(
            DYED_CHESTPLATE,
            &[("minecraft:protection", 2)],
            enchant_hidden,
        )
    } else {
        horizon_single_enchant_stack(DYED_CHESTPLATE, "minecraft:protection", 2, enchant_hidden)
    };
    let Some(Tag::Compound(parts)) = armor.get_mut("components") else {
        unreachable!()
    };
    parts.insert("minecraft:damage".into(), Tag::Int(37));
    let dye = if java {
        Tag::compound([
            ("rgb", Tag::Int(DYE_RGB)),
            ("show_in_tooltip", Tag::Byte(i8::from(!dye_hidden))),
        ])
    } else {
        Tag::Int(DYE_RGB)
    };
    parts.insert("minecraft:dyed_color".into(), dye);
    if !java && dye_hidden {
        let mut hidden = Vec::new();
        if enchant_hidden {
            hidden.push(text("minecraft:enchantments"));
        }
        hidden.push(text("minecraft:dyed_color"));
        parts.insert(
            "minecraft:tooltip_display".into(),
            Tag::compound([
                ("hide_tooltip", Tag::Byte(0)),
                ("hidden_components", Tag::List(hidden)),
            ]),
        );
    }
    armor
}

#[test]
fn leather_dye_and_enchantment_hide_independently() {
    for dye in [false, true] {
        for enchant in [false, true] {
            assert_eq!(
                stage::portable_stack(&dyed_chestplate(true, dye, enchant)),
                Ok(dyed_chestplate(false, dye, enchant))
            );
        }
    }
    let mut shorthand = dyed_chestplate(true, false, false);
    *shorthand
        .get_mut("components")
        .unwrap()
        .get_mut("minecraft:dyed_color")
        .unwrap() = Tag::Int(DYE_RGB);
    assert_eq!(
        stage::portable_stack(&shorthand),
        Ok(dyed_chestplate(false, false, false))
    );
}

#[test]
fn leather_refuses_malformed_dyes_and_each_items_broken_damage() {
    for (piece, cap) in [
        ("boots", 65),
        ("helmet", 55),
        ("chestplate", 80),
        ("leggings", 75),
    ] {
        let id = format!("minecraft:leather_{piece}");
        let sample = |wear| {
            Tag::compound([
                ("id", text(&id)),
                ("count", Tag::Int(1)),
                (
                    "components",
                    Tag::compound([
                        ("minecraft:damage", Tag::Int(wear)),
                        ("minecraft:dyed_color", Tag::Int(0xffffff)),
                    ]),
                ),
            ])
        };
        let valid = sample(cap - 1);
        assert_eq!(stage::portable_stack(&valid), Ok(valid));
        assert!(stage::portable_stack(&sample(cap)).is_err());
        assert!(stage::portable_stack(&sample(-1)).is_err());
    }
    for dye in [
        Tag::Int(-1),
        Tag::Int(0x1000000),
        text("#336699"),
        Tag::Byte(1),
        Tag::compound([("rgb", Tag::Int(4)), ("show_in_tooltip", Tag::Byte(2))]),
        Tag::compound([("rgb", Tag::Int(4)), ("extra", Tag::Int(1))]),
        Tag::compound([("show_in_tooltip", Tag::Byte(0))]),
    ] {
        let mut invalid = dyed_chestplate(true, false, false);
        *invalid
            .get_mut("components")
            .unwrap()
            .get_mut("minecraft:dyed_color")
            .unwrap() = dye;
        assert!(stage::portable_stack(&invalid).is_err());
    }
}

const RUIN_BIG_SAMPLE: &[(&str, i32)] = &[
    ("minecraft:gold_nugget", 64),
    ("minecraft:golden_helmet", 1),
    ("minecraft:fishing_rod", 1),
];
const RUIN_SMALL_SAMPLE: &[(&str, i32)] = &[
    ("minecraft:stone_axe", 1),
    ("minecraft:golden_helmet", 1),
    ("minecraft:fishing_rod", 1),
];

const OUTPOST_SAMPLE: &[(&str, i32)] = &[
    ("minecraft:arrow", 64),
    ("minecraft:crossbow", 1),
    ("minecraft:dark_oak_log", 64),
    ("minecraft:experience_bottle", 64),
    ("minecraft:goat_horn", 1),
    ("minecraft:sentry_armor_trim_smithing_template", 64),
    ("minecraft:tripwire_hook", 64),
];
const FORTRESS_SAMPLE: &[(&str, i32)] = &[
    ("minecraft:flint_and_steel", 1),
    ("minecraft:golden_chestplate", 1),
    ("minecraft:golden_sword", 1),
    ("minecraft:nether_wart", 64),
    ("minecraft:rib_armor_trim_smithing_template", 64),
];

const STRONGHOLD_LIBRARY_SAMPLE: &[(&str, i32)] = &[
    ("minecraft:book", 64),
    ("minecraft:paper", 64),
    ("minecraft:map", 64),
    ("minecraft:compass", 64),
    ("minecraft:eye_armor_trim_smithing_template", 64),
];
const STRONGHOLD_CORRIDOR_SAMPLE: &[(&str, i32)] = &[
    ("minecraft:ender_pearl", 16),
    ("minecraft:eye_armor_trim_smithing_template", 64),
];
const TRIAL_ENTRANCE_SAMPLE: &[(&str, i32)] = &[
    ("minecraft:trial_key", 1),
    ("minecraft:stick", 5),
    ("minecraft:wooden_axe", 1),
    ("minecraft:honeycomb", 8),
    ("minecraft:arrow", 10),
];

const TRIAL_INTERSECTION_CHEST_SAMPLE: &[(&str, i32)] = &[
    ("minecraft:diamond_block", 1),
    ("minecraft:emerald_block", 3),
    ("minecraft:diamond_axe", 1),
    ("minecraft:diamond_pickaxe", 1),
    ("minecraft:diamond", 2),
    ("minecraft:cake", 1),
    ("minecraft:cake", 1),
    ("minecraft:cake", 1),
    ("minecraft:cake", 1),
    ("minecraft:amethyst_shard", 20),
    ("minecraft:iron_block", 2),
];

#[test]
fn trial_intersection_chest_preserves_plain_stack_limits_and_refuses_edited_cake() {
    for &(id, count) in TRIAL_INTERSECTION_CHEST_SAMPLE {
        let plain = plain_stack(id, count);
        assert_eq!(stage::portable_stack(&plain), Ok(plain));
    }
    for (id, count) in [
        ("minecraft:cake", 2),
        ("minecraft:diamond_block", 65),
        ("minecraft:emerald_block", 65),
    ] {
        assert!(stage::portable_stack(&plain_stack(id, count)).is_err());
    }
    let partial_cake = Tag::compound([
        ("id", text("minecraft:cake")),
        ("count", Tag::Int(1)),
        (
            "components",
            Tag::compound([(
                "minecraft:block_state",
                Tag::compound([("bites", text("3"))]),
            )]),
        ),
    ]);
    assert!(stage::portable_stack(&partial_cake).is_err());
}

const TRIAL_INTERSECTION_BARREL_SAMPLE: &[(&str, i32)] = &[
    ("minecraft:diamond_axe", 1),
    ("minecraft:diamond_pickaxe", 1),
    ("minecraft:diamond", 3),
    ("minecraft:compass", 1),
    ("minecraft:bucket", 2),
    ("minecraft:golden_axe", 1),
    ("minecraft:golden_pickaxe", 1),
    ("minecraft:bamboo_planks", 15),
    ("minecraft:baked_potato", 10),
];

fn worn_tool(mut item: Tag, damage: i32) -> Tag {
    let Tag::Compound(stack) = &mut item else {
        unreachable!();
    };
    let Tag::Compound(patch) = stack
        .entry("components".into())
        .or_insert_with(|| Tag::Compound(Compound::new()))
    else {
        unreachable!();
    };
    patch.insert("minecraft:damage".into(), Tag::Int(damage));
    item
}

fn trial_intersection_axe_pair(damage: i32, hidden: bool) -> (Tag, Tag) {
    let id = "minecraft:diamond_axe";
    let sharpness = "minecraft:sharpness";
    (
        worn_tool(
            java_applied_enchant_stack(id, &[(sharpness, 5)], hidden),
            damage,
        ),
        worn_tool(
            horizon_single_enchant_stack(id, sharpness, 5, hidden),
            damage,
        ),
    )
}

#[test]
fn trial_intersection_axe_keeps_wear_and_legal_enchantments_only() {
    for (damage, hidden) in [(1000, false), (1560, true)] {
        let (input, expected) = trial_intersection_axe_pair(damage, hidden);
        assert_eq!(stage::portable_stack(&input), Ok(expected));
    }
    for damage in [-1, 1561] {
        assert!(stage::portable_stack(&trial_intersection_axe_pair(damage, false).0).is_err());
    }
    let id = "minecraft:diamond_axe";
    assert!(stage::portable_stack(&plain_stack(id, 2)).is_err());
    for levels in [
        &[("minecraft:sharpness", 6)][..],
        &[("minecraft:looting", 1)],
        &[("minecraft:sharpness", 1), ("minecraft:smite", 1)],
        &[("minecraft:silk_touch", 1), ("minecraft:fortune", 1)],
    ] {
        assert!(
            stage::portable_stack(&worn_tool(
                java_applied_enchant_stack(id, levels, false),
                1000
            ))
            .is_err()
        );
    }
}

#[test]
fn trial_entrance_accepts_plain_loot_and_refuses_unverified_components() {
    for &(id, count) in TRIAL_ENTRANCE_SAMPLE {
        let plain = plain_stack(id, count);
        assert_eq!(stage::portable_stack(&plain), Ok(plain));
    }
    assert!(stage::portable_stack(&plain_stack("minecraft:wooden_axe", 2)).is_err());
    assert!(stage::portable_stack(&plain_stack("minecraft:trial_key", 65)).is_err());
    for id in ["minecraft:wooden_axe", "minecraft:trial_key"] {
        let item = Tag::compound([
            ("id", text(id)),
            ("count", Tag::Int(1)),
            (
                "components",
                Tag::compound([("minecraft:damage", Tag::Int(8))]),
            ),
        ]);
        assert!(stage::portable_stack(&item).is_err());
    }
}

const TRIAL_CORRIDOR_SAMPLE: &[(&str, i32)] = &[
    ("minecraft:iron_axe", 1),
    ("minecraft:honeycomb", 64),
    ("minecraft:stone_axe", 1),
    ("minecraft:stone_pickaxe", 1),
    ("minecraft:ender_pearl", 16),
    ("minecraft:bamboo_hanging_sign", 16),
    ("minecraft:bamboo_planks", 64),
    ("minecraft:scaffolding", 64),
    ("minecraft:torch", 64),
    ("minecraft:tuff", 64),
];

const ANCIENT_CITY_SAMPLE: &[(&str, i32)] = &[
    ("minecraft:amethyst_shard", 15),
    ("minecraft:candle", 4),
    ("minecraft:disc_fragment_5", 3),
    ("minecraft:echo_shard", 3),
    ("minecraft:lead", 1),
    ("minecraft:sculk", 10),
    ("minecraft:sculk_catalyst", 2),
    ("minecraft:sculk_sensor", 3),
    ("minecraft:silence_armor_trim_smithing_template", 1),
    ("minecraft:soul_torch", 15),
    ("minecraft:ward_armor_trim_smithing_template", 1),
    ("minecraft:potion", 1),
    ("minecraft:diamond_hoe", 1),
    ("minecraft:diamond_leggings", 1),
];

const RUINED_PORTAL_SAMPLE: &[(&str, i32)] = &[
    ("minecraft:golden_sword", 1),
    ("minecraft:golden_axe", 1),
    ("minecraft:golden_hoe", 1),
    ("minecraft:golden_shovel", 1),
    ("minecraft:golden_pickaxe", 1),
    ("minecraft:golden_boots", 1),
    ("minecraft:golden_chestplate", 1),
    ("minecraft:golden_helmet", 1),
    ("minecraft:golden_leggings", 1),
    ("minecraft:bell", 64),
    ("minecraft:fire_charge", 64),
    ("minecraft:flint", 64),
    ("minecraft:glistering_melon_slice", 64),
    ("minecraft:gold_block", 64),
    ("minecraft:golden_carrot", 64),
    ("minecraft:iron_nugget", 64),
    ("minecraft:light_weighted_pressure_plate", 64),
];

const RUINED_PORTAL_DURABILITIES: [i32; 9] = [32, 32, 32, 32, 32, 91, 112, 77, 105];
const RUINED_PORTAL_ENCHANTS: [[(&str, i32); 2]; 9] = [
    [("minecraft:sharpness", 4), ("minecraft:looting", 3)],
    [("minecraft:smite", 5), ("minecraft:efficiency", 4)],
    [("minecraft:efficiency", 5), ("minecraft:fortune", 3)],
    [("minecraft:efficiency", 5), ("minecraft:silk_touch", 1)],
    [("minecraft:mending", 1), ("minecraft:unbreaking", 3)],
    [
        ("minecraft:feather_falling", 4),
        ("minecraft:frost_walker", 2),
    ],
    [("minecraft:protection", 4), ("minecraft:thorns", 3)],
    [("minecraft:aqua_affinity", 1), ("minecraft:respiration", 3)],
    [("minecraft:fire_protection", 3), ("minecraft:mending", 1)],
];

fn ruined_portal_pair(index: usize) -> (Tag, Tag) {
    let id = RUINED_PORTAL_SAMPLE[index].0;
    let [(first, first_level), (second, second_level)] = RUINED_PORTAL_ENCHANTS[index];
    let hidden = index.is_multiple_of(2);
    let mut java = java_applied_enchant_stack(id, &RUINED_PORTAL_ENCHANTS[index], hidden);
    let mut horizon = horizon_single_enchant_stack(id, first, first_level, hidden);
    let Some(Tag::Compound(levels)) = horizon
        .get_mut("components")
        .and_then(|parts| parts.get_mut("minecraft:enchantments"))
    else {
        unreachable!();
    };
    levels.insert(second.into(), Tag::Int(second_level));
    for stack in [&mut java, &mut horizon] {
        let Some(Tag::Compound(parts)) = stack.get_mut("components") else {
            unreachable!();
        };
        parts.insert(
            "minecraft:damage".into(),
            Tag::Int(RUINED_PORTAL_DURABILITIES[index] - 3),
        );
    }
    (java, horizon)
}

#[test]
fn ruined_portal_stacks_keep_wear_tooltip_levels_and_vanilla_caps() {
    for (index, &(id, cap)) in RUINED_PORTAL_SAMPLE.iter().enumerate() {
        if index < RUINED_PORTAL_DURABILITIES.len() {
            let (java, horizon) = ruined_portal_pair(index);
            assert_eq!(stage::portable_stack(&java), Ok(horizon), "{id}");
            let mut broken = java;
            let Some(Tag::Compound(parts)) = broken.get_mut("components") else {
                unreachable!();
            };
            parts.insert(
                "minecraft:damage".into(),
                Tag::Int(RUINED_PORTAL_DURABILITIES[index]),
            );
            assert!(stage::portable_stack(&broken).is_err(), "{id}");
        } else {
            assert_eq!(
                stage::portable_stack(&plain_stack(id, cap)),
                Ok(plain_stack(id, cap))
            );
        }
        assert!(
            stage::portable_stack(&plain_stack(id, cap + 1)).is_err(),
            "{id}"
        );
    }
}

#[test]
fn ruined_portal_gear_refuses_cross_item_enchants_conflicts_and_custom_trims() {
    for (id, enchantments) in [
        ("minecraft:golden_axe", &[("minecraft:looting", 1)][..]),
        (
            "minecraft:golden_axe",
            &[("minecraft:smite", 1), ("minecraft:sharpness", 1)],
        ),
        (
            "minecraft:golden_axe",
            &[("minecraft:fortune", 1), ("minecraft:silk_touch", 1)],
        ),
        ("minecraft:golden_shovel", &[("minecraft:efficiency", 6)]),
        (
            "minecraft:golden_sword",
            &[("minecraft:smite", 1), ("minecraft:bane_of_arthropods", 1)],
        ),
        (
            "minecraft:golden_chestplate",
            &[
                ("minecraft:blast_protection", 1),
                ("minecraft:fire_protection", 1),
            ],
        ),
        (
            "minecraft:golden_boots",
            &[
                ("minecraft:depth_strider", 1),
                ("minecraft:frost_walker", 1),
            ],
        ),
        ("minecraft:golden_leggings", &[("minecraft:respiration", 1)]),
    ] {
        assert!(
            stage::portable_stack(&java_applied_enchant_stack(id, enchantments, false)).is_err(),
            "{id} {enchantments:?}"
        );
    }
    let mut trimmed = ruined_portal_pair(6).0;
    let Some(Tag::Compound(parts)) = trimmed.get_mut("components") else {
        unreachable!();
    };
    parts.insert(
        "minecraft:trim".into(),
        Tag::compound([
            ("material", text("custom:gold")),
            ("pattern", text("minecraft:spire")),
        ]),
    );
    assert!(stage::portable_stack(&trimmed).is_err());
}

const BASTION_TREASURE_SAMPLE: &[(&str, i32)] = &[
    ("minecraft:netherite_upgrade_smithing_template", 1),
    ("minecraft:snout_armor_trim_smithing_template", 1),
    ("minecraft:netherite_ingot", 1),
    ("minecraft:quartz", 23),
    ("minecraft:diamond", 6),
    ("minecraft:ancient_debris", 2),
    ("minecraft:netherite_scrap", 1),
    ("minecraft:diamond_sword", 1),
    ("minecraft:spectral_arrow", 25),
    ("minecraft:gilded_blackstone", 15),
    ("minecraft:magma_cream", 8),
];

const BASTION_STABLE_SAMPLE: &[(&str, i32)] = &[
    ("minecraft:glowstone", 6),
    ("minecraft:soul_sand", 7),
    ("minecraft:crimson_nylium", 7),
    ("minecraft:crimson_fungus", 7),
    ("minecraft:crimson_roots", 7),
    ("minecraft:leather", 3),
    ("minecraft:snout_armor_trim_smithing_template", 1),
    ("minecraft:netherite_upgrade_smithing_template", 1),
    ("minecraft:golden_axe", 1),
    ("minecraft:saddle", 1),
    ("minecraft:golden_carrot", 17),
    ("minecraft:cooked_porkchop", 5),
    ("minecraft:gold_nugget", 8),
];

const JUNGLE_TEMPLE_SAMPLE: &[(&str, i32)] = &[
    ("minecraft:wild_armor_trim_smithing_template", 2),
    ("minecraft:bamboo", 7),
    ("minecraft:gold_ingot", 5),
    ("minecraft:iron_ingot", 4),
    ("minecraft:bone", 6),
    ("minecraft:rotten_flesh", 3),
    ("minecraft:emerald", 2),
    ("minecraft:saddle", 1),
    ("minecraft:iron_horse_armor", 1),
    ("minecraft:golden_horse_armor", 1),
    ("minecraft:diamond_horse_armor", 1),
];

#[test]
fn jungle_temple_keeps_plain_wild_templates_and_rejects_oversized_or_newer_gear() {
    for &(id, count) in JUNGLE_TEMPLE_SAMPLE {
        let plain = plain_stack(id, count);
        assert_eq!(stage::portable_stack(&plain), Ok(plain));
    }
    let id = "minecraft:wild_armor_trim_smithing_template";
    assert!(stage::portable_stack(&plain_stack(id, 65)).is_err());
    let edited = Tag::compound([
        ("id", text(id)),
        ("count", Tag::Int(2)),
        (
            "components",
            Tag::compound([("minecraft:custom_data", Tag::Compound(Compound::new()))]),
        ),
    ]);
    assert!(stage::portable_stack(&edited).is_err());
    for &(id, _) in &JUNGLE_TEMPLE_SAMPLE[7..] {
        assert!(stage::portable_stack(&plain_stack(id, 2)).is_err());
    }
    assert!(stage::portable_stack(&plain_stack("minecraft:copper_horse_armor", 1)).is_err());
}

#[test]
fn bastion_treasure_and_stable_keep_plain_templates_and_materials_without_patches() {
    for &(id, count) in BASTION_TREASURE_SAMPLE.iter().chain(BASTION_STABLE_SAMPLE) {
        let plain = plain_stack(id, count);
        assert_eq!(stage::portable_stack(&plain), Ok(plain));
        assert!(stage::portable_stack(&plain_stack(id, 65)).is_err());
    }
    let source = worn_tool(
        java_applied_enchant_stack(
            "minecraft:diamond_sword",
            &[("minecraft:sharpness", 4)],
            false,
        ),
        125,
    );
    let expected = worn_tool(
        horizon_single_enchant_stack("minecraft:diamond_sword", "minecraft:sharpness", 4, false),
        125,
    );
    assert_eq!(stage::portable_stack(&source), Ok(expected));
    for id in [
        "minecraft:netherite_upgrade_smithing_template",
        "minecraft:snout_armor_trim_smithing_template",
        "minecraft:crimson_fungus",
    ] {
        let edited = Tag::compound([
            ("id", text(id)),
            ("count", Tag::Int(1)),
            (
                "components",
                Tag::compound([("minecraft:custom_data", Tag::Compound(Compound::new()))]),
            ),
        ]);
        assert!(stage::portable_stack(&edited).is_err());
    }
}

const BASTION_SAMPLE: &[(&str, i32)] = &[
    ("minecraft:crossbow", 1),
    ("minecraft:ancient_debris", 64),
    ("minecraft:netherite_scrap", 64),
    ("minecraft:spectral_arrow", 64),
    ("minecraft:piglin_banner_pattern", 1),
    ("minecraft:music_disc_pigstep", 1),
    ("minecraft:gilded_blackstone", 64),
    ("minecraft:crying_obsidian", 64),
    ("minecraft:magma_cream", 64),
    ("minecraft:iron_block", 64),
    ("minecraft:bone_block", 64),
    ("minecraft:chain", 64),
    ("minecraft:cooked_porkchop", 64),
];

fn bastion_crossbow_pair(enchantment: &str, level: i32, damage: i32, hidden: bool) -> (Tag, Tag) {
    let id = "minecraft:crossbow";
    let mut source = java_applied_enchant_stack(id, &[(enchantment, level)], hidden);
    let mut expected = horizon_single_enchant_stack(id, enchantment, level, hidden);
    for stack in [&mut source, &mut expected] {
        let Some(Tag::Compound(parts)) = stack.get_mut("components") else {
            unreachable!();
        };
        parts.insert("minecraft:damage".into(), Tag::Int(damage));
    }
    (source, expected)
}

#[test]
fn bastion_saves_preserve_chain_rename_and_vanilla_crossbow_wear() {
    for &(id, count) in BASTION_SAMPLE {
        let dest = if id == "minecraft:chain" {
            "minecraft:iron_chain"
        } else {
            id
        };
        assert_eq!(
            stage::portable_stack(&plain_stack(id, count)),
            Ok(plain_stack(dest, count))
        );
        assert!(stage::portable_stack(&plain_stack(id, count + 1)).is_err());
    }
    // A destination ID must never be accepted as a source alias.
    assert!(stage::portable_stack(&plain_stack("minecraft:iron_chain", 1)).is_err());
    for (enchantment, level) in [
        ("minecraft:piercing", 4),
        ("minecraft:multishot", 1),
        ("minecraft:quick_charge", 3),
        ("minecraft:unbreaking", 3),
        ("minecraft:mending", 1),
        ("minecraft:vanishing_curse", 1),
    ] {
        for (damage, hidden) in [(0, false), (464, true)] {
            let (java, expected) = bastion_crossbow_pair(enchantment, level, damage, hidden);
            assert_eq!(stage::portable_stack(&java), Ok(expected));
        }
    }
    for (enchantment, level, damage) in [
        ("minecraft:piercing", 5, 173),
        ("minecraft:quick_charge", 4, 173),
        ("minecraft:multishot", 2, 173),
        ("minecraft:infinity", 1, 173),
        ("other:piercing", 1, 173),
        ("minecraft:piercing", 4, -1),
        ("minecraft:piercing", 4, 465),
    ] {
        let (java, _) = bastion_crossbow_pair(enchantment, level, damage, true);
        assert!(stage::portable_stack(&java).is_err());
    }
    let multi = java_applied_enchant_stack(
        "minecraft:crossbow",
        &[("minecraft:piercing", 1), ("minecraft:quick_charge", 1)],
        false,
    );
    assert!(stage::portable_stack(&multi).is_err());
    let mut chain = plain_stack("minecraft:chain", 1);
    let Tag::Compound(fields) = &mut chain else {
        unreachable!()
    };
    fields.insert(
        "components".into(),
        Tag::compound([("minecraft:damage", Tag::Int(1))]),
    );
    assert!(stage::portable_stack(&chain).is_err());
}

fn with_projectiles(mut crossbow: Tag, value: Tag) -> Tag {
    let Tag::Compound(fields) = &mut crossbow else {
        unreachable!()
    };
    let parts = fields
        .entry("components".into())
        .or_insert_with(|| Tag::Compound(Compound::new()));
    let Tag::Compound(parts) = parts else {
        unreachable!()
    };
    parts.insert("minecraft:charged_projectiles".into(), value);
    crossbow
}

#[test]
fn a_loaded_crossbow_keeps_exactly_one_plain_arrow_without_multishot() {
    let (java, horizon) = bastion_crossbow_pair("minecraft:piercing", 4, 173, true);
    let one = plain_stack("minecraft:arrow", 1);
    for arrow in [
        one.clone(),
        Tag::compound([("id", text("minecraft:arrow"))]),
    ] {
        let projectiles = Tag::List(vec![arrow]);
        assert_eq!(
            stage::portable_stack(&with_projectiles(java.clone(), projectiles.clone())),
            Ok(with_projectiles(horizon.clone(), projectiles))
        );
    }
    for projectiles in [
        Tag::List(vec![]),
        Tag::List(vec![one.clone(), one.clone()]),
        Tag::List(vec![plain_stack("minecraft:arrow", 2)]),
        Tag::List(vec![plain_stack("minecraft:arrow", 0)]),
        Tag::List(vec![plain_stack("minecraft:spectral_arrow", 1)]),
        Tag::List(vec![plain_stack("minecraft:tipped_arrow", 1)]),
        Tag::List(vec![plain_stack("minecraft:firework_rocket", 1)]),
        Tag::List(vec![Tag::compound([
            ("id", text("minecraft:arrow")),
            ("count", Tag::Byte(1)),
        ])]),
        Tag::List(vec![Tag::compound([
            ("id", text("minecraft:arrow")),
            ("Slot", Tag::Byte(0)),
        ])]),
        Tag::List(vec![Tag::compound([
            ("id", text("minecraft:arrow")),
            ("components", Tag::Compound(Compound::new())),
        ])]),
        Tag::compound([("id", text("minecraft:arrow"))]),
    ] {
        assert!(stage::portable_stack(&with_projectiles(java.clone(), projectiles)).is_err());
    }
    let (multishot, _) = bastion_crossbow_pair("minecraft:multishot", 1, 173, false);
    assert!(
        stage::portable_stack(&with_projectiles(multishot, Tag::List(vec![one.clone()]))).is_err()
    );
    assert!(
        stage::portable_stack(&with_projectiles(
            plain_stack("minecraft:iron_sword", 1),
            Tag::List(vec![one])
        ))
        .is_err()
    );
}

fn multishot_projectiles() -> Tag {
    let extra = Tag::compound([
        ("id", text("minecraft:arrow")),
        ("count", Tag::Int(1)),
        (
            "components",
            Tag::compound([(
                "minecraft:intangible_projectile",
                Tag::Compound(Compound::new()),
            )]),
        ),
    ]);
    Tag::List(vec![
        plain_stack("minecraft:arrow", 1),
        extra.clone(),
        extra,
    ])
}

#[test]
fn survival_multishot_requires_exactly_one_pickup_arrow_and_two_unit_marked_copies() {
    let (java, horizon) = bastion_crossbow_pair("minecraft:multishot", 1, 173, true);
    let charge = multishot_projectiles();
    assert_eq!(
        stage::portable_stack(&with_projectiles(java.clone(), charge.clone())),
        Ok(with_projectiles(horizon, charge.clone()))
    );
    let Tag::List(arrows) = charge.clone() else {
        unreachable!()
    };
    for (i, arrow) in arrows.iter().enumerate() {
        let mut absent_count = arrows.clone();
        let Tag::Compound(mut fields) = arrow.clone() else {
            unreachable!()
        };
        fields.remove(&"count".into());
        absent_count[i] = Tag::Compound(fields);
        assert!(
            stage::portable_stack(&with_projectiles(java.clone(), Tag::List(absent_count))).is_ok()
        );
    }
    for invalid in [
        vec![arrows[0].clone(); 3],
        vec![arrows[1].clone(); 3],
        vec![arrows[1].clone(), arrows[0].clone(), arrows[2].clone()],
        vec![arrows[0].clone(), arrows[1].clone()],
        vec![
            arrows[0].clone(),
            arrows[1].clone(),
            arrows[2].clone(),
            arrows[2].clone(),
        ],
    ] {
        assert!(
            stage::portable_stack(&with_projectiles(java.clone(), Tag::List(invalid))).is_err()
        );
    }
    for (key, flag) in [
        ("minecraft:intangible_projectile", Tag::Byte(1)),
        (
            "minecraft:intangible_projectile",
            Tag::compound([("bad", Tag::Int(1))]),
        ),
        (
            "!minecraft:intangible_projectile",
            Tag::Compound(Compound::new()),
        ),
        (
            "custom:intangible_projectile",
            Tag::Compound(Compound::new()),
        ),
    ] {
        let mut invalid = arrows.clone();
        invalid[2] = Tag::compound([
            ("id", text("minecraft:arrow")),
            ("components", Tag::compound([(key, flag)])),
        ]);
        assert!(
            stage::portable_stack(&with_projectiles(java.clone(), Tag::List(invalid))).is_err()
        );
    }
    let mut invalid = arrows;
    let parts = invalid[2].get_mut("components").unwrap();
    let Tag::Compound(parts) = parts else {
        unreachable!()
    };
    parts.insert(
        "minecraft:custom_data".into(),
        Tag::Compound(Compound::new()),
    );
    assert!(stage::portable_stack(&with_projectiles(java, Tag::List(invalid))).is_err());
    let (piercing, _) = bastion_crossbow_pair("minecraft:piercing", 4, 173, true);
    assert!(stage::portable_stack(&with_projectiles(piercing, charge)).is_err());
}

const END_CITY_SAMPLE: &[(&str, i32)] = &[
    ("minecraft:diamond_sword", 1),
    ("minecraft:diamond_helmet", 1),
    ("minecraft:diamond_chestplate", 1),
    ("minecraft:diamond_leggings", 1),
    ("minecraft:diamond_boots", 1),
    ("minecraft:diamond_shovel", 1),
    ("minecraft:iron_sword", 1),
    ("minecraft:iron_helmet", 1),
    ("minecraft:iron_chestplate", 1),
    ("minecraft:iron_leggings", 1),
    ("minecraft:iron_boots", 1),
    ("minecraft:iron_shovel", 1),
    ("minecraft:spire_armor_trim_smithing_template", 64),
    ("minecraft:diamond_horse_armor", 1),
    ("minecraft:iron_horse_armor", 1),
    ("minecraft:golden_horse_armor", 1),
    ("minecraft:beetroot_seeds", 64),
];

const END_CITY_DURABILITIES: [i32; 12] =
    [1561, 363, 528, 495, 429, 1561, 250, 165, 240, 225, 195, 250];
const END_CITY_ENCHANTS: [[(&str, i32); 2]; 6] = [
    [("minecraft:sharpness", 4), ("minecraft:looting", 3)],
    [("minecraft:aqua_affinity", 1), ("minecraft:respiration", 3)],
    [("minecraft:protection", 4), ("minecraft:unbreaking", 3)],
    [("minecraft:fire_protection", 3), ("minecraft:mending", 1)],
    [
        ("minecraft:feather_falling", 4),
        ("minecraft:depth_strider", 3),
    ],
    [("minecraft:efficiency", 5), ("minecraft:silk_touch", 1)],
];

fn end_city_pair(index: usize) -> (Tag, Tag) {
    let id = END_CITY_SAMPLE[index].0;
    let [(first, first_level), (second, second_level)] = END_CITY_ENCHANTS[index % 6];
    let hidden = index < 6;
    let mut java = java_applied_enchant_stack(id, &END_CITY_ENCHANTS[index % 6], hidden);
    let mut horizon = horizon_single_enchant_stack(id, first, first_level, hidden);
    let parts = horizon.get_mut("components").unwrap();
    let Some(Tag::Compound(levels)) = parts.get_mut("minecraft:enchantments") else {
        unreachable!();
    };
    levels.insert(second.into(), Tag::Int(second_level));
    for stack in [&mut java, &mut horizon] {
        let Some(Tag::Compound(parts)) = stack.get_mut("components") else {
            unreachable!();
        };
        parts.insert(
            "minecraft:damage".into(),
            Tag::Int(END_CITY_DURABILITIES[index] - 11),
        );
    }
    (java, horizon)
}

const END_CITY_TRIMS: &[(usize, &str, &str, bool)] = &[
    (1, "minecraft:quartz", "minecraft:spire", false),
    (2, "minecraft:diamond", "minecraft:ward", true),
    (7, "minecraft:gold", "minecraft:coast", true),
    (8, "minecraft:emerald", "minecraft:silence", false),
];

fn end_city_trim_pair(index: usize) -> (Tag, Tag) {
    let (mut source, mut target) = end_city_pair(index);
    let Some(&(_, material, pattern, hide_trim)) =
        END_CITY_TRIMS.iter().find(|&&(slot, ..)| slot == index)
    else {
        return (source, target);
    };
    let trim = Tag::compound([("material", text(material)), ("pattern", text(pattern))]);
    let mut java_trim = trim.clone();
    if hide_trim {
        let Tag::Compound(fields) = &mut java_trim else {
            unreachable!();
        };
        fields.insert("show_in_tooltip".into(), Tag::Byte(0));
    }
    for (item, component) in [(&mut source, java_trim), (&mut target, trim)] {
        let Some(Tag::Compound(parts)) = item.get_mut("components") else {
            unreachable!();
        };
        parts.insert("minecraft:trim".into(), component);
    }
    if hide_trim {
        let Some(Tag::Compound(parts)) = target.get_mut("components") else {
            unreachable!();
        };
        let hidden = if index < 6 {
            vec![text("minecraft:enchantments"), text("minecraft:trim")]
        } else {
            vec![text("minecraft:trim")]
        };
        parts.insert(
            "minecraft:tooltip_display".into(),
            Tag::compound([
                ("hide_tooltip", Tag::Byte(0)),
                ("hidden_components", Tag::List(hidden)),
            ]),
        );
    }
    (source, target)
}

#[test]
fn armor_trims_keep_exact_references_and_independent_tooltip_flags() {
    for &(i, ..) in END_CITY_TRIMS {
        let (source, expected) = end_city_trim_pair(i);
        assert_eq!(stage::portable_stack(&source), Ok(expected));
    }

    let trim = |extra| {
        let mut fields = Compound::from([
            ("material".into(), text("minecraft:quartz")),
            ("pattern".into(), text("minecraft:rib")),
        ]);
        if let Some((key, value)) = extra {
            fields.insert(key, value);
        }
        Tag::Compound(fields)
    };
    let with_trim = |id, count, trim| {
        Tag::compound([
            ("id", text(id)),
            ("count", Tag::Int(count)),
            ("components", Tag::compound([("minecraft:trim", trim)])),
        ])
    };
    let plain = with_trim("minecraft:golden_chestplate", 1, trim(None));
    assert_eq!(stage::portable_stack(&plain), Ok(plain.clone()));
    let explicit = with_trim(
        "minecraft:golden_chestplate",
        1,
        trim(Some(("show_in_tooltip".into(), Tag::Byte(1)))),
    );
    assert_eq!(stage::portable_stack(&explicit), Ok(plain));

    for (key, value) in [
        ("material", text("minecraft:resin")), // Added after Java 1.21.1.
        ("pattern", text("custom:rib")),
        ("pattern", text("rib")),
        ("pattern", Tag::Compound(Compound::new())),
        ("show_in_tooltip", Tag::Int(0)),
        ("show_in_tooltip", Tag::Byte(2)),
        ("extra", Tag::Byte(0)),
    ] {
        let source = with_trim(
            "minecraft:golden_chestplate",
            1,
            trim(Some((key.into(), value))),
        );
        assert!(stage::portable_stack(&source).is_err(), "{key}: {source:?}");
    }
    for (id, count) in [
        ("minecraft:golden_chestplate", 2),
        ("minecraft:golden_sword", 1),
        ("minecraft:golden_horse_armor", 1),
        ("minecraft:leather_chestplate", 1),
    ] {
        assert!(stage::portable_stack(&with_trim(id, count, trim(None))).is_err());
    }
    assert!(
        stage::portable_stack(&with_trim(
            "minecraft:iron_helmet",
            1,
            text("minecraft:rib")
        ))
        .is_err()
    );
}

#[test]
fn end_city_equipment_keeps_exact_wear_levels_and_tooltip_and_refuses_invalid_patches() {
    for (i, durability) in END_CITY_DURABILITIES.into_iter().enumerate() {
        let (source, expected) = end_city_pair(i);
        assert_eq!(stage::portable_stack(&source), Ok(expected));
        assert!(stage::portable_stack(&plain_stack(END_CITY_SAMPLE[i].0, 2)).is_err());
        let mut broken = source;
        let Some(Tag::Compound(parts)) = broken.get_mut("components") else {
            unreachable!();
        };
        parts.insert("minecraft:damage".into(), Tag::Int(durability));
        assert!(stage::portable_stack(&broken).is_err());
    }
    for (item, enchantments) in [
        (
            "iron_sword",
            vec![("minecraft:sharpness", 1), ("minecraft:smite", 1)],
        ),
        (
            "diamond_chestplate",
            vec![
                ("minecraft:protection", 4),
                ("minecraft:blast_protection", 1),
            ],
        ),
        (
            "iron_boots",
            vec![
                ("minecraft:depth_strider", 2),
                ("minecraft:frost_walker", 1),
            ],
        ),
        (
            "diamond_shovel",
            vec![("minecraft:fortune", 3), ("minecraft:silk_touch", 1)],
        ),
        ("diamond_leggings", vec![("minecraft:feather_falling", 1)]),
        ("iron_helmet", vec![("minecraft:respiration", 4)]),
    ] {
        let item = java_applied_enchant_stack(&format!("minecraft:{item}"), &enchantments, false);
        assert!(stage::portable_stack(&item).is_err());
    }
    let mut trimmed = end_city_pair(2).0;
    let Some(Tag::Compound(parts)) = trimmed.get_mut("components") else {
        unreachable!();
    };
    parts.insert("minecraft:trim".into(), Tag::Compound(Compound::new()));
    assert!(stage::portable_stack(&trimmed).is_err());
    assert_eq!(
        stage::portable_stack(&plain_stack(
            "minecraft:spire_armor_trim_smithing_template",
            64
        )),
        Ok(plain_stack(
            "minecraft:spire_armor_trim_smithing_template",
            64
        ))
    );
}

fn ancient_equipment_pair(id: &str) -> (Tag, Tag) {
    let (first, level, second, hidden) = match id {
        "minecraft:diamond_hoe" => ("minecraft:efficiency", 5, "minecraft:fortune", true),
        "minecraft:diamond_leggings" => ("minecraft:protection", 4, "minecraft:unbreaking", false),
        _ => unreachable!(),
    };
    let mut input = java_applied_enchant_stack(id, &[(first, level), (second, 3)], hidden);
    let mut output = horizon_single_enchant_stack(id, first, level, hidden);
    let Some(Tag::Compound(levels)) = output
        .get_mut("components")
        .unwrap()
        .get_mut("minecraft:enchantments")
    else {
        unreachable!()
    };
    levels.insert(second.into(), Tag::Int(3));
    if hidden {
        for stack in [&mut input, &mut output] {
            let Some(Tag::Compound(parts)) = stack.get_mut("components") else {
                unreachable!()
            };
            parts.insert("minecraft:damage".into(), Tag::Int(241));
        }
    }
    (input, output)
}

#[test]
fn ancient_city_equipment_keeps_wear_and_rejects_incompatible_or_unrepresentable_items() {
    for (id, durability) in [
        ("minecraft:diamond_hoe", 1561),
        ("minecraft:diamond_leggings", 495),
    ] {
        let (input, expected) = ancient_equipment_pair(id);
        assert_eq!(stage::portable_stack(&input), Ok(expected));
        assert!(stage::portable_stack(&plain_stack(id, 2)).is_err());
        let mut last_durable = input.clone();
        let Some(Tag::Compound(parts)) = last_durable.get_mut("components") else {
            unreachable!()
        };
        parts.insert("minecraft:damage".into(), Tag::Int(durability - 1));
        assert_eq!(
            int(
                stage::portable_stack(&last_durable)
                    .unwrap()
                    .get("components")
                    .unwrap(),
                "minecraft:damage"
            ),
            Ok(durability - 1)
        );
        for damage in [-1, durability] {
            let mut item = input.clone();
            let Some(Tag::Compound(parts)) = item.get_mut("components") else {
                unreachable!()
            };
            parts.insert("minecraft:damage".into(), Tag::Int(damage));
            assert!(stage::portable_stack(&item).is_err());
        }
        let mut custom = input;
        let Some(Tag::Compound(parts)) = custom.get_mut("components") else {
            unreachable!()
        };
        parts.insert("minecraft:repair_cost".into(), Tag::Int(1));
        assert!(stage::portable_stack(&custom).is_err());
    }
    for (id, bad) in [
        (
            "minecraft:diamond_hoe",
            &[("minecraft:fortune", 2), ("minecraft:silk_touch", 1)][..],
        ),
        ("minecraft:diamond_hoe", &[("minecraft:efficiency", 6)][..]),
        ("minecraft:diamond_hoe", &[("minecraft:protection", 4)][..]),
        (
            "minecraft:diamond_leggings",
            &[
                ("minecraft:protection", 4),
                ("minecraft:fire_protection", 1),
            ][..],
        ),
        (
            "minecraft:diamond_leggings",
            &[
                ("minecraft:projectile_protection", 2),
                ("minecraft:blast_protection", 4),
            ][..],
        ),
        (
            "minecraft:diamond_leggings",
            &[("minecraft:efficiency", 1)][..],
        ),
        (
            "minecraft:diamond_leggings",
            &[("minecraft:swift_sneak", 3)][..],
        ),
        (
            "minecraft:diamond_leggings",
            &[("fixture:protection", 1)][..],
        ),
    ] {
        assert!(stage::portable_stack(&java_applied_enchant_stack(id, bad, false)).is_err());
    }
}

#[test]
fn ancient_city_subset_retains_exact_counts_and_the_strong_potion_profile() {
    for &(id, count) in ANCIENT_CITY_SAMPLE {
        if id == "minecraft:potion" {
            continue;
        }
        let sample = plain_stack(id, count);
        assert_eq!(stage::portable_stack(&sample), Ok(sample));
        assert!(stage::portable_stack(&plain_stack(id, 65)).is_err());
    }
    let potion = standard_potion_stack("minecraft:potion", 1, "minecraft:strong_regeneration");
    assert_eq!(stage::portable_stack(&potion), Ok(potion));
    assert!(
        stage::portable_stack(&standard_potion_stack(
            "minecraft:potion",
            2,
            "minecraft:strong_regeneration"
        ))
        .is_err()
    );
    assert!(
        stage::portable_stack(&standard_potion_stack(
            "minecraft:tipped_arrow",
            65,
            "minecraft:strong_regeneration"
        ))
        .is_err()
    );
    assert!(
        stage::portable_stack(&standard_potion_stack(
            "minecraft:potion",
            1,
            "fixture:long_regeneration"
        ))
        .is_err()
    );
}

const TRIAL_SUPPLY_SAMPLE: &[(&str, i32)] = &[
    ("minecraft:arrow", 64),
    ("minecraft:tipped_arrow", 8),
    ("minecraft:tipped_arrow", 8),
    ("minecraft:baked_potato", 64),
    ("minecraft:glow_berries", 64),
    ("minecraft:acacia_planks", 64),
    ("minecraft:moss_block", 64),
    ("minecraft:bone_meal", 64),
    ("minecraft:tuff", 64),
    ("minecraft:torch", 64),
    ("minecraft:potion", 1),
    ("minecraft:potion", 1),
    ("minecraft:stone_pickaxe", 1),
    ("minecraft:milk_bucket", 1),
];

fn trial_supply_stack(offset: usize) -> Tag {
    let (id, count) = TRIAL_SUPPLY_SAMPLE[offset];
    match offset {
        1 => standard_potion_stack(id, count, "minecraft:poison"),
        2 => standard_potion_stack(id, count, "minecraft:slowness"),
        10 => standard_potion_stack(id, count, "minecraft:regeneration"),
        11 => standard_potion_stack(id, count, "minecraft:strength"),
        12 => trial_corridor_tool(id, Tag::Int(77)),
        _ => plain_stack(id, count),
    }
}

#[test]
fn trial_supply_preserves_only_portable_potion_contents_and_stack_limits() {
    for offset in 0..TRIAL_SUPPLY_SAMPLE.len() {
        let stack = trial_supply_stack(offset);
        assert_eq!(stage::portable_stack(&stack), Ok(stack));
    }
    for (id, count, potion) in [
        ("minecraft:tipped_arrow", 65, "minecraft:poison"),
        ("minecraft:tipped_arrow", 1, "fixture:long_slowness"),
        ("minecraft:tipped_arrow", 1, "minecraft:strength_extended"),
        ("minecraft:potion", 2, "minecraft:regeneration"),
        ("minecraft:potion", 1, "fixture:poison"),
    ] {
        assert!(stage::portable_stack(&standard_potion_stack(id, count, potion)).is_err());
    }
    assert!(stage::portable_stack(&plain_stack("minecraft:tipped_arrow", 8)).is_err());
    assert!(stage::portable_stack(&plain_stack("minecraft:milk_bucket", 2)).is_err());
}

fn trial_corridor_tool(id: &str, damage: Tag) -> Tag {
    let mut item = if id == "minecraft:iron_axe" {
        java_applied_enchant_stack(id, &[("minecraft:sharpness", 4)], true)
    } else {
        Tag::compound([
            ("id", text(id)),
            ("count", Tag::Int(1)),
            ("components", Tag::compound([] as [(&str, Tag); 0])),
        ])
    };
    let Some(Tag::Compound(patch)) = item.get_mut("components") else {
        unreachable!()
    };
    patch.insert("minecraft:damage".into(), damage);
    item
}

#[test]
fn trial_corridor_keeps_stack_caps_durability_and_one_vanilla_axe_enchantment() {
    for &(id, cap) in TRIAL_CORRIDOR_SAMPLE {
        let plain = plain_stack(id, cap);
        assert_eq!(stage::portable_stack(&plain), Ok(plain), "{id}");
        assert!(stage::portable_stack(&plain_stack(id, cap + 1)).is_err());
    }
    for (id, limit) in [
        ("minecraft:iron_axe", 250),
        ("minecraft:stone_axe", 131),
        ("minecraft:stone_pickaxe", 131),
    ] {
        let valid = trial_corridor_tool(id, Tag::Int(limit - 1));
        let saved = stage::portable_stack(&valid).unwrap();
        let patch = saved.get("components").unwrap();
        assert_eq!(patch.get("minecraft:damage"), Some(&Tag::Int(limit - 1)));
        if id == "minecraft:iron_axe" {
            assert_eq!(
                patch.get("minecraft:enchantments"),
                Some(&Tag::compound([("minecraft:sharpness", Tag::Int(4))]))
            );
            assert!(patch.get("minecraft:tooltip_display").is_some());
        } else {
            assert_eq!(
                patch,
                &Tag::compound([("minecraft:damage", Tag::Int(limit - 1))])
            );
        }
        for damage in [Tag::Int(-1), Tag::Int(limit), Tag::Short(1)] {
            assert!(stage::portable_stack(&trial_corridor_tool(id, damage)).is_err());
        }
    }
    for (id, enchants) in [
        ("minecraft:iron_axe", vec![("minecraft:sharpness", 6)]),
        ("minecraft:iron_axe", vec![("minecraft:lure", 1)]),
        (
            "minecraft:iron_axe",
            vec![("minecraft:efficiency", 1), ("minecraft:smite", 1)],
        ),
        ("minecraft:stone_axe", vec![("minecraft:sharpness", 1)]),
        ("minecraft:stone_pickaxe", vec![("minecraft:efficiency", 1)]),
    ] {
        assert!(stage::portable_stack(&java_applied_enchant_stack(id, &enchants, false)).is_err());
    }
}

#[test]
fn stronghold_supplies_preserve_plain_stacks_without_guessing_map_or_compass_data() {
    for &(id, max) in STRONGHOLD_LIBRARY_SAMPLE
        .iter()
        .chain(STRONGHOLD_CORRIDOR_SAMPLE)
    {
        let plain = plain_stack(id, max);
        assert_eq!(stage::portable_stack(&plain), Ok(plain));
        assert!(stage::portable_stack(&plain_stack(id, 0)).is_err());
        assert!(stage::portable_stack(&plain_stack(id, max + 1)).is_err());
    }
    for (id, key, value) in [
        ("minecraft:map", "minecraft:map_id", Tag::Int(17)),
        (
            "minecraft:compass",
            "minecraft:lodestone_tracker",
            Tag::compound([("tracked", Tag::Byte(0))]),
        ),
        (
            "minecraft:book",
            "minecraft:stored_enchantments",
            Tag::compound([(
                "levels",
                Tag::compound([("minecraft:mending", Tag::Int(1))]),
            )]),
        ),
    ] {
        let patched = Tag::compound([
            ("id", text(id)),
            ("count", Tag::Int(1)),
            ("components", Tag::compound([(key, value)])),
        ]);
        assert!(
            stage::portable_stack(&patched).is_err(),
            "{id} unexpectedly migrated"
        );
    }
}

fn bound_compass(dimension: &str, pos: [i32; 3], tracked: Option<Tag>) -> Tag {
    let mut fields = Compound::from([(
        "target".into(),
        Tag::compound([
            ("dimension", text(dimension)),
            ("pos", Tag::IntArray(pos.to_vec())),
        ]),
    )]);
    if let Some(flag) = tracked {
        fields.insert("tracked".into(), flag);
    }
    compass_with_tracker(Tag::Compound(fields), 1)
}

fn compass_with_tracker(tracker: Tag, count: i32) -> Tag {
    Tag::compound([
        ("id", text("minecraft:compass")),
        ("count", Tag::Int(count)),
        (
            "components",
            Tag::compound([("minecraft:lodestone_tracker", tracker)]),
        ),
    ])
}

fn packed_slot(slot: i32, item: Tag) -> Tag {
    Tag::compound([("slot", Tag::Int(slot)), ("item", item)])
}

const DYED_SHULKER_COLORS: &[&str] = &[
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];

fn packed_shulker(slots: Vec<Tag>, count: i32) -> Tag {
    packed_shulker_item("minecraft:shulker_box", slots, count)
}

fn packed_shulker_item(id: &str, slots: Vec<Tag>, count: i32) -> Tag {
    Tag::compound([
        ("id", text(id)),
        ("count", Tag::Int(count)),
        (
            "components",
            Tag::compound([("minecraft:container", Tag::List(slots))]),
        ),
    ])
}

fn fixture_shulker_contents() -> Vec<Tag> {
    vec![
        packed_slot(0, plain_stack("minecraft:emerald", 13)),
        packed_slot(8, plain_stack("minecraft:ender_pearl", 16)),
        packed_slot(26, plain_stack("minecraft:apple", 1)),
    ]
}

#[test]
fn vanilla_dyed_shulker_ids_preserve_sparse_contents_without_admitting_nested_boxes() {
    for dye in DYED_SHULKER_COLORS {
        let id = format!("minecraft:{dye}_shulker_box");
        let source = packed_shulker_item(&id, fixture_shulker_contents(), 1);
        assert_eq!(stage::portable_stack(&source), Ok(source));
        let empty = plain_stack(&id, 1);
        assert_eq!(stage::portable_stack(&empty), Ok(empty));
        assert!(
            stage::portable_stack(&packed_shulker_item(&id, fixture_shulker_contents(), 2))
                .is_err()
        );
        for nested in [&*id, "minecraft:shulker_box"] {
            let invalid = packed_shulker_item(&id, vec![packed_slot(0, plain_stack(nested, 1))], 1);
            assert!(stage::portable_stack(&invalid).is_err(), "{invalid:?}");
        }
    }
    for id in [
        "other:light_blue_shulker_box",
        "minecraft:silver_shulker_box",
        "minecraft:orange_shulker",
    ] {
        let invalid = packed_shulker_item(id, fixture_shulker_contents(), 1);
        assert!(stage::portable_stack(&invalid).is_err(), "{invalid:?}");
    }
}

fn rocket_stack(count: i32, duration: Tag, explosions: Option<Tag>) -> Tag {
    let mut firework = Compound::from([("flight_duration".into(), duration)]);
    if let Some(explosions) = explosions {
        firework.insert("explosions".into(), explosions);
    }
    Tag::compound([
        ("id", text("minecraft:firework_rocket")),
        ("count", Tag::Int(count)),
        (
            "components",
            Tag::compound([("minecraft:fireworks", Tag::Compound(firework))]),
        ),
    ])
}

fn rocket_explosions() -> Tag {
    Tag::List(vec![
        Tag::compound([
            ("shape", text("star")),
            ("colors", Tag::IntArray(vec![11743532, 2437522])),
            ("fade_colors", Tag::IntArray(vec![15790320])),
            ("has_trail", Tag::Byte(1)),
        ]),
        Tag::compound([
            ("shape", text("burst")),
            ("colors", Tag::IntArray(vec![14602026])),
            ("has_twinkle", Tag::Byte(1)),
        ]),
    ])
}

#[test]
fn rockets_retain_flight_and_exact_ordered_stars() {
    for rocket in [
        plain_stack("minecraft:firework_rocket", 64),
        rocket_stack(1, Tag::Byte(3), None),
        rocket_stack(64, Tag::Byte(2), Some(rocket_explosions())),
    ] {
        assert_eq!(stage::portable_stack(&rocket), Ok(rocket));
    }
}

#[test]
fn refuses_nonportable_rocket_profiles() {
    for bad in [
        rocket_stack(65, Tag::Byte(2), Some(rocket_explosions())),
        rocket_stack(1, Tag::Byte(0), None),
        rocket_stack(1, Tag::Byte(4), None),
        rocket_stack(1, Tag::Int(2), None),
        rocket_stack(1, Tag::Byte(2), Some(Tag::List(vec![]))),
    ] {
        assert!(stage::portable_stack(&bad).is_err(), "{bad:?}");
    }
    for (key, value) in [
        ("colors", Tag::IntArray(vec![-1])),
        ("colors", Tag::IntArray(vec![0x1000000])),
        ("colors", Tag::IntArray(vec![0; 9])),
        ("fade_colors", Tag::IntArray(vec![])),
        ("shape", text("mod:custom")),
        ("has_trail", Tag::Byte(2)),
        ("custom", Tag::Byte(1)),
    ] {
        let Tag::List(mut stars) = rocket_explosions() else {
            unreachable!()
        };
        let Tag::Compound(star) = &mut stars[0] else {
            unreachable!()
        };
        star.insert(key.into(), value);
        let bad = rocket_stack(1, Tag::Byte(1), Some(Tag::List(stars)));
        assert!(stage::portable_stack(&bad).is_err(), "{bad:?}");
    }
    let Tag::List(stars) = rocket_explosions() else {
        unreachable!()
    };
    let seven = Tag::List(vec![stars[0].clone(); 7]);
    let max = rocket_stack(1, Tag::Byte(1), Some(seven.clone()));
    assert_eq!(stage::portable_stack(&max), Ok(max));
    let bad = rocket_stack(1, Tag::Byte(2), Some(seven));
    assert!(stage::portable_stack(&bad).is_err());
}

fn firework_star(count: i32, explosion: Tag) -> Tag {
    Tag::compound([
        ("id", text("minecraft:firework_star")),
        ("count", Tag::Int(count)),
        (
            "components",
            Tag::compound([("minecraft:firework_explosion", explosion)]),
        ),
    ])
}

fn fixture_firework_star_explosion() -> Tag {
    Tag::compound([
        ("shape", text("star")),
        ("colors", Tag::IntArray(vec![11743532, 2437522])),
        ("fade_colors", Tag::IntArray(vec![15790320])),
        ("has_trail", Tag::Byte(1)),
        ("has_twinkle", Tag::Byte(1)),
    ])
}

#[test]
fn firework_stars_preserve_the_exact_single_explosion_component() {
    for count in [1, 2, 64] {
        let star = firework_star(count, fixture_firework_star_explosion());
        assert_eq!(stage::portable_stack(&star), Ok(star));
    }
}

#[test]
fn firework_stars_refuse_invalid_shapes_counts_and_extra_components() {
    let explosion = fixture_firework_star_explosion();
    for item in [
        plain_stack("minecraft:firework_star", 1),
        firework_star(0, explosion.clone()),
        firework_star(65, explosion.clone()),
        firework_star(1, Tag::List(vec![explosion.clone()])),
    ] {
        assert!(stage::portable_stack(&item).is_err(), "{item:?}");
    }
    let mut extra = firework_star(1, explosion.clone());
    let Some(Tag::Compound(parts)) = extra.get_mut("components") else {
        unreachable!();
    };
    parts.insert(
        "!minecraft:firework_explosion".into(),
        Tag::Compound(Compound::new()),
    );
    assert!(stage::portable_stack(&extra).is_err());
    for (key, value) in [
        ("shape", text("mod:custom")),
        ("colors", Tag::IntArray(vec![])),
        ("fade_colors", Tag::IntArray(vec![0x0100_0000])),
        ("has_trail", Tag::Byte(0)),
        ("has_twinkle", Tag::Int(1)),
        ("unrecognized", Tag::Byte(1)),
    ] {
        let mut malformed = explosion.clone();
        let Tag::Compound(fields) = &mut malformed else {
            unreachable!()
        };
        fields.insert(key.into(), value);
        let item = firework_star(1, malformed);
        assert!(stage::portable_stack(&item).is_err(), "{item:?}");
    }
}

fn banner_layer(pattern: &str, color: &str) -> Tag {
    Tag::compound([("pattern", text(pattern)), ("color", text(color))])
}

fn patterned_banner_layers() -> Vec<Tag> {
    vec![
        banner_layer("minecraft:stripe_middle", "white"),
        banner_layer("minecraft:guster", "red"),
        banner_layer("minecraft:stripe_middle", "blue"),
    ]
}

fn patterned_shield(count: i32, damage: i32) -> Tag {
    Tag::compound([
        ("id", text("minecraft:shield")),
        ("count", Tag::Int(count)),
        (
            "components",
            Tag::compound([
                ("minecraft:damage", Tag::Int(damage)),
                ("minecraft:base_color", text("blue")),
                (
                    "minecraft:banner_patterns",
                    Tag::List(patterned_banner_layers()),
                ),
            ]),
        ),
    ])
}

#[test]
fn shield_retains_exact_base_layers_and_wear() {
    for damage in [0, 37, 335] {
        let shield = patterned_shield(1, damage);
        assert_eq!(stage::portable_stack(&shield), Ok(shield));
    }
    let plain = plain_stack("minecraft:shield", 1);
    assert_eq!(stage::portable_stack(&plain), Ok(plain));
    let base_only = Tag::compound([
        ("id", text("minecraft:shield")),
        ("count", Tag::Int(1)),
        (
            "components",
            Tag::compound([("minecraft:base_color", text("light_gray"))]),
        ),
    ]);
    assert_eq!(stage::portable_stack(&base_only), Ok(base_only));
}

#[test]
fn shield_refuses_missing_or_invalid_decoration_and_unsupported_patches() {
    for bad in [
        patterned_shield(2, 37),
        patterned_shield(1, 336),
        patterned_shield(1, -1),
    ] {
        assert!(stage::portable_stack(&bad).is_err(), "{bad:?}");
    }
    for (key, value) in [
        ("minecraft:base_color", None),
        ("minecraft:base_color", Some(text("minecraft:blue"))),
        ("minecraft:base_color", Some(Tag::Byte(11))),
        ("minecraft:damage", Some(Tag::Short(37))),
        (
            "minecraft:banner_patterns",
            Some(Tag::List(vec![banner_layer("custom:guster", "red")])),
        ),
        (
            "minecraft:banner_patterns",
            Some(Tag::List(vec![banner_layer("minecraft:guster", "red"); 7])),
        ),
        ("minecraft:max_damage", Some(Tag::Int(337))),
        (
            "minecraft:custom_data",
            Some(Tag::compound([("extra", Tag::Int(1))])),
        ),
    ] {
        let mut bad = patterned_shield(1, 37);
        let Tag::Compound(fields) = &mut bad else {
            unreachable!()
        };
        let Some(Tag::Compound(patch)) = fields.get_mut(&"components".into()) else {
            unreachable!()
        };
        if let Some(value) = value {
            patch.insert(key.into(), value);
        } else {
            patch.remove(&key.into());
        }
        assert!(stage::portable_stack(&bad).is_err(), "{bad:?}");
    }
}

fn patterned_banner(id: &str, count: i32, layers: Tag) -> Tag {
    Tag::compound([
        ("id", text(id)),
        ("count", Tag::Int(count)),
        (
            "components",
            Tag::compound([("minecraft:banner_patterns", layers)]),
        ),
    ])
}

#[test]
fn ordinary_banner_keeps_order_and_repeated_patterns() {
    for (count, layers) in [
        (1, patterned_banner_layers()),
        (
            16,
            patterned_banner_layers()
                .into_iter()
                .cycle()
                .take(6)
                .collect(),
        ),
    ] {
        let item = patterned_banner("minecraft:blue_banner", count, Tag::List(layers));
        assert_eq!(stage::portable_stack(&item), Ok(item));
    }
    let plain = plain_stack("minecraft:light_gray_banner", 16);
    assert_eq!(stage::portable_stack(&plain), Ok(plain));
}

#[test]
fn refuses_banners_outside_the_verified_loom_profile() {
    let first = || banner_layer("minecraft:stripe_middle", "white");
    for (id, count) in [
        ("minecraft:blue_banner", 0),
        ("minecraft:blue_banner", 17),
        ("minecraft:banner", 1),
        ("example:blue_banner", 1),
        ("minecraft:shield", 1),
        ("minecraft:paper", 1),
    ] {
        let item = patterned_banner(id, count, Tag::List(vec![first()]));
        assert!(stage::portable_stack(&item).is_err(), "{item:?}");
    }
    for bad in [
        Tag::Int(1),
        Tag::List(vec![]),
        Tag::List(vec![first(); 7]),
        Tag::List(vec![banner_layer("packs:stripe_middle", "white")]),
        Tag::List(vec![banner_layer("minecraft:not_a_pattern", "white")]),
        Tag::List(vec![banner_layer("stripe_middle", "white")]),
        Tag::List(vec![banner_layer("minecraft:stripe_middle", "silver")]),
        Tag::List(vec![Tag::compound([("pattern", text("minecraft:base"))])]),
        Tag::List(vec![Tag::compound([
            (
                "pattern",
                Tag::compound([
                    ("asset_id", text("minecraft:base")),
                    ("translation_key", text("block.minecraft.banner.base")),
                ]),
            ),
            ("color", text("white")),
        ])]),
        Tag::List(vec![Tag::compound([
            ("pattern", text("minecraft:base")),
            ("color", text("white")),
            ("extra", Tag::Byte(0)),
        ])]),
    ] {
        let item = patterned_banner("minecraft:blue_banner", 1, bad);
        assert!(stage::portable_stack(&item).is_err(), "{item:?}");
    }
    let mut special = patterned_banner("minecraft:white_banner", 1, Tag::List(vec![first()]));
    let Tag::Compound(fields) = &mut special else {
        unreachable!()
    };
    let Some(Tag::Compound(patch)) = fields.get_mut(&"components".into()) else {
        unreachable!()
    };
    patch.insert(
        "minecraft:item_name".into(),
        text(r#"{"translate":"block.minecraft.ominous_banner"}"#),
    );
    assert!(stage::portable_stack(&special).is_err());
}

fn signed_book_fixture(java: bool, wrapped: bool, count: i32) -> Tag {
    let wrap = |tag| {
        if wrapped {
            Tag::compound([("raw", tag)])
        } else {
            tag
        }
    };
    let pages = ["Route \"A\"\n南 → north", "Counted 16 — finished."]
        .into_iter()
        .map(|line| {
            let page = if java {
                text(&serde_json::to_string(line).unwrap())
            } else {
                text(line)
            };
            wrap(page)
        })
        .collect();
    Tag::compound([
        ("id", text("minecraft:written_book")),
        ("count", Tag::Int(count)),
        (
            "components",
            Tag::compound([(
                "minecraft:written_book_content",
                Tag::compound([
                    ("title", wrap(text("Field Notes Δ"))),
                    ("author", text("LootrFixture")),
                    ("generation", Tag::Int(1)),
                    ("resolved", Tag::Byte(1)),
                    ("pages", Tag::List(pages)),
                ]),
            )]),
        ),
    ])
}

#[test]
fn resolved_signed_book_retains_literal_pages_and_refuses_lossy_conversion() {
    for wrapped in [false, true] {
        for count in [1, 16] {
            assert_eq!(
                stage::portable_stack(&signed_book_fixture(true, wrapped, count)),
                Ok(signed_book_fixture(false, wrapped, count))
            );
        }
    }
    assert!(stage::portable_stack(&signed_book_fixture(true, true, 17)).is_err());
    assert!(stage::portable_stack(&plain_stack("minecraft:written_book", 1)).is_err());
    for (key, value) in [
        (
            "title",
            Tag::compound([("raw", text("title")), ("filtered", text("alternate"))]),
        ),
        ("title", text(&"a".repeat(33))),
        ("author", text("custom author")),
        ("resolved", Tag::Byte(0)),
        ("generation", Tag::Int(4)),
        ("discard_me", Tag::Byte(1)),
        ("pages", Tag::List(vec![])),
        ("pages", Tag::List(vec![text("\"x\""); 101])),
        (
            "pages",
            Tag::List(vec![text(
                &serde_json::to_string(&"x".repeat(1025)).unwrap(),
            )]),
        ),
        (
            "pages",
            Tag::List(vec![text(r#"{"text":"notes","color":"red"}"#)]),
        ),
        ("pages", Tag::List(vec![text(r#"{"translate":"books.x"}"#)])),
        (
            "pages",
            Tag::List(vec![Tag::compound([
                ("raw", text("\"x\"")),
                ("filtered", text("\"y\"")),
            ])]),
        ),
    ] {
        let mut item = signed_book_fixture(true, true, 1);
        let Some(Tag::Compound(book)) = item
            .get_mut("components")
            .unwrap()
            .get_mut("minecraft:written_book_content")
        else {
            unreachable!()
        };
        book.insert(key.into(), value);
        assert!(stage::portable_stack(&item).is_err(), "{key}");
    }
}

#[test]
fn packed_shulker_keeps_sparse_slots_and_refuses_ambiguous_or_nested_items() {
    let empty = plain_stack("minecraft:shulker_box", 1);
    assert_eq!(stage::portable_stack(&empty), Ok(empty));
    let source = packed_shulker(fixture_shulker_contents(), 1);
    assert_eq!(stage::portable_stack(&source), Ok(source));
    assert!(stage::portable_stack(&packed_shulker(fixture_shulker_contents(), 2)).is_err());
    let cap = packed_shulker(
        (0..27)
            .map(|i| packed_slot(i, plain_stack("minecraft:emerald", 64)))
            .collect(),
        1,
    );
    assert_eq!(stage::portable_stack(&cap), Ok(cap));
    let box_in_box = packed_shulker(fixture_shulker_contents(), 1);
    for (slot, item) in [
        (-1, plain_stack("minecraft:apple", 1)),
        (27, plain_stack("minecraft:apple", 1)),
        (1, plain_stack("minecraft:ender_pearl", 17)),
        (1, plain_stack("minecraft:diamond_pickaxe", 2)),
        (1, plain_stack("minecraft:apple", 0)),
        (1, plain_stack("minecraft:chain", 1)),
        (1, plain_stack("other:emerald", 1)),
        (1, plain_stack("minecraft:shulker_box", 1)),
        (1, box_in_box),
        (1, bound_compass("minecraft:overworld", [0, 63, 0], None)),
    ] {
        assert!(stage::portable_stack(&packed_shulker(vec![packed_slot(slot, item)], 1)).is_err());
    }
    let mut duplicate = fixture_shulker_contents();
    duplicate.push(packed_slot(8, plain_stack("minecraft:emerald", 1)));
    assert!(stage::portable_stack(&packed_shulker(duplicate, 1)).is_err());
    let malformed = Tag::compound([
        ("slot", Tag::Byte(8)),
        ("item", plain_stack("minecraft:emerald", 1)),
    ]);
    assert!(stage::portable_stack(&packed_shulker(vec![malformed], 1)).is_err());
}

#[test]
fn lodestone_compass_keeps_only_one_canonical_tracked_vanilla_target() {
    for dim in [
        "minecraft:overworld",
        "minecraft:the_nether",
        "minecraft:the_end",
    ] {
        for tracked in [None, Some(Tag::Byte(1))] {
            let item = bound_compass(dim, [-273, 82, 291], tracked);
            assert_eq!(stage::portable_stack(&item), Ok(item));
        }
    }
    assert!(stage::portable_stack(&bound_compass("custom:moon", [0, 80, 0], None)).is_err());
    for bad_flag in [Tag::Byte(0), Tag::Byte(2), Tag::Int(1)] {
        assert!(
            stage::portable_stack(&bound_compass(
                "minecraft:overworld",
                [0, 80, 0],
                Some(bad_flag)
            ))
            .is_err()
        );
    }
    let target = |pos| Tag::compound([("dimension", text("minecraft:overworld")), ("pos", pos)]);
    for invalid in [
        Tag::Compound(Compound::new()),
        Tag::compound([("target", text("minecraft:overworld"))]),
        Tag::compound([("target", target(Tag::IntArray(vec![1, 2])))]),
        Tag::compound([("target", target(Tag::List(vec![Tag::Int(1); 3])))]),
        Tag::compound([("target", target(Tag::IntArray(vec![1, 2, 3, 4])))]),
        Tag::compound([
            ("target", target(Tag::IntArray(vec![1, 2, 3]))),
            ("extra", Tag::Byte(1)),
        ]),
    ] {
        assert!(stage::portable_stack(&compass_with_tracker(invalid, 1)).is_err());
    }
    let valid = Tag::compound([("target", target(Tag::IntArray(vec![1, 2, 3])))]);
    assert!(stage::portable_stack(&compass_with_tracker(valid.clone(), 2)).is_err());
    let mut extra = compass_with_tracker(valid, 1);
    let Some(Tag::Compound(patch)) = extra.get_mut("components") else {
        unreachable!()
    };
    patch.insert(
        "minecraft:custom_data".into(),
        Tag::Compound(Compound::new()),
    );
    assert!(stage::portable_stack(&extra).is_err());
}
#[test]
fn fortress_loot_keeps_vanilla_counts_and_refuses_unverified_gear_components() {
    for &(id, max) in FORTRESS_SAMPLE {
        let plain = plain_stack(id, max);
        assert_eq!(stage::portable_stack(&plain), Ok(plain));
        assert!(stage::portable_stack(&plain_stack(id, max + 1)).is_err());
    }
    for &(id, _) in &FORTRESS_SAMPLE[..3] {
        let stack = |component, value| {
            Tag::compound([
                ("id", text(id)),
                ("count", Tag::Int(1)),
                ("components", Tag::compound([(component, value)])),
            ])
        };
        assert!(stage::portable_stack(&stack("minecraft:damage", Tag::Int(200))).is_err());
        assert!(
            stage::portable_stack(&stack(
                "minecraft:enchantments",
                Tag::compound([(
                    "levels",
                    Tag::compound([("minecraft:riptide", Tag::Int(1))])
                )]),
            ))
            .is_err()
        );
        assert!(
            stage::portable_stack(&stack(
                "minecraft:trim",
                Tag::compound([
                    ("material", text("minecraft:quartz")),
                    ("pattern", text("unknown:rib"))
                ]),
            ))
            .is_err()
        );
    }
}

const MANSION_SAMPLE: &[(&str, i32)] = &[
    ("minecraft:chainmail_chestplate", 1),
    ("minecraft:vex_armor_trim_smithing_template", 1),
    ("minecraft:lead", 1),
    ("minecraft:enchanted_golden_apple", 1),
    ("minecraft:music_disc_13", 1),
    ("minecraft:music_disc_cat", 1),
    ("minecraft:name_tag", 1),
    ("minecraft:diamond_hoe", 1),
    ("minecraft:diamond_chestplate", 1),
    ("minecraft:melon_seeds", 4),
    ("minecraft:pumpkin_seeds", 4),
    ("minecraft:beetroot_seeds", 4),
    ("minecraft:gunpowder", 8),
    ("minecraft:rotten_flesh", 8),
    ("minecraft:string", 8),
    ("minecraft:coal", 4),
];

fn mansion_mail_pair(damage: i32, pattern: &str) -> (Tag, Tag) {
    let id = MANSION_SAMPLE[0].0;
    let protection = "minecraft:protection";
    let mut java = worn_tool(
        java_applied_enchant_stack(id, &[(protection, 4)], false),
        damage,
    );
    let mut horizon = worn_tool(
        horizon_single_enchant_stack(id, protection, 4, false),
        damage,
    );
    for item in [&mut java, &mut horizon] {
        let Some(Tag::Compound(parts)) = item.get_mut("components") else {
            unreachable!();
        };
        parts.insert(
            "minecraft:trim".into(),
            Tag::compound([
                ("material", text("minecraft:copper")),
                ("pattern", text(pattern)),
            ]),
        );
    }
    (java, horizon)
}

#[test]
fn mansion_chainmail_preserves_wear_protection_and_vex_without_custom_patches() {
    for damage in [97, 239] {
        let (source, expected) = mansion_mail_pair(damage, "minecraft:vex");
        assert_eq!(stage::portable_stack(&source), Ok(expected));
    }
    assert!(stage::portable_stack(&mansion_mail_pair(240, "minecraft:vex").0).is_err());
    assert!(stage::portable_stack(&mansion_mail_pair(97, "custom:vex").0).is_err());
    let id = MANSION_SAMPLE[0].0;
    assert!(stage::portable_stack(&plain_stack(id, 2)).is_err());
    for levels in [
        &[("minecraft:respiration", 1)][..],
        &[
            ("minecraft:protection", 1),
            ("minecraft:fire_protection", 1),
        ],
    ] {
        assert!(stage::portable_stack(&java_applied_enchant_stack(id, levels, false)).is_err());
    }
    assert!(stage::portable_stack(&plain_stack(MANSION_SAMPLE[1].0, 65)).is_err());
}

const MASON_SAMPLE: &[(&str, i32)] = &[
    ("minecraft:flower_pot", 1),
    ("minecraft:clay_ball", 3),
    ("minecraft:stone", 1),
    ("minecraft:stone_bricks", 1),
    ("minecraft:bread", 4),
    ("minecraft:yellow_dye", 1),
    ("minecraft:smooth_stone", 1),
    ("minecraft:emerald", 1),
];

const BUTCHER_SAMPLE: &[(&str, i32)] = &[
    ("minecraft:emerald", 1),
    ("minecraft:porkchop", 3),
    ("minecraft:wheat", 3),
    ("minecraft:beef", 3),
    ("minecraft:mutton", 3),
    ("minecraft:coal", 3),
];

#[test]
fn village_workshops_preserve_plain_goods_and_refuse_unverified_payloads() {
    for &(id, count) in MASON_SAMPLE.iter().chain(BUTCHER_SAMPLE) {
        let plain = plain_stack(id, count);
        assert_eq!(stage::portable_stack(&plain), Ok(plain));
        assert!(stage::portable_stack(&plain_stack(id, 65)).is_err());
    }
    for (id, key) in [
        ("minecraft:flower_pot", "minecraft:block_entity_data"),
        ("minecraft:stone_bricks", "minecraft:block_state"),
        ("minecraft:porkchop", "minecraft:food"),
        ("minecraft:beef", "minecraft:consumable"),
    ] {
        let stack = Tag::compound([
            ("id", text(id)),
            ("count", Tag::Int(1)),
            (
                "components",
                Tag::compound([(key, Tag::Compound(Compound::new()))]),
            ),
        ]);
        assert!(stage::portable_stack(&stack).is_err());
    }
}

const SHEPHERD_SAMPLE: &[(&str, i32)] = &[
    ("minecraft:shears", 1),
    ("minecraft:white_wool", 8),
    ("minecraft:black_wool", 3),
    ("minecraft:gray_wool", 3),
    ("minecraft:brown_wool", 3),
    ("minecraft:light_gray_wool", 3),
    ("minecraft:emerald", 1),
    ("minecraft:wheat", 6),
];

#[test]
fn shepherd_items_preserve_plain_wool_and_only_in_range_shears_wear() {
    for &(id, count) in SHEPHERD_SAMPLE {
        let item = plain_stack(id, count);
        assert_eq!(stage::portable_stack(&item), Ok(item));
    }
    let id = SHEPHERD_SAMPLE[0].0;
    for damage in [97, 237] {
        let shears = worn_tool(plain_stack(id, 1), damage);
        assert_eq!(stage::portable_stack(&shears), Ok(shears));
    }
    for damage in [-1, 238] {
        assert!(stage::portable_stack(&worn_tool(plain_stack(id, 1), damage)).is_err());
    }
    assert!(stage::portable_stack(&plain_stack(id, 2)).is_err());
    assert!(
        stage::portable_stack(&java_applied_enchant_stack(
            id,
            &[("minecraft:unbreaking", 1)],
            false
        ))
        .is_err()
    );
    assert!(stage::portable_stack(&plain_stack("minecraft:white_wool", 65)).is_err());
}

const SNOWY_HOUSE_SAMPLE: &[(&str, i32)] = &[
    ("minecraft:beetroot_soup", 1),
    ("minecraft:blue_ice", 1),
    ("minecraft:snow_block", 1),
    ("minecraft:furnace", 1),
    ("minecraft:snowball", 7),
    ("minecraft:potato", 7),
    ("minecraft:bread", 4),
    ("minecraft:beetroot_seeds", 5),
    ("minecraft:emerald", 4),
    ("minecraft:coal", 4),
];

#[test]
fn snowy_house_preserves_plain_stacks_without_accepting_custom_food_or_storage() {
    for &(id, count) in SNOWY_HOUSE_SAMPLE {
        let item = plain_stack(id, count);
        assert_eq!(stage::portable_stack(&item), Ok(item));
    }
    assert!(stage::portable_stack(&plain_stack("minecraft:beetroot_soup", 2)).is_err());
    assert!(stage::portable_stack(&plain_stack("minecraft:snowball", 17)).is_err());
    for (id, component) in [
        ("minecraft:beetroot_soup", "minecraft:food"),
        ("minecraft:furnace", "minecraft:block_entity_data"),
    ] {
        let item = Tag::compound([
            ("id", text(id)),
            ("count", Tag::Int(1)),
            (
                "components",
                Tag::compound([(component, Tag::Compound(Compound::new()))]),
            ),
        ]);
        assert!(stage::portable_stack(&item).is_err());
    }
}

const FISHER_SAMPLE: &[(&str, i32)] = &[
    ("minecraft:emerald", 1),
    ("minecraft:cod", 3),
    ("minecraft:salmon", 3),
    ("minecraft:water_bucket", 1),
    ("minecraft:water_bucket", 1),
    ("minecraft:water_bucket", 1),
    ("minecraft:barrel", 3),
    ("minecraft:wheat_seeds", 3),
    ("minecraft:coal", 3),
];

#[test]
fn fisher_accepts_plain_loot_and_refuses_stored_contents_or_oversized_buckets() {
    for &(id, count) in FISHER_SAMPLE {
        let plain = plain_stack(id, count);
        assert_eq!(stage::portable_stack(&plain), Ok(plain));
    }
    assert!(stage::portable_stack(&plain_stack("minecraft:water_bucket", 2)).is_err());
    assert!(stage::portable_stack(&plain_stack("minecraft:cod", 65)).is_err());
    let stocked_barrel = Tag::compound([
        ("id", text("minecraft:barrel")),
        ("count", Tag::Int(1)),
        (
            "components",
            Tag::compound([(
                "minecraft:container",
                Tag::List(vec![Tag::compound([
                    ("slot", Tag::Int(0)),
                    ("item", plain_stack("minecraft:diamond", 1)),
                ])]),
            )]),
        ),
    ]);
    assert!(stage::portable_stack(&stocked_barrel).is_err());
}

const WEAPONSMITH_SAMPLE: &[(&str, i32)] = &[
    ("minecraft:apple", 64),
    ("minecraft:iron_boots", 1),
    ("minecraft:iron_chestplate", 1),
    ("minecraft:iron_helmet", 1),
    ("minecraft:iron_leggings", 1),
    ("minecraft:oak_sapling", 64),
    ("minecraft:obsidian", 64),
];

#[test]
fn weaponsmith_plain_items_round_trip_without_accepting_overflow_or_unknown_patches() {
    for &(id, limit) in WEAPONSMITH_SAMPLE {
        let plain = plain_stack(id, limit);
        assert_eq!(stage::portable_stack(&plain), Ok(plain), "{id}");
        assert!(
            stage::portable_stack(&plain_stack(id, limit + 1)).is_err(),
            "{id}"
        );
    }
    let mut armor = plain_stack("minecraft:iron_chestplate", 1);
    let Tag::Compound(item) = &mut armor else {
        unreachable!()
    };
    item.insert(
        "components".into(),
        Tag::compound([("minecraft:repair_cost", Tag::Int(1))]),
    );
    assert!(stage::portable_stack(&armor).is_err());
}

#[test]
fn ocean_ruin_stacks_preserve_only_compatible_single_rod_enchantments() {
    let rod = "minecraft:fishing_rod";
    for &(id, cap) in RUIN_BIG_SAMPLE.iter().chain(RUIN_SMALL_SAMPLE) {
        let plain = plain_stack(id, cap);
        assert_eq!(stage::portable_stack(&plain), Ok(plain));
        assert!(stage::portable_stack(&plain_stack(id, cap + 1)).is_err());
    }
    for (name, max) in [
        ("minecraft:luck_of_the_sea", 3),
        ("minecraft:lure", 3),
        ("minecraft:unbreaking", 3),
        ("minecraft:mending", 1),
        ("minecraft:vanishing_curse", 1),
    ] {
        for hidden in [false, true] {
            let input = java_applied_enchant_stack(rod, &[(name, max)], hidden);
            assert_eq!(
                stage::portable_stack(&input),
                Ok(horizon_single_enchant_stack(rod, name, max, hidden))
            );
        }
        for invalid in [0, max + 1] {
            assert!(
                stage::portable_stack(&java_applied_enchant_stack(rod, &[(name, invalid)], false))
                    .is_err()
            );
        }
    }
    for list in [
        &[("minecraft:efficiency", 2)][..],
        &[("fixture:lure", 2)],
        &[("minecraft:luck_of_the_sea", 1), ("minecraft:lure", 1)],
    ] {
        assert!(stage::portable_stack(&java_applied_enchant_stack(rod, list, false)).is_err());
    }
    let mut altered = java_applied_enchant_stack(rod, &[("minecraft:lure", 1)], false);
    let Some(Tag::Compound(components)) = altered.get_mut("components") else {
        unreachable!();
    };
    components.insert("minecraft:damage".into(), Tag::Int(1));
    assert!(stage::portable_stack(&altered).is_err());
    assert!(
        stage::portable_stack(&java_applied_enchant_stack(
            "minecraft:golden_helmet",
            &[("minecraft:lure", 1)],
            false
        ))
        .is_err()
    );
}

#[test]
fn exploration_map_in_a_claim_refuses_both_exports_without_changes() {
    let mut map = plain_map(0);
    let Tag::Compound(patch) = map.get_mut("components").unwrap() else {
        unreachable!();
    };
    patch.insert(
        "minecraft:map_decorations".into(),
        Tag::Compound(Compound::new()),
    );
    let holder = block("lootr:lootr_chest", ID, SEED);
    let source = staging_world(
        vec![inventory(11, None), inventory(22, Some(vec![item(7), map]))],
        holder.clone(),
    );
    let destination = upgraded_world(vec![holder], 1230);
    copy_java_sidecars(&source.0, &destination.0);
    let snapshot = |root: &Path| {
        let mut bytes = BTreeMap::new();
        fixture_files(root, root, &mut bytes);
        bytes
    };
    let before_source = snapshot(&source.0);
    let before_destination = snapshot(&destination.0);
    let output = Scratch::new();
    let stage = output.0.join("refused.lootr-stage");
    let overlay = output.0.join("refused-overlay");
    assert!(audit(&source.0, io::sink()).unwrap());
    assert!(!stage_claims(&source.0, &stage, io::sink()).unwrap());
    assert!(!build_region_overlay(&source.0, &destination.0, &overlay, io::sink()).unwrap());
    assert!(!stage.exists() && !overlay.exists());
    assert_eq!(snapshot(&source.0), before_source);
    assert_eq!(snapshot(&destination.0), before_destination);
}

fn plain_map(id: i32) -> Tag {
    Tag::compound([
        ("id", text("minecraft:filled_map")),
        ("Slot", Tag::Byte(12)),
        ("count", Tag::Int(1)),
        (
            "components",
            Tag::compound([("minecraft:map_id", Tag::Int(id))]),
        ),
    ])
}

fn treasure_decoration(x: f64, z: f64) -> Tag {
    Tag::compound([(
        "+",
        Tag::compound([
            ("type", text("minecraft:red_x")),
            ("x", Tag::Double(x.to_bits())),
            ("z", Tag::Double(z.to_bits())),
            ("rotation", Tag::Float(180.0_f32.to_bits())),
        ]),
    )])
}

fn treasure_map(id: i32, x: f64, z: f64) -> Tag {
    let mut item = plain_map(id);
    let Some(Tag::Compound(patch)) = item.get_mut("components") else {
        unreachable!()
    };
    patch.insert(
        "minecraft:map_decorations".into(),
        treasure_decoration(x, z),
    );
    patch.insert(
        "minecraft:item_name".into(),
        text(r#"{"translate":"filled_map.buried_treasure"}"#),
    );
    item
}

#[test]
fn treasure_map_only_translates_the_verified_vanilla_red_x_and_name() {
    let item = treasure_map(17, 192.0, -64.0);
    let converted = stage::portable_stack(&item).unwrap();
    assert_eq!(
        string(&converted, "id"),
        Ok("minecraft:buried_treasure_map".into())
    );
    let comps = converted.get("components").unwrap();
    assert_eq!(
        comps.get("minecraft:map_decorations"),
        Some(&treasure_decoration(192.0, -64.0))
    );
    assert_eq!(int(comps, "minecraft:map_id"), Ok(17));
    assert!(comps.get("minecraft:item_name").is_none());
    for name in [
        r#"{"translate":"filled_map.buried_treasure","color":"red"}"#,
        r#"{"translate":"filled_map.mansion"}"#,
        r#"{"translate":"filled_map.buried_treasure","translate":"filled_map.buried_treasure"}"#,
    ] {
        let mut bad = item.clone();
        let Some(Tag::Compound(patch)) = bad.get_mut("components") else {
            unreachable!()
        };
        patch.insert("minecraft:item_name".into(), text(name));
        assert!(stage::portable_stack(&bad).is_err());
    }
    for x in [f64::NAN, f64::INFINITY, 192.5, 30_000_001.0] {
        assert!(stage::portable_stack(&treasure_map(17, x, -64.0)).is_err());
    }
    let mut bad = item;
    let marker = bad
        .get_mut("components")
        .unwrap()
        .get_mut("minecraft:map_decorations")
        .unwrap()
        .get_mut("+")
        .unwrap();
    *marker.get_mut("type").unwrap() = text("minecraft:mansion");
    assert!(stage::portable_stack(&bad).is_err());
}

#[test]
fn treasure_map_refuses_mismatched_coverage_before_writing_an_overlay() {
    let holder = block("lootr:lootr_chest", ID, SEED);
    let source = staging_world(
        vec![
            inventory(11, None),
            inventory(22, Some(vec![treasure_map(17, 512.0, -64.0)])),
        ],
        holder.clone(),
    );
    let destination = upgraded_world(vec![holder], 1230);
    copy_java_sidecars(&source.0, &destination.0);
    let ver = horizon_core::version::DATA_VERSION;
    gzip(&source.0.join("data/map_17.dat"), map_data(VERSION, 31));
    gzip(
        &source.0.join("data/idcounts.dat"),
        map_counter(VERSION, 19),
    );
    gzip(
        &destination.0.join("data/minecraft/maps/17.dat"),
        map_data(ver, 31),
    );
    gzip(
        &destination.0.join("data/minecraft/maps/last_id.dat"),
        map_counter(ver, 19),
    );
    let output = Scratch::new();
    let overlay = output.0.join("refused");
    let bundle = output.0.join("refused.lootr-stage");
    assert!(!stage_claims(&source.0, &bundle, io::sink()).unwrap());
    let err = build_region_overlay(&source.0, &destination.0, &overlay, io::sink()).unwrap_err();
    assert!(err.contains("outside the supported map coverage"), "{err}");
    assert!(!bundle.exists() && !overlay.exists());
}

fn map_data(version: i32, color: u8) -> Tag {
    let mut colors = vec![0; 128 * 128];
    colors[712] = color;
    Tag::compound([
        ("DataVersion", Tag::Int(version)),
        (
            "data",
            Tag::compound([
                ("dimension", text("minecraft:overworld")),
                ("xCenter", Tag::Int(192)),
                ("zCenter", Tag::Int(-64)),
                ("scale", Tag::Byte(1)),
                ("colors", Tag::ByteArray(colors)),
            ]),
        ),
    ])
}

fn map_counter(version: i32, count: i32) -> Tag {
    Tag::compound([
        ("DataVersion", Tag::Int(version)),
        ("data", Tag::compound([("map", Tag::Int(count))])),
    ])
}

#[test]
fn filled_map_needs_bound_world_pixels_and_an_unchanged_allocator() {
    let sample = plain_map(17);
    let holder = block("lootr:lootr_chest", ID, SEED);
    let source = staging_world(
        vec![
            inventory(11, None),
            inventory(22, Some(vec![item(7), sample])),
        ],
        holder.clone(),
    );
    let destination = upgraded_world(vec![holder], 1230);
    copy_java_sidecars(&source.0, &destination.0);
    let output = Scratch::new();
    let stage = output.0.join("refused.lootr-stage");
    let overlay = output.0.join("overlay");
    assert!(!stage_claims(&source.0, &stage, io::sink()).unwrap());
    assert!(!stage.exists());
    assert!(build_region_overlay(&source.0, &destination.0, &overlay, io::sink()).is_err());
    assert!(!overlay.exists());

    let map_path = Path::new("data/minecraft/maps/17.dat");
    let counter_path = Path::new("data/minecraft/maps/last_id.dat");
    let target_map = destination.0.join(map_path);
    let target_counter = destination.0.join(counter_path);
    let ver = horizon_core::version::DATA_VERSION;
    gzip(&source.0.join("data/map_17.dat"), map_data(VERSION, 31));
    gzip(
        &source.0.join("data/idcounts.dat"),
        map_counter(VERSION, 19),
    );
    gzip(&target_map, map_data(ver, 99));
    gzip(&target_counter, map_counter(ver, 19));
    assert!(build_region_overlay(&source.0, &destination.0, &overlay, io::sink()).is_err());
    assert!(!overlay.exists());

    gzip(&target_map, map_data(ver, 31));
    for bad in [16, 20] {
        gzip(&target_counter, map_counter(ver, bad));
        assert!(build_region_overlay(&source.0, &destination.0, &overlay, io::sink()).is_err());
        assert!(!overlay.exists());
    }
    gzip(&target_counter, map_counter(ver, 19));
    assert!(build_region_overlay(&source.0, &destination.0, &overlay, io::sink()).unwrap());
    assert_eq!(overlay_manifest::verify(&destination.0, &overlay), Ok(1));
    let checked = output.0.join("fixture");
    assert_eq!(
        fixture_copy::create(&destination.0, &overlay, &checked),
        Ok(1)
    );
    let checked = checked.canonicalize().unwrap();
    assert_eq!(
        fs::read(checked.join(map_path)).unwrap(),
        fs::read(&target_map).unwrap()
    );
    assert_eq!(
        fs::read(checked.join(counter_path)).unwrap(),
        fs::read(&target_counter).unwrap()
    );

    let (relative, index) = region::upgraded_address("minecraft:overworld", POS).unwrap();
    let patched = region::Region::open(&checked, &checked.join(relative))
        .unwrap()
        .chunk_version(index, ver)
        .unwrap();
    let entity = block_entity(&patched, POS).unwrap();
    assert_eq!(
        entity.get(&format!("lootr_player_{:032x}", 11)),
        Some(&Tag::Compound(Compound::new()))
    );
    let saved = entity
        .get(&format!("lootr_player_{:032x}", 22))
        .unwrap()
        .get("12")
        .unwrap();
    assert_eq!(
        int(saved.get("components").unwrap(), "minecraft:map_id"),
        Ok(17)
    );
    assert_eq!(int(saved, "count"), Ok(1));
    assert!(entity.get("Items").is_none());

    let pristine = fs::read(&target_map).unwrap();
    gzip(&target_map, map_data(ver, 45));
    assert!(overlay_manifest::verify(&destination.0, &overlay).is_err());
    assert!(fixture_copy::create(&destination.0, &overlay, &output.0.join("refused")).is_err());
    assert!(!output.0.join("refused").exists());
    fs::write(&target_map, pristine).unwrap();
    gzip(&target_counter, map_counter(ver, 20));
    assert!(overlay_manifest::verify(&destination.0, &overlay).is_err());
    assert_eq!(int(&saved_map(&checked, counter_path), "map"), Ok(19));
}

fn saved_map(root: &Path, relative: &Path) -> Tag {
    saved(root, &root.join(relative))
        .unwrap()
        .get("data")
        .unwrap()
        .clone()
}

fn stew(count: i32, effects: Vec<Tag>) -> Tag {
    Tag::compound([
        ("id", text("minecraft:suspicious_stew")),
        ("count", Tag::Int(count)),
        (
            "components",
            Tag::compound([("minecraft:suspicious_stew_effects", Tag::List(effects))]),
        ),
    ])
}

fn stew_effect(id: &str, duration: i32) -> Tag {
    Tag::compound([("id", text(id)), ("duration", Tag::Int(duration))])
}

#[test]
fn shipwreck_map_items_keep_plain_stacks_without_inventing_world_references() {
    for &(id, max) in SHIPWRECK_MAP_SAMPLE {
        let stack = plain_stack(id, max);
        assert_eq!(stage::portable_stack(&stack), Ok(stack), "{id}");
        assert!(
            stage::portable_stack(&plain_stack(id, max + 1)).is_err(),
            "{id}"
        );

        let phantom_map = Tag::compound([
            ("id", text(id)),
            ("count", Tag::Int(1)),
            (
                "components",
                Tag::compound([("minecraft:map_id", Tag::Int(17))]),
            ),
        ]);
        assert!(stage::portable_stack(&phantom_map).is_err(), "{id}");
    }
}

#[test]
fn shipwreck_supply_preserves_stacks_and_only_vanilla_single_effect_stew() {
    let poison = stew_effect("minecraft:poison", 240);
    for &(id, limit) in &SHIPWRECK_SUPPLY_SAMPLE[..8] {
        let stack = plain_stack(id, limit);
        assert_eq!(stage::portable_stack(&stack), Ok(stack), "{id}");
        assert!(stage::portable_stack(&plain_stack(id, limit + 1)).is_err());
    }
    for effect in [
        poison.clone(),
        stew_effect("minecraft:saturation", 7),
        stew_effect("minecraft:blindness", 100),
        stew_effect("minecraft:weakness", 160),
        stew_effect("minecraft:night_vision", 200),
        stew_effect("minecraft:jump_boost", 140),
        Tag::compound([("id", text("minecraft:night_vision"))]),
    ] {
        let one = stew(1, vec![effect.clone()]);
        assert_eq!(stage::portable_stack(&one), Ok(one));
        assert!(stage::portable_stack(&stew(2, vec![effect])).is_err());
    }
    for effects in [
        vec![],
        vec![poison.clone(), poison.clone()],
        vec![stew_effect("minecraft:poison", 241)],
        vec![stew_effect("minecraft:saturation", 140)],
        vec![stew_effect("minecraft:regeneration", 160)],
        vec![stew_effect("fixture:poison", 240)],
        vec![Tag::compound([("id", text("minecraft:poison"))])],
        vec![Tag::compound([
            ("id", text("minecraft:poison")),
            ("duration", Tag::Int(240)),
            ("amplifier", Tag::Int(1)),
        ])],
    ] {
        assert!(stage::portable_stack(&stew(1, effects)).is_err());
    }
    assert!(stage::portable_stack(&plain_stack("minecraft:suspicious_stew", 1)).is_err());
}

const THROWABLE_FIXTURE: &[(&str, &str)] = &[
    ("minecraft:splash_potion", "minecraft:long_weakness"),
    ("minecraft:lingering_potion", "minecraft:slow_falling"),
];

const BREW_FIXTURE: &[(&str, i32, &str)] = &[
    ("minecraft:potion", 1, "minecraft:long_water_breathing"),
    ("minecraft:tipped_arrow", 3, "minecraft:long_weakness"),
];

#[test]
fn each_potion_form_preserves_named_references_and_its_stack_limit() {
    for (item, cap) in [
        ("minecraft:potion", 1),
        ("minecraft:splash_potion", 1),
        ("minecraft:lingering_potion", 1),
        ("minecraft:tipped_arrow", 64),
    ] {
        for name in stage::VANILLA_POTIONS {
            let potion = format!("minecraft:{name}");
            let sample = standard_potion_stack(item, cap, &potion);
            assert_eq!(stage::portable_stack(&sample), Ok(sample));
        }
        for (count, potion) in [
            (cap + 1, "minecraft:long_weakness"),
            (0, "minecraft:long_weakness"),
            (1, "pack:slow_falling"),
            (1, "slow_falling"),
            (1, "minecraft:unknown"),
        ] {
            assert!(stage::portable_stack(&standard_potion_stack(item, count, potion)).is_err());
        }
        assert!(stage::portable_stack(&plain_stack(item, 1)).is_err());
        for (field, value) in [
            ("custom_color", Tag::Int(44)),
            ("custom_name", text("custom")),
            (
                "custom_effects",
                Tag::List(vec![Tag::compound([("id", text("minecraft:slowness"))])]),
            ),
        ] {
            let mut unsafe_stack = standard_potion_stack(item, 1, "minecraft:slow_falling");
            let Some(Tag::Compound(contents)) = unsafe_stack
                .get_mut("components")
                .unwrap()
                .get_mut("minecraft:potion_contents")
            else {
                unreachable!()
            };
            contents.insert(field.into(), value);
            assert!(stage::portable_stack(&unsafe_stack).is_err());
        }
        let mut unsafe_stack = standard_potion_stack(item, 1, "minecraft:slow_falling");
        let Some(Tag::Compound(patch)) = unsafe_stack.get_mut("components") else {
            unreachable!()
        };
        patch.insert(
            "minecraft:potion_duration_scale".into(),
            Tag::Float(2.0f32.to_bits()),
        );
        assert!(stage::portable_stack(&unsafe_stack).is_err());
    }
}

fn water_breathing_potion(count: i32) -> Tag {
    standard_potion_stack("minecraft:potion", count, "minecraft:water_breathing")
}

fn standard_potion_stack(id: &str, count: i32, potion: &str) -> Tag {
    Tag::compound([
        ("id", text(id)),
        ("count", Tag::Int(count)),
        (
            "components",
            Tag::compound([(
                "minecraft:potion_contents",
                Tag::compound([("potion", text(potion))]),
            )]),
        ),
    ])
}

#[test]
fn buried_treasure_potion_accepts_only_the_verified_vanilla_contents() {
    let valid = water_breathing_potion(1);
    assert_eq!(stage::portable_stack(&valid), Ok(valid.clone()));
    assert!(stage::portable_stack(&water_breathing_potion(2)).is_err());
    assert!(stage::portable_stack(&plain_stack("minecraft:potion", 1)).is_err());
    for (field, value) in [
        ("potion", text("minecraft:water_breathing_long")),
        ("potion", text("fixture:water_breathing")),
        ("custom_color", Tag::Int(0x123456)),
        (
            "custom_effects",
            Tag::List(vec![Tag::Compound(Compound::new())]),
        ),
    ] {
        let mut against = valid.clone();
        let Some(Tag::Compound(contents)) = against
            .get_mut("components")
            .unwrap()
            .get_mut("minecraft:potion_contents")
        else {
            unreachable!()
        };
        contents.insert(field.into(), value);
        assert!(stage::portable_stack(&against).is_err(), "{field}");
    }
    let mut extra_patch = valid;
    let Some(Tag::Compound(patch)) = extra_patch.get_mut("components") else {
        unreachable!()
    };
    patch.insert("minecraft:max_stack_size".into(), Tag::Int(16));
    assert!(stage::portable_stack(&extra_patch).is_err());
}

#[test]
fn desert_pyramid_stacks_preserve_items_and_refuse_unsupported_patches() {
    for &(id, cap) in DESERT_PYRAMID_SAMPLE {
        let stack = |count| Tag::compound([("id", text(id)), ("count", Tag::Int(count))]);
        let plain = stack(cap);
        assert_eq!(stage::portable_stack(&plain), Ok(plain), "{id}");
        assert!(stage::portable_stack(&stack(cap + 1)).is_err(), "{id}");
        let customized = Tag::compound([
            ("id", text(id)),
            ("count", Tag::Int(1)),
            (
                "components",
                Tag::compound([(
                    "minecraft:custom_data",
                    Tag::compound([("marker", Tag::Int(1))]),
                )]),
            ),
        ]);
        assert!(stage::portable_stack(&customized).is_err(), "{id}");
    }
}

#[test]
fn mineshaft_items_do_not_admit_custom_components_or_26_3_only_loot() {
    for &(id, count) in MINESHAFT_SAMPLE {
        let plain = Tag::compound([("id", text(id)), ("count", Tag::Int(count))]);
        assert_eq!(stage::portable_stack(&plain), Ok(plain), "{id}");
        let name = Tag::compound([("minecraft:custom_name", text("custom"))]);
        let item = Tag::compound([
            ("id", text(id)),
            ("count", Tag::Int(count)),
            ("components", name),
        ]);
        assert!(stage::portable_stack(&item).is_err(), "{id}");
    }
    let new_disc = Tag::compound([
        ("id", text("minecraft:music_disc_bounce")),
        ("count", Tag::Int(1)),
    ]);
    assert!(stage::portable_stack(&new_disc).is_err());
}

fn java_book(levels: Tag, tooltip: Option<Tag>, count: i32) -> Tag {
    let mut stored = Compound::from([("levels".into(), levels)]);
    if let Some(tooltip) = tooltip {
        stored.insert("show_in_tooltip".into(), tooltip);
    }
    Tag::compound([
        ("id", text("minecraft:enchanted_book")),
        ("count", Tag::Int(count)),
        (
            "components",
            Tag::compound([("minecraft:stored_enchantments", Tag::Compound(stored))]),
        ),
    ])
}

#[test]
fn book_conversion_preserves_valid_levels_and_tooltip_but_refuses_ambiguous_data() {
    let mut seen = std::collections::BTreeSet::new();
    for &(id, max) in stage::BOOK_ENCHANTMENT_LIMITS {
        assert!(seen.insert(id));
        let key = format!("minecraft:{id}");
        let levels = |level| Tag::compound([(key.as_str(), Tag::Int(level))]);
        assert!(stage::portable_stack(&java_book(levels(max), None, 1)).is_ok());
        for wrong in [0, max + 1] {
            assert!(stage::portable_stack(&java_book(levels(wrong), None, 1)).is_err());
        }
    }
    let levels = Tag::compound([
        ("minecraft:efficiency", Tag::Int(3)),
        ("minecraft:mending", Tag::Int(1)),
    ]);
    let sample = |tooltip| stage::portable_stack(&java_book(levels.clone(), tooltip, 1));
    let hidden = sample(Some(Tag::Byte(0))).unwrap();
    let patch = hidden.get("components").unwrap();
    assert_eq!(patch.get("minecraft:stored_enchantments"), Some(&levels));
    assert_eq!(
        patch.get("minecraft:tooltip_display"),
        Some(&Tag::compound([
            ("hide_tooltip", Tag::Byte(0)),
            (
                "hidden_components",
                Tag::List(vec![text("minecraft:stored_enchantments")])
            ),
        ]))
    );
    assert_eq!(sample(None), sample(Some(Tag::Byte(1))));
    assert!(sample(Some(Tag::Byte(2))).is_err());
    assert!(sample(Some(Tag::Int(0))).is_err());
    for wrong in [
        Tag::Compound(Compound::new()),
        Tag::compound([("custom:mending", Tag::Int(1))]),
        Tag::compound([("minecraft:mending", Tag::Byte(1))]),
    ] {
        assert!(stage::portable_stack(&java_book(wrong, None, 1)).is_err());
    }
    assert!(stage::portable_stack(&java_book(levels.clone(), None, 2)).is_err());
    let mut custom = java_book(levels, None, 1);
    let Some(Tag::Compound(patch)) = custom.get_mut("components") else {
        unreachable!()
    };
    patch.insert(
        "minecraft:custom_name".into(),
        text("unsupported custom name"),
    );
    assert!(stage::portable_stack(&custom).is_err());
}

fn java_pickaxe(levels: Tag, tooltip: Tag, damage: Tag) -> Tag {
    Tag::compound([
        ("id", text("minecraft:diamond_pickaxe")),
        ("count", Tag::Int(1)),
        (
            "components",
            Tag::compound([
                ("minecraft:damage", damage),
                (
                    "minecraft:enchantments",
                    Tag::compound([("levels", levels), ("show_in_tooltip", tooltip)]),
                ),
            ]),
        ),
    ])
}

fn java_iron_pickaxe(levels: Tag, tooltip: Tag, damage: Tag) -> Tag {
    let mut item = java_pickaxe(levels, tooltip, damage);
    *item.get_mut("id").unwrap() = text("minecraft:iron_pickaxe");
    item
}

fn plain_stack(id: &str, count: i32) -> Tag {
    Tag::compound([("id", text(id)), ("count", Tag::Int(count))])
}

fn goat_horn(instrument: Tag, count: i32) -> Tag {
    Tag::compound([
        ("id", text("minecraft:goat_horn")),
        ("count", Tag::Int(count)),
        (
            "components",
            Tag::compound([("minecraft:instrument", instrument)]),
        ),
    ])
}

#[test]
fn outpost_items_keep_vanilla_horn_instruments_and_refuse_unsafe_patches() {
    // The Java outpost can save a plain horn. Explicit stock instrument
    // references must also keep their own sound rather than fall to Ponder.
    let plain_horn = plain_stack("minecraft:goat_horn", 1);
    assert_eq!(stage::portable_stack(&plain_horn), Ok(plain_horn));
    for &id in stage::VANILLA_HORN_INSTRUMENTS {
        let horn = goat_horn(text(id), 1);
        assert_eq!(stage::portable_stack(&horn), Ok(horn));
        assert!(stage::portable_stack(&goat_horn(text(id), 2)).is_err());
    }
    for unsupported in [
        text("test:custom"),
        text("#minecraft:regular_goat_horns"),
        Tag::compound([("sound_event", text("minecraft:block.note_block.harp"))]),
        Tag::Int(1),
    ] {
        assert!(stage::portable_stack(&goat_horn(unsupported, 1)).is_err());
    }
    let removed = Tag::compound([
        ("id", text("minecraft:goat_horn")),
        ("count", Tag::Int(1)),
        (
            "components",
            Tag::compound([(
                "!minecraft:instrument",
                Tag::compound([] as [(&str, Tag); 0]),
            )]),
        ),
    ]);
    assert!(stage::portable_stack(&removed).is_err());
    let mut horn = goat_horn(text("minecraft:sing_goat_horn"), 1);
    let Tag::Compound(parts) = horn.get_mut("components").unwrap() else {
        unreachable!();
    };
    parts.insert(
        "minecraft:custom_data".into(),
        Tag::compound([("test", Tag::Int(1))]),
    );
    assert!(stage::portable_stack(&horn).is_err());
    let crossbow = plain_stack("minecraft:crossbow", 1);
    assert_eq!(stage::portable_stack(&crossbow), Ok(crossbow));
    let charged = Tag::compound([
        ("id", text("minecraft:crossbow")),
        ("count", Tag::Int(1)),
        (
            "components",
            Tag::compound([(
                "minecraft:charged_projectiles",
                Tag::List(vec![plain_stack("minecraft:tipped_arrow", 1)]),
            )]),
        ),
    ]);
    assert!(stage::portable_stack(&charged).is_err());
    assert!(stage::portable_stack(&plain_stack("minecraft:crossbow", 2)).is_err());
    for &(id, limit) in OUTPOST_SAMPLE {
        assert!(stage::portable_stack(&plain_stack(id, limit)).is_ok());
        assert!(stage::portable_stack(&plain_stack(id, limit + 1)).is_err());
    }
}

fn with_item_name(mut item: Tag, name: Tag) -> Tag {
    let Tag::Compound(fields) = &mut item else {
        unreachable!();
    };
    let Tag::Compound(patch) = fields
        .entry("components".into())
        .or_insert_with(|| Tag::Compound(Compound::new()))
    else {
        unreachable!();
    };
    patch.insert("minecraft:custom_name".into(), name);
    item
}

#[test]
fn portable_stacks_keep_only_plain_names_without_losing_other_components() {
    use horizon_core::nbt::JavaString;

    let pick = java_pickaxe(
        Tag::compound([("minecraft:efficiency", Tag::Int(4))]),
        Tag::Byte(0),
        Tag::Int(37),
    );
    let name = text(r#"{"text":"Mine \"α\" ⛏"}"#);
    let named = stage::portable_stack(&with_item_name(pick.clone(), name)).unwrap();
    let mut unnamed = stage::portable_stack(&pick).unwrap();
    let Some(Tag::Compound(patch)) = unnamed.get_mut("components") else {
        unreachable!();
    };
    patch.insert(
        "minecraft:custom_name".into(),
        Tag::compound([("text", text("Mine \"α\" ⛏"))]),
    );
    assert_eq!(named, unnamed);
    let bucket = plain_stack("minecraft:bucket", 16);
    let named_bucket =
        stage::portable_stack(&with_item_name(bucket.clone(), text(r#""Cache""#))).unwrap();
    assert_eq!(int(&named_bucket, "count"), Ok(16));
    assert_eq!(
        named_bucket
            .get("components")
            .unwrap()
            .get("minecraft:custom_name"),
        Some(&text("Cache")),
    );
    for invalid in [
        text(r#"{"text":"a","text":"b"}"#),
        text(r#"{"text":"a","italic":false}"#),
        text(r#"{"text":"a","extra":["b"]}"#),
        text(r#"{"translate":"item.minecraft.bucket"}"#),
        text(r#""control\u000a""#),
        text(&format!("\"{}\"", "a".repeat(257))),
        Tag::compound([("text", text("already modern"))]),
        Tag::String(JavaString(vec![0xd800])),
    ] {
        assert!(stage::portable_stack(&with_item_name(bucket.clone(), invalid)).is_err());
    }
    assert!(
        stage::portable_stack(&with_item_name(
            plain_stack("minecraft:enchanted_book", 1),
            text(r#""Missing enchantments""#),
        ))
        .is_err()
    );
}

#[test]
fn iron_pickaxe_keeps_hidden_vanilla_enchantments_and_uses_its_own_durability() {
    let levels = Tag::compound([("minecraft:efficiency", Tag::Int(2))]);
    let sample = |damage| java_iron_pickaxe(levels.clone(), Tag::Byte(0), damage);
    let stack = stage::portable_stack(&sample(Tag::Int(249))).unwrap();
    let patch = stack.get("components").unwrap();
    assert_eq!(patch.get("minecraft:damage"), Some(&Tag::Int(249)));
    assert_eq!(patch.get("minecraft:enchantments"), Some(&levels));
    assert_eq!(
        patch.get("minecraft:tooltip_display"),
        Some(&Tag::compound([
            ("hide_tooltip", Tag::Byte(0)),
            (
                "hidden_components",
                Tag::List(vec![text("minecraft:enchantments")])
            ),
        ]))
    );
    for bad in [Tag::Int(-1), Tag::Int(250), Tag::Int(1560), Tag::Short(249)] {
        assert!(stage::portable_stack(&sample(bad)).is_err());
    }
    let mut stacked = sample(Tag::Int(1));
    *stacked.get_mut("count").unwrap() = Tag::Int(2);
    assert!(stage::portable_stack(&stacked).is_err());
}

#[test]
fn pickaxe_conversion_keeps_damage_and_valid_enchantments_only() {
    let levels = Tag::compound([
        ("minecraft:efficiency", Tag::Int(5)),
        ("minecraft:silk_touch", Tag::Int(1)),
        ("minecraft:unbreaking", Tag::Int(3)),
    ]);
    let sample = |tooltip, damage| java_pickaxe(levels.clone(), tooltip, damage);
    let visible = stage::portable_stack(&sample(Tag::Byte(1), Tag::Int(37))).unwrap();
    let patch = visible.get("components").unwrap();
    assert_eq!(patch.get("minecraft:enchantments"), Some(&levels));
    assert_eq!(patch.get("minecraft:damage"), Some(&Tag::Int(37)));
    assert!(patch.get("minecraft:tooltip_display").is_none());
    for damage in [Tag::Int(-1), Tag::Int(1561), Tag::Byte(37)] {
        assert!(stage::portable_stack(&sample(Tag::Byte(1), damage)).is_err());
    }
    assert!(stage::portable_stack(&sample(Tag::Byte(2), Tag::Int(37))).is_err());
    for bad_enchants in [
        Tag::compound([("minecraft:sharpness", Tag::Int(1))]),
        Tag::compound([("custom:unbreaking", Tag::Int(1))]),
        Tag::compound([("minecraft:efficiency", Tag::Int(6))]),
        Tag::compound([
            ("minecraft:fortune", Tag::Int(3)),
            ("minecraft:silk_touch", Tag::Int(1)),
        ]),
    ] {
        assert!(
            stage::portable_stack(&java_pickaxe(bad_enchants, Tag::Byte(1), Tag::Int(37))).is_err()
        );
    }
    let mut custom = sample(Tag::Byte(0), Tag::Int(37));
    if let Some(Tag::Compound(patch)) = custom.get_mut("components") {
        patch.insert("minecraft:repair_cost".into(), Tag::Int(2));
    } else {
        unreachable!();
    }
    assert!(stage::portable_stack(&custom).is_err());
}

#[test]
#[ignore = "requires an executable linked to the pinned Horizon DataFixer"]
fn pinned_offline_datafix_checks_portable_item_shapes() {
    use std::io::Write as _;
    use std::process::{Command, Stdio};

    let stack = |id: &str, count| Tag::compound([("id", text(id)), ("count", Tag::Int(count))]);
    let mut samples: Compound = stage::PORTABLE_STACK_LIMITS
        .iter()
        .map(|&(id, cap)| (id.into(), stack(id, cap)))
        .collect();
    for amplifier in 0..=4 {
        samples.insert(
            format!("ominous_bottle_{amplifier}").as_str().into(),
            ominous_bottle(Tag::Int(amplifier), 3),
        );
    }
    for &instrument in stage::VANILLA_HORN_INSTRUMENTS {
        samples.insert(instrument.into(), goat_horn(text(instrument), 1));
    }
    for &(id, enchantment, level, hidden) in SHIPWRECK_ARMOR_ENCHANTS {
        samples.insert(
            format!("shipwreck_{id}").as_str().into(),
            java_applied_enchant_stack(id, &[(enchantment, level)], hidden),
        );
    }
    for (key, enchantment, level, hidden) in [
        ("ruin_big_rod", "minecraft:luck_of_the_sea", 3, true),
        ("ruin_small_rod", "minecraft:lure", 2, false),
    ] {
        samples.insert(
            key.into(),
            java_applied_enchant_stack("minecraft:fishing_rod", &[(enchantment, level)], hidden),
        );
    }
    for (id, damage) in [
        ("minecraft:iron_axe", 124),
        ("minecraft:stone_axe", 88),
        ("minecraft:stone_pickaxe", 109),
    ] {
        samples.insert(
            format!("trial_corridor_{id}").as_str().into(),
            trial_corridor_tool(id, Tag::Int(damage)),
        );
    }
    samples.insert(
        "trial_intersection_diamond_axe".into(),
        trial_intersection_axe_pair(1000, false).0,
    );
    samples.insert(
        "trial_intersection_diamond_axe_hidden".into(),
        trial_intersection_axe_pair(1560, true).0,
    );
    samples.insert(
        "mansion_copper_vex_chainmail".into(),
        mansion_mail_pair(97, "minecraft:vex").0,
    );
    samples.insert(
        "village_worn_shears".into(),
        worn_tool(plain_stack("minecraft:shears", 1), 97),
    );
    for id in ["minecraft:diamond_hoe", "minecraft:diamond_leggings"] {
        samples.insert(
            format!("ancient_city_{id}").as_str().into(),
            ancient_equipment_pair(id).0,
        );
    }
    for &(i, ..) in END_CITY_TRIMS {
        samples.insert(
            format!("end_city_trim_{i}").as_str().into(),
            end_city_trim_pair(i).0,
        );
    }
    for (label, enchantment, level, damage, hidden) in [
        ("bastion_worn_crossbow", "minecraft:piercing", 4, 173, true),
        (
            "bastion_visible_crossbow",
            "minecraft:multishot",
            1,
            464,
            false,
        ),
    ] {
        samples.insert(
            label.into(),
            bastion_crossbow_pair(enchantment, level, damage, hidden).0,
        );
    }
    samples.insert(
        "loaded_multishot_volley".into(),
        with_projectiles(
            bastion_crossbow_pair("minecraft:multishot", 1, 173, true).0,
            multishot_projectiles(),
        ),
    );
    let loaded = bastion_crossbow_pair("minecraft:piercing", 4, 173, true).0;
    for (label, arrow) in [
        (
            "loaded_arrow_explicit_count",
            plain_stack("minecraft:arrow", 1),
        ),
        (
            "loaded_arrow_implicit_count",
            Tag::compound([("id", text("minecraft:arrow"))]),
        ),
    ] {
        samples.insert(
            label.into(),
            with_projectiles(loaded.clone(), Tag::List(vec![arrow])),
        );
    }
    for (label, dimension, tracked) in [
        ("bound_compass_default", "minecraft:overworld", None),
        (
            "bound_compass_explicit",
            "minecraft:the_nether",
            Some(Tag::Byte(1)),
        ),
    ] {
        samples.insert(
            label.into(),
            bound_compass(dimension, [-273, 82, 291], tracked),
        );
    }
    for dye in DYED_SHULKER_COLORS {
        let id = format!("minecraft:{dye}_shulker_box");
        samples.insert(
            format!("packed_shulker_{dye}").as_str().into(),
            packed_shulker_item(&id, fixture_shulker_contents(), 1),
        );
    }
    samples.insert(
        "packed_shulker_box".into(),
        packed_shulker(fixture_shulker_contents(), 1),
    );
    samples.insert(
        "signed_book_raw_wrapper".into(),
        signed_book_fixture(true, true, 1),
    );
    samples.insert(
        "signed_book_shorthand".into(),
        signed_book_fixture(true, false, 16),
    );
    samples.insert(
        "firework_rocket".into(),
        rocket_stack(2, Tag::Byte(2), Some(rocket_explosions())),
    );
    for dye in [false, true] {
        for enchant in [false, true] {
            samples.insert(
                format!("dyed_leather_{dye}_{enchant}").as_str().into(),
                dyed_chestplate(true, dye, enchant),
            );
        }
    }
    samples.insert("patterned_shield".into(), patterned_shield(1, 37));
    samples.insert(
        "patterned_banner".into(),
        patterned_banner(
            "minecraft:blue_banner",
            1,
            Tag::List(patterned_banner_layers()),
        ),
    );
    samples.insert(
        "plain_filled_map".into(),
        stage::portable_stack(&plain_map(17)).unwrap(),
    );
    let Tag::Compound(mut old_treasure) = treasure_map(17, 192.0, -64.0) else {
        unreachable!()
    };
    old_treasure.remove(&"Slot".into());
    samples.insert("red_x_buried_treasure".into(), Tag::Compound(old_treasure));
    for (item, _) in THROWABLE_FIXTURE {
        for name in stage::VANILLA_POTIONS {
            samples.insert(
                format!("{item}/{name}").as_str().into(),
                standard_potion_stack(item, 1, &format!("minecraft:{name}")),
            );
        }
    }
    for (item, _, _) in BREW_FIXTURE {
        let cap = if *item == "minecraft:tipped_arrow" {
            64
        } else {
            1
        };
        for name in stage::VANILLA_POTIONS {
            samples.insert(
                format!("{item}/{name}").as_str().into(),
                standard_potion_stack(item, cap, &format!("minecraft:{name}")),
            );
        }
    }
    samples.insert("buried_treasure_potion".into(), water_breathing_potion(1));
    for offset in [1, 2, 10, 11] {
        samples.insert(
            format!("trial_supply_{offset}").as_str().into(),
            trial_supply_stack(offset),
        );
    }
    samples.insert(
        "shipwreck_stew_poison".into(),
        stew(1, vec![stew_effect("minecraft:poison", 240)]),
    );
    samples.insert(
        "shipwreck_stew_saturation".into(),
        stew(1, vec![stew_effect("minecraft:saturation", 7)]),
    );
    samples.insert(
        "shipwreck_stew_default".into(),
        stew(
            1,
            vec![Tag::compound([("id", text("minecraft:night_vision"))])],
        ),
    );
    for damage in [0, 37, 1560] {
        let Tag::Compound(mut pick) = stack("minecraft:diamond_pickaxe", 1) else {
            unreachable!()
        };
        pick.insert(
            "components".into(),
            Tag::compound([("minecraft:damage", Tag::Int(damage))]),
        );
        samples.insert(
            format!("damage_{damage}").as_str().into(),
            Tag::Compound(pick),
        );
    }
    let enchants = Tag::compound([
        ("minecraft:efficiency", Tag::Int(5)),
        ("minecraft:fortune", Tag::Int(3)),
        ("minecraft:unbreaking", Tag::Int(3)),
        ("minecraft:mending", Tag::Int(1)),
        ("minecraft:vanishing_curse", Tag::Int(1)),
    ]);
    samples.insert(
        "visible_pickaxe".into(),
        java_pickaxe(enchants, Tag::Byte(1), Tag::Int(37)),
    );
    samples.insert(
        "hidden_pickaxe".into(),
        java_pickaxe(
            Tag::compound([("minecraft:silk_touch", Tag::Int(1))]),
            Tag::Byte(0),
            Tag::Int(1560),
        ),
    );
    for tooltip in [0, 1] {
        let iron = java_iron_pickaxe(
            Tag::compound([("minecraft:efficiency", Tag::Int(2))]),
            Tag::Byte(tooltip),
            Tag::Int(249),
        );
        samples.insert(
            format!("iron_pickaxe_tooltip_{tooltip}").as_str().into(),
            iron,
        );
    }
    let wrong_item_enchant = java_pickaxe(
        Tag::compound([("minecraft:sharpness", Tag::Int(1))]),
        Tag::Byte(1),
        Tag::Int(37),
    );
    assert!(stage::portable_stack(&wrong_item_enchant).is_err());
    samples.insert("unsupported_pickaxe".into(), wrong_item_enchant);
    let levels = Tag::Compound(
        stage::BOOK_ENCHANTMENT_LIMITS
            .iter()
            .map(|&(name, max)| (format!("minecraft:{name}").as_str().into(), Tag::Int(max)))
            .collect(),
    );
    samples.insert("visible_book".into(), java_book(levels.clone(), None, 1));
    samples.insert(
        "named_book".into(),
        with_item_name(
            java_book(levels.clone(), None, 1),
            text(r#"{"text":"Notes — Δ"}"#),
        ),
    );
    samples.insert(
        "named_pickaxe".into(),
        with_item_name(
            java_pickaxe(
                Tag::compound([("minecraft:efficiency", Tag::Int(4))]),
                Tag::Byte(0),
                Tag::Int(37),
            ),
            text(r#"{"text":"Mine \"α\" ⛏"}"#),
        ),
    );
    samples.insert(
        "named_bucket_stack".into(),
        with_item_name(plain_stack("minecraft:bucket", 16), text(r#""Cache""#)),
    );
    samples.insert(
        "hidden_book".into(),
        java_book(levels, Some(Tag::Byte(0)), 1),
    );
    // Keep the DataFixer test executable's per-request size bound. As the
    // known-safe item set grows, verify every sample in bounded batches.
    let mut samples = samples.into_iter();
    let datafixer = std::env::var_os("LOOTR_FIXTURE_DATAFIXER").unwrap();
    loop {
        let batch: Compound = samples.by_ref().take(64).collect();
        if batch.is_empty() {
            break;
        }
        let input = NamedTag {
            name: "generated_item_samples".into(),
            tag: Tag::Compound(batch),
        };
        let limit = Limits {
            max_bytes: 65536,
            max_depth: 16,
            ..Limits::default()
        };
        let bytes = write_named(&input, limit).unwrap();
        let mut child = Command::new(&datafixer)
            .arg("--item-samples")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(&bytes).unwrap();
        let result = child.wait_with_output().unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let (fixed, used) = read_named(&result.stdout, limit).unwrap();
        assert_eq!(used, result.stdout.len());
        let (Tag::Compound(source), Tag::Compound(output)) = (input.tag, fixed.tag) else {
            panic!("DataFixer item samples must retain the compound wrapper");
        };
        assert_eq!(source.len(), output.len());
        for (name, item) in source {
            let name = name.to_string_lossy();
            let actual = output.get(&name.as_str().into()).unwrap();
            if name == "unsupported_pickaxe" {
                // The negative control proves the real upgrade ran and why copying
                // arbitrary Java component NBT into a private slot is unsafe.
                assert_ne!(&item, actual);
                assert_eq!(
                    actual
                        .get("components")
                        .unwrap()
                        .get("minecraft:enchantments"),
                    Some(&Tag::compound([("minecraft:sharpness", Tag::Int(1))]))
                );
            } else {
                assert_eq!(
                    &stage::portable_stack(&item).unwrap(),
                    actual,
                    "sample {name}"
                );
            }
        }
    }
}

fn fixture_files(root: &Path, dir: &Path, files: &mut BTreeMap<PathBuf, Vec<u8>>) {
    for entry in fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        let kind = entry.file_type().unwrap();
        if kind.is_dir() {
            fixture_files(root, &path, files);
        } else {
            assert!(kind.is_file(), "unexpected fixture file type");
            files.insert(
                path.strip_prefix(root).unwrap().into(),
                fs::read(&path).unwrap(),
            );
        }
    }
}

fn fixture_game_time(world: &Path) -> i64 {
    let level = saved(world, &world.join("level.dat")).unwrap();
    let Some(Tag::Long(time)) = level.get("Data").unwrap().get("Time") else {
        panic!("missing fixture world clock");
    };
    *time
}

fn upstream_fixture_deadline(world: &Path, kind: &str, id: u128) -> i64 {
    let bucket = format!("{:02x}", id >> 120);
    let path = world.join(format!("data/lootr/ticking/{kind}/{bucket}.dat"));
    let root = saved(world, &path).unwrap();
    let data = root.get("data").unwrap();
    let rows = list(data, "result").unwrap();
    assert_eq!(rows.len(), 1, "fixture should write one real {kind} record");
    assert_eq!(
        uuid(rows[0].get("id")),
        Ok(id),
        "timer must match the source holder"
    );
    let Some(Tag::Long(at)) = rows[0].get("value") else {
        panic!("expected upstream's long deadline");
    };
    assert!(*at >= 0, "active timer cannot be a cleared record");
    *at
}

fn checked_fixture_timer_checkpoint(clock: i64, entity: &Tag) -> Option<(i64, i64, i64)> {
    let Some(Tag::Long(refresh)) = entity.get("lootr_refresh_at") else {
        return None;
    };
    let Some(Tag::Long(decay)) = entity.get("lootr_decay_at") else {
        return None;
    };
    let remaining = refresh.checked_sub(clock)?;
    (clock >= 0 && *decay == clock && (1..=1200).contains(&remaining))
        .then_some((clock, *refresh, *decay))
}

#[test]
fn checked_fixture_timer_checkpoint_requires_long_fields_and_exact_due_decay() {
    let payload =
        |refresh, decay| Tag::compound([("lootr_refresh_at", refresh), ("lootr_decay_at", decay)]);
    for remaining in [1, 1200] {
        assert_eq!(
            checked_fixture_timer_checkpoint(
                400,
                &payload(Tag::Long(400 + remaining), Tag::Long(400)),
            ),
            Some((400, 400 + remaining, 400))
        );
    }
    for (clock, refresh, decay) in [
        (400, Tag::Long(400), Tag::Long(400)),
        (400, Tag::Long(1601), Tag::Long(400)),
        (400, Tag::Long(401), Tag::Long(399)),
        (400, Tag::Long(401), Tag::Long(401)),
        (400, Tag::Long(401), Tag::Int(400)),
        (400, Tag::Int(401), Tag::Long(400)),
        (-1, Tag::Long(401), Tag::Long(-1)),
        (i64::MIN, Tag::Long(i64::MAX), Tag::Long(i64::MIN)),
    ] {
        assert_eq!(
            checked_fixture_timer_checkpoint(clock, &payload(refresh, decay)),
            None
        );
    }
}

fn verify_retained_java_entity_regions(
    java: &BTreeMap<PathBuf, Vec<u8>>,
    source_region: &Path,
    pos: [i32; 3],
    index: usize,
) {
    let clone = || {
        let world = Scratch::new();
        for (name, bytes) in java {
            let dest = world.0.join(name);
            fs::create_dir_all(dest.parent().unwrap()).unwrap();
            fs::write(dest, bytes).unwrap();
        }
        world
    };
    let upgrade = |world: &Path| {
        let result =
            std::process::Command::new(std::env::var_os("LOOTR_FIXTURE_DATAFIXER").unwrap())
                .arg(world)
                .output()
                .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
    };
    let mixed = clone();
    let clean_source = clone();
    let java_path = clean_source.0.join(source_region);
    let canonical = clean_source.0.canonicalize().unwrap();
    let mut chunk = region::Region::open(&canonical, &java_path)
        .unwrap()
        .entity_chunk(index, VERSION)
        .unwrap();
    let Some(Tag::List(actors)) = chunk.get_mut("Entities") else {
        panic!("missing Java actors");
    };
    assert_eq!(actors.len(), 2);
    assert_eq!(
        actors
            .iter()
            .filter(|row| string(row, "id").unwrap().starts_with("lootr:"))
            .count(),
        1
    );
    actors.retain(|row| string(row, "id").as_deref() == Ok("minecraft:chest_minecart"));
    assert_eq!(actors.len(), 1);
    write_region_at(
        &java_path,
        chunk,
        [pos[0].div_euclid(16), pos[2].div_euclid(16)],
    );

    let clean_upgrade = Scratch::new();
    let mut files = BTreeMap::new();
    fixture_files(&clean_source.0, &clean_source.0, &mut files);
    for (name, bytes) in &files {
        let path = clean_upgrade.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }
    upgrade(&mixed.0);
    upgrade(&clean_upgrade.0);
    let upgraded = Path::new("dimensions/minecraft/overworld").join(source_region);
    let ordinary_path = clean_upgrade.0.join(&upgraded);
    let clean_bytes = fs::read(&ordinary_path).unwrap();
    let scratch = Scratch::new();
    let overlay = scratch.0.join("verified-overlay");
    let fixture = scratch.0.join("verified-fixture");
    assert!(build_region_overlay(&clean_source.0, &clean_upgrade.0, &overlay, io::sink()).unwrap());
    assert_eq!(
        fixture_copy::create(&clean_upgrade.0, &overlay, &fixture),
        Ok(1)
    );
    assert_eq!(fs::read(fixture.join(&upgraded)).unwrap(), clean_bytes);
    let root = fixture.canonicalize().unwrap();
    let cart_chunk = region::Region::open(&root, &root.join(&upgraded))
        .unwrap()
        .entity_chunk(index, horizon_core::version::DATA_VERSION)
        .unwrap();
    let carts = list(&cart_chunk, "Entities").unwrap();
    assert_eq!(carts.len(), 1);
    assert_eq!(
        string(&carts[0], "id").as_deref(),
        Ok("minecraft:chest_minecart")
    );
    let stacks = list(&carts[0], "Items").unwrap();
    assert_eq!(stacks.len(), 1);
    assert_eq!(
        string(&stacks[0], "id").as_deref(),
        Ok("minecraft:iron_ingot")
    );
    assert_eq!(int(&stacks[0], "count"), Ok(2));

    let mixed_bytes = fs::read(mixed.0.join(&upgraded)).unwrap();
    let refused = scratch.0.join("refused-fixture");
    let failed_overlay = scratch.0.join("refused-overlay");
    // Simulate an entity region replaced after publication. The checked
    // base level, claim sidecars and selected terrain files remain the same.
    fs::write(&ordinary_path, &mixed_bytes).unwrap();
    assert_eq!(overlay_manifest::verify(&clean_upgrade.0, &overlay), Ok(1));
    for result in [
        build_region_overlay(
            &clean_source.0,
            &clean_upgrade.0,
            &failed_overlay,
            io::sink(),
        )
        .map(|_| ()),
        fixture_copy::create(&clean_upgrade.0, &overlay, &refused).map(|_| ()),
    ] {
        let err =
            result.expect_err("the real unverified Minecart cannot survive the destination audit");
        assert!(
            err.contains("Lootr entity needs separate migration"),
            "{err}"
        );
    }
    assert!(!refused.exists() && !failed_overlay.exists());
    assert_eq!(fs::read(ordinary_path).unwrap(), mixed_bytes);
    assert_eq!(fs::read(java_path).unwrap(), files[source_region]);
    println!(
        "The real upgraded Lootr cart blocked both destination paths; the ordinary chest minecart and its two ingots were copied unchanged."
    );
}

fn verify_real_java_reference_refusal(
    source: &Path,
    upgraded: &Path,
    dimension: &str,
    neighbor: [i32; 3],
    before: &BTreeMap<PathBuf, Vec<u8>>,
    fixed: &BTreeMap<PathBuf, Vec<u8>>,
) {
    let source = source.canonicalize().unwrap();
    let upgraded = upgraded.canonicalize().unwrap();
    let (region, slot) = region::address(dimension, neighbor).unwrap();
    let java_chunk = region::Region::open(&source, &source.join(region))
        .unwrap()
        .chunk_version(slot, VERSION)
        .unwrap();
    let custom = block_entity(&java_chunk, neighbor).unwrap();
    let id = uuid(custom.get("LootrId")).unwrap();
    let path = PathBuf::from(format!("data/lootr/{}.dat", uuid_key(id)));
    let java_file = saved(&source, &source.join(&path)).unwrap();
    let data = java_file.get("data").unwrap();
    // The real custom chest still uses the ordinary chest type ID.
    // Reference metadata, not this ID alone, distinguishes its save.
    assert_eq!(string(data, "newType").as_deref(), Ok("lootr:chest"));
    assert_eq!(int(data, "referenceSize"), Ok(27));
    assert!(data.get("table").is_none());
    let stack = &list(data.get("reference").unwrap(), "Items").unwrap()[0];
    assert_eq!(string(stack, "id").as_deref(), Ok("minecraft:iron_ingot"));
    assert_eq!(int(stack, "count"), Ok(2));
    assert_eq!(inspect_inventories(data), Ok([1, 1, 0]));

    let (region, slot) = region::upgraded_address(dimension, neighbor).unwrap();
    let target = region::Region::open(&upgraded, &upgraded.join(region))
        .unwrap()
        .chunk_version(slot, horizon_core::version::DATA_VERSION)
        .unwrap();
    assert_eq!(
        uuid(block_entity(&target, neighbor).unwrap().get("LootrId")),
        Ok(id)
    );
    assert_eq!(before[&path], fixed[&path]);

    let output = Scratch::new();
    let stage = output.0.join("claims.lootr-stage");
    let overlay = output.0.join("overlay");
    assert_eq!(audit(&source, io::sink()), Ok(false));
    let mut report = Vec::new();
    assert_eq!(stage_claims(&source, &stage, &mut report), Ok(false));
    let summary = String::from_utf8(report).unwrap();
    assert!(
        summary.contains("Java reference inventory requires separate migration"),
        "{summary}"
    );
    assert!(summary.contains("matched=1 blocked="), "{summary}");
    assert!(!summary.contains("minecraft:iron_ingot"), "{summary}");
    assert_eq!(
        build_region_overlay(&source, &upgraded, &overlay, io::sink()),
        Ok(false)
    );
    assert!(!stage.exists() && !overlay.exists());
    let mut source_after = BTreeMap::new();
    fixture_files(&source, &source, &mut source_after);
    assert_eq!(&source_after, before);
    let mut upgraded_after = BTreeMap::new();
    fixture_files(&upgraded, &upgraded, &mut upgraded_after);
    assert_eq!(&upgraded_after, fixed);
    println!(
        "Real custom-chest reference and a spent owner survived the offline upgrade; both exporters refused the mixed save and left both inputs byte-identical."
    );
}

#[test]
#[ignore = "requires the opt-in upstream Java GameTest harness and pinned DataFixer"]
fn upstream_java_gametest_then_lootr_overlay() {
    let source = PathBuf::from(std::env::var_os("LOOTR_JAVA_FIXTURE").unwrap());
    let (table, extra_stacks) = match std::env::var("LOOTR_FIXTURE_TABLE").as_deref() {
        Ok("simple_dungeon") => (TABLE, &[][..]),
        Ok("ancient_city") => ("minecraft:chests/ancient_city", ANCIENT_CITY_SAMPLE),
        Ok("jungle_temple") => ("minecraft:chests/jungle_temple", JUNGLE_TEMPLE_SAMPLE),
        Ok("end_city_treasure") => ("minecraft:chests/end_city_treasure", END_CITY_SAMPLE),
        Ok("ruined_portal") => ("minecraft:chests/ruined_portal", RUINED_PORTAL_SAMPLE),
        Ok("bastion_other") => ("minecraft:chests/bastion_other", BASTION_SAMPLE),
        Ok("bastion_treasure") => ("minecraft:chests/bastion_treasure", BASTION_TREASURE_SAMPLE),
        Ok("bastion_hoglin_stable") => (
            "minecraft:chests/bastion_hoglin_stable",
            BASTION_STABLE_SAMPLE,
        ),
        Ok("abandoned_mineshaft") => ("minecraft:chests/abandoned_mineshaft", MINESHAFT_SAMPLE),
        Ok("desert_pyramid") => ("minecraft:chests/desert_pyramid", DESERT_PYRAMID_SAMPLE),
        Ok("buried_treasure") => ("minecraft:chests/buried_treasure", BURIED_TREASURE_SAMPLE),
        Ok("shipwreck_supply") => ("minecraft:chests/shipwreck_supply", SHIPWRECK_SUPPLY_SAMPLE),
        Ok("shipwreck_map") => ("minecraft:chests/shipwreck_map", SHIPWRECK_MAP_SAMPLE),
        Ok("pillager_outpost") => ("minecraft:chests/pillager_outpost", OUTPOST_SAMPLE),
        Ok("nether_bridge") => ("minecraft:chests/nether_bridge", FORTRESS_SAMPLE),
        Ok("stronghold_library") => (
            "minecraft:chests/stronghold_library",
            STRONGHOLD_LIBRARY_SAMPLE,
        ),
        Ok("stronghold_corridor") => (
            "minecraft:chests/stronghold_corridor",
            STRONGHOLD_CORRIDOR_SAMPLE,
        ),
        Ok("trial_chambers/entrance") => (
            "minecraft:chests/trial_chambers/entrance",
            TRIAL_ENTRANCE_SAMPLE,
        ),
        Ok("trial_chambers/intersection") => (
            "minecraft:chests/trial_chambers/intersection",
            TRIAL_INTERSECTION_CHEST_SAMPLE,
        ),
        Ok("trial_chambers/intersection_barrel") => (
            "minecraft:chests/trial_chambers/intersection_barrel",
            TRIAL_INTERSECTION_BARREL_SAMPLE,
        ),
        Ok("trial_chambers/corridor") => (
            "minecraft:chests/trial_chambers/corridor",
            TRIAL_CORRIDOR_SAMPLE,
        ),
        Ok("trial_chambers/supply") => (
            "minecraft:chests/trial_chambers/supply",
            TRIAL_SUPPLY_SAMPLE,
        ),
        Ok("underwater_ruin_big") => ("minecraft:chests/underwater_ruin_big", RUIN_BIG_SAMPLE),
        Ok("underwater_ruin_small") => {
            ("minecraft:chests/underwater_ruin_small", RUIN_SMALL_SAMPLE)
        }
        Ok("village/village_weaponsmith") => (
            "minecraft:chests/village/village_weaponsmith",
            WEAPONSMITH_SAMPLE,
        ),
        Ok("village/village_fisher") => ("minecraft:chests/village/village_fisher", FISHER_SAMPLE),
        Ok("village/village_mason") => ("minecraft:chests/village/village_mason", MASON_SAMPLE),
        Ok("village/village_butcher") => {
            ("minecraft:chests/village/village_butcher", BUTCHER_SAMPLE)
        }
        Ok("village/village_shepherd") => {
            ("minecraft:chests/village/village_shepherd", SHEPHERD_SAMPLE)
        }
        Ok("village/village_snowy_house") => (
            "minecraft:chests/village/village_snowy_house",
            SNOWY_HOUSE_SAMPLE,
        ),
        Ok("woodland_mansion") => ("minecraft:chests/woodland_mansion", MANSION_SAMPLE),
        _ => panic!("fixture generator must set a supported loot table"),
    };
    let with_treasure_map = std::env::var("LOOTR_FIXTURE_TREASURE_MAP").as_deref() == Ok("yes");
    let with_map =
        with_treasure_map || std::env::var("LOOTR_FIXTURE_FILLED_MAP").as_deref() == Ok("yes");
    let with_timers = match std::env::var("LOOTR_FIXTURE_TIMERS").as_deref() {
        Ok("yes") => true,
        Ok("no") => false,
        _ => panic!("fixture generator must set its timer mode"),
    };
    let (kind, facing, chest_waterlogged) =
        match std::env::var("LOOTR_FIXTURE_CONTAINER").as_deref() {
            Ok("chest") => ("lootr:lootr_chest", "north", Some("false")),
            Ok("trapped-chest") => ("lootr:lootr_trapped_chest", "east", Some("true")),
            Ok("barrel") => ("lootr:lootr_barrel", "up", None),
            Ok("shulker") => ("lootr:lootr_shulker", "east", None),
            _ => panic!("fixture generator must set a supported container kind"),
        };
    let owner_id = |variable| {
        let raw = std::env::var(variable).unwrap();
        let id = u128::from_str_radix(&raw, 16).unwrap();
        assert_ne!(id, 0);
        id
    };
    let empty = format!("lootr_player_{:032x}", owner_id("LOOTR_FIXTURE_EMPTY"));
    let stocked = format!("lootr_player_{:032x}", owner_id("LOOTR_FIXTURE_STOCKED"));
    assert_ne!(empty, stocked);
    let pos: [i32; 3] = std::env::var("LOOTR_JAVA_FIXTURE_POS")
        .unwrap()
        .split(',')
        .map(|part| part.parse().unwrap())
        .collect::<Vec<_>>()
        .try_into()
        .unwrap();
    let dx = if pos[0] & 15 == 15 { -1 } else { 1 };
    let neighbor = [pos[0] + dx, pos[1], pos[2]];
    let dimension = std::env::var("LOOTR_FIXTURE_DIMENSION").unwrap();
    let dimension = dimension.as_str();
    let lodestone = (std::env::var("LOOTR_FIXTURE_LODESTONE_COMPASS").as_deref() == Ok("yes"))
        .then(|| {
            let [x, y, z] = pos;
            [x + if x.rem_euclid(16) > 10 { -5 } else { 5 }, y, z]
        });
    let expected_region = match dimension {
        "minecraft:overworld" => "region",
        "minecraft:the_nether" => "DIM-1/region",
        "minecraft:the_end" => "DIM1/region",
        _ => panic!("unknown fixture dimension"),
    };
    let mut before = BTreeMap::new();
    fixture_files(&source, &source, &mut before);
    if std::env::var("LOOTR_FIXTURE_ENTITY_REFUSAL").as_deref() == Ok("yes") {
        let output = Scratch::new();
        let stage = output.0.join("claims.lootr-stage");
        let overlay = output.0.join("overlay");
        let destination = output.0.join("stopped-destination");
        fs::create_dir(&destination).unwrap();
        let mut report = Vec::new();
        assert!(!stage_claims(&source, &stage, &mut report).unwrap());
        let report = String::from_utf8(report).unwrap();
        assert!(report.contains("matched=1 blocked=1"), "{report}");
        assert!(
            report.contains("1 unsupported Lootr entity record(s)"),
            "{report}"
        );
        assert!(!build_region_overlay(&source, &destination, &overlay, io::sink()).unwrap());
        assert!(!stage.exists() && !overlay.exists());
        let mut after = BTreeMap::new();
        fixture_files(&source, &source, &mut after);
        assert_eq!(after, before, "source save changed during a refused export");

        // Re-use real, stopped Java Anvil bytes. The minecart's chunk is
        // only present below a nested custom dimension in this scratch copy,
        // and the real block chunk still exists at its original address too.
        let relocated = Scratch::new();
        let (real_block_region, slot) = region::address(dimension, pos).unwrap();
        let region_name = real_block_region.file_name().unwrap();
        let real_entity_region = Path::new("entities").join(region_name);
        assert!(before.contains_key(&real_entity_region));
        let custom = Path::new("dimensions/lootr_qa/deep/review");
        for (name, bytes) in &before {
            let relative = if *name == real_entity_region {
                custom.join("entities").join(region_name)
            } else {
                name.clone()
            };
            let path = relocated.0.join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        }
        let block_copy = relocated.0.join(custom).join(&real_block_region);
        fs::create_dir_all(block_copy.parent().unwrap()).unwrap();
        fs::write(&block_copy, &before[&real_block_region]).unwrap();
        let mut relocated_before = BTreeMap::new();
        fixture_files(&relocated.0, &relocated.0, &mut relocated_before);
        let mut report = Vec::new();
        assert!(!stage_claims(&relocated.0, &stage, &mut report).unwrap());
        let report = String::from_utf8(report).unwrap();
        assert!(
            report.contains("Lootr block entity in a custom dimension"),
            "{report}"
        );
        assert!(
            report.contains("1 unsupported Lootr entity record(s)"),
            "{report}"
        );
        assert!(
            report.contains("review") && report.contains("matched=1 blocked=2"),
            "{report}"
        );
        assert!(!build_region_overlay(&relocated.0, &destination, &overlay, io::sink()).unwrap());
        assert!(!stage.exists() && !overlay.exists());
        let mut relocated_after = BTreeMap::new();
        fixture_files(&relocated.0, &relocated.0, &mut relocated_after);
        assert_eq!(relocated_before, relocated_after);
        println!("The real unclaimed Java Lootr minecart blocked both kinds of export.");
        println!("The same real bytes at nested custom-dimension addresses blocked both exports.");
        verify_retained_java_entity_regions(&before, &real_entity_region, pos, slot);
        return;
    }
    let upgraded = Scratch::new();
    for (name, bytes) in &before {
        let dest = upgraded.0.join(name);
        fs::create_dir_all(dest.parent().unwrap()).unwrap();
        fs::write(dest, bytes).unwrap();
    }
    let result = std::process::Command::new(std::env::var_os("LOOTR_FIXTURE_DATAFIXER").unwrap())
        .arg(&upgraded.0)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    println!("{}", String::from_utf8_lossy(&result.stdout));

    let mut fixed = BTreeMap::new();
    fixture_files(&upgraded.0, &upgraded.0, &mut fixed);
    if std::env::var("LOOTR_FIXTURE_REFERENCE_REFUSAL").as_deref() == Ok("yes") {
        verify_real_java_reference_refusal(
            &source,
            &upgraded.0,
            dimension,
            neighbor,
            &before,
            &fixed,
        );
        return;
    }
    let scratch = Scratch::new();
    let output = scratch.0.join("overlay");
    let mut report = Vec::new();
    let completed = build_region_overlay(&source, &upgraded.0, &output, &mut report);
    assert_eq!(completed, Ok(true), "{}", String::from_utf8_lossy(&report));
    assert_eq!(overlay_manifest::verify(&upgraded.0, &output), Ok(1));

    // Keep genuine Java sidecars and terrain, but change the upgraded seed
    // in a separate stopped clone. Neither new nor already-built overlays
    // may be used with the wrong generator.
    let wrong_generator = Scratch::new();
    for (name, bytes) in &fixed {
        let path = wrong_generator.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }
    let path = wrong_generator.0.join(overlay::GENERATOR_PATH);
    let canonical = wrong_generator.0.canonicalize().unwrap();
    let mut changed = saved(&canonical, &path).unwrap();
    let seed = changed.get_mut("data").unwrap().get_mut("seed").unwrap();
    let Tag::Long(actual) = *seed else {
        panic!("expected signed generator seed")
    };
    *seed = Tag::Long(actual ^ 1);
    gzip(&path, changed);
    let wrong = fs::read(&path).unwrap();
    let wrong_overlay = scratch.0.join("refused-generator-overlay");
    let wrong_fixture = scratch.0.join("refused-generator-fixture");
    assert_eq!(
        build_region_overlay(&source, &wrong_generator.0, &wrong_overlay, io::sink()),
        Err("Java source and upgraded world have different generator seeds".into()),
    );
    assert!(overlay_manifest::verify(&wrong_generator.0, &output).is_err());
    assert!(fixture_copy::create(&wrong_generator.0, &output, &wrong_fixture).is_err());
    assert!(!wrong_overlay.exists() && !wrong_fixture.exists());
    assert_eq!(fs::read(&path).unwrap(), wrong);
    println!("Changing only the upgraded generator seed blocked both overlay paths.");
    // A stopped clone with identical terrain and claims but a different
    // structure switch must also be refused, even before it is fingerprinted.
    fs::write(&path, &fixed[Path::new(overlay::GENERATOR_PATH)]).unwrap();
    let mut changed = saved(&canonical, &path).unwrap();
    let flag = changed
        .get_mut("data")
        .unwrap()
        .get_mut("generate_structures")
        .expect("pinned DataFixer must rename the genuine Java structure setting");
    let Tag::Byte(flag @ (0 | 1)) = flag else {
        panic!("expected a saved generator structure switch")
    };
    *flag = 1 - *flag;
    gzip(&path, changed);
    let unchanged = fs::read(&path).unwrap();
    assert_eq!(
        build_region_overlay(&source, &wrong_generator.0, &wrong_overlay, io::sink()),
        Err("Java source and upgraded world disagree on structure generation".into()),
    );
    assert!(fixture_copy::create(&wrong_generator.0, &output, &wrong_fixture).is_err());
    assert!(!wrong_overlay.exists() && !wrong_fixture.exists());
    assert_eq!(fs::read(&path).unwrap(), unchanged);
    println!("Changing only the upgraded structure switch blocked both overlay paths.");
    if table == "minecraft:chests/stronghold_library" && !with_map {
        let (_, _, manifest) = overlay_manifest::checked(&upgraded.0, &output).unwrap();
        assert!(
            manifest.maps.is_none(),
            "empty maps do not reference world map data"
        );
    }

    // Change only the spelling of the authentic sidecar root, in a separate
    // stopped clone. Use an intermediate name for case-insensitive filesystems.
    let aliased = Scratch::new();
    for (name, bytes) in &fixed {
        let dest = aliased.0.join(name);
        fs::create_dir_all(dest.parent().unwrap()).unwrap();
        fs::write(dest, bytes).unwrap();
    }
    let alias = aliased.0.join("data/LOOTR");
    let intermediate = aliased.0.join("data/lootr-rename-test");
    fs::rename(aliased.0.join("data/lootr"), &intermediate).unwrap();
    fs::rename(intermediate, alias).unwrap();
    let mut aliased_before = BTreeMap::new();
    fixture_files(&aliased.0, &aliased.0, &mut aliased_before);
    let refused_copy = scratch.0.join("refused-sidecar-alias");
    for attempt in [
        overlay_manifest::verify(&aliased.0, &output),
        fixture_copy::create(&aliased.0, &output, &refused_copy),
    ] {
        assert_eq!(
            attempt,
            Err("noncanonical Java Lootr sidecar directory".into())
        );
    }
    assert!(!refused_copy.exists());
    let mut aliased_after = BTreeMap::new();
    fixture_files(&aliased.0, &aliased.0, &mut aliased_after);
    assert_eq!(aliased_after, aliased_before);
    println!("A case-aliased Java sidecar directory blocked verification and materialization.");

    let (source_region, source_index) = region::address(dimension, pos).unwrap();
    assert_eq!(source_region.parent(), Some(Path::new(expected_region)));
    let mut orphan_chunk = region::Region::open(&source, &source.join(&source_region))
        .unwrap()
        .chunk_version(source_index, VERSION)
        .unwrap();
    let holder_id = uuid(block_entity(&orphan_chunk, pos).unwrap().get("LootrId")).unwrap();
    let sidecar = PathBuf::from(format!("data/lootr/{}.dat", uuid_key(holder_id)));
    let mut extended = read_nbt(MultiGzDecoder::new(before[&sidecar].as_slice())).unwrap();
    assert_eq!(
        string(extended.get("data").unwrap(), "dimension").as_deref(),
        Ok(dimension)
    );
    let Some(Tag::List(owners)) = extended
        .get_mut("data")
        .and_then(|data| data.get_mut("inventories"))
    else {
        panic!("expected a Java Lootr owner list");
    };
    assert_eq!(owners.len(), 2);
    extend_owner_record(&mut owners[1]);
    let extended_source = Scratch::new();
    let extended_dest = Scratch::new();
    for (copy, original) in [(&extended_source.0, &before), (&extended_dest.0, &fixed)] {
        for (name, bytes) in original {
            let file = copy.join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, bytes).unwrap();
        }
        // Identical altered sidecars prove the owner-schema check refused
        // the overlay, not just the source/upgrade fingerprint check.
        gzip(&copy.join(&sidecar), extended.clone());
    }
    assert_redacted_sidecar_refusal(
        &extended_source.0,
        &extended_dest.0,
        "unsupported private owner record",
        "alternateInventory",
    );
    println!(
        "A separate Java-written two-owner fixture with an extra owner field blocked both exports."
    );

    let mut extended_claim = read_nbt(MultiGzDecoder::new(before[&sidecar].as_slice())).unwrap();
    let Some(Tag::Compound(claim_data)) = extended_claim.get_mut("data") else {
        panic!("expected a Java Lootr claim compound");
    };
    assert!(
        claim_data
            .insert("futureOwnerData".into(), text("private test sentinel"))
            .is_none()
    );
    for copy in [&extended_source.0, &extended_dest.0] {
        gzip(&copy.join(&sidecar), extended_claim.clone());
    }
    assert_redacted_sidecar_refusal(
        &extended_source.0,
        &extended_dest.0,
        "unsupported Java claim metadata",
        "futureOwnerData",
    );
    println!("A Java-written sidecar with a top-level claim extension blocked both exports.");
    if with_timers {
        let bucket = format!("{:02x}", holder_id >> 120);
        let relative = PathBuf::from(format!("data/lootr/ticking/refresh/{bucket}.dat"));
        assert!(before.contains_key(&relative));
        for copy in [&extended_source.0, &extended_dest.0] {
            // Restore the claim, then move the authentic timer through a
            // temporary name so this control also changes case on Windows.
            fs::write(copy.join(&sidecar), &before[&sidecar]).unwrap();
            let canonical = copy.join(&relative);
            let temporary = canonical.with_extension("tmp");
            fs::rename(&canonical, &temporary).unwrap();
            fs::rename(&temporary, canonical.with_extension("DAT")).unwrap();
        }
        assert_redacted_sidecar_refusal(
            &extended_source.0,
            &extended_dest.0,
            "noncanonical timer path",
            "nonpublic test sentinel",
        );
        println!(
            "An authentic Java refresh bucket with a case-aliased filename blocked both exports."
        );
    }

    // Leave the real source and checked destination alone. In a scratch
    // copy, use Java-written packed terrain from the genuine holder's chunk
    // but omit the block-entity list in an extra nested dimension region.
    let orphan = Scratch::new();
    for (name, bytes) in &before {
        let dest = orphan.0.join(name);
        fs::create_dir_all(dest.parent().unwrap()).unwrap();
        fs::write(dest, bytes).unwrap();
    }
    let Tag::Compound(fields) = &mut orphan_chunk else {
        unreachable!()
    };
    assert!(fields.remove(&"block_entities".into()).is_some());
    let orphan_path = orphan
        .0
        .join("dimensions/lootr_qa/missing/holder/region")
        .join(source_region.file_name().unwrap());
    write_region_at(
        &orphan_path,
        orphan_chunk,
        [pos[0].div_euclid(16), pos[2].div_euclid(16)],
    );
    let mut orphan_before = BTreeMap::new();
    fixture_files(&orphan.0, &orphan.0, &mut orphan_before);
    let orphan_stage = scratch.0.join("orphan.lootr-stage");
    let orphan_overlay = scratch.0.join("orphan-overlay");
    let mut report = Vec::new();
    let allowed = stage_claims(&orphan.0, &orphan_stage, &mut report);
    let report = String::from_utf8(report).unwrap();
    assert_eq!(allowed, Ok(false), "{report}");
    assert!(
        report.contains(&format!(
            "Lootr block state at {pos:?} has no Lootr block entity"
        )),
        "{report}"
    );
    assert!(report.contains("matched=1 blocked=1"), "{report}");
    assert!(!build_region_overlay(&orphan.0, &upgraded.0, &orphan_overlay, io::sink()).unwrap());
    assert!(!orphan_stage.exists() && !orphan_overlay.exists());
    let mut orphan_after = BTreeMap::new();
    fixture_files(&orphan.0, &orphan.0, &mut orphan_after);
    assert_eq!(orphan_before, orphan_after);
    println!(
        "Java-written packed terrain with a missing Lootr block-entity list blocked both exports."
    );

    let (region, index) = region::upgraded_address(dimension, pos).unwrap();
    assert_eq!(
        region::upgraded_address(dimension, neighbor).unwrap(),
        (region.clone(), index)
    );
    let read = |root: &Path| {
        region::Region::open(&root.canonicalize().unwrap(), &root.join(&region))
            .unwrap()
            .chunk_version(index, horizon_core::version::DATA_VERSION)
            .unwrap()
    };
    let original = read(&upgraded.0);
    // Derive an independent mixed destination from the real offline-upgraded
    // chunk. Leave both the Java save and the valid upgrade untouched.
    let mixed = Scratch::new();
    for relative in ["level.dat", overlay::GENERATOR_PATH] {
        let path = mixed.0.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::copy(upgraded.0.join(relative), path).unwrap();
    }
    copy_java_sidecars(&source, &mixed.0);
    // This control tests only the mixed holder. Keep map dependencies
    // unchanged so a missing side file cannot cause an earlier refusal.
    if with_map {
        for (relative, bytes) in &fixed {
            if relative.starts_with("data/minecraft/maps") {
                let path = mixed.0.join(relative);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, bytes).unwrap();
            }
        }
    }
    let [x, y, z] = [pos[0], pos[1] + 16, pos[2]];
    assert!(block_entity(&original, [x, y, z]).is_err());
    let mut mixed_chunk = original.clone();
    let Some(Tag::List(rows)) = mixed_chunk.get_mut("block_entities") else {
        panic!("expected a modeled block entity list in the upgraded fixture");
    };
    rows.push(Tag::compound([
        ("id", text("lootr:personal_loot")),
        ("x", Tag::Int(x)),
        ("y", Tag::Int(y)),
        ("z", Tag::Int(z)),
        ("lootr_table", text(TABLE)),
    ]));
    let mixed_region = mixed.0.join(&region);
    write_region_at(
        &mixed_region,
        mixed_chunk,
        [x.div_euclid(16), z.div_euclid(16)],
    );
    let mixed_before = fs::read(&mixed_region).unwrap();
    let mixed_output = scratch.0.join("refused-mixed-destination");
    let reason = build_region_overlay(&source, &mixed.0, &mixed_output, io::sink()).unwrap_err();
    assert!(reason.contains("unverified Lootr block entity"), "{reason}");
    assert!(!mixed_output.exists());
    assert_eq!(fs::read(mixed_region).unwrap(), mixed_before);
    println!("A separate upgraded chunk with a second unverified Lootr holder was refused.");

    // Use the authentic generated fixture, but change a saved claim only in
    // its temporary DataFixer copy. Its region and clock are intentionally
    // untouched so this cannot pass merely because those fingerprints match.
    let java_id = uuid(block_entity(&original, pos).unwrap().get("LootrId")).unwrap();
    let claim_path = upgraded
        .0
        .join(format!("data/lootr/{}.dat", uuid_key(java_id)));
    let checked_claim = fs::read(&claim_path).unwrap();
    fs::write(&claim_path, [&checked_claim[..], &[0]].concat()).unwrap();
    let refused = scratch.0.join("refused-sidecars");
    assert!(
        build_region_overlay(&source, &upgraded.0, &refused, io::sink())
            .unwrap_err()
            .contains("different Lootr sidecars")
    );
    assert!(
        fixture_copy::create(&upgraded.0, &output, &refused)
            .unwrap_err()
            .contains("sidecars differ")
    );
    assert!(!refused.exists());
    fs::write(&claim_path, checked_claim).unwrap();
    assert_eq!(overlay_manifest::verify(&upgraded.0, &output), Ok(1));

    let patched = read(&output);
    let state_before = block_state::at(&original, pos).unwrap();
    let state_after = block_state::at(&patched, pos).unwrap();
    if let Some(target) = lodestone {
        let stone = block_state::at(&patched, target).unwrap();
        assert_eq!(string(stone, "id").unwrap(), "minecraft:lodestone");
    }
    assert_eq!(string(state_after, "id").unwrap(), kind);
    let properties = state_after.get("properties").unwrap();
    assert_eq!(string(properties, "facing").unwrap(), facing);
    if kind == "lootr:lootr_barrel" {
        let before = state_before.get("properties").unwrap();
        assert!(
            before.get("open").is_some(),
            "Java barrel should have saved its open property"
        );
        assert!(
            properties.get("open").is_none(),
            "Horizon barrel must omit the Java open property"
        );
    } else {
        assert_eq!(
            state_after, state_before,
            "overlay changed the durable block state"
        );
    }
    if let Some(waterlogged) = chest_waterlogged {
        assert_eq!(string(properties, "type").unwrap(), "single");
        assert_eq!(string(properties, "waterlogged").unwrap(), waterlogged);
    }
    let entity = block_entity(&patched, pos).unwrap();
    assert_eq!(string(entity, "id").unwrap(), "lootr:personal_loot");
    assert_eq!(string(entity, "lootr_table").unwrap(), table);
    assert_eq!(entity.get("lootr_table_seed"), Some(&Tag::Long(SEED)));
    assert!(entity.get("Items").is_none());
    if with_timers {
        let original_holder = block_entity(&original, pos).unwrap();
        let id = uuid(original_holder.get("LootrId")).unwrap();
        let source_clock = fixture_game_time(&source);
        let destination_clock = fixture_game_time(&upgraded.0);
        let refresh = upstream_fixture_deadline(&source, "refresh", id) - source_clock;
        let decay = upstream_fixture_deadline(&source, "decay", id) - source_clock;
        assert!(
            (1..=1200).contains(&refresh),
            "expected future refresh, got {refresh}"
        );
        assert!(decay <= 0, "expected a due decay, got {decay}");
        assert_eq!(
            entity.get("lootr_refresh_at"),
            Some(&Tag::Long(destination_clock + refresh))
        );
        assert_eq!(
            entity.get("lootr_decay_at"),
            Some(&Tag::Long(destination_clock))
        );
    } else {
        assert!(entity.get("lootr_refresh_at").is_none());
        assert!(entity.get("lootr_decay_at").is_none());
    }
    let Tag::Compound(fields) = entity else {
        panic!("expected migrated block entity");
    };
    assert_eq!(
        fields
            .keys()
            .filter(|key| key.to_string_lossy().starts_with("lootr_player_"))
            .count(),
        2
    );
    assert_eq!(
        entity.get("lootr_title"),
        (table == "minecraft:chests/abandoned_mineshaft")
            .then(|| text("Supply cache — Δ"))
            .as_ref()
    );
    assert_eq!(entity.get(&empty), Some(&Tag::Compound(Compound::new())));
    let past = format!("{:032x}", owner_id("LOOTR_FIXTURE_HISTORIC"));
    let visual = format!("{:032x}", owner_id("LOOTR_FIXTURE_VISUAL"));
    assert_eq!(
        entity.get(&format!("lootr_opened_{past}")),
        Some(&Tag::Byte(1))
    );
    assert!(entity.get(&format!("lootr_player_{past}")).is_none());
    assert!(entity.get(&format!("lootr_opened_{visual}")).is_none());
    let Some(Tag::Compound(items)) = entity.get(&stocked) else {
        panic!("missing second claim");
    };
    let with_seek_horn = table == "minecraft:chests/pillager_outpost";
    let with_packed_shulker = std::env::var("LOOTR_FIXTURE_PACKED_SHULKER").as_deref() == Ok("yes");
    let with_dyed_shulker = std::env::var("LOOTR_FIXTURE_DYED_SHULKER").as_deref() == Ok("yes");
    let with_throwable_potions =
        std::env::var("LOOTR_FIXTURE_THROWABLE_POTIONS").as_deref() == Ok("yes");
    let with_dyed_leather = std::env::var("LOOTR_FIXTURE_DYED_LEATHER").as_deref() == Ok("yes");
    let with_signed_book = std::env::var("LOOTR_FIXTURE_SIGNED_BOOK").as_deref() == Ok("yes");
    let with_patterned_banner =
        std::env::var("LOOTR_FIXTURE_PATTERNED_BANNER").as_deref() == Ok("yes");
    let with_firework_star = std::env::var("LOOTR_FIXTURE_FIREWORK_STAR").as_deref() == Ok("yes");
    let with_firework_rocket =
        std::env::var("LOOTR_FIXTURE_FIREWORK_ROCKET").as_deref() == Ok("yes");
    let with_patterned_shield =
        std::env::var("LOOTR_FIXTURE_PATTERNED_SHIELD").as_deref() == Ok("yes");
    let with_drink_and_arrows =
        std::env::var("LOOTR_FIXTURE_DRINK_AND_ARROWS").as_deref() == Ok("yes");
    assert_eq!(
        items.len(),
        3 + extra_stacks.len()
            + usize::from(with_map)
            + usize::from(with_seek_horn)
            + usize::from(with_packed_shulker)
            + usize::from(with_dyed_shulker)
            + 2 * usize::from(with_throwable_potions)
            + 2 * usize::from(with_drink_and_arrows)
            + usize::from(with_dyed_leather)
            + usize::from(with_signed_book)
            + usize::from(with_patterned_banner)
            + usize::from(with_firework_rocket)
            + usize::from(with_firework_star)
            + usize::from(with_patterned_shield)
    );
    if with_patterned_shield {
        assert_eq!(items.get(&"21".into()), Some(&patterned_shield(1, 37)));
    }
    if with_firework_star {
        assert_eq!(
            items.get(&"5".into()),
            Some(&firework_star(2, fixture_firework_star_explosion()))
        );
    }
    if with_firework_rocket {
        assert_eq!(
            items.get(&"22".into()),
            Some(&rocket_stack(2, Tag::Byte(2), Some(rocket_explosions())))
        );
    }
    if with_patterned_banner {
        assert_eq!(
            items.get(&"23".into()),
            Some(&patterned_banner(
                "minecraft:blue_banner",
                1,
                Tag::List(patterned_banner_layers())
            ))
        );
    }
    if with_signed_book {
        assert_eq!(
            items.get(&"24".into()),
            Some(&signed_book_fixture(false, true, 1))
        );
    }
    if with_drink_and_arrows {
        for (slot, (item, count, potion)) in ["17", "18"].into_iter().zip(BREW_FIXTURE) {
            assert_eq!(
                items.get(&slot.into()),
                Some(&standard_potion_stack(item, *count, potion))
            );
        }
    }
    if with_throwable_potions {
        for (slot, (item, potion)) in ["17", "18"].into_iter().zip(THROWABLE_FIXTURE) {
            assert_eq!(
                items.get(&slot.into()),
                Some(&standard_potion_stack(item, 1, potion))
            );
        }
    }
    if with_dyed_leather {
        assert_eq!(
            items.get(&"19".into()),
            Some(&dyed_chestplate(false, true, true))
        );
    }
    if with_dyed_shulker {
        assert_eq!(
            items.get(&"20".into()),
            Some(&packed_shulker_item(
                "minecraft:light_blue_shulker_box",
                fixture_shulker_contents(),
                1
            )),
            "the migrated dyed item must retain its vanilla item ID and exact contents"
        );
    }
    if with_packed_shulker {
        assert_eq!(
            items.get(&"25".into()),
            Some(&packed_shulker(fixture_shulker_contents(), 1)),
            "the migrated private item must retain exact vanilla box slots and counts"
        );
    }
    if with_map {
        let map = items.get(&"26".into()).expect("stocked map slot");
        let id = int(map.get("components").unwrap(), "minecraft:map_id").unwrap();
        let expected_item = if with_treasure_map {
            "minecraft:buried_treasure_map"
        } else {
            "minecraft:filled_map"
        };
        assert_eq!(string(map, "id"), Ok(expected_item.into()));
        if with_treasure_map {
            let patch = map.get("components").unwrap();
            assert_eq!(
                patch.get("minecraft:map_decorations"),
                Some(&treasure_decoration(96.0, -160.0))
            );
            assert!(patch.get("minecraft:item_name").is_none());
        }
        assert_eq!(int(map, "count"), Ok(1));
        let source_path = PathBuf::from(format!("data/map_{id}.dat"));
        let base_path = PathBuf::from(format!("data/minecraft/maps/{id}.dat"));
        let original_map = saved_map(&source, &source_path);
        assert!(
            matches!(original_map.get("colors"), Some(Tag::ByteArray(pixels)) if pixels[712] == 31)
        );
        assert_eq!(saved_map(&upgraded.0, &base_path), original_map);
        assert_eq!(
            saved_map(&source, Path::new("data/idcounts.dat")),
            saved_map(&upgraded.0, Path::new("data/minecraft/maps/last_id.dat")),
        );
        assert_eq!(
            overlay_manifest::checked(&upgraded.0, &output)
                .unwrap()
                .2
                .maps
                .unwrap()
                .ids,
            BTreeSet::from([id])
        );
    }
    if with_seek_horn {
        assert_eq!(
            items.get(&"24".into()),
            Some(&goat_horn(text("minecraft:seek_goat_horn"), 1)),
            "the explicit Seek instrument must not fall back to Ponder",
        );
    }
    for (offset, &(id, count)) in extra_stacks.iter().enumerate() {
        let slot = (10 + offset).to_string();
        let stack = items.get(&slot.as_str().into()).unwrap();
        if table == "minecraft:chests/village/village_shepherd" && id == SHEPHERD_SAMPLE[0].0 {
            assert_eq!(stack, &worn_tool(plain_stack(id, count), 97));
        } else if table == "minecraft:chests/woodland_mansion" && id == MANSION_SAMPLE[0].0 {
            assert_eq!(stack, &mansion_mail_pair(97, "minecraft:vex").1);
        } else if table == "minecraft:chests/trial_chambers/intersection" {
            let expected = match id {
                "minecraft:diamond_axe" => worn_tool(plain_stack(id, count), 1000),
                "minecraft:diamond_pickaxe" => worn_tool(plain_stack(id, count), 900),
                _ => plain_stack(id, count),
            };
            assert_eq!(
                stack, &expected,
                "saved intersection chest stack in slot {slot}"
            );
        } else if table == "minecraft:chests/trial_chambers/intersection_barrel" {
            let expected = match id {
                "minecraft:diamond_axe" => trial_intersection_axe_pair(1000, false).1,
                "minecraft:diamond_pickaxe" => worn_tool(plain_stack(id, count), 900),
                "minecraft:golden_axe" => worn_tool(plain_stack(id, count), 19),
                "minecraft:golden_pickaxe" => worn_tool(plain_stack(id, count), 18),
                _ => plain_stack(id, count),
            };
            assert_eq!(stack, &expected, "saved intersection stack in slot {slot}");
        } else if id == "minecraft:compass"
            && let Some(target) = lodestone
        {
            assert_eq!(stack, &bound_compass(dimension, target, None));
        } else if id == "minecraft:iron_pickaxe" {
            let mut without_name = stack.clone();
            let Some(Tag::Compound(components)) = without_name.get_mut("components") else {
                panic!("missing iron pickaxe components");
            };
            let name = components.remove(&"minecraft:custom_name".into()).unwrap();
            let literal = text("Rail survey — Δ");
            assert!(
                name == literal || name == Tag::compound([("text", literal)]),
                "saved iron pickaxe name: {name:?}",
            );
            assert_eq!(
                without_name,
                Tag::compound([
                    ("id", text(id)),
                    ("count", Tag::Int(count)),
                    (
                        "components",
                        Tag::compound([
                            ("minecraft:damage", Tag::Int(249)),
                            (
                                "minecraft:enchantments",
                                Tag::compound([("minecraft:efficiency", Tag::Int(2))])
                            ),
                            (
                                "minecraft:tooltip_display",
                                Tag::compound([
                                    ("hide_tooltip", Tag::Byte(0)),
                                    (
                                        "hidden_components",
                                        Tag::List(vec![text("minecraft:enchantments")])
                                    )
                                ])
                            ),
                        ]),
                    ),
                ]),
                "saved iron pickaxe at mineshaft slot {slot}"
            );
        } else if table == "minecraft:chests/trial_chambers/supply" {
            assert_eq!(
                stack,
                &trial_supply_stack(offset),
                "saved trial supply slot {slot}"
            );
        } else if table == "minecraft:chests/trial_chambers/corridor"
            && matches!(
                id,
                "minecraft:iron_axe" | "minecraft:stone_axe" | "minecraft:stone_pickaxe"
            )
        {
            let mut expected = if id == "minecraft:iron_axe" {
                horizon_single_enchant_stack(id, "minecraft:sharpness", 4, true)
            } else {
                Tag::compound([
                    ("id", text(id)),
                    ("count", Tag::Int(1)),
                    ("components", Tag::Compound(Compound::new())),
                ])
            };
            let Some(Tag::Compound(patch)) = expected.get_mut("components") else {
                unreachable!()
            };
            let damage = match id {
                "minecraft:iron_axe" => 124,
                "minecraft:stone_axe" => 88,
                "minecraft:stone_pickaxe" => 109,
                _ => unreachable!(),
            };
            patch.insert("minecraft:damage".into(), Tag::Int(damage));
            assert_eq!(stack, &expected, "saved trial corridor tool at slot {slot}");
        } else if table == "minecraft:chests/bastion_treasure" && id == "minecraft:diamond_sword" {
            assert_eq!(
                stack,
                &worn_tool(
                    horizon_single_enchant_stack(id, "minecraft:sharpness", 4, false),
                    125
                )
            );
        } else if table == "minecraft:chests/bastion_hoglin_stable" && id == "minecraft:golden_axe"
        {
            assert_eq!(
                stack,
                &horizon_single_enchant_stack(id, "minecraft:efficiency", 4, false)
            );
        } else if table == "minecraft:chests/bastion_other" && id == "minecraft:crossbow" {
            let mut expected = bastion_crossbow_pair("minecraft:piercing", 4, 173, true).1;
            if std::env::var("LOOTR_FIXTURE_MULTISHOT_CROSSBOW").as_deref() == Ok("yes") {
                expected = with_projectiles(
                    bastion_crossbow_pair("minecraft:multishot", 1, 173, true).1,
                    multishot_projectiles(),
                );
            } else if std::env::var("LOOTR_FIXTURE_LOADED_CROSSBOW").as_deref() == Ok("yes") {
                expected =
                    with_projectiles(expected, Tag::List(vec![plain_stack("minecraft:arrow", 1)]));
            }
            assert_eq!(stack, &expected);
        } else if table == "minecraft:chests/bastion_other" && id == "minecraft:chain" {
            assert_eq!(stack, &plain_stack("minecraft:iron_chain", count));
        } else if table == "minecraft:chests/ruined_portal"
            && offset < RUINED_PORTAL_DURABILITIES.len()
        {
            assert_eq!(
                stack,
                &ruined_portal_pair(offset).1,
                "saved ruined portal gear slot {slot}"
            );
        } else if table == "minecraft:chests/end_city_treasure" && offset < 12 {
            assert_eq!(
                stack,
                &if std::env::var("LOOTR_FIXTURE_ARMOR_TRIMS").as_deref() == Ok("yes") {
                    end_city_trim_pair(offset).1
                } else {
                    end_city_pair(offset).1
                },
                "saved End City equipment slot {slot}"
            );
        } else if table == "minecraft:chests/ancient_city"
            && matches!(id, "minecraft:diamond_hoe" | "minecraft:diamond_leggings")
        {
            assert_eq!(
                stack,
                &ancient_equipment_pair(id).1,
                "saved equipment slot {slot}"
            );
        } else if table == "minecraft:chests/ancient_city" && id == "minecraft:potion" {
            assert_eq!(
                stack,
                &standard_potion_stack(id, 1, "minecraft:strong_regeneration")
            );
        } else if id == "minecraft:potion" {
            assert_eq!(
                stack,
                &water_breathing_potion(1),
                "saved potion slot {slot}"
            );
        } else if id == "minecraft:suspicious_stew" {
            assert_eq!(
                stack,
                &stew(1, vec![stew_effect("minecraft:poison", 240)]),
                "saved shipwreck stew slot {slot}"
            );
        } else if id == "minecraft:fishing_rod" {
            let (enchantment, level, hidden) = match table {
                "minecraft:chests/underwater_ruin_big" => ("minecraft:luck_of_the_sea", 3, true),
                "minecraft:chests/underwater_ruin_small" => ("minecraft:lure", 2, false),
                _ => panic!("fixture does not seed a fishing rod for {table}"),
            };
            assert_eq!(
                stack,
                &horizon_single_enchant_stack(id, enchantment, level, hidden),
                "saved fishing rod in {table} slot {slot}"
            );
        } else if let Some(&(_, enchantment, level, hidden)) = (table
            == "minecraft:chests/shipwreck_supply")
            .then(|| {
                SHIPWRECK_ARMOR_ENCHANTS
                    .iter()
                    .find(|(item, ..)| *item == id)
            })
            .flatten()
        {
            assert_eq!(
                stack,
                &horizon_single_enchant_stack(id, enchantment, level, hidden),
                "saved shipwreck armor at slot {slot}"
            );
        } else {
            assert_eq!(
                stack,
                &Tag::compound([("id", text(id)), ("count", Tag::Int(count))]),
                "saved plain {table} slot {slot}",
            );
        }
    }
    let stack = items.get(&"7".into()).unwrap();
    assert_eq!(string(stack, "id").unwrap(), "minecraft:diamond_pickaxe");
    assert_eq!(int(stack, "count"), Ok(1));
    let pickaxe_components = stack.get("components").unwrap();
    assert_eq!(int(pickaxe_components, "minecraft:damage"), Ok(37));
    assert_eq!(
        pickaxe_components.get("minecraft:enchantments"),
        Some(&Tag::compound([("minecraft:efficiency", Tag::Int(4))]))
    );
    assert_eq!(
        pickaxe_components.get("minecraft:tooltip_display"),
        Some(&Tag::compound([
            ("hide_tooltip", Tag::Byte(0)),
            (
                "hidden_components",
                Tag::List(vec![text("minecraft:enchantments")])
            ),
        ]))
    );
    let buckets = items.get(&"8".into()).unwrap();
    assert_eq!(string(buckets, "id").unwrap(), "minecraft:bucket");
    assert_eq!(int(buckets, "count"), Ok(16));
    let book = items.get(&"9".into()).unwrap();
    assert_eq!(string(book, "id").unwrap(), "minecraft:enchanted_book");
    assert_eq!(int(book, "count"), Ok(1));
    let components = book.get("components").unwrap();
    assert_eq!(
        components.get("minecraft:stored_enchantments"),
        Some(&if table == "minecraft:chests/ancient_city" {
            Tag::compound([("minecraft:swift_sneak", Tag::Int(3))])
        } else {
            Tag::compound([("minecraft:efficiency", Tag::Int(3))])
        })
    );
    assert_eq!(
        components.get("minecraft:tooltip_display"),
        Some(&Tag::compound([
            ("hide_tooltip", Tag::Byte(0)),
            (
                "hidden_components",
                Tag::List(vec![text("minecraft:stored_enchantments")])
            ),
        ]))
    );
    assert_eq!(
        block_state::at(&patched, neighbor).unwrap(),
        block_state::at(&original, neighbor).unwrap()
    );
    let ordinary = block_entity(&patched, neighbor).unwrap();
    assert_eq!(ordinary, block_entity(&original, neighbor).unwrap());
    let items = list(ordinary, "Items").unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(string(&items[0], "id").unwrap(), "minecraft:iron_ingot");
    assert_eq!(int(&items[0], "count"), Ok(2));

    let mut after = BTreeMap::new();
    fixture_files(&source, &source, &mut after);
    assert!(before == after, "overlay changed the Java input files");
    after.clear();
    fixture_files(&upgraded.0, &upgraded.0, &mut after);
    assert!(fixed == after, "overlay changed the fixed input files");

    // Materialize a third, never-opened copy for the live test. Publish no
    // stale Java level.dat fallback, transient session lock, or second copy of
    // the private claims in Java's saved-data files with the fixture.
    let checked = PathBuf::from(std::env::var_os("LOOTR_FIXTURE_CHECKED_WORLD").unwrap());
    assert_eq!(fixture_copy::create(&upgraded.0, &output, &checked), Ok(1));
    fixed.remove(Path::new("level.dat_old"));
    fixed.remove(Path::new("session.lock"));
    let count = fixed.len();
    fixed.retain(|name, _| !name.starts_with("data/lootr"));
    assert!(
        fixed.len() < count,
        "expected a Java claim file in the upgraded input"
    );
    let replacement = fs::read(output.join(&region)).unwrap();
    assert!(fixed.insert(region.clone(), replacement).is_some());
    assert!(
        overlay_manifest::verify(&checked, &output)
            .unwrap_err()
            .contains("sidecars differ"),
        "an already-converted export cannot be the base for another overlay"
    );
    after.clear();
    fixture_files(&checked, &checked, &mut after);
    assert!(
        fixed == after,
        "live fixture did not match the checked overlay"
    );
    // A stale copy of a real upgraded holder in another region must not
    // hitch a ride alongside the correctly migrated holder.
    let (shift, extra) = (1..=32)
        .map(|step| {
            let shift = 512 * step;
            let (path, _) =
                region::upgraded_address(dimension, [pos[0] + shift, pos[1], pos[2]]).unwrap();
            (shift, upgraded.0.join(path))
        })
        .find(|(_, path)| !path.exists())
        .expect("disposable fixture has a free neighboring region");
    let mut copied_chunk = original.clone();
    let [cx, cz] = [(pos[0] + shift).div_euclid(16), pos[2].div_euclid(16)];
    *copied_chunk.get_mut("xPos").unwrap() = Tag::Int(cx);
    let Some(Tag::List(rows)) = copied_chunk.get_mut("block_entities") else {
        panic!("expected original Java block entities");
    };
    for row in rows {
        let x = int(row, "x").unwrap();
        *row.get_mut("x").unwrap() = Tag::Int(x + shift);
    }
    write_region_at(&extra, copied_chunk, [cx, cz]);
    let extra_before = fs::read(&extra).unwrap();
    let refused = scratch.0.join("refused-retained-holder");
    assert!(
        build_region_overlay(&source, &upgraded.0, &refused, io::sink())
            .unwrap_err()
            .contains("unverified Lootr")
    );
    assert!(
        fixture_copy::create(&upgraded.0, &output, &refused)
            .unwrap_err()
            .contains("unverified Lootr")
    );
    assert!(!refused.exists());
    assert_eq!(fs::read(&extra).unwrap(), extra_before);
    fs::remove_file(&extra).unwrap();
    println!("A copied Java Lootr holder in an unlisted upgraded region blocked both paths.");

    if with_timers {
        let world_tag = read(&checked);
        let holder =
            block_entity(&world_tag, pos).expect("materialized fixture has migrated holder");
        let (clock, refresh, decay) =
            checked_fixture_timer_checkpoint(fixture_game_time(&checked), holder)
                .expect("materialized fixture has its checked absolute deadlines");
        println!("LOOTR_FIXTURE_TIMERS={clock},{refresh},{decay}");
    }
}

#[test]
fn stages_separate_owner_payloads_and_does_not_bake_in_the_source_clock() {
    let world = staging_world(
        vec![inventory(11, None), inventory(22, Some(vec![item(7)]))],
        block("lootr:lootr_chest", ID, SEED),
    );
    let refresh = world.0.join("data/lootr/ticking/refresh/f0.dat");
    let decay = world.0.join("data/lootr/ticking/decay/f0.dat");
    gzip(
        &refresh,
        timer_file(
            Some("f0"),
            vec![timer_row(ID, Tag::Long(SOURCE_TIME + 250))],
        ),
    );
    gzip(
        &decay,
        timer_file(Some("f0"), vec![timer_row(ID, Tag::Long(SOURCE_TIME - 3))]),
    );
    let files = [
        world.0.join("level.dat"),
        world.0.join(format!("data/lootr/{}.dat", uuid_key(ID))),
        world.0.join("region/r.-1.-1.mca"),
        refresh,
        decay,
    ];
    let before = files.clone().map(|p| fs::read(p).unwrap());
    let dest = Scratch::new();
    let output = dest.0.join("fixture.lootr-stage");
    let mut report = Vec::new();
    assert!(stage_claims(&world.0, &output, &mut report).unwrap());
    let log = String::from_utf8(report).unwrap();
    assert!(!log.contains("diamond_pickaxe"), "{log}");
    assert!(!log.contains("lootr_player_"), "{log}");
    let contents = fs::read(&output).unwrap();
    let stage = read_nbt(contents.as_slice()).unwrap();
    assert_eq!(int(&stage, "format"), Ok(1));
    assert_eq!(
        string(&stage, "owner_keys").unwrap(),
        "java_player_uuids_unverified"
    );
    let [record] = list(&stage, "containers").unwrap() else {
        panic!("expected exactly the verified container");
    };
    assert_eq!(record.get("source_lootr_id"), Some(&tag_uuid(ID)));
    assert_eq!(record.get("refresh_in"), Some(&Tag::Long(250)));
    assert_eq!(record.get("decay_in"), Some(&Tag::Long(0)));
    assert_eq!(string(record, "dimension").unwrap(), "minecraft:overworld");
    assert!(
        string(record, "state")
            .unwrap()
            .ends_with("waterlogged=true]")
    );
    let block = record.get("block_entity").unwrap();
    assert_eq!(string(block, "id").unwrap(), "lootr:personal_loot");
    assert_eq!(int(block, "x"), Ok(POS[0]));
    assert_eq!(int(block, "y"), Ok(POS[1]));
    assert_eq!(int(block, "z"), Ok(POS[2]));
    assert_eq!(block.get("lootr_table"), Some(&text(TABLE)));
    assert_eq!(block.get("lootr_table_seed"), Some(&Tag::Long(SEED)));
    assert!(block.get("Items").is_none());
    assert!(block.get("lootr_refresh_at").is_none());
    for (id, expected_slots) in [(11, 0), (22, 1)] {
        let key = format!("lootr_player_{id:032x}");
        let Some(Tag::Compound(slots)) = block.get(&key) else {
            panic!("owner is missing");
        };
        assert_eq!(slots.len(), expected_slots);
    }
    let stack = block
        .get(&format!("lootr_player_{:032x}", 22))
        .unwrap()
        .get("7")
        .unwrap();
    assert_eq!(string(stack, "id").unwrap(), "minecraft:diamond_pickaxe");
    assert_eq!(int(stack, "count"), Ok(1));
    assert_eq!(
        int(stack.get("components").unwrap(), "minecraft:damage"),
        Ok(37)
    );
    assert!(stack.get("Slot").is_none());
    assert!(stage_claims(&world.0, &output, io::sink()).is_err());
    assert_eq!(fs::read(output).unwrap(), contents);
    assert_eq!(files.map(|p| fs::read(p).unwrap()), before);
}

#[test]
fn staging_refuses_unsafe_outputs_and_nonportable_item_metadata() {
    let base = block("lootr:lootr_chest", ID, SEED);
    let world = staging_world(vec![inventory(11, None)], base.clone());
    let inside = world.0.join("fixture.lootr-stage");
    assert!(stage_claims(&world.0, &inside, io::sink()).is_err());
    assert!(!inside.exists());
    let dest = Scratch::new();
    let wrong_type = dest.0.join("fixture.dat");
    assert!(stage_claims(&world.0, &wrong_type, io::sink()).is_err());
    assert!(!wrong_type.exists());

    let mut unsupported = item(7);
    *unsupported.get_mut("components").unwrap() = Tag::compound([(
        "minecraft:custom_name",
        text(r#"{"text":"private name","color":"red"}"#),
    )]);
    let world = staging_world(vec![inventory(11, Some(vec![unsupported]))], base);
    assert!(audit(&world.0, io::sink()).unwrap());
    let output = dest.0.join("fixture.lootr-stage");
    let mut log = Vec::new();
    assert!(!stage_claims(&world.0, &output, &mut log).unwrap());
    assert!(!output.exists());
    let log = String::from_utf8(log).unwrap();
    assert!(
        log.contains("item name is not a supported Java literal"),
        "{log}"
    );
    assert!(!log.contains("private name"), "{log}");
}

#[test]
fn java_opener_history_is_not_a_claim_and_malformed_history_never_exports() {
    let world = staging_world(
        vec![inventory(11, None), inventory(22, Some(vec![item(7)]))],
        block("lootr:lootr_chest", ID, SEED),
    );
    let source = world.0.join(format!("data/lootr/{}.dat", uuid_key(ID)));
    let output = Scratch::new();
    let mut original = saved(&world.0.canonicalize().unwrap(), &source).unwrap();
    let patch = |root: &mut Tag, actual: Tag| {
        let Some(Tag::Compound(data)) = root.get_mut("data") else {
            unreachable!()
        };
        data.insert("actualOpeners".into(), actual);
        data.insert("openers".into(), Tag::List(vec![tag_uuid(44)]));
    };
    patch(&mut original, Tag::List(vec![tag_uuid(11), tag_uuid(33)]));
    gzip(&source, original.clone());
    let staged = output.0.join("history.lootr-stage");
    assert!(stage_claims(&world.0, &staged, io::sink()).unwrap());
    let staged = read_nbt(File::open(staged).unwrap()).unwrap();
    let records = list(&staged, "containers").unwrap();
    let holder = records[0].get("block_entity").unwrap();
    for id in [11, 33] {
        assert_eq!(
            holder.get(&format!("lootr_opened_{id:032x}")),
            Some(&Tag::Byte(1))
        );
    }
    for id in [22, 44] {
        assert!(holder.get(&format!("lootr_opened_{id:032x}")).is_none());
    }
    assert!(holder.get(&format!("lootr_player_{:032x}", 33)).is_none());
    assert_eq!(
        holder.get(&format!("lootr_player_{:032x}", 11)),
        Some(&Tag::Compound(Compound::new()))
    );
    for (index, invalid) in [
        Tag::Int(1),
        Tag::List(vec![Tag::IntArray(vec![1, 2, 3])]),
        Tag::List(vec![tag_uuid(11), tag_uuid(11)]),
        Tag::List((1..=4097).map(tag_uuid).collect()),
    ]
    .into_iter()
    .enumerate()
    {
        let mut input = original.clone();
        patch(&mut input, invalid);
        gzip(&source, input);
        let path = output.0.join(format!("refused-{index}.lootr-stage"));
        let mut report = Vec::new();
        assert!(!stage_claims(&world.0, &path, &mut report).unwrap());
        assert!(!path.exists());
        assert!(
            !String::from_utf8(report)
                .unwrap()
                .contains(&format!("{:032x}", 11))
        );
    }
}

#[test]
fn staging_withholds_even_a_valid_record_if_reverse_validation_later_fails() {
    let base = block("lootr:lootr_chest", ID, SEED);
    let world = staging_world(vec![inventory(11, None)], base.clone());
    write_region(
        &world.0.join("DIM1/region/r.-1.-1.mca"),
        chunk_tag(vec![base]),
    );
    let dest = Scratch::new();
    let output = dest.0.join("fixture.lootr-stage");
    let mut log = Vec::new();
    assert!(!stage_claims(&world.0, &output, &mut log).unwrap());
    assert!(!output.exists());
    assert!(
        String::from_utf8(log).unwrap().contains("MATCH"),
        "the verified record alone was not enough"
    );
}

#[test]
fn detects_a_copied_container_without_counting_ordinary_storage() {
    let world = Scratch::new();
    let level = world.0.join("level.dat");
    let claims = world.0.join(format!("data/lootr/{}.dat", uuid_key(ID)));
    let overworld = world.0.join("region/r.-1.-1.mca");
    let nether = world.0.join("DIM-1/region/r.-1.-1.mca");
    gzip(&level, Tag::compound([("Data", level_data())]));
    gzip(
        &claims,
        claim_file(vec![
            inventory(11, None),
            inventory(22, Some(vec![item(7)])),
        ]),
    );
    let ordinary = Tag::compound([
        ("id", text("minecraft:chest")),
        ("x", Tag::Int(POS[0] - 1)),
        ("y", Tag::Int(POS[1])),
        ("z", Tag::Int(POS[2])),
        ("Items", Tag::List(vec![item(2)])),
    ]);
    let lootr = block("lootr:lootr_chest", ID, SEED);
    write_region(&overworld, chunk_tag(vec![lootr.clone()]));
    write_region(&nether, chunk_tag(vec![ordinary.clone()]));
    assert!(audit(&world.0, io::sink()).unwrap());
    write_region(&nether, chunk_tag(vec![lootr, ordinary]));
    let paths = [&level, &claims, &overworld, &nether];
    let before = paths.map(|p| fs::read(p).unwrap());
    let mut output = Vec::new();
    assert!(!audit(&world.0, &mut output).unwrap());
    assert_eq!(paths.map(|p| fs::read(p).unwrap()), before);
    let output = String::from_utf8(output).unwrap();
    assert!(output.contains("BLOCKED minecraft:the_nether [-17, 61, -1]: Lootr block entity has no verified Java claim"), "{output}");
    assert!(output.contains("matched=1 blocked=1"), "{output}");
    assert!(output.contains("2 chunk(s) read; 1 unmatched"), "{output}");
    assert!(!output.contains("diamond_pickaxe"), "{output}");
}

#[test]
fn discovers_unclaimed_and_already_ported_blocks_even_without_a_claim_directory() {
    let world = Scratch::new();
    gzip(
        &world.0.join("level.dat"),
        Tag::compound([("Data", level_data())]),
    );
    let old = block("lootr:lootr_chest", ID, SEED);
    let mut ported = block("lootr:personal_loot", ID + 1, SEED);
    // Keep both coordinates inside the same negative chunk.
    *ported.get_mut("x").unwrap() = Tag::Int(POS[0] - 1);
    let region = world.0.join("region/r.-1.-1.mca");
    write_region(&region, chunk_tag(vec![old, ported]));
    let before = fs::read(&region).unwrap();
    let mut output = Vec::new();
    assert!(!audit(&world.0, &mut output).unwrap());
    assert!(!world.0.join("data").exists());
    assert_eq!(fs::read(&region).unwrap(), before);
    let output = String::from_utf8(output).unwrap();
    assert!(
        output.contains("[-17, 61, -1]: Lootr block entity has no verified Java claim"),
        "{output}"
    );
    assert!(
        output.contains("[-18, 61, -1]: already contains a Horizon Lootr payload"),
        "{output}"
    );
    assert!(output.contains("matched=0 blocked=2"), "{output}");
}

#[test]
fn refuses_overlapping_or_unreadable_chunks_outside_the_claim_lookup() {
    let world = Scratch::new();
    gzip(
        &world.0.join("level.dat"),
        Tag::compound([("Data", level_data())]),
    );
    let region = world.0.join("DIM1/region/r.-1.-1.mca");
    write_region(&region, chunk_tag(vec![]));
    let mut bytes = fs::read(&region).unwrap();
    // Slot zero references the same sectors as the valid negative chunk.
    bytes[..4].copy_from_slice(&[0, 0, 2, 1]);
    fs::write(&region, &bytes).unwrap();
    let mut output = Vec::new();
    assert!(!audit(&world.0, &mut output).unwrap());
    assert!(
        String::from_utf8(output)
            .unwrap()
            .contains("overlapping region sectors")
    );

    bytes[..4].fill(0);
    bytes[8196] = 130; // External-chunk compression flag, not scanned.
    fs::write(&region, &bytes).unwrap();
    let mut output = Vec::new();
    assert!(!audit(&world.0, &mut output).unwrap());
    assert!(
        String::from_utf8(output)
            .unwrap()
            .contains("unsupported Anvil compression or external chunk")
    );
}

#[test]
fn rejects_ambiguous_timers_without_admitting_partial_bucket_data() {
    use timers::{Kind, Timers};
    let cases = [
        (timer_file(Some("aa"), vec![]), "cachedName"),
        (
            timer_file(Some("f0"), vec![timer_row(1, Tag::Long(100))]),
            "wrong bucket",
        ),
        (
            timer_file(Some("f0"), vec![timer_row(ID, Tag::Long(-2))]),
            "invalid timer deadline",
        ),
        (
            timer_file(Some("f0"), vec![timer_row(ID, Tag::Int(100))]),
            "invalid timer deadline",
        ),
        (
            timer_file(Some("f0"), vec![timer_row(ID, Tag::Long(i64::MAX))]),
            "exceed the Java range",
        ),
        (
            timer_file(
                Some("f0"),
                vec![timer_row(ID, Tag::Long(100)), timer_row(ID, Tag::Long(-1))],
            ),
            "duplicate timer UUID",
        ),
    ];
    let mut timers = Timers::default();
    for (file, error) in cases {
        assert!(
            timers
                .add(&file, Kind::Refresh, Some("f0"), &level_data())
                .unwrap_err()
                .contains(error)
        );
        assert_eq!(timers.unmatched_active(), 0);
    }
    let empty = Tag::compound([] as [(&str, Tag); 0]);
    assert!(
        timers
            .add(
                &timer_file(Some("f0"), vec![]),
                Kind::Decay,
                Some("f0"),
                &empty
            )
            .unwrap_err()
            .contains("Overworld Time")
    );
}

#[test]
fn unknown_timer_fields_block_both_exports_without_exposing_them() {
    const FIELD: &str = "fixturePrivateDeadline";
    for layer in ["envelope", "bucket", "row"] {
        let mut timer = timer_file(
            Some("f0"),
            vec![timer_row(ID, Tag::Long(SOURCE_TIME + 250))],
        );
        let target = match layer {
            "envelope" => &mut timer,
            "bucket" => timer.get_mut("data").unwrap(),
            "row" => {
                let Some(Tag::List(rows)) = timer.get_mut("data").unwrap().get_mut("result") else {
                    panic!("expected a timer fixture row");
                };
                rows.first_mut().unwrap()
            }
            _ => unreachable!(),
        };
        let Tag::Compound(fields) = target else {
            panic!("expected a timer fixture compound");
        };
        fields.insert(FIELD.into(), text("private test sentinel"));
        let holder = block("lootr:lootr_chest", ID, SEED);
        let source = staging_world(vec![inventory(11, None)], holder.clone());
        let upgrade = upgraded_world(vec![holder], 1230);
        gzip(&source.0.join("data/lootr/ticking/refresh/f0.dat"), timer);
        copy_java_sidecars(&source.0, &upgrade.0);
        assert_redacted_sidecar_refusal(&source.0, &upgrade.0, "unsupported Java timer", FIELD);
    }
}

#[test]
fn audit_refuses_timer_aliases_and_unknown_lootr_metadata_instead_of_dropping_them() {
    for (path, bucket, reason) in [
        ("lootr-refreshdata.dat", None, "noncanonical timer path"),
        ("Lootr-DecayData.DAT", None, "noncanonical timer path"),
        (
            "TICKING/refresh/f0.dat",
            Some("f0"),
            "noncanonical timer path",
        ),
        (
            "ticking/DECAY/f0.dat",
            Some("f0"),
            "noncanonical timer path",
        ),
        (
            "ticking/refresh/F0.dat",
            Some("f0"),
            "noncanonical timer path",
        ),
        (
            "ticking/decay/f0.DAT",
            Some("f0"),
            "noncanonical timer path",
        ),
        (
            "Lootr-OtherClaimData.dat",
            None,
            "unrecognized Java Lootr metadata file",
        ),
        (
            "other/Lootr-AdvancementData.dat",
            None,
            "unrecognized Java Lootr metadata file",
        ),
    ] {
        let holder = block("lootr:lootr_chest", ID, SEED);
        let source = staging_world(vec![inventory(11, None)], holder.clone());
        let upgrade = upgraded_world(vec![holder], 1230);
        gzip(
            &source.0.join("data/lootr").join(path),
            timer_file(bucket, vec![timer_row(ID, Tag::Long(SOURCE_TIME + 250))]),
        );
        copy_java_sidecars(&source.0, &upgrade.0);
        assert_redacted_sidecar_refusal(&source.0, &upgrade.0, reason, "nonpublic test sentinel");
    }
}

#[test]
fn empty_legacy_files_are_safe_but_live_legacy_records_are_not_mixed_in() {
    use timers::{Kind, Timers};
    let mut timers = Timers::default();
    timers
        .add(&timer_file(None, vec![]), Kind::Decay, None, &level_data())
        .unwrap();
    assert!(
        timers
            .add(
                &timer_file(None, vec![timer_row(ID, Tag::Int(12))]),
                Kind::Decay,
                None,
                &level_data()
            )
            .unwrap_err()
            .contains("legacy timer records")
    );
    assert!(matches!(
        Kind::identify(Path::new("Lootr-DecayData.dat")),
        Some(Ok((Kind::Decay, None)))
    ));
    assert!(matches!(
        Kind::identify(Path::new("ticking/refresh/f0.dat")),
        Some(Ok((Kind::Refresh, Some("f0"))))
    ));
    assert!(matches!(
        Kind::identify(Path::new("ticking/not_refresh/f0.dat")),
        Some(Err(_))
    ));

    let holder = block("lootr:lootr_chest", ID, SEED);
    let source = staging_world(vec![inventory(11, None)], holder.clone());
    let upgrade = upgraded_world(vec![holder], 1230);
    gzip(
        &source.0.join("data/lootr/Lootr-AdvancementData.dat"),
        Tag::compound([
            ("DataVersion", Tag::Int(VERSION)),
            ("data", Tag::compound([("data", Tag::List(vec![]))])),
        ]),
    );
    copy_java_sidecars(&source.0, &upgrade.0);
    let mut report = Vec::new();
    assert!(audit(&source.0, &mut report).unwrap());
    assert!(
        String::from_utf8(report)
            .unwrap()
            .contains("other_metadata=1")
    );
    let scratch = Scratch::new();
    assert!(
        build_region_overlay(
            &source.0,
            &upgrade.0,
            &scratch.0.join("overlay"),
            io::sink()
        )
        .unwrap()
    );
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

#[test]
fn palette_uses_the_exact_cell_and_rejects_truncated_or_ambiguous_storage() {
    let mut chunk = chunk_tag(vec![block("lootr:lootr_chest", ID, SEED)]);
    let path = format!("{}.dat", uuid_key(ID));
    let claim = parse_claim(&claim_file(vec![]), Path::new(&path)).unwrap();
    let vanilla = state("minecraft:chest", &[("facing", "north")]);
    let lootr = chest_state("lootr:lootr_chest", "single");
    // Java 1.21.1 uses five bits for this palette and pads each 64-bit
    // word. Use a negative chunk coordinate and a cell beyond word zero.
    let mut palette = vec![vanilla.clone()];
    palette.extend((1..16).map(|i| state(&format!("synthetic:block_{i}"), &[])));
    palette.push(lootr);
    // Local (x=15, y=13, z=15) is index 3583. With 12 entries per
    // long, that is word 298 at bit 35. Assemble it independently of
    // the production decoder to exercise Java's per-word padding.
    let mut words = vec![0_i64; 342];
    words[298] = 16 << 35;
    let install =
        |chunk: &mut Tag, sections| *chunk.get_mut("sections").unwrap() = Tag::List(sections);
    let correct = section(palette.clone(), Some(words.clone()));
    install(&mut chunk, vec![correct.clone()]);
    assert!(
        verify_block(&chunk, &claim)
            .unwrap()
            .ends_with("waterlogged=true]")
    );

    install(&mut chunk, vec![correct.clone(), correct]);
    assert!(
        verify_block(&chunk, &claim)
            .unwrap_err()
            .contains("duplicate block-state sections")
    );
    install(
        &mut chunk,
        vec![section(palette.clone(), Some(words[..1].to_vec()))],
    );
    assert!(
        verify_block(&chunk, &claim)
            .unwrap_err()
            .contains("invalid block-state storage")
    );
    words[298] = 31 << 35;
    install(&mut chunk, vec![section(palette, Some(words))]);
    assert!(
        verify_block(&chunk, &claim)
            .unwrap_err()
            .contains("outside palette")
    );

    // A stale block entity must not authorize conversion of ordinary storage.
    install(&mut chunk, vec![section(vec![vanilla], None)]);
    assert!(
        verify_block(&chunk, &claim)
            .unwrap_err()
            .contains("block-state name")
    );
    install(
        &mut chunk,
        vec![section(
            vec![chest_state("lootr:lootr_chest", "left")],
            None,
        )],
    );
    assert!(
        verify_block(&chunk, &claim)
            .unwrap_err()
            .contains("paired Lootr chest")
    );
}

#[test]
fn maps_barrel_and_shulker_facing_without_carrying_a_transient_open_flag() {
    let barrel = state(
        "lootr:lootr_barrel",
        &[("facing", "down"), ("open", "true")],
    );
    assert_eq!(
        block_state::destination(&barrel, "lootr:lootr_barrel").unwrap(),
        "lootr:lootr_barrel[facing=down]"
    );
    let shulker = state("lootr:lootr_shulker", &[("facing", "up")]);
    assert_eq!(
        block_state::destination(&shulker, "lootr:lootr_shulker").unwrap(),
        "lootr:lootr_shulker[facing=up]"
    );
}
