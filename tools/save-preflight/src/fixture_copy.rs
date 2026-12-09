//! Materialize a new disposable fixture without patching either input tree.
use super::{
    Result, io_err, java_lootr_directory, open, output_inside_world, overlay, overlay_manifest,
};
use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

pub(super) fn create(base: &Path, overlay: &Path, output: &Path) -> Result<usize> {
    let (base, overlay, manifest) = overlay_manifest::checked(base, overlay)?;
    if manifest.base_generator.is_none() {
        return Err("rebuild the overlay with a bound generator before materializing".into());
    }
    let output = output_path(output, &base, &overlay)?;
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    // Exclusive creation. Only remove this tree after successful creation by
    // this invocation. Never merge with or patch a pre-existing world.
    builder.create(&output).map_err(io_err)?;
    let result = (|| {
        copy_base(&base, &output, &manifest)?;
        if java_lootr_directory(&output)?.is_some() {
            return Err("disposable copy still contains Java Lootr sidecars".into());
        }
        manifest.verify_generator(&output)?;
        manifest.verify_maps(&output)?;
        // Inspect the files we actually copied before publishing level.dat.
        // Unlisted regions are not bound by the overlay's fingerprints.
        overlay::verify_unreplaced_regions(&output, |_| false)?;
        for (relative, (_, expected)) in &manifest.regions {
            let path = output.join(relative);
            copy_file(&overlay, &overlay.join(relative), &path)?;
            if overlay_manifest::fingerprint(open(&output, &path)?)? != *expected {
                return Err("copied replacement did not match the checked overlay".into());
            }
            overlay::verify_retained_slots(&base, &output, relative)?;
        }
        // Do not expose an openable world until all region copying and
        // validation finished. An interrupted copy has no level.dat fallback.
        let level_staged = output.join(".lootr-level.dat.tmp");
        copy_file(&base, &base.join("level.dat"), &level_staged)?;
        if overlay_manifest::fingerprint(open(&output, &level_staged)?)? != manifest.base_level {
            return Err("copied level.dat did not match the checked base".into());
        }
        // Detect a touched region or level.dat changing while the clone was
        // built. Other regions still depend on the caller stopping the world.
        if overlay_manifest::checked(&base, &overlay)?.2 != manifest {
            return Err("overlay manifest changed while building the fixture".into());
        }
        fs::rename(&level_staged, output.join("level.dat")).map_err(io_err)?;
        Ok(manifest.regions.len())
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&output);
    }
    result
}

fn output_path(path: &Path, base: &Path, overlay: &Path) -> Result<PathBuf> {
    let name = path.file_name().ok_or("choose a new fixture directory")?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
        .canonicalize()
        .map_err(io_err)?;
    if parent.starts_with(base) || parent.starts_with(overlay) || output_inside_world(&parent) {
        return Err("the fixture must be outside the overlay and all world directories".into());
    }
    Ok(parent.join(name))
}

fn copy_base(base: &Path, output: &Path, manifest: &overlay_manifest::Manifest) -> Result<()> {
    let mut dirs = vec![PathBuf::new()];
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(base.join(&dir)).map_err(io_err)? {
            let entry = entry.map_err(io_err)?;
            let relative = dir.join(entry.file_name());
            // These are deliberately omitted only from the disposable copy.
            // These root metadata names are reserved even on a case-sensitive
            // filesystem: the fixture might later be opened on Windows.
            let root_metadata = dir.as_os_str().is_empty()
                && entry.file_name().to_str().is_some_and(|name| {
                    ["level.dat", "level.dat_old", "session.lock"]
                        .iter()
                        .any(|reserved| name.eq_ignore_ascii_case(reserved))
                });
            if root_metadata
                || relative == Path::new("data/lootr")
                || manifest.regions.contains_key(&relative)
            {
                continue;
            }
            let source = entry.path();
            let target = output.join(&relative);
            let kind = entry.file_type().map_err(io_err)?;
            if source.canonicalize().map_err(io_err)? != source {
                return Err("fixture base contains a linked or aliased path".into());
            }
            if kind.is_dir() {
                fs::create_dir(&target).map_err(io_err)?;
                dirs.push(relative);
            } else if kind.is_file() {
                copy_file(base, &source, &target)?;
            } else {
                return Err("fixture base must contain only ordinary files and directories".into());
            }
        }
    }
    Ok(())
}

fn copy_file(root: &Path, from: &Path, to: &Path) -> Result<()> {
    let mut source = open(root, from)?;
    let mut target = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(to)
        .map_err(io_err)?;
    io::copy(&mut source, &mut target).map_err(io_err)?;
    target.sync_all().map_err(io_err)
}
