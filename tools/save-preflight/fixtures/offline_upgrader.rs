use horizon_core::nbt::{Limits, Tag, read_named, write_named};
use horizon_world::datafix::{self, schema::Ty};
use std::io::{Read, Write};

fn fix_item_samples() -> Result<(), Box<dyn std::error::Error>> {
    const SOURCE: i32 = 3955;
    const MAX_BYTES: usize = 64 * 1024;
    let limits = Limits {
        max_bytes: MAX_BYTES,
        max_depth: 16,
        ..Limits::default()
    };
    let mut bytes = Vec::new();
    std::io::stdin()
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_BYTES {
        return Err("item samples exceeded the fixture size limit".into());
    }
    let (mut input, used) = read_named(&bytes, limits)?;
    let Tag::Compound(fields) = &mut input.tag else {
        return Err("expected a compound of generated item samples".into());
    };
    if used != bytes.len() || fields.len() > 64 {
        return Err("expected at most 64 samples and no trailing bytes".into());
    }
    for stack in fields.values_mut() {
        datafix::update(Ty::ItemStack, stack, SOURCE, datafix::CURRENT);
    }
    std::io::stdout().write_all(&write_named(&input, limits)?)?;
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arg = std::env::args_os()
        .nth(1)
        .ok_or("expected a generated test copy")?;
    if arg == "--item-samples" {
        return fix_item_samples();
    }
    let temp = std::env::temp_dir().canonicalize()?;
    let path = std::path::PathBuf::from(arg).canonicalize()?;
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("invalid fixture name")?;
    if !path.is_dir() || path.parent() != Some(&temp) || !name.starts_with("lootr-preflight-") {
        return Err("refusing a path other than a generated temporary Lootr fixture".into());
    }
    let from = datafix::files::upgrade_world(&path)?;
    println!(
        "source={from} destination={} resource_tables={}",
        datafix::CURRENT,
        datafix::tables_available()
    );
    Ok(())
}
