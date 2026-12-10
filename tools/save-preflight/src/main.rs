use flate2::read::MultiGzDecoder;
use horizon_core::nbt::{Limits, Tag, read_named};
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

mod block_state;
mod fixture_copy;
mod map_refs;
mod overlay;
mod overlay_manifest;
mod region;
mod stage;
mod timers;

const VERSION: i32 = 3955;
const LIMIT: usize = 32 * 1024 * 1024;
type Result<T> = std::result::Result<T, String>;

fn io_err(e: io::Error) -> String {
    e.to_string()
}

fn output_inside_world(parent: &Path) -> bool {
    // Match the pinned host's world discovery, including a recoverable world
    // whose primary level file is missing.
    parent.ancestors().any(|dir| {
        ["level.dat", "level.dat_old"]
            .iter()
            .any(|name| dir.join(name).is_file())
    })
}

fn read_nbt(reader: impl Read) -> Result<Tag> {
    let mut bytes = Vec::new();
    reader
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(io_err)?;
    if bytes.len() > LIMIT {
        return Err("NBT exceeds 32 MiB".into());
    }
    let limits = Limits {
        max_bytes: LIMIT,
        max_depth: 128,
        ..Limits::default()
    };
    let (root, len) = read_named(&bytes, limits).map_err(|error| error.to_string())?;
    if len != bytes.len() || !matches!(root.tag, Tag::Compound(_)) {
        return Err("expected exactly one compound NBT root".into());
    }
    Ok(root.tag)
}

fn open(world: &Path, path: &Path) -> Result<File> {
    let resolved = path.canonicalize().map_err(io_err)?;
    if !resolved.starts_with(world) || !resolved.is_file() {
        return Err("not a regular file inside the world".into());
    }
    File::open(resolved).map_err(io_err)
}

fn saved(world: &Path, path: &Path) -> Result<Tag> {
    read_nbt(MultiGzDecoder::new(open(world, path)?))
}

fn int(tag: &Tag, field: &str) -> Result<i32> {
    match tag.get(field) {
        Some(Tag::Int(n)) => Ok(*n),
        _ => Err(format!("missing or invalid {field}")),
    }
}

fn string(tag: &Tag, field: &str) -> Result<String> {
    match tag.get(field) {
        Some(Tag::String(s)) => Ok(s.to_string_lossy()),
        _ => Err(format!("missing or invalid {field}")),
    }
}

fn list<'a>(tag: &'a Tag, field: &str) -> Result<&'a [Tag]> {
    match tag.get(field) {
        Some(Tag::List(rows)) => Ok(rows),
        _ => Err(format!("missing or invalid {field} list")),
    }
}

fn uuid(value: Option<&Tag>) -> Result<u128> {
    let Some(Tag::IntArray(words)) = value else {
        return Err("missing UUID int array".into());
    };
    let [a, b, c, d] = words.as_slice() else {
        return Err("UUID must have four words".into());
    };
    Ok([a, b, c, d]
        .into_iter()
        .fold(0, |acc, &word| (acc << 32) | u128::from(word as u32)))
}

fn uuid_key(id: u128) -> String {
    let s = format!("{id:032x}");
    format!(
        "{}/{}/{}-{}-{}-{}-{}",
        &s[..1],
        &s[..2],
        &s[..8],
        &s[8..12],
        &s[12..16],
        &s[16..20],
        &s[20..]
    )
}

fn resource_id(s: &str) -> bool {
    let Some((ns, path)) = s.split_once(':') else {
        return false;
    };
    let valid = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit() || b"_.-".contains(&c);
    !ns.is_empty()
        && !path.is_empty()
        && ns.bytes().all(valid)
        && path.bytes().all(|c| valid(c) || c == b'/')
}

#[derive(Debug)]
struct Claim {
    id: u128,
    kind: &'static str,
    dimension: String,
    pos: [i32; 3],
    table: String,
    seed: i64,
    counts: [usize; 3],
}

fn inspect_inventories(data: &Tag) -> Result<[usize; 3]> {
    let mut owners = BTreeSet::new();
    let (mut empty, mut stacks) = (0, 0);
    for row in list(data, "inventories")? {
        // The pinned LootrSavedData writer records only the owner UUID and
        // its chest here. An extension at this layer could carry other
        // private items or ownership semantics and must never be stripped.
        let Tag::Compound(fields) = row else {
            return Err("unsupported private owner record".into());
        };
        if fields
            .keys()
            .any(|key| !matches!(key.to_string().as_deref(), Ok("uuid" | "chest")))
        {
            return Err("unsupported private owner record".into());
        }
        if !owners.insert(uuid(row.get("uuid"))?) {
            return Err("duplicate private claim UUID".into());
        }
        let Some(chest @ Tag::Compound(_)) = row.get("chest") else {
            return Err("missing private inventory compound".into());
        };
        let items = if chest.get("Items").is_some() {
            list(chest, "Items")?
        } else {
            &[]
        };
        empty += usize::from(items.is_empty());
        let mut slots = BTreeSet::new();
        for item in items {
            let Some(Tag::Byte(slot @ 0..=26)) = item.get("Slot") else {
                return Err("unsupported private slot".into());
            };
            if !slots.insert(slot) {
                return Err("duplicate private slot".into());
            }
            if !resource_id(&string(item, "id")?)
                || int(item, "count")? <= 0
                || item
                    .get("components")
                    .is_some_and(|c| !matches!(c, Tag::Compound(_)))
            {
                return Err("invalid item stack".into());
            }
            stacks += 1;
        }
    }
    Ok([owners.len(), empty, stacks])
}

fn parse_claim(root: &Tag, relative: &Path) -> Result<Claim> {
    if int(root, "DataVersion")? != VERSION {
        return Err("claim file is not Java 1.21.1".into());
    }
    let Tag::Compound(envelope) = root else {
        return Err("unsupported Java claim envelope".into());
    };
    if envelope
        .keys()
        .any(|field| !matches!(field.to_string().as_deref(), Ok("DataVersion" | "data")))
    {
        return Err("unsupported Java claim envelope".into());
    }
    let data = root.get("data").ok_or("missing saved claim data")?;
    let id = uuid(data.get("uuid"))?;
    let key = uuid_key(id);
    if relative != Path::new(&format!("{key}.dat"))
        || string(data, "key")? != format!("lootr/{key}")
    {
        return Err("claim path or saved key does not match its UUID".into());
    }
    let holder_type = string(data, "newType")?;
    // A Java custom container has a reference template rather than a
    // loot table. Never let a copied or half-written marker fall back to
    // ordinary table/claim migration or print the template contents.
    if holder_type == "lootr:inventory"
        || data.get("reference").is_some()
        || data.get("referenceSize").is_some()
    {
        return Err("Java reference inventory requires separate migration".into());
    }
    let (kind, legacy_block) = match holder_type.as_str() {
        "lootr:chest" => ("lootr:lootr_chest", 0),
        "lootr:trapped_chest" => ("lootr:lootr_trapped_chest", 1),
        "lootr:barrel" => ("lootr:lootr_barrel", 2),
        "lootr:shulker" => ("lootr:lootr_shulker", 3),
        _ => return Err("unsupported Java Lootr type".into()),
    };
    if int(data, "size")? != 27 {
        return Err("unsupported Java inventory size".into());
    }
    validate_claim_metadata(data, legacy_block)?;
    let Some(Tag::IntArray(pos)) = data.get("position") else {
        return Err("missing container position".into());
    };
    let pos = <[i32; 3]>::try_from(pos.as_slice()).map_err(|_| "invalid container position")?;
    let table = string(data, "table")?;
    if !resource_id(&table) {
        return Err("invalid loot-table ID".into());
    }
    let Some(Tag::Long(seed)) = data.get("seed") else {
        return Err("missing signed seed".into());
    };
    Ok(Claim {
        id,
        kind,
        dimension: string(data, "dimension")?,
        pos,
        table,
        seed: *seed,
        counts: inspect_inventories(data)?,
    })
}

// Match LootrSavedData#save and ILootrInfo#saveInfoToTag on the
// pinned upstream version. Unknown envelope data may contain inventory
// or ownership semantics. Never discard it while creating a usable copy.
fn validate_claim_metadata(data: &Tag, legacy_block: i32) -> Result<()> {
    let Tag::Compound(fields) = data else {
        return Err("invalid Java claim metadata shape".into());
    };
    for (field, value) in fields {
        let valid = match field.to_string().as_deref() {
            Ok(
                "newType" | "position" | "key" | "dimension" | "uuid" | "size" | "table" | "seed"
                | "inventories" | "actualOpeners",
            ) => true,
            // These optional ordinals are redundant for modern Lootr but
            // must agree with the block-holder designation when present.
            Ok(name @ ("type" | "blockType")) => {
                let expected = if name == "type" { 0 } else { legacy_block };
                if value != &Tag::Int(expected) {
                    return Err("conflicting legacy claim type".into());
                }
                true
            }
            // The block entity is the source of the custom title. Visual
            // openers are not claim keys or actual first-open history.
            Ok("name") => matches!(value, Tag::String(_)),
            Ok("openers") => {
                matches!(value, Tag::List(openers) if openers.iter().all(|opener| uuid(Some(opener)).is_ok()))
            }
            Ok("hasBeenOpened") => matches!(value, Tag::Byte(0 | 1)),
            _ => return Err("unsupported Java claim metadata".into()),
        };
        if !valid {
            return Err("invalid Java claim metadata shape".into());
        }
    }
    Ok(())
}

fn block_entity(chunk: &Tag, position: [i32; 3]) -> Result<&Tag> {
    let mut rows = list(chunk, "block_entities")?.iter().filter(|b| {
        ["x", "y", "z"]
            .iter()
            .zip(position)
            .all(|(axis, n)| int(b, axis) == Ok(n))
    });
    let block = rows
        .next()
        .ok_or("no block entity at the saved claim position")?;
    if rows.next().is_some() {
        return Err("duplicate block entities at the saved position".into());
    }
    Ok(block)
}

fn verify_block(chunk: &Tag, claim: &Claim) -> Result<String> {
    let block = block_entity(chunk, claim.pos)?;
    verify_block_entity(block, claim)?;
    block_state::destination(block_state::at(chunk, claim.pos)?, claim.kind)
}

fn verify_block_entity(block: &Tag, claim: &Claim) -> Result<()> {
    let kind = string(block, "id")?;
    if kind == "lootr:personal_loot" || block.get("lootr_table").is_some() {
        return Err("already contains a Horizon Lootr payload".into());
    }
    if kind != claim.kind || uuid(block.get("LootrId"))? != claim.id {
        return Err("block entity or Lootr UUID mismatch".into());
    }
    let seed = match block.get("LootTableSeed") {
        None => 0,
        Some(Tag::Long(value)) => *value,
        _ => return Err("invalid block entity seed".into()),
    };
    if string(block, "LootTable")? != claim.table || seed != claim.seed {
        return Err("table or seed mismatch".into());
    }
    if block
        .get("Items")
        .is_some_and(|t| !matches!(t, Tag::List(items) if items.is_empty()))
        || ["Lock", "lock", "customInventory", "customSize"]
            .iter()
            .any(|f| block.get(f).is_some())
    {
        return Err("shared items, lock, or custom inventory need separate handling".into());
    }
    Ok(())
}

fn discover(dir: &Path, depth: usize, files: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(dir).map_err(io_err)? {
        let entry = entry.map_err(io_err)?;
        let ty = entry.file_type().map_err(io_err)?;
        if ty.is_symlink() {
            return Err("symlink in Java Lootr data directory".into());
        }
        if ty.is_dir() {
            if depth == 0 {
                return Err("unexpected Java Lootr data nesting".into());
            }
            discover(&entry.path(), depth - 1, files)?;
        } else if ty.is_file()
            && entry
                .path()
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("dat"))
        {
            files.push(entry.path());
        }
    }
    Ok(())
}

/// Resolve the Java writer's exact sidecar root, regardless of the case
/// sensitivity of the machine that will open the disposable fixture.
fn java_lootr_directory(world: &Path) -> Result<Option<PathBuf>> {
    fn child(parent: &Path, canonical: &str) -> Result<Option<PathBuf>> {
        let mut found = None;
        for entry in fs::read_dir(parent).map_err(io_err)? {
            let entry = entry.map_err(io_err)?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            if !name
                .trim_end_matches(['.', ' '])
                .eq_ignore_ascii_case(canonical)
            {
                continue;
            }
            if name != canonical {
                return Err("noncanonical Java Lootr sidecar directory".into());
            }
            let path = entry.path();
            if !entry.file_type().map_err(io_err)?.is_dir()
                || path.canonicalize().map_err(io_err)? != path
            {
                return Err("Java Lootr data directory is linked or not a directory".into());
            }
            found = Some(path);
        }
        Ok(found)
    }

    match child(world, "data")? {
        Some(data) => child(&data, "lootr"),
        None => Ok(None),
    }
}

fn audit(world: &Path, out: impl Write) -> Result<bool> {
    audit_with(world, out, None)
}

fn audit_with(
    world: &Path,
    mut out: impl Write,
    mut stage: Option<&mut stage::Stage>,
) -> Result<bool> {
    let world = world.canonicalize().map_err(io_err)?;
    let level = saved(&world, &world.join("level.dat"))?;
    let level = level.get("Data").ok_or("missing world data")?;
    let version = int(level, "DataVersion")?;
    if version != VERSION {
        return Err(format!(
            "world DataVersion {version} is not {VERSION} (Java 1.21.1)"
        ));
    }
    let sidecars = java_lootr_directory(&world)?;
    let mut files = Vec::new();
    if let Some(dir) = &sidecars {
        discover(dir, 2, &mut files)?;
    }
    let dir = sidecars.unwrap_or_else(|| world.join("data/lootr"));
    files.sort();
    let mut timers = timers::Timers::default();
    let (mut matched, mut blocked, mut timer_files, mut planned_timers, mut metadata) =
        (0, 0, 0, 0, 0);
    let mut claims = Vec::new();
    let mut matches = BTreeSet::new();
    for file in files {
        let relative = file.strip_prefix(&dir).unwrap();
        if let Some(section) = timers::Kind::identify(relative) {
            timer_files += 1;
            let parsed = section
                .and_then(|(kind, bucket)| timers.add(&saved(&world, &file)?, kind, bucket, level));
            if let Err(reason) = parsed {
                blocked += 1;
                writeln!(out, "BLOCKED {}: {reason}", relative.display()).map_err(io_err)?;
            }
        } else {
            claims.push(file);
        }
    }
    for file in claims {
        let relative = file.strip_prefix(&dir).unwrap();
        let stem = relative.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        if relative == Path::new("Lootr-AdvancementData.dat") {
            // This exact root file is obsolete in the pinned Java writer.
            metadata += 1;
            continue;
        }
        if stem.to_ascii_lowercase().starts_with("lootr-") {
            blocked += 1;
            writeln!(
                out,
                "BLOCKED {}: unrecognized Java Lootr metadata file",
                relative.display()
            )
            .map_err(io_err)?;
            continue;
        }
        let report = saved(&world, &file).and_then(|root| {
            let claim = parse_claim(&root, relative)?;
            let chunk = region::locate(&world, &claim)?;
            let state = verify_block(&chunk, &claim)?;
            let title = if stage.is_some() {
                stage::validate_block(block_entity(&chunk, claim.pos)?)?
            } else {
                None
            };
            Ok((claim, state, root, title))
        });
        match report {
            Ok((c, state, root, title)) => {
                matched += 1;
                matches.insert((c.dimension.clone(), c.pos, c.id));
                let deadlines: Vec<_> = timers.take_for(c.id).collect();
                let [claims, empty, stacks] = c.counts;
                write!(
                    out,
                    "MATCH {} {:?} {} seed={} claims={claims} empty={empty} stacks={stacks} state={state}",
                    c.dimension, c.pos, c.table, c.seed
                )
                .map_err(io_err)?;
                for (kind, ticks) in &deadlines {
                    planned_timers += 1;
                    write!(out, " {}={ticks}", kind.name()).map_err(io_err)?;
                }
                writeln!(out).map_err(io_err)?;
                if let Some(destination) = stage.as_deref_mut()
                    && let Err(reason) =
                        destination.add(&root, &c, &state, title.as_deref(), &deadlines)
                {
                    blocked += 1;
                    writeln!(out, "BLOCKED {}: {reason}", relative.display()).map_err(io_err)?;
                }
            }
            Err(reason) => {
                blocked += 1;
                writeln!(out, "BLOCKED {}: {reason}", relative.display()).map_err(io_err)?;
            }
        }
    }
    let scan = region::audit(&world, &matches, &mut out)?;
    blocked += scan.refusals;
    let unmatched_timers = timers.unmatched_active();
    if unmatched_timers != 0 {
        blocked += unmatched_timers;
        writeln!(
            out,
            "BLOCKED {unmatched_timers} active timer record(s) have no matched Lootr container"
        )
        .map_err(io_err)?;
    }
    writeln!(out, "Read-only preflight: matched={matched} blocked={blocked} timer_files={timer_files} planned_timers={planned_timers} other_metadata={metadata}; no conversion performed.").map_err(io_err)?;
    writeln!(
        out,
        "Region audit: {} chunk(s) read; {} unmatched Lootr block entity record(s); {} chunk(s) with a Lootr block state missing its block entity.",
        scan.chunks, scan.unmatched, scan.orphan_chunks
    )
    .map_err(io_err)?;
    writeln!(
        out,
        "Entity audit: {} chunk(s) read; {} unsupported Lootr entity record(s).",
        scan.entity_chunks, scan.unsupported_entities
    )
    .map_err(io_err)?;
    Ok(matched > 0 && blocked == 0)
}

fn stage_claims(world: &Path, output: &Path, mut out: impl Write) -> Result<bool> {
    let mut staged = stage::Stage::default();
    if !audit_with(world, &mut out, Some(&mut staged))? {
        return Ok(false);
    }
    if !map_refs::references(staged.as_records())?.is_empty() {
        writeln!(out, "BLOCKED filled maps require a verified world overlay").map_err(io_err)?;
        return Ok(false);
    }
    staged.finish(world, output)?;
    writeln!(
        out,
        "Wrote a private, inert staging bundle. No world was modified."
    )
    .map_err(io_err)?;
    Ok(true)
}

fn build_region_overlay(
    source: &Path,
    destination: &Path,
    output: &Path,
    mut out: impl Write,
) -> Result<bool> {
    let source = source.canonicalize().map_err(io_err)?;
    let source_lootr = overlay_manifest::claim_tree(&source)?;
    let mut staged = stage::Stage::default();
    if !audit_with(&source, &mut out, Some(&mut staged))? {
        return Ok(false);
    }
    if overlay_manifest::claim_tree(&source)? != source_lootr {
        return Err("Java Lootr sidecars changed during preflight".into());
    }
    let regions = overlay::write(&source, destination, output, source_lootr, staged.records())?;
    writeln!(
        out,
        "Wrote {regions} replacement region file(s). Neither input world was modified."
    )
    .map_err(io_err)?;
    Ok(true)
}

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let result = match (
        args.next(),
        args.next(),
        args.next(),
        args.next(),
        args.next(),
    ) {
        (Some(arg), None, None, None, None) if arg == "--help" => {
            println!("Usage: lootr-save-preflight <stopped Java 1.21.1 world copy>");
            println!(
                "       lootr-save-preflight --stage-player-claims <world copy> <new .lootr-stage file>"
            );
            println!(
                "       lootr-save-preflight --build-region-overlay <Java copy> <upgraded Horizon copy> <new output directory>"
            );
            println!(
                "       lootr-save-preflight --verify-overlay-base <stopped Horizon clone> <overlay directory>"
            );
            println!(
                "       lootr-save-preflight --materialize-fixture <stopped Horizon copy> <overlay directory> <new fixture directory>"
            );
            return ExitCode::SUCCESS;
        }
        (Some(path), None, None, None, None) => audit(Path::new(&path), io::stdout().lock()),
        (Some(mode), Some(path), Some(output), None, None) if mode == "--stage-player-claims" => {
            stage_claims(Path::new(&path), Path::new(&output), io::stdout().lock())
        }
        (Some(mode), Some(base), Some(overlay), None, None) if mode == "--verify-overlay-base" => {
            overlay_manifest::verify(Path::new(&base), Path::new(&overlay)).map(|count| {
                println!("Verified level.dat and {count} matching base and replacement region file(s). No files were changed.");
                true
            })
        }
        (Some(mode), Some(base), Some(overlay), Some(output), None)
            if mode == "--materialize-fixture" =>
        {
            fixture_copy::create(Path::new(&base), Path::new(&overlay), Path::new(&output)).map(
                |count| {
                    println!("Built a new disposable world with {count} replacement region file(s). Both inputs are unchanged.");
                    true
                },
            )
        }
        (Some(mode), Some(source), Some(destination), Some(output), None)
            if mode == "--build-region-overlay" =>
        {
            build_region_overlay(
                Path::new(&source),
                Path::new(&destination),
                Path::new(&output),
                io::stdout().lock(),
            )
        }
        _ => {
            eprintln!("Invalid arguments. Use --help for usage.");
            return 2.into();
        }
    };
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => 1.into(),
        Err(reason) => {
            eprintln!("Preflight refused: {reason}");
            2.into()
        }
    }
}

#[cfg(test)]
mod tests;
