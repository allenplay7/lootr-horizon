use crate::api::{Compound, Host, Identifier, Tag};
use std::collections::HashSet;
use std::sync::Arc;

pub const CONFIG_FILE: &str = "lootr-server.conf";
pub const DEFAULT_CONFIG: &str = "# Durations in server ticks. Zero disables the timer.
# A timer starts when the container is first opened.
refresh_ticks = 0
decay_ticks = 0
# Upstream Lootr powers a comparator on a private container by default.
power_comparators = true
# Comma-separated namespaced IDs or namespace names. Empty means no restriction.
disable_conversion = false
# Convert eligible pending containers after their chunk loads.
convert_on_chunk_load = true
dimension_whitelist =
dimension_blacklist =
modid_dimension_whitelist =
modid_dimension_blacklist =
loot_table_blacklist =
loot_modid_blacklist =
loot_table_forced_whitelist =
";

const REFRESH_AT: &str = "lootr_refresh_at";
const DECAY_AT: &str = "lootr_decay_at";
const GENERATION: &str = "lootr_generation";
const COMPARATOR_POWER: &str = "lootr_comparator_power";

#[derive(Clone)]
pub struct Settings {
    refresh_ticks: i64,
    decay_ticks: i64,
    power_comparators: bool,
    conversion_enabled: bool,
    convert_on_chunk_load: bool,
    conversion: Arc<ConversionPolicy>,
}

#[derive(Clone, Default)]
struct ConversionPolicy {
    dimension_whitelist: HashSet<String>,
    dimension_blacklist: HashSet<String>,
    modid_dimension_whitelist: HashSet<String>,
    modid_dimension_blacklist: HashSet<String>,
    loot_table_blacklist: HashSet<String>,
    loot_modid_blacklist: HashSet<String>,
    loot_table_forced_whitelist: HashSet<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            refresh_ticks: 0,
            decay_ticks: 0,
            power_comparators: true,
            conversion_enabled: true,
            convert_on_chunk_load: true,
            conversion: Arc::new(ConversionPolicy::default()),
        }
    }
}

pub enum Visit {
    Ready,
    Changed,
    Decayed,
}

#[derive(Clone, Copy)]
pub enum Timer {
    Refresh,
    Decay,
}

impl Settings {
    pub fn invalid_config() -> Self {
        Self {
            conversion_enabled: false,
            ..Self::default()
        }
    }

    pub fn parse(input: &str) -> Option<Self> {
        let mut settings = Self::default();
        let mut seen = HashSet::new();
        for line in input.lines() {
            let line = line.split('#').next()?.trim();
            if line.is_empty() {
                continue;
            }
            let (key, value) = line.split_once('=')?;
            let key = key.trim();
            if !seen.insert(key) {
                return None;
            }
            let value = value.trim();
            match key {
                "refresh_ticks" => settings.refresh_ticks = i64::from(value.parse::<u32>().ok()?),
                "decay_ticks" => settings.decay_ticks = i64::from(value.parse::<u32>().ok()?),
                "power_comparators" => {
                    settings.power_comparators = match value {
                        "true" => true,
                        "false" => false,
                        _ => return None,
                    };
                }
                "disable_conversion" => {
                    settings.conversion_enabled = match value {
                        "true" => false,
                        "false" => true,
                        _ => return None,
                    };
                }
                "convert_on_chunk_load" => {
                    settings.convert_on_chunk_load = match value {
                        "true" => true,
                        "false" => false,
                        _ => return None,
                    };
                }
                "dimension_whitelist" => {
                    Arc::make_mut(&mut settings.conversion).dimension_whitelist =
                        parse_list(value, false)?;
                }
                "dimension_blacklist" => {
                    Arc::make_mut(&mut settings.conversion).dimension_blacklist =
                        parse_list(value, false)?;
                }
                "modid_dimension_whitelist" => {
                    Arc::make_mut(&mut settings.conversion).modid_dimension_whitelist =
                        parse_list(value, true)?;
                }
                "modid_dimension_blacklist" => {
                    Arc::make_mut(&mut settings.conversion).modid_dimension_blacklist =
                        parse_list(value, true)?;
                }
                "loot_table_blacklist" => {
                    Arc::make_mut(&mut settings.conversion).loot_table_blacklist =
                        parse_list(value, false)?;
                }
                "loot_modid_blacklist" => {
                    Arc::make_mut(&mut settings.conversion).loot_modid_blacklist =
                        parse_list(value, true)?;
                }
                "loot_table_forced_whitelist" => {
                    Arc::make_mut(&mut settings.conversion).loot_table_forced_whitelist =
                        parse_list(value, false)?;
                }
                _ => return None,
            }
        }
        Some(settings)
    }

    pub fn power_comparators(&self) -> bool {
        self.power_comparators
    }

    pub fn sync_comparator_power(&self, data: &mut Compound) -> bool {
        let key = COMPARATOR_POWER.into();
        let power = Tag::Byte(i8::from(self.power_comparators));
        if data.get(&key) == Some(&power) {
            return false;
        }
        data.insert(key, power);
        true
    }

    pub fn allows_conversion(&self, dimension: &str, table: &str) -> bool {
        self.conversion_enabled && self.conversion.allows(dimension, table)
    }

    pub fn convert_on_chunk_load(&self) -> bool {
        self.conversion_enabled && self.convert_on_chunk_load
    }

    pub fn schedule(&self, data: &mut Compound, timer: Timer, now: i64) -> Option<i64> {
        let (field, ticks) = match timer {
            Timer::Refresh => (REFRESH_AT, self.refresh_ticks),
            Timer::Decay => (DECAY_AT, self.decay_ticks),
        };
        (ticks > 0).then(|| set_deadline(data, field, now, ticks))
    }

    pub fn visit(&self, host: &dyn Host, data: &mut Compound, now: i64, start: bool) -> Visit {
        let decay_at = read_tick(data, DECAY_AT);
        if self.decay_ticks > 0 && decay_at.is_some_and(|at| now >= at) {
            return Visit::Decayed;
        }

        let refresh_at = read_tick(data, REFRESH_AT);
        let refreshed = self.refresh_ticks > 0 && refresh_at.is_some_and(|at| now >= at);
        let mut changed = refreshed;
        if refreshed {
            if !try_reset_claims(host, data) {
                // Leave the overdue deadline available for an exact retry
                // after the saved shape or missing item has been restored.
                return Visit::Ready;
            }
            data.remove(&REFRESH_AT.into());
        }
        if start && self.decay_ticks > 0 && decay_at.is_none() {
            set_deadline(data, DECAY_AT, now, self.decay_ticks);
            changed = true;
        }
        if start && self.refresh_ticks > 0 && (refresh_at.is_none() || refreshed) {
            set_deadline(data, REFRESH_AT, now, self.refresh_ticks);
            changed = true;
        }
        if changed {
            Visit::Changed
        } else {
            Visit::Ready
        }
    }
}

impl ConversionPolicy {
    fn allows(&self, dimension: &str, table: &str) -> bool {
        let Some((dimension_ns, _)) = dimension.split_once(':') else {
            return false;
        };
        let Some((table_ns, _)) = table.split_once(':') else {
            return false;
        };
        (self.dimension_whitelist.is_empty() || self.dimension_whitelist.contains(dimension))
            && !self.dimension_blacklist.contains(dimension)
            && (self.modid_dimension_whitelist.is_empty()
                || self.modid_dimension_whitelist.contains(dimension_ns))
            && !self.modid_dimension_blacklist.contains(dimension_ns)
            && (!self.loot_table_blacklist.contains(table)
                || self.loot_table_forced_whitelist.contains(table))
            && !self.loot_modid_blacklist.contains(table_ns)
    }
}

fn parse_list(value: &str, namespaces: bool) -> Option<HashSet<String>> {
    if value.is_empty() {
        return Some(HashSet::new());
    }
    value
        .split(',')
        .map(|part| {
            let part = part.trim();
            if namespaces {
                let valid = !part.is_empty()
                    && part.bytes().all(|byte| {
                        byte.is_ascii_lowercase()
                            || byte.is_ascii_digit()
                            || matches!(byte, b'_' | b'-' | b'.')
                    });
                valid.then(|| part.to_owned())
            } else {
                let id = Identifier::parse(part).ok()?;
                (part.contains(':') && id.to_string() == part).then(|| part.to_owned())
            }
        })
        .collect()
}

pub fn generation(data: &Compound) -> i64 {
    read_tick(data, GENERATION).unwrap_or_default()
}

pub(super) fn try_reset_claims(host: &dyn Host, data: &mut Compound) -> bool {
    if !matches!(data.get(&GENERATION.into()), None | Some(Tag::Long(_)))
        || !crate::storage::claims_are_readable(host, data)
    {
        return false;
    }
    crate::storage::clear_inventories(data);
    data.insert(
        GENERATION.into(),
        Tag::Long(generation(data).wrapping_add(1)),
    );
    true
}

pub fn deadlines(data: &Compound) -> (Option<i64>, Option<i64>) {
    (read_tick(data, REFRESH_AT), read_tick(data, DECAY_AT))
}

fn read_tick(data: &Compound, field: &str) -> Option<i64> {
    match data.get(&field.into()) {
        Some(Tag::Long(tick)) => Some(*tick),
        _ => None,
    }
}

fn set_deadline(data: &mut Compound, field: &str, now: i64, ticks: i64) -> i64 {
    let deadline = now.saturating_add(ticks);
    data.insert(field.into(), Tag::Long(deadline));
    deadline
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overdue_refresh_waits_until_the_original_claim_is_readable() {
        let mut host = crate::api::testing::FakeHost::new();
        let settings = Settings::parse("refresh_ticks=10").unwrap();
        let unreadable = "lootr_player_00000000000000000000000000000002";
        let mut data = Compound::from([
            (REFRESH_AT.into(), Tag::Long(10)),
            (GENERATION.into(), Tag::Long(42)),
            (
                "lootr_player_00000000000000000000000000000001".into(),
                Tag::Compound(Compound::new()),
            ),
            (
                unreadable.into(),
                Tag::Compound(Compound::from([(
                    "0".into(),
                    Tag::Compound(Compound::from([
                        ("id".into(), Tag::String("qa:missing_item".into())),
                        ("count".into(), Tag::Int(1)),
                    ])),
                )])),
            ),
        ]);
        let before = data.clone();
        for start in [false, true] {
            assert!(matches!(
                settings.visit(&host, &mut data, 11, start),
                Visit::Ready
            ));
            assert_eq!(data, before);
        }
        host.registries
            .resolve_items([Identifier::parse("qa:missing_item").unwrap()])
            .unwrap();
        assert!(matches!(
            settings.visit(&host, &mut data, 12, false),
            Visit::Changed
        ));
        assert_eq!(generation(&data), 43);
        assert_eq!(deadlines(&data).0, None);
        assert_eq!(crate::storage::claimed_players(&data), 0);
        assert!(matches!(
            settings.visit(&host, &mut data, 13, false),
            Visit::Ready
        ));
        assert_eq!(generation(&data), 43);
    }

    #[test]
    fn bulk_clear_rejects_unsupported_generation_and_aliases_without_writing() {
        let host = crate::api::testing::FakeHost::new();
        let mut data = Compound::from([
            (GENERATION.into(), Tag::String("future".into())),
            (DECAY_AT.into(), Tag::Long(100)),
            (
                "lootr_player_0000000000000000000000000000000a".into(),
                Tag::Compound(Compound::new()),
            ),
        ]);
        let snapshot = data.clone();
        assert!(!try_reset_claims(&host, &mut data));
        assert_eq!(data, snapshot);
        data.remove(&GENERATION.into());
        let alias = "lootr_player_0000000000000000000000000000000A";
        data.insert(alias.into(), Tag::Compound(Compound::new()));
        let snapshot = data.clone();
        assert!(!try_reset_claims(&host, &mut data));
        assert_eq!(data, snapshot);
        data.remove(&alias.into());
        assert!(try_reset_claims(&host, &mut data));
        assert_eq!(generation(&data), 1);
        assert_eq!(deadlines(&data).1, Some(100));
        assert_eq!(crate::storage::claimed_players(&data), 0);
    }

    #[test]
    fn automatic_conversion_can_be_disabled_without_disabling_manual_conversion() {
        assert!(Settings::default().convert_on_chunk_load());
        assert!(
            Settings::parse("refresh_ticks = 10")
                .unwrap()
                .convert_on_chunk_load()
        );
        let manual = Settings::parse("convert_on_chunk_load = false").unwrap();
        assert!(!manual.convert_on_chunk_load());
        assert!(manual.allows_conversion("minecraft:overworld", "minecraft:chests/simple_dungeon"));
        assert!(
            !Settings::parse("disable_conversion = true")
                .unwrap()
                .convert_on_chunk_load()
        );
        assert!(!Settings::invalid_config().convert_on_chunk_load());
        assert!(Settings::parse("convert_on_chunk_load = yes").is_none());
        assert!(
            Settings::parse("convert_on_chunk_load = true\nconvert_on_chunk_load = false")
                .is_none()
        );
    }

    #[test]
    fn comparator_refresh_only_marks_added_or_changed_power() {
        let on = Settings::default();
        let off = Settings::parse("power_comparators = false").unwrap();
        let mut data = Compound::new();
        crate::storage::set_inventory(&crate::api::testing::FakeHost::new(), &mut data, 1, &[])
            .unwrap();
        let original = data.clone();
        assert!(on.sync_comparator_power(&mut data));
        assert!(!on.sync_comparator_power(&mut data));
        assert!(off.sync_comparator_power(&mut data));
        assert!(!off.sync_comparator_power(&mut data));
        assert!(on.sync_comparator_power(&mut data));
        data.remove(&COMPARATOR_POWER.into());
        assert_eq!(data, original);
    }

    #[test]
    fn operator_schedules_replace_only_the_selected_deadline() {
        let settings = Settings::parse("refresh_ticks = 10\ndecay_ticks = 20").unwrap();
        let mut data = Compound::new();
        for uuid in [1, 2] {
            crate::storage::set_inventory(
                &crate::api::testing::FakeHost::new(),
                &mut data,
                uuid,
                &[],
            )
            .unwrap();
        }
        assert_eq!(settings.schedule(&mut data, Timer::Refresh, 100), Some(110));
        assert_eq!(settings.schedule(&mut data, Timer::Decay, 100), Some(120));
        assert_eq!(settings.schedule(&mut data, Timer::Refresh, 105), Some(115));
        assert_eq!(deadlines(&data), (Some(115), Some(120)));
        assert_eq!(
            Settings::default().schedule(&mut data, Timer::Decay, 106),
            None
        );
        assert!(matches!(
            settings.visit(&crate::api::testing::FakeHost::new(), &mut data, 114, true),
            Visit::Ready
        ));
        assert_eq!(crate::storage::claimed_players(&data), 2);
        assert_eq!(generation(&data), 0);
        assert!(matches!(
            settings.visit(&crate::api::testing::FakeHost::new(), &mut data, 115, false),
            Visit::Changed
        ));
        assert_eq!(deadlines(&data), (None, Some(120)));
        assert_eq!(crate::storage::claimed_players(&data), 0);
        assert_eq!(generation(&data), 1);
        assert!(matches!(
            settings.visit(&crate::api::testing::FakeHost::new(), &mut data, 120, false),
            Visit::Decayed
        ));
    }

    #[test]
    fn refresh_clears_claims_and_decay_takes_precedence() {
        let settings = Settings::parse("refresh_ticks = 10\ndecay_ticks = 20").unwrap();
        let mut data = Compound::new();
        data.insert(
            "lootr_player_00000000000000000000000000000001".into(),
            Tag::Compound(Compound::new()),
        );
        assert!(matches!(
            settings.visit(&crate::api::testing::FakeHost::new(), &mut data, 100, true),
            Visit::Changed
        ));
        assert!(matches!(
            settings.visit(&crate::api::testing::FakeHost::new(), &mut data, 109, false),
            Visit::Ready
        ));
        assert!(crate::storage::has_inventory(&data, 1));
        assert!(matches!(
            settings.visit(&crate::api::testing::FakeHost::new(), &mut data, 110, true),
            Visit::Changed
        ));
        assert_eq!(generation(&data), 1);
        assert!(!crate::storage::has_inventory(&data, 1));
        assert!(matches!(
            settings.visit(&crate::api::testing::FakeHost::new(), &mut data, 120, true),
            Visit::Decayed
        ));
        assert_eq!(generation(&data), 1);
    }

    #[test]
    fn config_defaults_to_disabled_and_refuses_invalid_durations() {
        let mut data = Compound::new();
        let settings = Settings::parse(DEFAULT_CONFIG).unwrap();
        assert!(matches!(
            settings.visit(&crate::api::testing::FakeHost::new(), &mut data, 1, true),
            Visit::Ready
        ));
        assert!(Settings::parse("decay_ticks = -1").is_none());
        assert!(Settings::parse("decay_ticks=2\ndecay_ticks=3").is_none());
        assert!(settings.power_comparators());
        assert!(
            !Settings::parse("power_comparators = false")
                .unwrap()
                .power_comparators()
        );
        assert!(Settings::parse("power_comparators = yes").is_none());
    }

    #[test]
    fn conversion_filters_keep_excluded_containers_vanilla() {
        let defaults = Settings::parse(DEFAULT_CONFIG).unwrap();
        assert!(defaults.allows_conversion("minecraft:overworld", "example:chests/ruins"));

        let settings = Settings::parse(
            "dimension_whitelist = minecraft:overworld, example:moon\n\
             dimension_blacklist = example:moon\n\
             modid_dimension_whitelist = minecraft, example\n\
             modid_dimension_blacklist = forbidden\n\
             loot_table_blacklist = example:chests/ruins, minecraft:chests/simple_dungeon\n\
             loot_table_forced_whitelist = example:chests/ruins\n\
             loot_modid_blacklist = blocked",
        )
        .unwrap();
        assert!(settings.allows_conversion("minecraft:overworld", "example:chests/ruins"));
        assert!(
            !settings.allows_conversion("minecraft:overworld", "minecraft:chests/simple_dungeon")
        );
        assert!(!settings.allows_conversion("example:moon", "example:chests/ruins"));
        assert!(!settings.allows_conversion("forbidden:realm", "example:chests/ruins"));
        assert!(!settings.allows_conversion("minecraft:the_nether", "example:chests/ruins"));
        assert!(!settings.allows_conversion("minecraft:overworld", "blocked:chests/ruins"));
        assert!(!settings.allows_conversion("overworld", "example:chests/ruins"));
    }

    #[test]
    fn conversion_filter_config_rejects_invalid_ids_and_duplicate_keys() {
        assert!(Settings::parse("dimension_whitelist = minecraft:overworld,").is_none());
        assert!(Settings::parse("dimension_whitelist = Minecraft:overworld").is_none());
        assert!(Settings::parse("loot_table_blacklist = chests/simple_dungeon").is_none());
        assert!(Settings::parse("loot_modid_blacklist = minecraft:chests").is_none());
        assert!(
            Settings::parse(
                "dimension_whitelist = minecraft:overworld\n\
                             dimension_whitelist = minecraft:the_nether"
            )
            .is_none()
        );
        assert!(
            !Settings::invalid_config()
                .allows_conversion("minecraft:overworld", "minecraft:chests/simple_dungeon")
        );
        assert!(
            !Settings::parse("disable_conversion = true")
                .unwrap()
                .allows_conversion("minecraft:overworld", "minecraft:chests/simple_dungeon")
        );
    }
}
