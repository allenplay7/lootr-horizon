use flate2::read::{GzDecoder, MultiGzDecoder, ZlibDecoder};
use horizon_core::nbt::{Limits, Tag, read_named};
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

mod block_state;
mod timers;

const VERSION: i32 = 3955;
const LIMIT: usize = 32 * 1024 * 1024;
type Result<T> = std::result::Result<T, String>;

fn io_err(e: io::Error) -> String {
    e.to_string()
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
    let data = root.get("data").ok_or("missing saved claim data")?;
    let id = uuid(data.get("uuid"))?;
    let key = uuid_key(id);
    if relative != Path::new(&format!("{key}.dat"))
        || string(data, "key")? != format!("lootr/{key}")
    {
        return Err("claim path or saved key does not match its UUID".into());
    }
    let kind = match string(data, "newType")?.as_str() {
        "lootr:chest" => "lootr:lootr_chest",
        "lootr:trapped_chest" => "lootr:lootr_trapped_chest",
        "lootr:barrel" => "lootr:lootr_barrel",
        "lootr:shulker" => "lootr:lootr_shulker",
        _ => return Err("unsupported Java Lootr type".into()),
    };
    if int(data, "size")? != 27
        || data.get("reference").is_some()
        || data.get("referenceSize").is_some()
    {
        return Err("unsupported inventory size or reference inventory".into());
    }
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

fn chunk(world: &Path, claim: &Claim) -> Result<Tag> {
    let dir = match claim.dimension.as_str() {
        "minecraft:overworld" => "region",
        "minecraft:the_nether" => "DIM-1/region",
        "minecraft:the_end" => "DIM1/region",
        _ => return Err("unsupported custom dimension".into()),
    };
    let [x, _, z] = claim.pos;
    let (cx, cz) = (x.div_euclid(16), z.div_euclid(16));
    let path = world
        .join(dir)
        .join(format!("r.{}.{}.mca", cx.div_euclid(32), cz.div_euclid(32)));
    let mut file = open(world, &path).map_err(|e| format!("region unavailable: {e}"))?;
    let index = cx.rem_euclid(32) + 32 * cz.rem_euclid(32);
    file.seek(SeekFrom::Start(index as u64 * 4))
        .map_err(io_err)?;
    let mut entry = [0; 4];
    file.read_exact(&mut entry).map_err(io_err)?;
    let offset = u64::from(u32::from_be_bytes([0, entry[0], entry[1], entry[2]])) * 4096;
    let span = u32::from(entry[3]) * 4096;
    if offset < 8192 || span == 0 {
        return Err("missing chunk or invalid sector entry".into());
    }
    file.seek(SeekFrom::Start(offset)).map_err(io_err)?;
    let mut header = [0; 5];
    file.read_exact(&mut header).map_err(io_err)?;
    let len = u32::from_be_bytes(header[..4].try_into().unwrap());
    if len < 2 || len > span - 4 {
        return Err("invalid Anvil chunk length".into());
    }
    let mut bytes = vec![0; len as usize - 1];
    file.read_exact(&mut bytes).map_err(io_err)?;
    let chunk = match header[4] {
        1 => read_nbt(GzDecoder::new(bytes.as_slice())),
        2 => read_nbt(ZlibDecoder::new(bytes.as_slice())),
        3 => read_nbt(bytes.as_slice()),
        _ => return Err("unsupported Anvil compression or external chunk".into()),
    }?;
    if int(&chunk, "DataVersion")? != VERSION
        || int(&chunk, "xPos")? != cx
        || int(&chunk, "zPos")? != cz
    {
        return Err("chunk version or position mismatch".into());
    }
    Ok(chunk)
}

fn verify_block(chunk: &Tag, claim: &Claim) -> Result<String> {
    let mut rows = list(chunk, "block_entities")?.iter().filter(|b| {
        ["x", "y", "z"]
            .iter()
            .zip(claim.pos)
            .all(|(axis, n)| int(b, axis) == Ok(n))
    });
    let block = rows
        .next()
        .ok_or("no block entity at the saved claim position")?;
    if rows.next().is_some() {
        return Err("duplicate block entities at the saved position".into());
    }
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
    block_state::destination(block_state::at(chunk, claim.pos)?, claim.kind)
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
        } else if ty.is_file() && entry.path().extension().is_some_and(|x| x == "dat") {
            files.push(entry.path());
        }
    }
    Ok(())
}

fn audit(world: &Path, mut out: impl Write) -> Result<bool> {
    let world = world.canonicalize().map_err(io_err)?;
    let level = saved(&world, &world.join("level.dat"))?;
    let level = level.get("Data").ok_or("missing world data")?;
    let version = int(level, "DataVersion")?;
    if version != VERSION {
        return Err(format!(
            "world DataVersion {version} is not {VERSION} (Java 1.21.1)"
        ));
    }
    let dir = world
        .join("data/lootr")
        .canonicalize()
        .map_err(|e| format!("missing Java Lootr data: {e}"))?;
    if !dir.starts_with(&world) {
        return Err("Lootr data directory is outside the world".into());
    }
    let mut files = Vec::new();
    discover(&dir, 2, &mut files)?;
    files.sort();
    let mut timers = timers::Timers::default();
    let (mut matched, mut blocked, mut timer_files, mut planned_timers, mut metadata) =
        (0, 0, 0, 0, 0);
    let mut claims = Vec::new();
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
        if stem.starts_with("Lootr-") || stem.starts_with("lootr-") {
            metadata += 1;
            continue;
        }
        let report = saved(&world, &file)
            .and_then(|root| parse_claim(&root, relative))
            .and_then(|claim| {
                let state = verify_block(&chunk(&world, &claim)?, &claim)?;
                Ok((claim, state))
            });
        match report {
            Ok((c, state)) => {
                matched += 1;
                let [claims, empty, stacks] = c.counts;
                write!(
                    out,
                    "MATCH {} {:?} {} seed={} claims={claims} empty={empty} stacks={stacks} state={state}",
                    c.dimension, c.pos, c.table, c.seed
                )
                .map_err(io_err)?;
                for (kind, ticks) in timers.take_for(c.id) {
                    planned_timers += 1;
                    write!(out, " {}={ticks}", kind.name()).map_err(io_err)?;
                }
                writeln!(out).map_err(io_err)?;
            }
            Err(reason) => {
                blocked += 1;
                writeln!(out, "BLOCKED {}: {reason}", relative.display()).map_err(io_err)?;
            }
        }
    }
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
    Ok(matched > 0 && blocked == 0)
}

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    match (args.next(), args.next()) {
        (Some(arg), None) if arg == "--help" => {
            println!("Usage: lootr-save-preflight <stopped Java 1.21.1 world copy>");
            ExitCode::SUCCESS
        }
        (Some(path), None) => match audit(Path::new(&path), io::stdout().lock()) {
            Ok(true) => ExitCode::SUCCESS,
            Ok(false) => 1.into(),
            Err(reason) => {
                eprintln!("Preflight refused: {reason}");
                2.into()
            }
        },
        _ => {
            eprintln!("Expected one world folder. Use --help for usage.");
            2.into()
        }
    }
}

#[cfg(test)]
mod tests;
