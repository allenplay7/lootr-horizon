//! Verify world-local references before exporting supported private filled maps.
use super::{Result, VERSION, int, io_err, overlay_manifest::base_file, read_nbt};
use flate2::read::MultiGzDecoder;
use horizon_core::nbt::{Compound, Tag};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::io::Read;
use std::path::{Path, PathBuf};

const MAX_MAPS: usize = 64;
const MAX_COMPRESSED_BYTES: usize = 64 * 1024;
const MAX_MAP_ID: i32 = i32::MAX - 2;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Binding {
    pub ids: BTreeSet<i32>,
    pub hash: String,
}

fn valid_id(id: i32) -> bool {
    (0..=MAX_MAP_ID).contains(&id)
}

pub(super) const ITEM: &str = "minecraft:filled_map";

fn map_id(stack: &Tag) -> Result<i32> {
    let map_id = stack
        .get("components")
        .and_then(|patch| patch.get("minecraft:map_id"));
    match map_id {
        Some(Tag::Int(id)) if valid_id(*id) => Ok(*id),
        _ => Err("filled map needs a supported world-local map ID".into()),
    }
}

pub(super) fn portable_patch(patch: Compound) -> Result<Compound> {
    if patch.len() != 1
        || !matches!(patch.get(&"minecraft:map_id".into()), Some(Tag::Int(id)) if valid_id(*id))
    {
        return Err("unsupported filled-map components or map reference".into());
    }
    Ok(patch)
}

pub(super) fn referenced_ids(records: &[Tag]) -> Result<BTreeSet<i32>> {
    let mut ids = BTreeSet::new();
    for record in records {
        let Some(Tag::Compound(data)) = record.get("block_entity") else {
            return Err("missing staged block entity".into());
        };
        for (key, value) in data {
            if !key.to_string_lossy().starts_with("lootr_player_") {
                continue;
            }
            let Tag::Compound(slots) = value else {
                return Err("invalid staged private slots".into());
            };
            for item in slots.values() {
                if matches!(item.get("id"), Some(Tag::String(id)) if id == &ITEM.into()) {
                    ids.insert(map_id(item)?);
                    if ids.len() > MAX_MAPS {
                        return Err("too many map dependencies to verify".into());
                    }
                }
            }
        }
    }
    Ok(ids)
}

pub(super) fn parse_ids(raw: &str) -> Result<BTreeSet<i32>> {
    let mut ids = BTreeSet::new();
    for part in raw.split(',') {
        let id: i32 = part.parse().map_err(|_| "invalid map dependency ID")?;
        if !valid_id(id)
            || id.to_string() != part
            || ids.last().is_some_and(|last| *last >= id)
            || ids.len() >= MAX_MAPS
        {
            return Err("noncanonical or too many map dependencies".into());
        }
        ids.insert(id);
    }
    Ok(ids)
}

struct Snapshot {
    counter: i32,
    data: Vec<Tag>,
    hash: String,
}

fn read(root: &Path, relative: PathBuf, java: bool, hash: &mut Sha256) -> Result<Tag> {
    let mut bytes = Vec::new();
    base_file(root, &relative)
        .map_err(|_| "missing or unreadable map dependency")?
        .take(MAX_COMPRESSED_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(io_err)?;
    if bytes.len() > MAX_COMPRESSED_BYTES {
        return Err("compressed map dependency exceeds its size limit".into());
    }
    let mut nbt = Vec::new();
    MultiGzDecoder::new(bytes.as_slice())
        .take(MAX_COMPRESSED_BYTES as u64 + 1)
        .read_to_end(&mut nbt)
        .map_err(io_err)?;
    if nbt.len() > MAX_COMPRESSED_BYTES {
        return Err("decoded map dependency exceeds its size limit".into());
    }
    let root = read_nbt(nbt.as_slice())?;
    let version = int(&root, "DataVersion")?;
    if version != VERSION && (java || version != horizon_core::version::DATA_VERSION) {
        return Err("unsupported saved map data version".into());
    }
    hash.update((bytes.len() as u64).to_be_bytes());
    hash.update(&bytes);
    root.get("data")
        .cloned()
        .ok_or("missing saved map data".into())
}

fn verify_map_payload(tag: &Tag) -> Result<()> {
    let Tag::Compound(data) = tag else {
        return Err("invalid saved map payload".into());
    };
    if !data.keys().all(|key| {
        matches!(
            key.to_string().as_deref(),
            Ok("dimension"
                | "xCenter"
                | "zCenter"
                | "colors"
                | "scale"
                | "locked"
                | "trackingPosition"
                | "unlimitedTracking"
                | "banners"
                | "frames")
        )
    }) {
        return Err("saved map uses unsupported fields".into());
    }
    if !matches!(tag.get("dimension"), Some(Tag::String(id))
        if matches!(id.to_string().as_deref(), Ok("minecraft:overworld" | "minecraft:the_nether" | "minecraft:the_end")))
        || !matches!(tag.get("colors"), Some(Tag::ByteArray(colors)) if colors.len() == 128 * 128)
        || !["xCenter", "zCenter"].into_iter().all(|axis| {
            int(tag, axis).is_ok_and(|center| (-30_000_000..=30_000_000).contains(&center))
        })
        || !matches!(tag.get("scale"), None | Some(Tag::Byte(0..=4)))
        || !["locked", "trackingPosition", "unlimitedTracking"]
            .into_iter()
            .all(|key| matches!(tag.get(key), None | Some(Tag::Byte(0 | 1))))
        || !["banners", "frames"]
            .into_iter()
            .all(|key| match tag.get(key) {
                None => true,
                Some(Tag::List(entries)) => entries.is_empty(),
                _ => false,
            })
    {
        return Err("unsupported map pixels, coordinates or markers".into());
    }
    Ok(())
}

fn snapshot(base: &Path, ids: &BTreeSet<i32>, java: bool) -> Result<Snapshot> {
    let max = *ids.last().ok_or("missing map dependency IDs")?;
    let mut hash = Sha256::new();
    hash.update(b"lootr-world-map-dependencies-v1\0");
    let counter_path = if java {
        "data/idcounts.dat"
    } else {
        "data/minecraft/maps/last_id.dat"
    };
    let counter = read(base, counter_path.into(), java, &mut hash)?;
    let count = int(&counter, "map")?;
    if !matches!(&counter, Tag::Compound(fields) if fields.len() == 1)
        || count < max
        || !valid_id(count)
    {
        return Err("map allocation counter does not cover the referenced maps safely".into());
    }
    let mut data = Vec::new();
    for id in ids {
        hash.update(id.to_be_bytes());
        let relative = if java {
            format!("data/map_{id}.dat")
        } else {
            format!("data/minecraft/maps/{id}.dat")
        };
        let tag = read(base, relative.into(), java, &mut hash)?;
        verify_map_payload(&tag)?;
        data.push(tag);
    }
    Ok(Snapshot {
        data,
        counter: count,
        hash: format!("{:x}", hash.finalize()),
    })
}

pub(super) fn verify_upgrade(
    source: &Path,
    base: &Path,
    ids: BTreeSet<i32>,
) -> Result<Option<Binding>> {
    if ids.is_empty() {
        return Ok(None);
    }
    let java = snapshot(source, &ids, true)?;
    let horizon = snapshot(base, &ids, false)?;
    if java.counter != horizon.counter || java.data != horizon.data {
        return Err("offline upgrade changed a referenced map or its allocation counter".into());
    }
    Ok(Some(Binding {
        ids,
        hash: horizon.hash,
    }))
}

impl Binding {
    pub(super) fn verify(&self, base: &Path) -> Result<()> {
        if snapshot(base, &self.ids, false)?.hash != self.hash {
            return Err(
                "referenced maps or their allocation counter changed after overlay verification"
                    .into(),
            );
        }
        Ok(())
    }
}
