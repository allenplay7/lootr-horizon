//! Read-only byte checks for a stopped overlay base and its replacement files.
use super::{
    Result, io_err, java_lootr_directory, map_refs, open, overlay::GENERATOR_PATH, region,
};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

const NAME: &str = "OVERLAY.txt";
const HEADER: &str = "Lootr region overlay v4; not a world.";
const MAP_HEADER: &str = "Lootr region overlay v3; not a world.";
const LEGACY_HEADER: &str = "Lootr region overlay v2; not a world.";
const MAX_BYTES: usize = 1024 * 1024;
const MAX_REGIONS: usize = 2048;

pub(super) fn fingerprint(mut input: impl Read) -> Result<String> {
    let mut hash = Sha256::new();
    let mut bytes = [0; 32 * 1024];
    loop {
        match input.read(&mut bytes).map_err(io_err)? {
            0 => return Ok(format!("{:x}", hash.finalize())),
            len => hash.update(&bytes[..len]),
        }
    }
}

/// Hash the relative paths and bytes the materializer will omit from the
/// new fixture. The original Java world and its offline upgrade must agree.
pub(super) fn claim_tree(base: &Path) -> Result<String> {
    let mut hash = Sha256::new();
    hash.update(b"lootr-java-sidecars-v1\0");
    let mut files = BTreeMap::new();
    if let Some(dir) = java_lootr_directory(base)? {
        hash_claim_files(base, &dir, "", 2, &mut files)?;
    }
    for (path, digest) in files {
        hash.update((path.len() as u64).to_be_bytes());
        hash.update(path.as_bytes());
        hash.update(digest.as_bytes());
    }
    Ok(format!("{:x}", hash.finalize()))
}

fn plain_directory(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() && path.canonicalize().map_err(io_err)? == path => Ok(true),
        Ok(_) => Err("Java Lootr data directory is linked or not a directory".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(io_err(e)),
    }
}

fn hash_claim_files(
    base: &Path,
    directory: &Path,
    parent: &str,
    depth: usize,
    files: &mut BTreeMap<String, String>,
) -> Result<()> {
    for entry in fs::read_dir(directory).map_err(io_err)? {
        let entry = entry.map_err(io_err)?;
        let name = entry.file_name();
        let name = name
            .to_str()
            .filter(|name| !name.contains(['/', '\\', ':']))
            .ok_or("invalid Java Lootr sidecar path")?;
        let relative = format!("{parent}{name}");
        let path = entry.path();
        let kind = entry.file_type().map_err(io_err)?;
        if kind.is_dir() && depth > 0 && plain_directory(&path)? {
            hash_claim_files(base, &path, &format!("{relative}/"), depth - 1, files)?;
        } else if kind.is_file() {
            let file = base_file(base, path.strip_prefix(base).map_err(|e| e.to_string())?)?;
            files.insert(relative, fingerprint(file)?);
        } else {
            return Err("Java Lootr sidecars contain a link or unsupported nesting".into());
        }
    }
    Ok(())
}

#[derive(PartialEq, Eq)]
pub(super) struct Manifest {
    pub base_level: String,
    pub base_lootr: String,
    pub base_generator: Option<String>,
    pub maps: Option<map_refs::Binding>,
    // Path -> SHA-256 of the exact region copied, and of its replacement.
    pub regions: BTreeMap<PathBuf, (String, String)>,
}

impl Manifest {
    pub(super) fn verify_generator(&self, base: &Path) -> Result<()> {
        if let Some(expected) = &self.base_generator
            && fingerprint(base_file(base, Path::new(GENERATOR_PATH))?)? != *expected
        {
            return Err("stopped base generator settings differ from the overlay input".into());
        }
        Ok(())
    }

    pub(super) fn verify_maps(&self, base: &Path) -> Result<()> {
        if let Some(maps) = &self.maps {
            maps.verify(base)?;
        }
        Ok(())
    }

    pub(super) fn verify_base(&self, base: &Path) -> Result<()> {
        if fingerprint(base_file(base, Path::new("level.dat"))?)? != self.base_level {
            return Err("stopped base level.dat differs from the overlay input".into());
        }
        if claim_tree(base)? != self.base_lootr {
            return Err("stopped base Java Lootr sidecars differ from the overlay input".into());
        }
        self.verify_generator(base)?;
        self.verify_maps(base)?;
        for (relative, (base_hash, _)) in &self.regions {
            if fingerprint(base_file(base, relative)?)? != *base_hash {
                return Err(format!(
                    "stopped base region differs: {}",
                    relative.display()
                ));
            }
        }
        Ok(())
    }

    pub(super) fn publish(&self, base: &Path, overlay: &Path) -> Result<()> {
        // Tie publication to the exact stopped bytes used by the writer.
        self.verify_base(base)?;
        let generator = self
            .base_generator
            .as_deref()
            .ok_or("missing destination generator fingerprint")?;
        let mut manifest = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(overlay.join(NAME))
            .map_err(io_err)?;
        writeln!(
            manifest,
            "{HEADER}\nlevel.dat {}\ndata/lootr {}\ngenerator {generator}",
            self.base_level, self.base_lootr
        )
        .map_err(io_err)?;
        if let Some(maps) = &self.maps {
            let ids = maps
                .ids
                .iter()
                .map(i32::to_string)
                .collect::<Vec<_>>()
                .join(",");
            writeln!(manifest, "maps {} {ids}", maps.hash).map_err(io_err)?;
        } else {
            writeln!(manifest, "maps -").map_err(io_err)?;
        }
        for (path, (base, patched)) in &self.regions {
            let path = path.to_str().ok_or("invalid overlay region path")?;
            let path = path.replace('\\', "/");
            writeln!(manifest, "{base} {patched} {path}").map_err(io_err)?;
        }
        writeln!(manifest, "end {}", self.regions.len()).map_err(io_err)?;
        manifest.sync_all().map_err(io_err)
    }

    fn read(overlay: &Path) -> Result<Self> {
        let mut text = String::new();
        open(overlay, &overlay.join(NAME))?
            .take(MAX_BYTES as u64 + 1)
            .read_to_string(&mut text)
            .map_err(io_err)?;
        if text.len() > MAX_BYTES {
            return Err("overlay manifest exceeds its size limit".into());
        }
        parse(&text)
    }
}

fn digest(s: &str) -> Result<String> {
    if s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        Ok(s.to_owned())
    } else {
        Err("invalid SHA-256 in overlay manifest".into())
    }
}

fn parse(text: &str) -> Result<Manifest> {
    let mut lines = text.lines();
    let version = match lines.next() {
        Some(HEADER) => 4,
        Some(MAP_HEADER) => 3,
        Some(LEGACY_HEADER) => 2,
        _ => return Err("missing or unsupported overlay manifest version".into()),
    };
    let base_level = digest(
        lines
            .next()
            .and_then(|line| line.strip_prefix("level.dat "))
            .ok_or("missing destination level.dat fingerprint")?,
    )?;
    let base_lootr = digest(
        lines
            .next()
            .and_then(|line| line.strip_prefix("data/lootr "))
            .ok_or("missing destination Java Lootr sidecar fingerprint")?,
    )?;
    let base_generator = if version >= 4 {
        Some(digest(
            lines
                .next()
                .and_then(|line| line.strip_prefix("generator "))
                .ok_or("missing destination generator fingerprint")?,
        )?)
    } else {
        None
    };
    let maps = if version == 2 {
        None
    } else {
        match lines.next() {
            Some("maps -") => None,
            Some(line) => {
                let raw = line
                    .strip_prefix("maps ")
                    .ok_or("missing map dependencies")?;
                let (hash, ids) = raw.split_once(' ').ok_or("invalid map dependencies")?;
                Some(map_refs::Binding {
                    ids: map_refs::parse_ids(ids)?,
                    hash: digest(hash)?,
                })
            }
            None => return Err("missing map dependencies".into()),
        }
    };
    let mut regions = BTreeMap::new();
    while let Some(line) = lines.next() {
        if let Some(count) = line.strip_prefix("end ") {
            if !regions.is_empty() && count == regions.len().to_string() && lines.next().is_none() {
                return Ok(Manifest {
                    base_level,
                    base_lootr,
                    base_generator,
                    maps,
                    regions,
                });
            }
            return Err("inconsistent overlay manifest footer".into());
        }
        let fields: Vec<_> = line.split(' ').collect();
        let [base, patched, path] = fields.as_slice() else {
            return Err("invalid overlay manifest entry".into());
        };
        let parts: Vec<_> = path.split('/').collect();
        let [
            "dimensions",
            "minecraft",
            "overworld" | "the_nether" | "the_end",
            "region",
            _,
        ] = parts.as_slice()
        else {
            return Err("invalid overlay region path".into());
        };
        let file = Path::new(parts[4]);
        if file.file_name() != Some(file.as_os_str()) || parts[4].contains(['\\', ':']) {
            return Err("invalid overlay region filename".into());
        }
        region::region_pos(file)?;
        let relative = parts.into_iter().collect::<PathBuf>();
        if regions.len() >= MAX_REGIONS
            || regions
                .insert(relative, (digest(base)?, digest(patched)?))
                .is_some()
        {
            return Err("too many or duplicate overlay region paths".into());
        }
    }
    Err("incomplete overlay manifest".into())
}

pub(super) fn verify(base: &Path, overlay: &Path) -> Result<usize> {
    Ok(checked(base, overlay)?.2.regions.len())
}

pub(super) fn checked(base: &Path, overlay: &Path) -> Result<(PathBuf, PathBuf, Manifest)> {
    let base = base.canonicalize().map_err(io_err)?;
    let overlay = overlay.canonicalize().map_err(io_err)?;
    if !base.is_dir()
        || !overlay.is_dir()
        || base.starts_with(&overlay)
        || overlay.starts_with(&base)
    {
        return Err("use separate stopped-base and overlay directories".into());
    }
    let manifest = Manifest::read(&overlay)?;
    let files: BTreeSet<_> = manifest
        .regions
        .keys()
        .cloned()
        .chain([PathBuf::from(NAME)])
        .collect();
    let dirs = files
        .iter()
        .flat_map(|path| path.ancestors().skip(1))
        .filter(|path| !path.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .collect();
    let mut present = BTreeSet::new();
    check_layout(&overlay, Path::new(""), &files, &dirs, &mut present)?;
    if present != files {
        return Err("overlay is missing manifest-listed files".into());
    }
    manifest.verify_base(&base)?;
    for (relative, (_, overlay_hash)) in &manifest.regions {
        if fingerprint(open(&overlay, &overlay.join(relative))?)? != *overlay_hash {
            return Err(format!(
                "replacement region differs: {}",
                relative.display()
            ));
        }
    }
    Ok((base, overlay, manifest))
}

pub(super) fn base_file(base: &Path, relative: &Path) -> Result<fs::File> {
    let path = base.join(relative);
    if path.canonicalize().map_err(io_err)? != path {
        return Err("stopped base contains an aliased overlay target".into());
    }
    open(base, &path)
}

fn check_layout(
    root: &Path,
    dir: &Path,
    files: &BTreeSet<PathBuf>,
    dirs: &BTreeSet<PathBuf>,
    present: &mut BTreeSet<PathBuf>,
) -> Result<()> {
    for entry in fs::read_dir(root.join(dir)).map_err(io_err)? {
        let entry = entry.map_err(io_err)?;
        let relative = dir.join(entry.file_name());
        let kind = entry.file_type().map_err(io_err)?;
        if kind.is_dir() && dirs.contains(&relative) {
            check_layout(root, &relative, files, dirs, present)?;
        } else if kind.is_file() && files.contains(&relative) {
            present.insert(relative);
        } else {
            return Err("overlay contains an unlisted path or a link".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v3_binds_canonical_map_ids_and_v2_remains_map_free() {
        let hash = "a".repeat(64);
        let header = |version: &str| format!("{version}\nlevel.dat {hash}\ndata/lootr {hash}\n");
        let region =
            format!("{hash} {hash} dimensions/minecraft/overworld/region/r.0.0.mca\nend 1\n");
        let legacy = format!("{}{region}", header(LEGACY_HEADER));
        assert!(parse(&legacy).unwrap().maps.is_none());
        assert!(parse(&format!("{}{region}", header(MAP_HEADER))).is_err());

        let newer = |value: &str| format!("{}maps {value}\n{region}", header(MAP_HEADER));
        assert!(parse(&newer("-")).unwrap().base_generator.is_none());
        let bound = parse(&newer(&format!("{hash} 0,17")))
            .unwrap()
            .maps
            .unwrap();
        assert_eq!(bound.ids, BTreeSet::from([0, 17]));
        assert_eq!(bound.hash, hash);
        for value in [
            format!("{hash} 00,17"),
            format!("{hash} 17,0"),
            format!("{hash} 17,17"),
            format!("{hash} -1"),
            format!("{hash} 1,"),
            format!("{hash} 2147483647"),
            format!(
                "{hash} {}",
                (0..65).map(|i| i.to_string()).collect::<Vec<_>>().join(",")
            ),
            "invalid 17".to_owned(),
        ] {
            assert!(parse(&newer(&value)).is_err(), "{value}");
        }
    }

    #[test]
    fn strict_manifest_accepts_canonical_regions_and_rejects_ambiguous_paths() {
        let hash = "0".repeat(64);
        let entry = |path| format!("{hash} {hash} {path}\n");
        let head =
            format!("{HEADER}\nlevel.dat {hash}\ndata/lootr {hash}\ngenerator {hash}\nmaps -\n");
        let valid = entry("dimensions/minecraft/the_end/region/r.-12.3.mca");
        let complete = format!("{head}{valid}end 1\n");
        assert_eq!(parse(&complete).unwrap().base_generator, Some(hash.clone()));
        assert!(parse(&complete.replace(&format!("generator {hash}\n"), "")).is_err());
        assert_eq!(
            parse(&format!("{head}{valid}end 1\n"))
                .unwrap()
                .regions
                .len(),
            1
        );
        assert!(parse(&format!("{head}{valid}{valid}end 2\n")).is_err());
        assert!(parse(&format!("{head}{valid}end 1\nextra\n")).is_err());
        assert!(
            parse(&format!(
                "Lootr region overlay v1; not a world.\nlevel.dat {hash}\n{valid}end 1\n"
            ))
            .is_err()
        );
        assert!(parse(&format!("{HEADER}\nlevel.dat {hash}\n{valid}end 1\n")).is_err());
        for path in [
            "dimensions/minecraft/overworld/region/../r.1.0.mca",
            "dimensions/minecraft/overworld/region/r.01.0.mca",
            "dimensions/minecraft/overworld/region/sub\\r.1.0.mca",
            "dimensions/minecraft/custom/region/r.1.0.mca",
            "/dimensions/minecraft/overworld/region/r.1.0.mca",
            "C:/dimensions/minecraft/overworld/region/r.1.0.mca",
        ] {
            let line = entry(path);
            assert!(parse(&format!("{head}{line}end 1\n")).is_err(), "{path}");
        }
    }
}
