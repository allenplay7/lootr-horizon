//! Check the other direction of the migration join. A claim file may agree with
//! one block while a copied, orphaned or unsupported block sits elsewhere.
use flate2::read::{GzDecoder, ZlibDecoder};
use horizon_core::nbt::Tag;
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use super::{Claim, Result, VERSION, int, io_err, open, read_nbt, string, uuid};

const DIMENSIONS: [(&str, &str); 3] = [
    ("minecraft:overworld", "region"),
    ("minecraft:the_nether", "DIM-1/region"),
    ("minecraft:the_end", "DIM1/region"),
];
const SECTOR: u64 = 4096;
pub(super) const CELLS: usize = 32 * 32;

pub(super) struct Region {
    file: File,
    origin: [i32; 2],
    entries: [Option<(u64, u64)>; CELLS],
}

impl Region {
    pub(super) fn open(world: &Path, path: &Path) -> Result<Self> {
        let file = open(world, path).map_err(|e| format!("region unavailable: {e}"))?;
        Self::from_file(path, file)
    }

    fn open_entities(world: &Path, path: &Path) -> Result<Option<Self>> {
        let file = open(world, path).map_err(|e| format!("entity region unavailable: {e}"))?;
        if file.metadata().map_err(io_err)?.len() == 0 {
            // Java 1.21.1 can leave empty files after a lookup in an empty
            // entity region. There is no header or saved entity to inspect.
            region_pos(path)?;
            return Ok(None);
        }
        Self::from_file(path, file).map(Some)
    }

    pub(super) fn from_file(path: &Path, mut file: File) -> Result<Self> {
        let [rx, rz] = region_pos(path)?;
        let origin = [rx, rz].map(|n| n.checked_mul(32));
        let [Some(x), Some(z)] = origin else {
            return Err("region coordinates are out of range".into());
        };
        let size = file.metadata().map_err(io_err)?.len();
        if size < 2 * SECTOR {
            return Err("truncated region header".into());
        }
        let mut header = [0; CELLS * 4];
        file.rewind().map_err(io_err)?;
        file.read_exact(&mut header).map_err(io_err)?;
        let mut entries = [None; CELLS];
        let mut ranges = Vec::new();
        for (i, bytes) in header.as_chunks::<4>().0.iter().enumerate() {
            let offset = u64::from(u32::from_be_bytes([0, bytes[0], bytes[1], bytes[2]])) * SECTOR;
            let span = u64::from(bytes[3]) * SECTOR;
            if offset == 0 && span == 0 {
                continue;
            }
            if offset < 2 * SECTOR || span == 0 || offset + span > size {
                return Err("invalid region sector entry".into());
            }
            ranges.push((offset, offset + span));
            entries[i] = Some((offset, span));
        }
        ranges.sort_unstable();
        if ranges.windows(2).any(|a| a[0].1 > a[1].0) {
            return Err("overlapping region sectors".into());
        }
        Ok(Self {
            file,
            origin: [x, z],
            entries,
        })
    }

    pub(super) fn populated(&self, index: usize) -> bool {
        self.entries[index].is_some()
    }

    pub(super) fn unchanged_slot(&self, original: &Self, index: usize) -> bool {
        self.entries[index] == original.entries[index]
    }

    pub(super) fn verify_append_only(&mut self, original: &mut Self) -> Result<()> {
        let end = original.file.metadata().map_err(io_err)?.len();
        let mut changed = false;
        for (&before, &after) in original.entries.iter().zip(&self.entries) {
            if before == after {
                continue;
            }
            if !matches!((before, after), (Some(_), Some((at, _))) if at >= end) {
                return Err(
                    "overlay must append replacements for existing chunk slots only".into(),
                );
            }
            changed = true;
        }
        if !changed {
            return Err("overlay region contains no appended replacement chunks".into());
        }

        // Only the first sector (the slot location table) can change in
        // the original prefix. Compare timestamps and sectors as bytes,
        // including records no longer referenced by the new slot table.
        let [mut base, mut patched] = [[0u8; 32 * 1024]; 2];
        original
            .file
            .seek(SeekFrom::Start(SECTOR))
            .map_err(io_err)?;
        self.file.seek(SeekFrom::Start(SECTOR)).map_err(io_err)?;
        let mut remaining = end - SECTOR;
        while remaining != 0 {
            let count = remaining.min(base.len() as u64) as usize;
            original
                .file
                .read_exact(&mut base[..count])
                .map_err(io_err)?;
            self.file
                .read_exact(&mut patched[..count])
                .map_err(io_err)?;
            if base[..count] != patched[..count] {
                return Err("overlay rewrote original region timestamps or sectors".into());
            }
            remaining -= count as u64;
        }
        Ok(())
    }

    fn chunk(&mut self, index: usize) -> Result<Tag> {
        self.chunk_version(index, VERSION)
    }

    pub(super) fn chunk_version(&mut self, index: usize, version: i32) -> Result<Tag> {
        let chunk = self.decode(index, version)?;
        let [x, z] = self.chunk_position(index);
        if int(&chunk, "xPos")? != x || int(&chunk, "zPos")? != z {
            return Err("chunk position mismatch".into());
        }
        Ok(chunk)
    }

    fn chunk_position(&self, index: usize) -> [i32; 2] {
        let [x, z] = self.origin;
        [x + (index % 32) as i32, z + (index / 32) as i32]
    }

    pub(super) fn entity_chunk(&mut self, index: usize, version: i32) -> Result<Tag> {
        let chunk = self.decode(index, version)?;
        if !matches!(chunk.get("Position"), Some(Tag::IntArray(pos))
            if pos.as_slice() == self.chunk_position(index))
        {
            return Err("entity chunk position mismatch".into());
        }
        super::list(&chunk, "Entities")?;
        Ok(chunk)
    }

    fn decode(&mut self, index: usize, version: i32) -> Result<Tag> {
        let (offset, span) = self.entries[index].ok_or("missing region chunk")?;
        self.file.seek(SeekFrom::Start(offset)).map_err(io_err)?;
        let mut header = [0; 5];
        self.file.read_exact(&mut header).map_err(io_err)?;
        let len = u64::from(u32::from_be_bytes(header[..4].try_into().unwrap()));
        if len < 2 || len > span - 4 {
            return Err("invalid Anvil chunk length".into());
        }
        let mut bytes = vec![0; len as usize - 1];
        self.file.read_exact(&mut bytes).map_err(io_err)?;
        let chunk = match header[4] {
            1 => read_nbt(GzDecoder::new(bytes.as_slice())),
            2 => read_nbt(ZlibDecoder::new(bytes.as_slice())),
            3 => read_nbt(bytes.as_slice()),
            _ => return Err("unsupported Anvil compression or external chunk".into()),
        }?;
        if int(&chunk, "DataVersion")? != version {
            return Err("chunk version mismatch".into());
        }
        Ok(chunk)
    }
}

pub(super) fn region_pos(path: &Path) -> Result<[i32; 2]> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("invalid region filename")?;
    let coordinates = name
        .strip_prefix("r.")
        .and_then(|s| s.strip_suffix(".mca"))
        .and_then(|s| s.split_once('.'))
        .ok_or("invalid region filename")?;
    let parse = |s: &str| -> Result<i32> {
        let n = s.parse::<i32>().map_err(|_| "invalid region coordinate")?;
        if s != n.to_string() {
            return Err("noncanonical region filename".into());
        }
        Ok(n)
    };
    Ok([parse(coordinates.0)?, parse(coordinates.1)?])
}

pub(super) fn locate(world: &Path, claim: &Claim) -> Result<Tag> {
    let (relative, index) = address(&claim.dimension, claim.pos)?;
    Region::open(world, &world.join(relative))?.chunk(index)
}

pub(super) fn address(dimension: &str, [x, _, z]: [i32; 3]) -> Result<(PathBuf, usize)> {
    let (_, dir) = DIMENSIONS
        .iter()
        .find(|(d, _)| *d == dimension)
        .ok_or("unsupported custom dimension")?;
    Ok(address_in(Path::new(dir), x, z))
}

pub(super) fn upgraded_address(dimension: &str, [x, _, z]: [i32; 3]) -> Result<(PathBuf, usize)> {
    // The pinned host's offline file upgrade moves all three Java region roots.
    let dir = match dimension {
        "minecraft:overworld" => "dimensions/minecraft/overworld/region",
        "minecraft:the_nether" => "dimensions/minecraft/the_nether/region",
        "minecraft:the_end" => "dimensions/minecraft/the_end/region",
        _ => return Err("unsupported custom dimension".into()),
    };
    Ok(address_in(Path::new(dir), x, z))
}

fn address_in(dir: &Path, x: i32, z: i32) -> (PathBuf, usize) {
    let (cx, cz) = (x.div_euclid(16), z.div_euclid(16));
    let path = dir.join(format!("r.{}.{}.mca", cx.div_euclid(32), cz.div_euclid(32)));
    let index = (cx.rem_euclid(32) + 32 * cz.rem_euclid(32)) as usize;
    (path, index)
}

fn files(world: &Path, path: &Path) -> Result<Vec<PathBuf>> {
    match path.canonicalize() {
        Ok(resolved) if !resolved.starts_with(world) => {
            return Err("region directory is outside the world".into());
        }
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(io_err(e)),
    }
    let mut paths = Vec::new();
    for entry in fs::read_dir(path).map_err(io_err)? {
        let path = entry.map_err(io_err)?.path();
        if path.extension().is_some_and(|ext| ext == "mca") {
            paths.push(path);
        }
    }
    paths.sort();
    Ok(paths)
}

#[derive(Default)]
pub(super) struct Audit {
    pub chunks: usize,
    pub unmatched: usize,
    pub orphan_chunks: usize,
    pub entity_chunks: usize,
    pub unsupported_entities: usize,
    pub refusals: usize,
}

fn rejected(
    scan: &mut Audit,
    out: &mut impl Write,
    context: impl std::fmt::Display,
    reason: &str,
) -> Result<()> {
    scan.refusals += 1;
    writeln!(out, "BLOCKED {context}: {reason}").map_err(io_err)
}

type MatchedBlocks = BTreeSet<(String, [i32; 3], u128)>;

#[derive(Default)]
struct CustomRoots {
    blocks: Vec<PathBuf>,
    entities: Vec<PathBuf>,
}

/// Java stores dimension IDs containing slashes in nested directories. Walk
/// those directories, including directories named "region" in the ID itself.
/// This is discovery only. The supported source and destination addresses
/// for staged claims above deliberately remain limited to vanilla dimensions.
fn custom_roots(world: &Path, scan: &mut Audit, out: &mut impl Write) -> Result<CustomRoots> {
    let mut roots = CustomRoots::default();
    let top = world.join("dimensions");
    match top.symlink_metadata() {
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(roots),
        Err(err) => return Err(io_err(err)),
        Ok(meta) if !meta.is_dir() => {
            rejected(
                scan,
                out,
                "dimensions",
                "custom dimension root is not an ordinary directory",
            )?;
            return Ok(roots);
        }
        Ok(_) => {}
    }
    let mut todo = vec![(top, 0)];
    while let Some((dir, depth)) = todo.pop() {
        let relative = dir.strip_prefix(world).unwrap();
        if dir.canonicalize().map_err(io_err)? != dir {
            rejected(
                scan,
                out,
                relative.display(),
                "linked or aliased custom dimension directory",
            )?;
            continue;
        }
        if depth >= 3 {
            match dir.file_name().and_then(|name| name.to_str()) {
                Some("region") => roots.blocks.push(relative.to_owned()),
                Some("entities") => roots.entities.push(relative.to_owned()),
                _ => {}
            }
        }
        for entry in fs::read_dir(&dir).map_err(io_err)? {
            let entry = entry.map_err(io_err)?;
            let kind = entry.file_type().map_err(io_err)?;
            let path = entry.path();
            if kind.is_symlink() {
                rejected(
                    scan,
                    out,
                    path.strip_prefix(world).unwrap().display(),
                    "linked entry inside the custom dimension tree",
                )?;
            } else if kind.is_dir() {
                todo.push((path, depth + 1));
            }
        }
    }
    roots.blocks.sort();
    roots.entities.sort();
    Ok(roots)
}

pub(super) fn upgraded_terrain_with_checked_entities(world: &Path) -> Result<Vec<PathBuf>> {
    let mut scan = Audit::default();
    let mut report = Vec::new();
    let roots = custom_roots(world, &mut scan, &mut report)?;
    if scan.refusals != 0 {
        return Err(format!(
            "cannot inspect upgraded destination dimensions: {}",
            String::from_utf8_lossy(&report).trim_end()
        ));
    }
    audit_entities(
        world,
        roots.entities,
        horizon_core::version::DATA_VERSION,
        &mut scan,
        &mut report,
    )?;
    if scan.refusals != 0 {
        return Err(format!(
            "cannot retain upgraded entity regions: {}",
            String::from_utf8_lossy(&report).trim_end()
        ));
    }
    let mut terrain = Vec::new();
    for dir in roots.blocks {
        terrain.extend(files(world, &world.join(dir))?);
    }
    Ok(terrain)
}

fn audit_entities(
    world: &Path,
    dirs: impl IntoIterator<Item = PathBuf>,
    version: i32,
    scan: &mut Audit,
    out: &mut impl Write,
) -> Result<()> {
    for dir in dirs {
        let paths = match files(world, &world.join(&dir)) {
            Ok(paths) => paths,
            Err(reason) => {
                rejected(scan, out, dir.display(), &reason)?;
                continue;
            }
        };
        for path in paths {
            let relative = path.strip_prefix(world).unwrap().display();
            let mut region = match Region::open_entities(world, &path) {
                Ok(Some(region)) => region,
                Ok(None) => continue,
                Err(reason) => {
                    rejected(scan, out, relative, &reason)?;
                    continue;
                }
            };
            for index in 0..CELLS {
                if region.entries[index].is_none() {
                    continue;
                }
                let context = format_args!("{relative} slot {index}");
                let chunk = match region.entity_chunk(index, version) {
                    Ok(chunk) => chunk,
                    Err(reason) => {
                        rejected(scan, out, context, &reason)?;
                        continue;
                    }
                };
                scan.entity_chunks += 1;
                walk_entity_findings(super::list(&chunk, "Entities")?, |finding| {
                    if matches!(finding, EntityFinding::Lootr) {
                        scan.unsupported_entities += 1;
                    }
                    rejected(scan, out, context, finding.reason())
                })?;
            }
        }
    }
    Ok(())
}

enum EntityFinding {
    Lootr,
    Malformed(String),
}

impl EntityFinding {
    fn reason(&self) -> &str {
        match self {
            Self::Lootr => "Lootr entity needs separate migration",
            Self::Malformed(reason) => reason,
        }
    }
}

fn walk_entity_findings(
    rows: &[Tag],
    mut report: impl FnMut(EntityFinding) -> Result<()>,
) -> Result<()> {
    let mut pending: Vec<_> = rows.iter().collect();
    while let Some(row) = pending.pop() {
        match string(row, "id") {
            Ok(id) if id.starts_with("lootr:") || row.get("LootrId").is_some() => {
                report(EntityFinding::Lootr)?;
            }
            Ok(_) => {}
            Err(reason) => report(EntityFinding::Malformed(reason))?,
        }
        match row.get("Passengers") {
            Some(Tag::List(passengers)) => pending.extend(passengers),
            None => {}
            _ => report(EntityFinding::Malformed(
                "invalid entity passenger list".into(),
            ))?,
        }
    }
    Ok(())
}

pub(super) fn verify_inline_entities(chunk: &Tag) -> Result<()> {
    // The pinned host still loads this legacy root list from terrain in
    // addition to separate entity-region files.
    if chunk.get("entities").is_none() {
        return Ok(());
    }
    walk_entity_findings(super::list(chunk, "entities")?, |issue| {
        Err(issue.reason().to_owned())
    })
}

pub(super) fn audit(world: &Path, matched: &MatchedBlocks, mut out: impl Write) -> Result<Audit> {
    let mut scan = Audit::default();
    let custom = custom_roots(world, &mut scan, &mut out)?;
    let vanilla = DIMENSIONS.map(|(id, dir)| (Some(id), PathBuf::from(dir)));
    for (dimension, dir) in vanilla
        .into_iter()
        .chain(custom.blocks.into_iter().map(|dir| (None, dir)))
    {
        let paths = match files(world, &world.join(&dir)) {
            Ok(paths) => paths,
            Err(reason) => {
                rejected(&mut scan, &mut out, dir.display(), &reason)?;
                continue;
            }
        };
        for path in paths {
            let relative = path.strip_prefix(world).unwrap().display();
            let mut region = match Region::open(world, &path) {
                Ok(region) => region,
                Err(reason) => {
                    rejected(&mut scan, &mut out, relative, &reason)?;
                    continue;
                }
            };
            for index in 0..CELLS {
                if region.entries[index].is_none() {
                    continue;
                }
                let chunk = match region.chunk(index) {
                    Ok(chunk) => chunk,
                    Err(reason) => {
                        rejected(
                            &mut scan,
                            &mut out,
                            format_args!("{relative} slot {index}"),
                            &reason,
                        )?;
                        continue;
                    }
                };
                scan.chunks += 1;
                let rows = match chunk.get("block_entities") {
                    Some(Tag::List(rows)) => rows.as_slice(),
                    None if chunk.get("Level").is_none() => &[],
                    _ => {
                        rejected(
                            &mut scan,
                            &mut out,
                            format_args!("{relative} slot {index}"),
                            "invalid block entity list",
                        )?;
                        continue;
                    }
                };
                let mut lootr_positions = BTreeSet::new();
                for row in rows {
                    let kind = match string(row, "id") {
                        Ok(kind) => kind,
                        Err(reason) => {
                            rejected(
                                &mut scan,
                                &mut out,
                                format_args!("{relative} slot {index}"),
                                &reason,
                            )?;
                            continue;
                        }
                    };
                    if !kind.starts_with("lootr:")
                        && row.get("LootrId").is_none()
                        && row.get("lootr_table").is_none()
                    {
                        continue; // ordinary vanilla or unrelated mod block
                    }
                    let position =
                        || Ok::<_, String>([int(row, "x")?, int(row, "y")?, int(row, "z")?]);
                    let pos = position();
                    if let Ok(pos) = pos {
                        lootr_positions.insert(pos);
                    }
                    let Some(dimension) = dimension else {
                        scan.unmatched += 1;
                        rejected(
                            &mut scan,
                            &mut out,
                            format_args!("{relative} slot {index}"),
                            "Lootr block entity in a custom dimension needs separate migration",
                        )?;
                        continue;
                    };
                    let pos = match pos {
                        Ok(pos) => pos,
                        Err(reason) => {
                            scan.unmatched += 1;
                            rejected(
                                &mut scan,
                                &mut out,
                                format_args!("{relative} slot {index}"),
                                &reason,
                            )?;
                            continue;
                        }
                    };
                    // A stale copy in the wrong sector must not match the
                    // original block simply because its saved coordinates agree.
                    let [x, z] = region.origin;
                    let in_chunk = pos[0].div_euclid(16) == x + (index % 32) as i32
                        && pos[2].div_euclid(16) == z + (index / 32) as i32;
                    if in_chunk
                        && uuid(row.get("LootrId"))
                            .is_ok_and(|id| matched.contains(&(dimension.to_owned(), pos, id)))
                    {
                        continue;
                    }
                    scan.unmatched += 1;
                    let reason =
                        if kind == "lootr:personal_loot" || row.get("lootr_table").is_some() {
                            "already contains a Horizon Lootr payload"
                        } else if !in_chunk {
                            "Lootr block entity position does not belong to its chunk"
                        } else {
                            "Lootr block entity has no verified Java claim record at this location"
                        };
                    rejected(
                        &mut scan,
                        &mut out,
                        format_args!("{dimension} {pos:?}"),
                        reason,
                    )?;
                }
                let context = format_args!("{relative} slot {index}");
                match super::block_state::first_orphan(
                    &chunk,
                    region.chunk_position(index),
                    &lootr_positions,
                ) {
                    Ok(None) => {}
                    Ok(Some(pos)) => {
                        scan.orphan_chunks += 1;
                        rejected(
                            &mut scan,
                            &mut out,
                            context,
                            &format!("Lootr block state at {pos:?} has no Lootr block entity"),
                        )?;
                    }
                    Err(reason) => rejected(&mut scan, &mut out, context, &reason)?,
                }
            }
        }
    }
    let legacy = ["entities", "DIM-1/entities", "DIM1/entities"].map(PathBuf::from);
    audit_entities(
        world,
        legacy.into_iter().chain(custom.entities),
        VERSION,
        &mut scan,
        &mut out,
    )?;
    Ok(scan)
}
