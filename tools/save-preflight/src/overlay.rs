//! Build copy-only region replacements for a stopped, already upgraded fixture.
use super::{
    Claim, LIMIT, Result, block_state, int, io_err, map_refs, output_inside_world,
    overlay_manifest::{Manifest, base_file, claim_tree, fingerprint},
    read_nbt, region, stage, string, uuid, verify_block_entity,
};
use flate2::{Compression, read::MultiGzDecoder, write::ZlibEncoder};
use horizon_core::nbt::{Limits, NamedTag, Tag, write_named};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const HORIZON_DATA_VERSION: i32 = horizon_core::version::DATA_VERSION;
const SECTOR: u64 = 4096;
pub(super) const GENERATOR_PATH: &str = "data/minecraft/world_gen_settings.dat";

pub(super) fn write(
    source: &Path,
    destination: &Path,
    output: &Path,
    source_lootr: String,
    records: Vec<Tag>,
) -> Result<usize> {
    let source = source.canonicalize().map_err(io_err)?;
    let destination = destination.canonicalize().map_err(io_err)?;
    if destination.starts_with(&source) || source.starts_with(&destination) {
        return Err("the source and destination must be separate stopped worlds".into());
    }
    let (now, base_level) = snapshot_clock(&destination)?;
    if claim_tree(&destination)? != source_lootr {
        return Err("offline upgrade and Java source have different Lootr sidecars".into());
    }
    let (source_generator, source_level) = snapshot_java_generator(&source)?;
    let (upgraded_generator, base_generator) = snapshot_horizon_generator(&destination)?;
    if source_generator.seed != upgraded_generator.seed {
        return Err("Java source and upgraded world have different generator seeds".into());
    }
    if source_generator.structures != upgraded_generator.structures {
        return Err("Java source and upgraded world disagree on structure generation".into());
    }
    let map_refs = map_refs::references(&records)?;
    let maps = map_refs::verify_upgrade(&source, &destination, &map_refs)?;
    let mut manifest = Manifest {
        base_level,
        base_lootr: source_lootr,
        base_generator: Some(base_generator),
        maps,
        regions: BTreeMap::new(),
    };

    let output = output_path(output, &source, &destination)?;
    let mut regions = BTreeMap::<PathBuf, BTreeMap<usize, Vec<Tag>>>::new();
    for record in records {
        let dimension = string(&record, "dimension")?;
        let pos = position(
            record
                .get("block_entity")
                .ok_or("missing staged block entity")?,
        )?;
        let (relative, chunk) = region::upgraded_address(&dimension, pos)?;
        regions
            .entry(relative)
            .or_default()
            .entry(chunk)
            .or_default()
            .push(record);
    }
    if regions.is_empty() {
        return Err("no verified regions to write".into());
    }

    verify_unreplaced_regions(&destination, |relative| regions.contains_key(relative))?;

    let mut directory = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        directory.mode(0o700);
    }
    directory.create(&output).map_err(io_err)?;
    let result = (|| {
        for (relative, chunks) in &regions {
            let dest = output.join(relative);
            fs::create_dir_all(dest.parent().ok_or("missing overlay region directory")?)
                .map_err(io_err)?;
            let (mut copy, mut snapshot, original) =
                snapshot_region(&destination, relative, &dest)?;
            verify_untouched_slots(&mut snapshot, |_, index| chunks.contains_key(&index))
                .map_err(|reason| format!("destination {}: {reason}", relative.display()))?;
            for (&index, records) in chunks {
                let mut chunk = snapshot.chunk_version(index, HORIZON_DATA_VERSION)?;
                if string(&chunk, "Status")? != "minecraft:full" {
                    return Err("refusing a destination chunk that is not fully generated".into());
                }
                let mut applied = BTreeSet::new();
                for record in records {
                    applied.insert(apply(&mut chunk, record, now)?);
                }
                verify_chunk_holders(&chunk, &applied)?;
                append_chunk(&mut copy, index, &chunk)?;
            }
            copy.sync_all().map_err(io_err)?;
            copy.rewind().map_err(io_err)?;
            manifest
                .regions
                .insert(relative.clone(), (original, fingerprint(&mut copy)?));
        }
        if claim_tree(&source)? != manifest.base_lootr {
            return Err("Java Lootr sidecars changed while preparing the overlay".into());
        }
        if snapshot_java_generator(&source)?.1 != source_level {
            return Err("Java level.dat changed while preparing the overlay".into());
        }
        if map_refs::verify_upgrade(&source, &destination, &map_refs)? != manifest.maps {
            return Err("map inputs changed while preparing the overlay".into());
        }
        manifest.publish(&destination, &output)?;
        Ok(regions.len())
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&output);
    }
    result
}

fn snapshot_nbt(base: &Path, relative: &str) -> Result<(Tag, String)> {
    let mut bytes = Vec::new();
    base_file(base, Path::new(relative))?
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(io_err)?;
    if bytes.len() > LIMIT {
        return Err(format!("compressed {relative} exceeds 32 MiB"));
    }
    Ok((
        read_nbt(MultiGzDecoder::new(bytes.as_slice()))?,
        fingerprint(bytes.as_slice())?,
    ))
}

struct GeneratorOptions {
    seed: i64,
    structures: bool,
}

fn structure_generation(settings: &Tag, key: &str, wrong_key: &str) -> Result<bool> {
    if settings.get(wrong_key).is_some() {
        return Err(format!(
            "unexpected structure generation setting {wrong_key}"
        ));
    }
    match settings.get(key) {
        // Horizon's saved world generator defaults to enabling structures.
        None | Some(Tag::Byte(1)) => Ok(true),
        Some(Tag::Byte(0)) => Ok(false),
        _ => Err(format!("invalid structure generation setting {key}")),
    }
}

fn snapshot_java_generator(source: &Path) -> Result<(GeneratorOptions, String)> {
    let (level, hash) = snapshot_nbt(source, "level.dat")?;
    let settings = level
        .get("Data")
        .and_then(|data| data.get("WorldGenSettings"))
        .ok_or("Java world generator seed is unavailable")?;
    let Some(Tag::Long(seed)) = settings.get("seed") else {
        return Err("Java world generator seed is unavailable".into());
    };
    let structures = structure_generation(settings, "generate_features", "generate_structures")?;
    Ok((
        GeneratorOptions {
            seed: *seed,
            structures,
        },
        hash,
    ))
}

fn snapshot_horizon_generator(base: &Path) -> Result<(GeneratorOptions, String)> {
    let (root, hash) = snapshot_nbt(base, GENERATOR_PATH)?;
    if int(&root, "DataVersion")? != HORIZON_DATA_VERSION {
        return Err("destination generator settings have not been upgraded".into());
    }
    let settings = root
        .get("data")
        .ok_or("destination world generator seed is unavailable")?;
    let Some(Tag::Long(seed)) = settings.get("seed") else {
        return Err("destination world generator seed is unavailable".into());
    };
    let structures = structure_generation(settings, "generate_structures", "generate_features")?;
    Ok((
        GeneratorOptions {
            seed: *seed,
            structures,
        },
        hash,
    ))
}

pub(super) fn snapshot_clock(base: &Path) -> Result<(i64, String)> {
    let (level, hash) = snapshot_nbt(base, "level.dat")?;
    let data = level.get("Data").ok_or("missing destination world data")?;
    if int(data, "DataVersion")? != HORIZON_DATA_VERSION {
        return Err("destination has not been upgraded to the pinned Horizon world version".into());
    }
    let Some(Tag::Long(now)) = data.get("Time") else {
        return Err("destination game time is unavailable".into());
    };
    if *now < 0 {
        return Err("invalid destination game time".into());
    }
    Ok((*now, hash))
}

pub(super) fn snapshot_region(
    base: &Path,
    relative: &Path,
    dest: &Path,
) -> Result<(File, region::Region, String)> {
    let mut input = base_file(base, relative)?;
    let mut copy = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(dest)
        .map_err(io_err)?;
    io::copy(&mut input, &mut copy).map_err(io_err)?;
    copy.rewind().map_err(io_err)?;
    let original = fingerprint(&mut copy)?;
    // Read chunks from the same bytes we fingerprinted, never from a second
    // read of the live input. The clone may share the cursor, so region
    // reads and replacement writes seek explicitly.
    let snapshot = region::Region::from_file(relative, copy.try_clone().map_err(io_err)?)?;
    Ok((copy, snapshot, original))
}

fn output_path(path: &Path, source: &Path, destination: &Path) -> Result<PathBuf> {
    let name = path.file_name().ok_or("choose a new overlay directory")?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
        .canonicalize()
        .map_err(io_err)?;
    if parent.starts_with(source) || parent.starts_with(destination) || output_inside_world(&parent)
    {
        return Err("the overlay must be outside all world directories".into());
    }
    Ok(parent.join(name))
}

fn position(tag: &Tag) -> Result<[i32; 3]> {
    Ok([int(tag, "x")?, int(tag, "y")?, int(tag, "z")?])
}

pub(super) fn verify_unreplaced_regions(
    base: &Path,
    replaced: impl Fn(&Path) -> bool,
) -> Result<()> {
    for path in region::upgraded_terrain_with_checked_entities(base)? {
        let relative = path.strip_prefix(base).map_err(|err| err.to_string())?;
        if !replaced(relative) {
            let mut snapshot = region::Region::open(base, &path)?;
            verify_untouched_slots(&mut snapshot, |_, _| false)
                .map_err(|reason| format!("destination {}: {reason}", relative.display()))?;
        }
    }
    Ok(())
}

pub(super) fn verify_retained_slots(base: &Path, copy: &Path, relative: &Path) -> Result<()> {
    let mut original = region::Region::open(base, &base.join(relative))?;
    let mut replacement = region::Region::open(copy, &copy.join(relative))?;
    // Replacement chunks are appended. All other slots keep their
    // original offsets and the original sector bytes beneath them.
    let empty = BTreeSet::new();
    let checked = (|| {
        replacement.verify_append_only(&mut original)?;
        for index in 0..region::CELLS {
            if replacement.populated(index) {
                let chunk = replacement.chunk_version(index, HORIZON_DATA_VERSION)?;
                if replacement.unchanged_slot(&original, index) {
                    verify_chunk_holders(&chunk, &empty)?;
                } else {
                    verify_patched_chunk(
                        original.chunk_version(index, HORIZON_DATA_VERSION)?,
                        &chunk,
                    )?;
                }
            }
        }
        Ok::<(), String>(())
    })();
    checked.map_err(|reason| format!("destination {}: {reason}", relative.display()))
}

fn verify_patched_chunk(mut expected: Tag, patched: &Tag) -> Result<()> {
    let after = super::list(patched, "block_entities")?;
    let Some(Tag::List(before)) = expected.get_mut("block_entities") else {
        return Err("overlay replacement has no original block entity list".into());
    };
    if before.len() != after.len() {
        return Err("overlay changed the number of block entities in a patched chunk".into());
    }
    let mut applied = BTreeSet::new();
    let mut holders = Vec::new();
    for (old, new) in before.iter_mut().zip(after) {
        if old == new {
            continue;
        }
        let kind = match string(old, "id")?.as_str() {
            "lootr:lootr_chest" => "lootr:lootr_chest",
            "lootr:lootr_trapped_chest" => "lootr:lootr_trapped_chest",
            "lootr:lootr_barrel" => "lootr:lootr_barrel",
            "lootr:lootr_shulker" => "lootr:lootr_shulker",
            _ => return Err("overlay changed an ordinary block entity in a patched chunk".into()),
        };
        let pos = position(old)?;
        if pos != position(new)?
            || string(new, "id")? != "lootr:personal_loot"
            || ["LootrId", "LootTable", "Items"]
                .iter()
                .any(|field| new.get(field).is_some())
            || !applied.insert(pos)
        {
            return Err("overlay changed a Lootr holder outside its migration shape".into());
        }
        let Some(Tag::Long(seed)) = new.get("lootr_table_seed") else {
            return Err("replacement Lootr holder has no signed seed".into());
        };
        let id = uuid(old.get("LootrId"))?;
        verify_block_entity(
            old,
            &Claim {
                id,
                kind,
                dimension: String::new(), // Holder verification only uses its position, kind, UUID and loot.
                pos,
                table: string(new, "lootr_table")?,
                seed: *seed,
                counts: [0; 3],
            },
        )?;
        stage::verify_title(new, stage::validate_block(old)?.as_deref())?;
        holders.push((id, kind, pos));
        *old = new.clone();
    }
    if applied.is_empty() {
        return Err("overlay patched a chunk without migrating a Java Lootr holder".into());
    }
    // The writer walks the canonical sidecar filenames in UUID order.
    // Use that order too, since barrel normalization can extend a palette.
    holders.sort_unstable();
    for (_, kind, pos) in holders {
        block_state::upgraded_destination(block_state::at(&expected, pos)?, kind)?;
        if kind == "lootr:lootr_barrel" {
            block_state::normalize_barrel(&mut expected, pos)?;
        }
    }
    if &expected != patched {
        return Err("overlay changed non-Lootr terrain or metadata in a patched chunk".into());
    }
    verify_chunk_holders(patched, &applied)
}

fn verify_untouched_slots(
    snapshot: &mut region::Region,
    skip: impl Fn(&region::Region, usize) -> bool,
) -> Result<()> {
    let empty = BTreeSet::new();
    for index in 0..region::CELLS {
        if snapshot.populated(index) && !skip(snapshot, index) {
            let chunk = snapshot.chunk_version(index, HORIZON_DATA_VERSION)?;
            verify_chunk_holders(&chunk, &empty)?;
        }
    }
    Ok(())
}

fn verify_chunk_holders(chunk: &Tag, applied: &BTreeSet<[i32; 3]>) -> Result<()> {
    region::verify_inline_entities(chunk)?;
    let entities = match chunk.get("block_entities") {
        None => &[][..],
        Some(Tag::List(entities)) => entities.as_slice(),
        _ => return Err("invalid destination block entity list".into()),
    };
    for row in entities {
        let kind = string(row, "id")?;
        if kind.starts_with("lootr:")
            || row.get("LootrId").is_some()
            || row.get("lootr_table").is_some()
        {
            let pos = position(row)?;
            if !applied.contains(&pos) {
                return Err(format!(
                    "unverified Lootr block entity in destination at {pos:?}"
                ));
            }
        }
    }
    let at = [int(chunk, "xPos")?, int(chunk, "zPos")?];
    if let Some(pos) = block_state::first_unmatched_upgraded(chunk, at, applied)? {
        return Err(format!(
            "unverified Lootr block state in destination at {pos:?}"
        ));
    }
    Ok(())
}

fn apply(chunk: &mut Tag, record: &Tag, now: i64) -> Result<[i32; 3]> {
    let state = string(record, "state")?;
    let kind = match state.split_once('[').map(|(name, _)| name) {
        Some("lootr:lootr_chest") => "lootr:lootr_chest",
        Some("lootr:lootr_trapped_chest") => "lootr:lootr_trapped_chest",
        Some("lootr:lootr_shulker") => "lootr:lootr_shulker",
        Some("lootr:lootr_barrel") => "lootr:lootr_barrel",
        _ => return Err("unsupported overlay block state".into()),
    };
    let payload = record
        .get("block_entity")
        .ok_or("missing staged block entity")?;
    let pos = position(payload)?;
    let Some(Tag::Long(seed)) = payload.get("lootr_table_seed") else {
        return Err("missing staged seed".into());
    };
    let check = Claim {
        id: uuid(record.get("source_lootr_id"))?,
        kind,
        dimension: string(record, "dimension")?,
        pos,
        table: string(payload, "lootr_table")?,
        seed: *seed,
        counts: [0; 3],
    };
    // The upgraded destination must still have the exact original Java
    // Lootr holder and state. A vanilla chest or a previously applied
    // overlay must not be overwritten, even when its position matches.
    let entity = super::block_entity(chunk, pos)?;
    verify_block_entity(entity, &check)?;
    if block_state::upgraded_destination(block_state::at(chunk, pos)?, kind)? != state {
        return Err("destination block state differs from the verified source".into());
    }
    let title = stage::validate_block(entity)?;
    stage::verify_title(payload, title.as_deref())?;
    let Tag::Compound(mut payload) = payload.clone() else {
        return Err("invalid staged block payload".into());
    };
    for (offset, field) in [
        ("refresh_in", "lootr_refresh_at"),
        ("decay_in", "lootr_decay_at"),
    ] {
        if let Some(Tag::Long(ticks)) = record.get(offset) {
            let at = now
                .checked_add(*ticks)
                .ok_or("destination timer would overflow")?;
            payload.insert(field.into(), Tag::Long(at));
        }
    }
    if kind == "lootr:lootr_barrel" {
        block_state::normalize_barrel(chunk, pos)?;
    }
    let Some(Tag::List(entities)) = chunk.get_mut("block_entities") else {
        return Err("missing destination block entities".into());
    };
    let entity = entities
        .iter_mut()
        .find(|entity| position(entity) == Ok(pos))
        .ok_or("missing verified target block entity")?;
    *entity = Tag::Compound(payload);
    Ok(pos)
}

pub(super) fn append_chunk(file: &mut File, index: usize, chunk: &Tag) -> Result<()> {
    let limits = Limits {
        max_bytes: LIMIT,
        ..Limits::default()
    };
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
    let raw = write_named(
        &NamedTag {
            name: Default::default(),
            tag: chunk.clone(),
        },
        limits,
    )
    .map_err(|e| e.to_string())?;
    encoder.write_all(&raw).map_err(io_err)?;
    let compressed = encoder.finish().map_err(io_err)?;
    let total = compressed.len() as u64 + 5;
    let span = total.div_ceil(SECTOR);
    let end = file.seek(SeekFrom::End(0)).map_err(io_err)?;
    let sector = end.div_ceil(SECTOR);
    if span > 255 || sector >= 1 << 24 {
        return Err("replacement exceeds inline Anvil sector limits".into());
    }
    let offset = sector * SECTOR;
    file.seek(SeekFrom::Start(offset)).map_err(io_err)?;
    file.write_all(&(total as u32 - 4).to_be_bytes())
        .map_err(io_err)?;
    file.write_all(&[2]).map_err(io_err)?; // standard inline Zlib
    file.write_all(&compressed).map_err(io_err)?;
    file.set_len((sector + span) * SECTOR).map_err(io_err)?;
    let sector_bytes = (sector as u32).to_be_bytes();
    file.seek(SeekFrom::Start(index as u64 * 4))
        .map_err(io_err)?;
    file.write_all(&[
        sector_bytes[1],
        sector_bytes[2],
        sector_bytes[3],
        span as u8,
    ])
    .map_err(io_err)
}
