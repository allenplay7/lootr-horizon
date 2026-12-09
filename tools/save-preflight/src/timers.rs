//! Read the pinned Java Lootr NewTickingData layout. Do not tick or reset claims here.
use std::{collections::BTreeMap, path::Path};

use super::{Result, VERSION, int, list, string, uuid};
use horizon_core::nbt::Tag;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Kind {
    Refresh,
    Decay,
}

impl Kind {
    pub(super) fn identify(relative: &Path) -> Option<Result<(Self, Option<&str>)>> {
        for (name, kind) in [
            ("Lootr-RefreshData.dat", Self::Refresh),
            ("Lootr-DecayData.dat", Self::Decay),
        ] {
            if relative
                .to_str()
                .is_some_and(|path| path.eq_ignore_ascii_case(name))
            {
                return Some(if relative == Path::new(name) {
                    Ok((kind, None))
                } else {
                    Err("noncanonical timer path".into())
                });
            }
        }
        let folder = relative.components().next()?.as_os_str().to_str()?;
        if !folder.eq_ignore_ascii_case("ticking") {
            return None;
        }
        Some((|| {
            let bucket = relative
                .file_stem()
                .and_then(|stem| stem.to_str())
                .filter(|stem| stem.len() == 2 && stem.bytes().all(|b| b.is_ascii_hexdigit()))
                .ok_or("invalid timer bucket filename")?;
            let parent = relative.parent().ok_or("missing timer directory")?;
            let directory = parent
                .file_name()
                .and_then(|name| name.to_str())
                .ok_or("unknown timer directory")?;
            let (kind, canonical) = if directory.eq_ignore_ascii_case("refresh") {
                (Self::Refresh, "ticking/refresh")
            } else if directory.eq_ignore_ascii_case("decay") {
                (Self::Decay, "ticking/decay")
            } else {
                return Err("unknown timer directory".into());
            };
            // Preserve the Java writer's exact layout. On Windows these
            // spellings can name active files, so failing to recognize one
            // must block export instead of silently canceling its deadline.
            if parent != Path::new(canonical)
                || !bucket
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                || relative.extension().is_none_or(|ext| ext != "dat")
            {
                return Err("noncanonical timer path".into());
            }
            Ok((kind, Some(bucket)))
        })())
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Refresh => "refresh_in",
            Self::Decay => "decay_in",
        }
    }
}

fn clock(level: &Tag) -> Result<i64> {
    match level.get("Time") {
        Some(Tag::Long(time)) if *time >= 0 => Ok(*time),
        _ => Err("missing or invalid source Overworld Time".into()),
    }
}

fn require_fields(tag: &Tag, allowed: &[&str], error: &'static str) -> Result<()> {
    let Tag::Compound(fields) = tag else {
        return Err(error.into());
    };
    if fields.keys().any(|key| match key.to_string() {
        Ok(key) => !allowed.contains(&key.as_str()),
        Err(_) => true,
    }) {
        return Err(error.into());
    }
    Ok(())
}

#[derive(Default)]
pub(super) struct Timers(BTreeMap<(Kind, u128), Option<i64>>);

impl Timers {
    pub(super) fn add(
        &mut self,
        root: &Tag,
        kind: Kind,
        bucket: Option<&str>,
        level: &Tag,
    ) -> Result<()> {
        if int(root, "DataVersion")? != VERSION {
            return Err("timer file is not Java 1.21.1".into());
        }
        // Only the pinned Java writer's format has known deadline semantics.
        // Never silently strip an extension or report its private contents.
        require_fields(
            root,
            &["DataVersion", "data"],
            "unsupported Java timer envelope",
        )?;
        let data = root.get("data").ok_or("missing saved timer data")?;
        let fields: &[&str] = if bucket.is_some() {
            &["result", "cachedName"]
        } else {
            &["result"]
        };
        require_fields(data, fields, "unsupported Java timer data")?;
        let rows = list(data, "result")?;
        let Some(bucket) = bucket else {
            return if rows.is_empty() {
                Ok(())
            } else {
                Err("active legacy timer records need separate handling".into())
            };
        };
        if string(data, "cachedName")? != bucket {
            return Err("timer bucket and cachedName do not match".into());
        }
        let now = clock(level)?;
        let mut checked = BTreeMap::new();
        for row in rows {
            require_fields(row, &["id", "value"], "unsupported Java timer row")?;
            let id = uuid(row.get("id"))?;
            if format!("{:02x}", id >> 120) != bucket {
                return Err("timer UUID is in the wrong bucket".into());
            }
            let remaining = match row.get("value") {
                Some(Tag::Long(-1)) => None,
                Some(Tag::Long(at)) if *at >= 0 => {
                    let remaining = (*at - now).max(0);
                    // The pinned Java Lootr API narrows the result to int.
                    // Do not invent behavior for a value that would wrap.
                    if remaining > i64::from(i32::MAX) {
                        return Err("timer remaining ticks exceed the Java range".into());
                    }
                    Some(remaining)
                }
                _ => return Err("invalid timer deadline".into()),
            };
            let key = (kind, id);
            if checked.insert(key, remaining).is_some() || self.0.contains_key(&key) {
                return Err("duplicate timer UUID".into());
            }
        }
        self.0.extend(checked);
        Ok(())
    }

    pub(super) fn take_for(&mut self, id: u128) -> impl Iterator<Item = (Kind, i64)> + '_ {
        [Kind::Refresh, Kind::Decay]
            .into_iter()
            .filter_map(move |kind| {
                self.0
                    .remove(&(kind, id))
                    .flatten()
                    .map(|ticks| (kind, ticks))
            })
    }

    pub(super) fn unmatched_active(&self) -> usize {
        // Java retains -1 tombstones after clearing a timer.
        self.0.values().filter(|timer| timer.is_some()).count()
    }
}
