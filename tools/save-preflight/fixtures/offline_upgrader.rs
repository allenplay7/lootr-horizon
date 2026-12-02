fn main() -> Result<(), Box<dyn std::error::Error>> {
    let temp = std::env::temp_dir().canonicalize()?;
    let path = std::path::PathBuf::from(
        std::env::args_os()
            .nth(1)
            .ok_or("expected a generated test copy")?,
    )
    .canonicalize()?;
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("invalid fixture name")?;
    if !path.is_dir() || path.parent() != Some(&temp) || !name.starts_with("lootr-preflight-") {
        return Err("refusing a path other than a generated temporary Lootr fixture".into());
    }
    let from = horizon_world::datafix::files::upgrade_world(&path)?;
    println!(
        "source={from} destination={} resource_tables={}",
        horizon_world::datafix::CURRENT,
        horizon_world::datafix::tables_available()
    );
    Ok(())
}
