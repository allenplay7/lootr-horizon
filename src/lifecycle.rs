use crate::api::{Compound, Host, Identifier, Tag};
use std::collections::HashSet;
use std::sync::Arc;

pub const CONFIG_FILE: &str = "lootr-server.conf";
pub const DEFAULT_CONFIG: &str = "# Durations in server ticks. Zero disables the timer.
# A timer starts when the container is first opened.
refresh_ticks = 0
decay_ticks = 0
# Restrict new automatic deadlines by setting that timer's all switch to false.
refresh_all = true
refresh_dimensions =
refresh_loot_tables =
refresh_modids =
decay_all = true
decay_dimensions =
decay_loot_tables =
decay_modids =
# Upstream Lootr powers a comparator on a private container by default.
power_comparators = true
# Allows an in-game level-2 operator to view another UUID's saved loot.
allow_claim_views = false

# Opt-in nearby hints sent only to each intended viewer.
ambient_unopened_particles = false
ambient_timer_particles = false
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
    allow_claim_views: bool,
    ambient_unopened_particles: bool,
    ambient_timer_particles: bool,
    conversion_enabled: bool,
    convert_on_chunk_load: bool,
    conversion: Arc<ConversionPolicy>,
    refresh_scope: Arc<TimerScope>,
    decay_scope: Arc<TimerScope>,
}

#[derive(Clone)]
struct TimerScope {
    all: bool,
    dimensions: HashSet<String>,
    tables: HashSet<String>,
    namespaces: HashSet<String>,
}

impl Default for TimerScope {
    fn default() -> Self {
        Self {
            all: true,
            dimensions: HashSet::new(),
            tables: HashSet::new(),
            namespaces: HashSet::new(),
        }
    }
}

impl TimerScope {
    fn parse_field(&mut self, key: &str, value: &str) -> Option<()> {
        match key {
            "all" => self.all = value.parse().ok()?,
            "dimensions" => self.dimensions = parse_list(value, false)?,
            "loot_tables" => self.tables = parse_list(value, false)?,
            "modids" => self.namespaces = parse_list(value, true)?,
            _ => return None,
        }
        Some(())
    }

    fn allows(&self, dimension: &str, data: &Compound) -> bool {
        self.all
            || self.dimensions.contains(dimension)
            || crate::storage::table(data, crate::storage::TABLE).is_some_and(|table| {
                self.tables.contains(&table)
                    || table
                        .split_once(':')
                        .is_some_and(|(namespace, _)| self.namespaces.contains(namespace))
            })
    }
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
            allow_claim_views: false,
            ambient_unopened_particles: false,
            ambient_timer_particles: false,
            conversion_enabled: true,
            convert_on_chunk_load: true,
            conversion: Arc::new(ConversionPolicy::default()),
            refresh_scope: Arc::default(),
            decay_scope: Arc::default(),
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
    pub(super) fn allow_claim_views(&self) -> bool {
        self.allow_claim_views
    }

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
                "allow_claim_views" => settings.allow_claim_views = value.parse().ok()?,
                "ambient_unopened_particles" => {
                    settings.ambient_unopened_particles = value.parse().ok()?;
                }
                "ambient_timer_particles" => {
                    settings.ambient_timer_particles = value.parse().ok()?;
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
                key if key.starts_with("refresh_") => {
                    Arc::make_mut(&mut settings.refresh_scope).parse_field(&key[8..], value)?;
                }
                key if key.starts_with("decay_") => {
                    Arc::make_mut(&mut settings.decay_scope).parse_field(&key[6..], value)?;
                }
                _ => return None,
            }
        }
        Some(settings)
    }

    pub(crate) fn ambient_policy(&self) -> crate::ambient::Policy {
        crate::ambient::Policy {
            unopened: self.ambient_unopened_particles,
            timers: self.ambient_timer_particles,
            refresh_enabled: self.refresh_ticks > 0,
            decay_enabled: self.decay_ticks > 0,
        }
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

    pub fn conversion_enabled(&self) -> bool {
        self.conversion_enabled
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

    pub fn visit(
        &self,
        host: &dyn Host,
        data: &mut Compound,
        now: i64,
        opening: Option<&str>,
    ) -> Visit {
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
        // Selection controls only new automatic schedules. Existing deadlines
        // retain their original behavior after changing the selection.
        if self.decay_ticks > 0
            && !data.contains_key(&DECAY_AT.into())
            && opening.is_some_and(|dimension| self.decay_scope.allows(dimension, data))
        {
            set_deadline(data, DECAY_AT, now, self.decay_ticks);
            changed = true;
        }
        if self.refresh_ticks > 0
            && !data.contains_key(&REFRESH_AT.into())
            && opening.is_some_and(|dimension| self.refresh_scope.allows(dimension, data))
        {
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

pub(super) fn read_generation(data: &Compound) -> Result<i64, ()> {
    match data.get(&GENERATION.into()) {
        None => Ok(0),
        Some(Tag::Long(value)) => Ok(*value),
        _ => Err(()),
    }
}

pub(crate) fn generation_is_readable(data: &Compound) -> bool {
    read_generation(data).is_ok()
}

pub(super) fn try_reset_claims(host: &dyn Host, data: &mut Compound) -> bool {
    if !generation_is_readable(data) || !crate::storage::claims_are_readable(host, data) {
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
    use crate::api::testing::FakeHost;

    fn timer_holder(table: &str) -> Compound {
        Compound::from([(crate::storage::TABLE.into(), Tag::String(table.into()))])
    }

    #[test]
    fn automatic_scheduling_never_overwrites_an_unknown_deadline_format() {
        let settings = Settings::parse(
            "refresh_ticks=60
decay_ticks=90",
        )
        .unwrap();
        let host = FakeHost::new();
        let mut data = timer_holder("example:chests/ruins");
        data.insert(REFRESH_AT.into(), Tag::String("future format".into()));
        data.insert(DECAY_AT.into(), Tag::Int(123));
        let before = data.clone();
        assert!(matches!(
            settings.visit(&host, &mut data, 100, Some("minecraft:overworld")),
            Visit::Ready
        ));
        assert_eq!(data, before);
    }

    #[test]
    fn automatic_timers_select_the_union_of_dimensions_tables_and_namespaces() {
        let host = FakeHost::new();
        let settings = Settings::parse(
            "refresh_ticks=60\nrefresh_all=false\nrefresh_dimensions=minecraft:the_end\n\
             refresh_loot_tables=minecraft:chests/simple_dungeon\nrefresh_modids=fixture\n\
             decay_ticks=90\ndecay_all=false\ndecay_dimensions=minecraft:the_nether",
        )
        .unwrap();
        for (dimension, table, expected) in [
            ("minecraft:the_end", "example:ordinary", (Some(160), None)),
            (
                "minecraft:overworld",
                "minecraft:chests/simple_dungeon",
                (Some(160), None),
            ),
            (
                "minecraft:overworld",
                "fixture:chests/extras",
                (Some(160), None),
            ),
            (
                "minecraft:the_nether",
                "example:ordinary",
                (None, Some(190)),
            ),
            (
                "minecraft:the_nether",
                "fixture:chests/extras",
                (Some(160), Some(190)),
            ),
            ("minecraft:overworld", "example:ordinary", (None, None)),
        ] {
            let mut data = timer_holder(table);
            assert!(matches!(
                settings.visit(&host, &mut data, 90, None),
                Visit::Ready
            ));
            assert_eq!(deadlines(&data), (None, None));
            settings.visit(&host, &mut data, 100, Some(dimension));
            assert_eq!(deadlines(&data), expected, "{dimension} {table}");
        }
        assert!(Settings::parse(DEFAULT_CONFIG).is_some());
        for invalid in [
            "refresh_all=maybe",
            "decay_dimensions=overworld",
            "refresh_loot_tables=minecraft:chests/example,",
            "decay_modids=minecraft:chests/example",
            "refresh_dimensions=minecraft:overworld\nrefresh_dimensions=minecraft:the_end",
        ] {
            assert!(Settings::parse(invalid).is_none(), "{invalid}");
        }
    }

    #[test]
    fn scope_changes_keep_saved_deadlines_and_explicit_operator_schedules() {
        let host = FakeHost::new();
        let legacy = Settings::parse("refresh_ticks=10\ndecay_ticks=20").unwrap();
        let narrowed =
            Settings::parse("refresh_ticks=10\nrefresh_all=false\ndecay_ticks=20\ndecay_all=false")
                .unwrap();
        let mut data = timer_holder("minecraft:chests/simple_dungeon");
        crate::storage::set_inventory(&crate::api::testing::FakeHost::new(), &mut data, 7, &[])
            .unwrap();
        legacy.visit(&host, &mut data, 100, Some("minecraft:overworld"));
        // Load the old payload unchanged under the narrowed policy.
        let mut reloaded = data.clone();
        assert_eq!(deadlines(&reloaded), (Some(110), Some(120)));
        let visit = narrowed.visit(&host, &mut reloaded, 110, Some("minecraft:overworld"));
        assert!(matches!(visit, Visit::Changed));
        assert!(!crate::storage::has_inventory(&reloaded, 7));
        assert_eq!(deadlines(&reloaded), (None, Some(120)));
        assert!(matches!(
            narrowed.visit(&host, &mut reloaded, 120, None),
            Visit::Decayed
        ));
        // Explicit schedules are not subject to the automatic selection.
        let mut excluded = timer_holder("example:unselected");
        assert_eq!(
            narrowed.schedule(&mut excluded, Timer::Refresh, 150),
            Some(160)
        );
        assert_eq!(
            narrowed.schedule(&mut excluded, Timer::Decay, 150),
            Some(170)
        );
        assert!(matches!(
            narrowed.visit(&host, &mut excluded, 160, None),
            Visit::Changed
        ));
        assert_eq!(deadlines(&excluded), (None, Some(170)));
    }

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
                settings.visit(&host, &mut data, 11, start.then_some("minecraft:overworld")),
                Visit::Ready
            ));
            assert_eq!(data, before);
        }
        host.registries
            .resolve_items([Identifier::parse("qa:missing_item").unwrap()])
            .unwrap();
        assert!(matches!(
            settings.visit(&host, &mut data, 12, None),
            Visit::Changed
        ));
        assert_eq!(generation(&data), 43);
        assert_eq!(deadlines(&data).0, None);
        assert_eq!(crate::storage::claimed_players(&data), 0);
        assert!(matches!(
            settings.visit(&host, &mut data, 13, None),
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
            settings.visit(
                &crate::api::testing::FakeHost::new(),
                &mut data,
                114,
                Some("minecraft:overworld")
            ),
            Visit::Ready
        ));
        assert_eq!(crate::storage::claimed_players(&data), 2);
        assert_eq!(generation(&data), 0);
        assert!(matches!(
            settings.visit(&crate::api::testing::FakeHost::new(), &mut data, 115, None),
            Visit::Changed
        ));
        assert_eq!(deadlines(&data), (None, Some(120)));
        assert_eq!(crate::storage::claimed_players(&data), 0);
        assert_eq!(generation(&data), 1);
        assert!(matches!(
            settings.visit(&crate::api::testing::FakeHost::new(), &mut data, 120, None),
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
            settings.visit(
                &crate::api::testing::FakeHost::new(),
                &mut data,
                100,
                Some("minecraft:overworld")
            ),
            Visit::Changed
        ));
        assert!(matches!(
            settings.visit(&crate::api::testing::FakeHost::new(), &mut data, 109, None),
            Visit::Ready
        ));
        assert!(crate::storage::has_inventory(&data, 1));
        assert!(matches!(
            settings.visit(
                &crate::api::testing::FakeHost::new(),
                &mut data,
                110,
                Some("minecraft:overworld")
            ),
            Visit::Changed
        ));
        assert_eq!(generation(&data), 1);
        assert!(!crate::storage::has_inventory(&data, 1));
        assert!(matches!(
            settings.visit(
                &crate::api::testing::FakeHost::new(),
                &mut data,
                120,
                Some("minecraft:overworld")
            ),
            Visit::Decayed
        ));
        assert_eq!(generation(&data), 1);
    }

    #[test]
    fn config_defaults_to_disabled_and_refuses_invalid_durations() {
        let mut data = Compound::new();
        let settings = Settings::parse(DEFAULT_CONFIG).unwrap();
        assert!(matches!(
            settings.visit(
                &crate::api::testing::FakeHost::new(),
                &mut data,
                1,
                Some("minecraft:overworld")
            ),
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
