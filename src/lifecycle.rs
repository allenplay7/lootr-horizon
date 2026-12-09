use crate::api::{Compound, Host, Identifier, Tag};
use std::collections::HashSet;
use std::sync::Arc;

pub const CONFIG_FILE: &str = "lootr-server.conf";
pub const DEFAULT_CONFIG: &str = "# Durations in server ticks. Zero disables the timer.
# A timer starts when the container is first opened unless opted into a tick start.
refresh_ticks = 0
start_refresh_while_ticking = false
perform_refresh_while_ticking = true
decay_ticks = 0
start_decay_while_ticking = false
perform_decay_while_ticking = true
replace_when_decayed = false
# Keep global behavior unless an operator opts into a selective timer.
refresh_all = true
refresh_dimensions =
refresh_loot_tables =
refresh_modids =
decay_all = true
decay_dimensions =
decay_loot_tables =
decay_modids =
# Notify the opener about a timer this many ticks away. Zero disables notices.
timer_notify_ticks = 600
# Opt in to sparse, private hints for nearby unopened Lootr containers.
ambient_unopened_particles = false
# Also opt in to nearby hints for active refresh and decay timers.
ambient_timer_particles = false
# Upstream Lootr powers a comparator on a private container by default.
power_comparators = true
# Comma-separated namespaced IDs or namespace names. Empty means no restriction.
disable_conversion = false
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

pub(crate) fn known_decay_timer_field(name: &str, value: &Tag) -> bool {
    match name {
        REFRESH_AT | DECAY_AT | GENERATION => matches!(value, Tag::Long(_)),
        // The comparator flag is a derived cache, reconciled from settings.
        COMPARATOR_POWER => true,
        _ => false,
    }
}

#[derive(Clone)]
pub struct Settings {
    refresh_ticks: i64,
    start_refresh_while_ticking: bool,
    perform_refresh_while_ticking: bool,
    decay_ticks: i64,
    start_decay_while_ticking: bool,
    perform_decay_while_ticking: bool,
    replace_when_decayed: bool,
    timer_notify_ticks: i64,
    ambient_unopened_particles: bool,
    ambient_timer_particles: bool,
    power_comparators: bool,
    conversion_enabled: bool,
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
    fn parse_field(&mut self, field: &str, value: &str) -> Option<()> {
        match field {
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
            start_refresh_while_ticking: false,
            perform_refresh_while_ticking: true,
            decay_ticks: 0,
            start_decay_while_ticking: false,
            perform_decay_while_ticking: true,
            replace_when_decayed: false,
            timer_notify_ticks: 600,
            ambient_unopened_particles: false,
            ambient_timer_particles: false,
            power_comparators: true,
            conversion_enabled: true,
            conversion: Arc::new(ConversionPolicy::default()),
            refresh_scope: Arc::default(),
            decay_scope: Arc::default(),
        }
    }
}

pub enum Visit {
    Ready,
    Scheduled,
    Changed,
    Decayed,
}

enum TimerVisit {
    LoadedTick,
    PlayerAction,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Timer {
    Refresh,
    Decay,
}

impl Timer {
    const fn deadline_key(self) -> &'static str {
        match self {
            Self::Refresh => REFRESH_AT,
            Self::Decay => DECAY_AT,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimerNotice {
    Started(Timer, i64),
    Ongoing(Timer, i64),
    Complete(Timer),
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
                "start_refresh_while_ticking" => {
                    settings.start_refresh_while_ticking = value.parse().ok()?
                }
                "perform_refresh_while_ticking" => {
                    settings.perform_refresh_while_ticking = value.parse().ok()?
                }
                "decay_ticks" => settings.decay_ticks = i64::from(value.parse::<u32>().ok()?),
                "start_decay_while_ticking" => {
                    settings.start_decay_while_ticking = value.parse().ok()?
                }
                "perform_decay_while_ticking" => {
                    settings.perform_decay_while_ticking = value.parse().ok()?
                }
                "replace_when_decayed" => settings.replace_when_decayed = value.parse().ok()?,
                "timer_notify_ticks" => {
                    settings.timer_notify_ticks = i64::from(value.parse::<u32>().ok()?);
                }
                "ambient_unopened_particles" => {
                    settings.ambient_unopened_particles = value.parse().ok()?
                }
                "ambient_timer_particles" => {
                    settings.ambient_timer_particles = value.parse().ok()?
                }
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

    pub fn replace_when_decayed(&self) -> bool {
        self.replace_when_decayed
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

    pub fn schedule(&self, data: &mut Compound, timer: Timer, now: i64) -> Option<i64> {
        let ticks = match timer {
            Timer::Refresh => self.refresh_ticks,
            Timer::Decay => self.decay_ticks,
        };
        (ticks > 0).then(|| set_deadline(data, timer.deadline_key(), now, ticks))
    }

    pub fn visit_tick(
        &self,
        host: &dyn Host,
        data: &mut Compound,
        now: i64,
        dimension: &str,
    ) -> Visit {
        let outcome = self.visit_with_origin(host, data, now, None, TimerVisit::LoadedTick);
        if !matches!(outcome, Visit::Ready) {
            return outcome;
        }
        let start_refresh = self.start_refresh_while_ticking
            && self.refresh_ticks > 0
            && !data.contains_key(&REFRESH_AT.into())
            && generation_is_readable(data)
            && self.refresh_scope.allows(dimension, data);
        let start_decay = self.start_decay_while_ticking
            && self.decay_ticks > 0
            && !data.contains_key(&DECAY_AT.into())
            && self.decay_scope.allows(dimension, data)
            && crate::may_decay(data)
            && crate::storage::decay_metadata_is_known(data);
        if !(start_refresh || start_decay)
            || crate::storage::table(data, crate::storage::TABLE).is_none()
            || !crate::storage::can_start_tick_timer(host, data)
        {
            return Visit::Ready;
        }
        if start_decay {
            set_deadline(data, DECAY_AT, now, self.decay_ticks);
        }
        if start_refresh {
            set_deadline(data, REFRESH_AT, now, self.refresh_ticks);
        }
        Visit::Scheduled
    }

    pub fn visit(
        &self,
        host: &dyn Host,
        data: &mut Compound,
        now: i64,
        opening: Option<&str>,
    ) -> Visit {
        self.visit_with_origin(host, data, now, opening, TimerVisit::PlayerAction)
    }

    fn visit_with_origin(
        &self,
        host: &dyn Host,
        data: &mut Compound,
        now: i64,
        opening: Option<&str>,
        origin: TimerVisit,
    ) -> Visit {
        let player_action = matches!(origin, TimerVisit::PlayerAction);
        let decay_at = read_tick(data, DECAY_AT);
        if (player_action || self.perform_decay_while_ticking)
            && self.decay_ticks > 0
            && decay_at.is_some_and(|at| now >= at)
        {
            return Visit::Decayed;
        }

        // Refresh replaces the generation and clears every claim. A malformed
        // present value is not a legacy holder with no saved generation.
        let refresh_at = read_tick(data, REFRESH_AT);
        let refreshed = (player_action || self.perform_refresh_while_ticking)
            && self.refresh_ticks > 0
            && refresh_at.is_some_and(|at| now >= at)
            && try_reset_claims(host, data);
        let mut changed = refreshed;
        if refreshed {
            data.remove(&REFRESH_AT.into());
        }
        // An unreadable existing deadline is not an unarmed timer. Only an
        // explicit schedule may replace it. A completed refresh has already
        // removed its valid deadline, so it can start a new one on open.
        if self.decay_ticks > 0
            && !data.contains_key(&DECAY_AT.into())
            && opening.is_some_and(|dimension| self.decay_scope.allows(dimension, data))
            && crate::may_decay(data)
            && crate::storage::decay_metadata_is_known(data)
        {
            set_deadline(data, DECAY_AT, now, self.decay_ticks);
            changed = true;
        }
        if self.refresh_ticks > 0
            && generation_is_readable(data)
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

    /// Apply the same lifecycle as any other opening, then derive feedback
    /// from the actual transition. Tick and inventory-click paths do not
    /// generate notices or send anything to bystanders.
    pub fn visit_opening(
        &self,
        host: &dyn Host,
        data: &mut Compound,
        now: i64,
        dimension: &str,
    ) -> (Visit, Option<TimerNotice>) {
        if self.timer_notify_ticks == 0 {
            return (self.visit(host, data, now, Some(dimension)), None);
        }
        let (refresh_before, decay_before) = deadlines(data);
        let prior_generation = generation(data);
        let visit = self.visit(host, data, now, Some(dimension));
        if matches!(visit, Visit::Decayed) {
            return (visit, Some(TimerNotice::Complete(Timer::Decay)));
        }
        if generation(data) != prior_generation {
            return (visit, Some(TimerNotice::Complete(Timer::Refresh)));
        }
        let (refresh_after, decay_after) = deadlines(data);
        // One action bar message per open. When both timers are visible,
        // show the earlier one and prefer decay on ties.
        let notice = [
            (Timer::Decay, self.decay_ticks, decay_before, decay_after),
            (
                Timer::Refresh,
                self.refresh_ticks,
                refresh_before,
                refresh_after,
            ),
        ]
        .into_iter()
        .filter_map(|(timer, enabled, before, after)| {
            if timer == Timer::Refresh && !generation_is_readable(data) {
                return None;
            }
            let remaining = after?.saturating_sub(now);
            (enabled > 0 && (1..=self.timer_notify_ticks).contains(&remaining)).then_some((
                remaining,
                timer,
                before.is_none(),
            ))
        })
        .min_by_key(|&(remaining, _, _)| remaining)
        .map(|(remaining, timer, started)| {
            let seconds = (remaining + 19) / 20;
            if started {
                TimerNotice::Started(timer, seconds)
            } else {
                TimerNotice::Ongoing(timer, seconds)
            }
        });
        (visit, notice)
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

fn generation_is_readable(data: &Compound) -> bool {
    matches!(data.get(&GENERATION.into()), None | Some(Tag::Long(_)))
}

/// Replace a generation as one logical decision. Neither automatic refresh
/// nor reset-all may first erase records it cannot interpret.
pub(crate) fn try_reset_claims(host: &dyn Host, data: &mut Compound) -> bool {
    if !generation_is_readable(data) || !crate::storage::try_refresh_inventories(host, data) {
        return false;
    }
    advance_generation(data);
    true
}

pub(crate) fn advance_generation(data: &mut Compound) {
    data.insert(
        GENERATION.into(),
        Tag::Long(generation(data).wrapping_add(1)),
    );
}

pub fn deadlines(data: &Compound) -> (Option<i64>, Option<i64>) {
    (read_tick(data, REFRESH_AT), read_tick(data, DECAY_AT))
}

pub fn deadline_status(data: &Compound, timer: Timer) -> String {
    match data.get(&timer.deadline_key().into()) {
        None => "disabled".into(),
        Some(Tag::Long(tick)) => tick.to_string(),
        Some(_) => "unreadable".into(),
    }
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
    use mod_api::prelude::ItemsHost;

    #[test]
    fn leaving_a_vanilla_block_after_timed_decay_requires_an_explicit_opt_in() {
        assert!(!Settings::default().replace_when_decayed());
        assert!(
            !Settings::parse(DEFAULT_CONFIG)
                .unwrap()
                .replace_when_decayed()
        );
        assert!(
            !Settings::parse("decay_ticks = 10")
                .unwrap()
                .replace_when_decayed()
        );
        assert!(
            Settings::parse("decay_ticks = 10\nreplace_when_decayed = true")
                .unwrap()
                .replace_when_decayed()
        );
        assert!(Settings::parse("replace_when_decayed = yes").is_none());
        assert!(
            Settings::parse("replace_when_decayed = true\nreplace_when_decayed = false").is_none()
        );
    }

    fn timer_holder(table: &str) -> Compound {
        Compound::from([(crate::storage::TABLE.into(), Tag::String(table.into()))])
    }

    #[test]
    fn bulk_reset_checks_every_claim_and_generation_before_changing_anything() {
        let mut host = FakeHost::new();
        let id = Identifier::parse("minecraft:emerald").unwrap();
        host.registries.resolve_items([id.clone()]).unwrap();
        let emerald = crate::api::ItemStack::of(host.item_key(&id).unwrap());
        let mut saved = timer_holder("lootr_qa:chests/sample");
        crate::storage::set_inventory(&host, &mut saved, 1, &[]).unwrap();
        crate::storage::set_inventory(&host, &mut saved, 2, &[Some(emerald)]).unwrap();
        saved.insert(GENERATION.into(), Tag::Long(9));
        saved.insert(REFRESH_AT.into(), Tag::Long(1000));
        saved.insert(DECAY_AT.into(), Tag::Long(2000));
        saved.insert("lootr_table_seed".into(), Tag::Long(-771));
        let owner = |id: u128| format!("lootr_player_{id:032x}");
        for (key, value) in [
            (GENERATION.to_owned(), Tag::String("future".into())),
            (owner(3), Tag::String("future inventory".into())),
            (
                owner(10)
                    .to_uppercase()
                    .replacen("LOOTR_PLAYER_", "lootr_player_", 1),
                Tag::Compound(Compound::new()),
            ),
            (
                owner(3),
                Tag::compound([("27", Tag::String("future slot".into()))]),
            ),
            (
                owner(3),
                Tag::compound([(
                    "0",
                    Tag::compound([
                        ("id", Tag::String("othermod:unregistered".into())),
                        ("count", Tag::Int(1)),
                    ]),
                )]),
            ),
        ] {
            let mut blocked = saved.clone();
            blocked.insert(key.as_str().into(), value);
            let snapshot = blocked.clone();
            assert!(!try_reset_claims(&host, &mut blocked));
            assert_eq!(blocked, snapshot);
        }

        assert!(try_reset_claims(&host, &mut saved));
        assert_eq!(crate::storage::claimed_players(&saved), 0);
        assert_eq!(generation(&saved), 10);
        assert_eq!(deadlines(&saved), (Some(1000), Some(2000)));
        assert_eq!(
            saved.get(&"lootr_table_seed".into()),
            Some(&Tag::Long(-771))
        );
    }

    #[test]
    fn implicit_refresh_preserves_an_unreadable_saved_generation_until_repaired() {
        let mut host = FakeHost::new();
        let id = Identifier::parse("minecraft:emerald").unwrap();
        host.registries.resolve_items([id.clone()]).unwrap();
        let emerald = crate::api::ItemStack::of(host.item_key(&id).unwrap());
        let world = "minecraft:overworld";
        let tick_settings =
            Settings::parse("refresh_ticks=20\nstart_refresh_while_ticking=true").unwrap();
        let open_settings =
            Settings::parse("refresh_ticks=20\nperform_refresh_while_ticking=false").unwrap();
        let mut saved = timer_holder("lootr_qa:chests/sample");
        crate::storage::set_inventory(&host, &mut saved, 1, &[]).unwrap();
        crate::storage::set_inventory(&host, &mut saved, 2, &[Some(emerald)]).unwrap();
        saved.insert(GENERATION.into(), Tag::String("future-format".into()));
        saved.insert("lootr_table_seed".into(), Tag::Long(-771));

        for (settings, open) in [(&tick_settings, false), (&open_settings, true)] {
            let visit = |data: &mut Compound, now| {
                if open {
                    settings.visit_opening(&host, data, now, world)
                } else {
                    (settings.visit_tick(&host, data, now, world), None)
                }
            };
            let mut data = saved.clone();
            assert!(matches!(visit(&mut data, 100), (Visit::Ready, None)));
            assert_eq!(data, saved, "do not implicitly arm a blocked holder");

            // An existing valid schedule survives without changing any claim.
            data.insert(REFRESH_AT.into(), Tag::Long(90));
            let blocked = data.clone();
            for now in [100, 120] {
                assert!(matches!(visit(&mut data, now), (Visit::Ready, None)));
                assert_eq!(data, blocked);
            }

            data.insert(GENERATION.into(), Tag::Long(42));
            assert!(matches!(visit(&mut data, 140).0, Visit::Changed));
            assert_eq!(generation(&data), 43);
            assert_eq!(crate::storage::claimed_players(&data), 0);
            assert_eq!(data.get(&"lootr_table_seed".into()), Some(&Tag::Long(-771)));
            assert_ne!(deadlines(&data).0, Some(90));
            let after_refresh = data.clone();
            assert!(matches!(visit(&mut data, 141), (Visit::Ready, _)));
            assert_eq!(data, after_refresh, "an overdue schedule completes once");
        }
    }

    #[test]
    fn implicit_opens_and_ticks_preserve_unreadable_timer_records() {
        let mut host = FakeHost::new();
        let settings = Settings::parse(
            "refresh_ticks=20\ndecay_ticks=40\nstart_refresh_while_ticking=true\nstart_decay_while_ticking=true",
        )
        .unwrap();
        let world = "minecraft:overworld";
        let mut saved = timer_holder("lootr_qa:chests/sample");
        let id = Identifier::parse("minecraft:emerald").unwrap();
        host.registries.resolve_items([id.clone()]).unwrap();
        let emerald = crate::api::ItemStack::of(host.item_key(&id).unwrap());
        crate::storage::set_inventory(&host, &mut saved, 1, &[Some(emerald)]).unwrap();
        crate::storage::set_inventory(&host, &mut saved, 2, &[]).unwrap();
        saved.insert("lootr_table_seed".into(), Tag::Long(-555));
        saved.insert(REFRESH_AT.into(), Tag::Int(75));
        saved.insert(DECAY_AT.into(), Tag::String("future-format".into()));
        assert_eq!(deadline_status(&saved, Timer::Refresh), "unreadable");
        assert_eq!(deadline_status(&saved, Timer::Decay), "unreadable");

        // A 32-bit integer that looks like an overdue deadline is not a
        // saved long. Neither implicit path may replace either field.
        let mut reopened = saved.clone();
        for now in [100, 160] {
            let (visit, notice) = settings.visit_opening(&host, &mut reopened, now, world);
            assert!(matches!(visit, Visit::Ready));
            assert_eq!(notice, None);
            assert_eq!(reopened, saved);
            assert!(matches!(
                settings.visit_tick(&host, &mut reopened, now, world),
                Visit::Ready
            ));
            assert_eq!(reopened, saved);
        }

        // The other timer may still start if its key is truly absent.
        let mut one_absent = saved.clone();
        one_absent.remove(&REFRESH_AT.into());
        assert_eq!(deadline_status(&one_absent, Timer::Refresh), "disabled");
        let (visit, notice) = settings.visit_opening(&host, &mut one_absent, 100, world);
        assert!(matches!(visit, Visit::Changed));
        assert_eq!(notice, Some(TimerNotice::Started(Timer::Refresh, 1)));
        assert_eq!(deadlines(&one_absent), (Some(120), None));
        assert_eq!(deadline_status(&one_absent, Timer::Refresh), "120");
        assert_eq!(
            one_absent.get(&DECAY_AT.into()),
            saved.get(&DECAY_AT.into())
        );

        // Explicit operator scheduling can replace only its target, then
        // expire normally. It does not restore the other timer implicitly.
        assert_eq!(
            settings.schedule(&mut saved, Timer::Refresh, 100),
            Some(120)
        );
        assert_eq!(deadlines(&saved), (Some(120), None));
        assert!(matches!(
            settings.visit_tick(&host, &mut saved, 120, world),
            Visit::Changed
        ));
        assert_eq!(deadlines(&saved), (None, None));
        assert_eq!(
            saved.get(&DECAY_AT.into()),
            Some(&Tag::String("future-format".into()))
        );
        assert!(!crate::storage::has_inventory(&saved, 1));
        assert!(!crate::storage::has_inventory(&saved, 2));
    }

    #[test]
    fn tick_expiry_options_defer_independently_without_consuming_saved_deadlines() {
        use crate::storage;
        let host = FakeHost::new();
        let world = "minecraft:overworld";
        let legacy = Settings::parse("decay_ticks=20\nrefresh_ticks=20").unwrap();
        let paused = Settings::parse(
            "decay_ticks=20\nrefresh_ticks=20\nperform_decay_while_ticking=false\nperform_refresh_while_ticking=false",
        ).unwrap();
        let mut saved = timer_holder("lootr_qa:chests/sample");
        storage::set_inventory(&host, &mut saved, 1, &[]).unwrap();
        storage::set_inventory(&host, &mut saved, 2, &[]).unwrap();
        saved.insert("lootr_table_seed".into(), Tag::Long(-555));
        legacy.schedule(&mut saved, Timer::Refresh, 100);
        legacy.schedule(&mut saved, Timer::Decay, 100);

        let mut data = saved.clone();
        assert!(matches!(
            paused.visit_tick(&host, &mut data, 120, world),
            Visit::Ready
        ));
        assert_eq!(data, saved);
        assert!(matches!(
            paused.visit_tick(&host, &mut data, 150, world),
            Visit::Ready
        ));
        assert_eq!(data, saved);
        assert!(matches!(
            legacy.visit_tick(&host, &mut data, 150, world),
            Visit::Decayed
        ));
        assert_eq!(data, saved, "default decay still takes priority");

        let refresh_only =
            Settings::parse("decay_ticks=20\nrefresh_ticks=20\nperform_decay_while_ticking=false")
                .unwrap();
        assert!(matches!(
            refresh_only.visit_tick(&host, &mut data, 150, world),
            Visit::Changed
        ));
        assert_eq!(deadlines(&data), (None, Some(120)));
        assert_eq!(generation(&data), 1);
        assert!(!storage::has_inventory(&data, 1));
        assert!(!storage::has_inventory(&data, 2));
        assert_eq!(data.get(&"lootr_table_seed".into()), Some(&Tag::Long(-555)));

        let mut data = saved;
        let (visit, notice) = paused.visit_opening(&host, &mut data, 150, world);
        assert!(matches!(visit, Visit::Decayed));
        assert_eq!(notice, Some(TimerNotice::Complete(Timer::Decay)));
        assert_eq!(deadlines(&data), (Some(120), Some(120)));
        data.remove(&DECAY_AT.into());
        let before = data.clone();
        assert!(matches!(
            paused.visit_tick(&host, &mut data, 150, world),
            Visit::Ready
        ));
        assert_eq!(data, before);
        let mut opened = before;
        let (visit, notice) = paused.visit_opening(&host, &mut opened, 150, world);
        assert!(matches!(visit, Visit::Changed));
        assert_eq!(notice, Some(TimerNotice::Complete(Timer::Refresh)));
        assert_eq!(deadlines(&opened), (Some(170), Some(170)));
        assert_eq!(generation(&opened), 1);
        assert!(matches!(
            paused.visit(&host, &mut data, 150, None),
            Visit::Changed
        ));
        assert_eq!(
            deadlines(&data),
            (None, None),
            "a private slot interaction still processes expiry"
        );
    }

    #[test]
    fn deferring_tick_expiry_does_not_disable_tick_start() {
        let host = FakeHost::new();
        let world = "minecraft:overworld";
        let settings = Settings::parse(
            "refresh_ticks=20\ndecay_ticks=40\nstart_refresh_while_ticking=true\nstart_decay_while_ticking=true\nperform_refresh_while_ticking=false\nperform_decay_while_ticking=false",
        ).unwrap();
        let mut data = timer_holder("lootr_qa:chests/sample");
        crate::storage::set_inventory(&host, &mut data, 1, &[]).unwrap();
        assert!(matches!(
            settings.visit_tick(&host, &mut data, 100, world),
            Visit::Scheduled
        ));
        assert_eq!(deadlines(&data), (Some(120), Some(140)));
        let saved = data.clone();
        assert!(matches!(
            settings.visit_tick(&host, &mut data, 141, world),
            Visit::Ready
        ));
        assert_eq!(data, saved);
        for flag in [
            "perform_refresh_while_ticking",
            "perform_decay_while_ticking",
        ] {
            assert!(Settings::parse(&format!("{flag}=maybe")).is_none());
            assert!(Settings::parse(&format!("{flag}=true\n{flag}=false")).is_none());
        }
    }

    #[test]
    fn background_refresh_is_an_explicit_compatible_option() {
        assert!(Settings::parse("refresh_ticks=30\nstart_refresh_while_ticking=true").is_some());
        assert!(Settings::parse("start_refresh_while_ticking=maybe").is_none());
        assert!(
            Settings::parse("start_refresh_while_ticking=true\nstart_refresh_while_ticking=false")
                .is_none()
        );
    }

    #[test]
    fn loaded_tick_arms_independent_opt_in_decay_without_touching_claims() {
        use crate::storage;
        let host = FakeHost::new();
        let world = "minecraft:overworld";
        let mut saved = timer_holder("lootr_qa:chests/sample");
        storage::set_inventory(&host, &mut saved, 1, &[]).unwrap();
        storage::set_inventory(&host, &mut saved, 2, &[]).unwrap();
        saved.insert("lootr_table_seed".into(), Tag::Long(-555));
        let default = Settings::parse("decay_ticks=40\nrefresh_ticks=80").unwrap();
        let mut data = saved.clone();
        assert!(matches!(
            default.visit_tick(&host, &mut data, 100, world),
            Visit::Ready
        ));
        assert_eq!(data, saved);
        let enabled = Settings::parse("decay_ticks=40\nstart_decay_while_ticking=true\ndecay_all=false\ndecay_modids=lootr_qa\nrefresh_ticks=80\nstart_refresh_while_ticking=true\nrefresh_all=false\nrefresh_dimensions=minecraft:the_end").unwrap();
        let mut both = saved.clone();
        assert!(matches!(
            enabled.visit_tick(&host, &mut both, 100, "minecraft:the_end"),
            Visit::Scheduled
        ));
        assert_eq!(deadlines(&both), (Some(180), Some(140)));
        assert!(matches!(
            enabled.visit_tick(&host, &mut data, 100, world),
            Visit::Scheduled
        ));
        assert_eq!(deadlines(&data), (None, Some(140)));
        let mut expected = saved;
        expected.insert(DECAY_AT.into(), Tag::Long(140));
        assert_eq!(data, expected);
        let reloaded = Settings::parse("decay_ticks=400\ndecay_all=false").unwrap();
        assert!(matches!(
            reloaded.visit_tick(&host, &mut data, 139, world),
            Visit::Ready
        ));
        assert!(matches!(
            reloaded.visit_tick(&host, &mut data, 140, world),
            Visit::Decayed
        ));
        assert_eq!(data, expected, "only the world-write step can apply expiry");
    }

    #[test]
    fn loaded_tick_does_not_arm_decay_for_unclaimed_or_unreadable_holders() {
        use crate::storage;
        let host = FakeHost::new();
        let world = "minecraft:overworld";
        let enabled = Settings::parse("decay_ticks=40\nstart_decay_while_ticking=true\ndecay_all=false\ndecay_loot_tables=lootr_qa:chests/sample").unwrap();
        assert!(Settings::parse("start_decay_while_ticking=maybe").is_none());
        assert!(
            Settings::parse("start_decay_while_ticking=true\nstart_decay_while_ticking=false")
                .is_none()
        );
        let prepared = timer_holder("lootr_qa:chests/sample");
        let mut claimed = prepared.clone();
        storage::set_inventory(&host, &mut claimed, 1, &[]).unwrap();
        let mut pending = claimed.clone();
        storage::prepare_open_history(&mut pending, 1, false);
        let mut excluded = claimed.clone();
        excluded.insert(
            storage::TABLE.into(),
            Tag::String("lootr_qa:chests/overflow".into()),
        );
        let mut malformed = claimed.clone();
        malformed.insert(DECAY_AT.into(), Tag::String("old-format".into()));
        let mut mixed = claimed.clone();
        mixed.insert("LootTableSeed".into(), Tag::Long(-321));
        let mut unreadable = claimed.clone();
        unreadable.insert(
            "lootr_player_00000000000000000000000000000002".into(),
            Tag::Int(1),
        );
        for mut data in [prepared, pending, excluded, malformed, mixed, unreadable] {
            let original = data.clone();
            assert!(matches!(
                enabled.visit_tick(&host, &mut data, 100, world),
                Visit::Ready
            ));
            assert_eq!(data, original);
        }
        assert!(matches!(
            enabled.visit(&host, &mut claimed, 100, None),
            Visit::Ready
        ));
        assert_eq!(deadlines(&claimed), (None, None));
    }

    #[test]
    fn a_missing_mod_item_cannot_be_erased_by_an_expired_refresh() {
        use crate::{api::prelude::ItemsHost, storage};
        let mut host = FakeHost::new();
        let emerald = Identifier::parse("minecraft:emerald").unwrap();
        let absent = Identifier::parse("fixture:old_relic").unwrap();
        host.registries.resolve_items([emerald.clone()]).unwrap();
        let settings =
            Settings::parse("refresh_ticks=20\nstart_refresh_while_ticking=true").unwrap();
        let world = "minecraft:overworld";
        let mut data = timer_holder("lootr_qa:chests/sample");
        let stack = crate::api::ItemStack::of(host.item_key(&emerald).unwrap());
        storage::set_inventory(&host, &mut data, 1, &[Some(stack.clone())]).unwrap();
        data.insert(
            "lootr_player_00000000000000000000000000000002".into(),
            Tag::Compound(
                [(
                    "0".into(),
                    Tag::Compound(
                        [
                            ("id".into(), Tag::String("fixture:old_relic".into())),
                            ("count".into(), Tag::Int(1)),
                        ]
                        .into(),
                    ),
                )]
                .into(),
            ),
        );
        data.insert("lootr_table_seed".into(), Tag::Long(-555));
        storage::validate_inventory_layout(&data, 2).unwrap();
        assert!(storage::read_inventory(&host, &data, 2).is_err());
        let before_scheduling = data.clone();
        assert!(matches!(
            settings.visit_tick(&host, &mut data, 99, world),
            Visit::Ready
        ));
        assert_eq!(data, before_scheduling);
        assert_eq!(settings.schedule(&mut data, Timer::Refresh, 100), Some(120));
        let original = data.clone();
        assert!(matches!(
            settings.visit_tick(&host, &mut data, 120, world),
            Visit::Ready
        ));
        let (visit, notice) = settings.visit_opening(&host, &mut data, 121, world);
        assert!(matches!(visit, Visit::Ready));
        assert_eq!(notice, None);
        assert_eq!(data, original);
        assert_eq!(
            storage::read_inventory(&host, &data, 1).unwrap()[0],
            Some(stack)
        );

        // The narrower settings apply to new schedules, not the saved deadline.
        let narrowed = Settings::parse(
            "refresh_ticks=20\nstart_refresh_while_ticking=true\nrefresh_all=false",
        )
        .unwrap();
        assert!(matches!(
            narrowed.visit_tick(&host, &mut data, 122, world),
            Visit::Ready
        ));
        assert_eq!(data, original);

        // A fresh immutable registry models restoring the item's mod on restart.
        std::thread::spawn(move || {
            let mut host = FakeHost::new();
            host.registries.resolve_items([emerald, absent]).unwrap();
            assert!(storage::read_inventory(&host, &data, 2).unwrap()[0].is_some());
            assert!(matches!(
                narrowed.visit_tick(&host, &mut data, 123, world),
                Visit::Changed
            ));
            assert_eq!(deadlines(&data), (None, None));
            assert_eq!(generation(&data), 1);
            assert_eq!(data.get(&"lootr_table_seed".into()), Some(&Tag::Long(-555)));
            assert!(!storage::has_inventory(&data, 1));
            assert!(!storage::has_inventory(&data, 2));
            let refreshed = data.clone();
            assert!(matches!(
                narrowed.visit_tick(&host, &mut data, 145, world),
                Visit::Ready
            ));
            assert_eq!(data, refreshed);
        })
        .join()
        .unwrap();
    }

    #[test]
    fn due_refresh_preserves_every_claim_if_one_saved_layout_is_unsupported() {
        use crate::storage;
        let mut host = FakeHost::new();
        host.registries
            .resolve_items([Identifier::parse("minecraft:emerald").unwrap()])
            .unwrap();
        let world = "minecraft:overworld";
        let settings =
            Settings::parse("refresh_ticks=20\nstart_refresh_while_ticking=true").unwrap();
        let mut valid = timer_holder("lootr_qa:chests/sample");
        storage::set_inventory(&host, &mut valid, 1, &[]).unwrap();
        storage::set_inventory(&host, &mut valid, 2, &[]).unwrap();
        storage::prepare_open_history(&mut valid, 1, true);
        valid.insert("lootr_table_seed".into(), Tag::Long(-555));
        valid.insert(GENERATION.into(), Tag::Long(7));
        assert_eq!(
            settings.schedule(&mut valid, Timer::Refresh, 100),
            Some(120)
        );
        for (name, bad) in [
            (
                "lootr_player_00000000000000000000000000000002",
                Tag::Compound([("27".into(), Tag::Compound(Compound::new()))].into()),
            ),
            (
                "lootr_player_00000000000000000000000000000002",
                Tag::Compound(
                    [(
                        "0".into(),
                        Tag::Compound(
                            [("id".into(), Tag::String("minecraft:emerald".into()))].into(),
                        ),
                    )]
                    .into(),
                ),
            ),
            (
                "lootr_player_00000000000000000000000000000002",
                Tag::Compound(
                    [(
                        "0".into(),
                        Tag::Compound(
                            [
                                ("id".into(), Tag::String("minecraft:emerald".into())),
                                ("count".into(), Tag::Int(1)),
                                (
                                    "components".into(),
                                    Tag::Compound(
                                        [("minecraft:damage".into(), Tag::Int(-1))].into(),
                                    ),
                                ),
                            ]
                            .into(),
                        ),
                    )]
                    .into(),
                ),
            ),
            (
                "lootr_player_000000000000000000000000000000AB",
                Tag::Compound(Compound::new()),
            ),
            ("lootr_player_future_identity", Tag::Int(1)),
        ] {
            let mut data = valid.clone();
            let original_value = data.insert(name.into(), bad);
            let before = data.clone();
            assert!(
                matches!(
                    settings.visit_tick(&host, &mut data, 120, world),
                    Visit::Ready
                ),
                "{name}"
            );
            assert_eq!(data, before);
            assert!(matches!(
                settings.visit(&host, &mut data, 121, None),
                Visit::Ready
            ));
            assert_eq!(data, before);
            let (visit, notice) = settings.visit_opening(&host, &mut data, 122, world);
            assert!(matches!(visit, Visit::Ready));
            assert_eq!(notice, None, "never report a refresh that did not run");
            assert_eq!(data, before);
            assert_eq!(
                storage::read_inventory(&host, &data, 1).unwrap(),
                vec![None; storage::SLOTS]
            );
            match original_value {
                Some(original) => {
                    data.insert(name.into(), original);
                }
                None => {
                    data.remove(&name.into());
                }
            }
            assert_eq!(data, valid);
            assert!(matches!(
                settings.visit_tick(&host, &mut data, 123, world),
                Visit::Changed
            ));
            assert_eq!(deadlines(&data), (None, None));
            assert_eq!(generation(&data), 8);
            assert!(!storage::has_inventory(&data, 1));
            assert!(!storage::has_inventory(&data, 2));
            assert_eq!(data.get(&"lootr_table_seed".into()), Some(&Tag::Long(-555)));
        }
    }

    #[test]
    fn tick_start_preserves_two_claims_until_deadline_and_does_not_rearm_an_empty_holder() {
        use crate::{api::prelude::ItemsHost, storage};
        let settled = Settings::parse("refresh_ticks=20\ndecay_ticks=200").unwrap();
        let enabled = Settings::parse(
            "refresh_ticks=20\ndecay_ticks=200\nstart_refresh_while_ticking=true\n\
             refresh_all=false\nrefresh_loot_tables=lootr_qa:chests/sample",
        )
        .unwrap();
        let world = "minecraft:overworld";
        let mut data = timer_holder("lootr_qa:chests/sample");
        let mut host = FakeHost::new();
        let item = Identifier::parse("minecraft:emerald").unwrap();
        host.registries.resolve_items([item.clone()]).unwrap();
        let stack = crate::api::ItemStack::of(host.item_key(&item).unwrap());
        storage::set_inventory(&host, &mut data, 1, &[Some(stack)]).unwrap();
        storage::set_inventory(&host, &mut data, 2, &[]).unwrap();
        storage::prepare_open_history(&mut data, 2, true);
        data.insert("lootr_table_seed".into(), Tag::Long(-555));
        assert_eq!(settled.schedule(&mut data, Timer::Decay, 100), Some(300));
        let before = data.clone();
        assert!(matches!(
            settled.visit_tick(&host, &mut data, 100, world),
            Visit::Ready
        ));
        assert_eq!(data, before);
        assert!(matches!(
            enabled.visit_tick(&host, &mut data, 100, world),
            Visit::Scheduled
        ));
        assert_eq!(deadlines(&data), (Some(120), Some(300)));
        let mut without_deadline = data.clone();
        assert_eq!(
            without_deadline.remove(&REFRESH_AT.into()),
            Some(Tag::Long(120))
        );
        assert_eq!(without_deadline, before, "arm only the refresh deadline");

        // Simulate reloading the saved holder under a narrower selector.
        let narrowed = Settings::parse("refresh_ticks=60\nstart_refresh_while_ticking=true\nrefresh_all=false\ndecay_ticks=200").unwrap();
        assert!(matches!(
            narrowed.visit_tick(&host, &mut data, 119, world),
            Visit::Ready
        ));
        assert_eq!(deadlines(&data), (Some(120), Some(300)));
        assert!(matches!(
            narrowed.visit_tick(&host, &mut data, 120, world),
            Visit::Changed
        ));
        assert!(!storage::has_inventory(&data, 1));
        assert!(!storage::has_inventory(&data, 2));
        assert_eq!(generation(&data), 1);
        assert_eq!(data.get(&"lootr_table_seed".into()), Some(&Tag::Long(-555)));
        assert!(matches!(
            enabled.visit_tick(&host, &mut data, 121, world),
            Visit::Ready
        ));
        assert_eq!(deadlines(&data), (None, Some(300)));
    }

    #[test]
    fn tick_start_refuses_unopened_unselected_pending_or_invalid_holders() {
        use crate::storage;
        let settings = Settings::parse(
            "refresh_ticks=20\nstart_refresh_while_ticking=true\nrefresh_all=false\nrefresh_modids=lootr_qa",
        ).unwrap();
        let mut selected = timer_holder("lootr_qa:chests/sample");
        let mut history_only = selected.clone();
        storage::prepare_open_history(&mut history_only, 1, true);
        let host = FakeHost::new();
        storage::set_inventory(&host, &mut selected, 1, &[]).unwrap();
        let mut pending = selected.clone();
        storage::set_inventory(&host, &mut pending, 2, &[]).unwrap();
        assert!(storage::prepare_open_history(&mut pending, 2, false));
        let mut ambiguous = selected.clone();
        ambiguous.insert(
            "lootr_player_000000000000000000000000000000AB".into(),
            Tag::Compound(Compound::new()),
        );
        let mut invalid_slot = selected.clone();
        invalid_slot.insert(
            "lootr_player_00000000000000000000000000000001".into(),
            Tag::Compound([("27".into(), Tag::Compound(Compound::new()))].into()),
        );
        let mut excluded = selected.clone();
        excluded.insert(
            storage::TABLE.into(),
            Tag::String("minecraft:chests/simple_dungeon".into()),
        );
        let mut unknown_deadline = selected.clone();
        unknown_deadline.insert(REFRESH_AT.into(), Tag::String("future-format".into()));
        for mut data in [
            timer_holder("lootr_qa:chests/sample"),
            history_only,
            pending,
            ambiguous,
            invalid_slot,
            excluded,
            unknown_deadline,
        ] {
            let original = data.clone();
            assert!(matches!(
                settings.visit_tick(&host, &mut data, 100, "minecraft:overworld"),
                Visit::Ready
            ));
            assert_eq!(data, original);
        }
        // Other non-opening callers still only process already-due timers.
        assert!(matches!(
            settings.visit(&host, &mut selected, 100, None),
            Visit::Ready
        ));
        assert_eq!(deadlines(&selected), (None, None));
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
            let (_, notice) = settings.visit_opening(&host, &mut data, 100, dimension);
            assert_eq!(deadlines(&data), expected, "{dimension} {table}");
            assert_eq!(notice.is_some(), expected != (None, None));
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
        legacy.visit_opening(&host, &mut data, 100, "minecraft:overworld");
        // Load the old payload unchanged under the narrowed policy.
        let mut reloaded = data.clone();
        assert_eq!(deadlines(&reloaded), (Some(110), Some(120)));
        let (visit, notice) =
            narrowed.visit_opening(&host, &mut reloaded, 110, "minecraft:overworld");
        assert!(matches!(visit, Visit::Changed));
        assert_eq!(notice, Some(TimerNotice::Complete(Timer::Refresh)));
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
        let host = FakeHost::new();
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
            settings.visit(&host, &mut data, 114, Some("minecraft:overworld")),
            Visit::Ready
        ));
        assert_eq!(crate::storage::claimed_players(&data), 2);
        assert_eq!(generation(&data), 0);
        assert!(matches!(
            settings.visit(&host, &mut data, 115, None),
            Visit::Changed
        ));
        assert_eq!(deadlines(&data), (None, Some(120)));
        assert_eq!(crate::storage::claimed_players(&data), 0);
        assert_eq!(generation(&data), 1);
        assert!(matches!(
            settings.visit(&host, &mut data, 120, None),
            Visit::Decayed
        ));
    }

    #[test]
    fn refresh_clears_claims_and_decay_takes_precedence() {
        let host = FakeHost::new();
        let settings = Settings::parse("refresh_ticks = 10\ndecay_ticks = 20").unwrap();
        let mut data = Compound::new();
        data.insert(
            "lootr_player_00000000000000000000000000000001".into(),
            Tag::Compound(Compound::new()),
        );
        assert!(matches!(
            settings.visit(&host, &mut data, 100, Some("minecraft:overworld")),
            Visit::Changed
        ));
        assert!(matches!(
            settings.visit(&host, &mut data, 109, None),
            Visit::Ready
        ));
        assert!(crate::storage::has_inventory(&data, 1));
        assert!(matches!(
            settings.visit(&host, &mut data, 110, Some("minecraft:overworld")),
            Visit::Changed
        ));
        assert_eq!(generation(&data), 1);
        assert!(!crate::storage::has_inventory(&data, 1));
        assert!(matches!(
            settings.visit(&host, &mut data, 120, Some("minecraft:overworld")),
            Visit::Decayed
        ));
        assert_eq!(generation(&data), 1);
    }

    #[test]
    fn config_defaults_to_disabled_and_refuses_invalid_durations() {
        let host = FakeHost::new();
        let mut data = Compound::new();
        let settings = Settings::parse(DEFAULT_CONFIG).unwrap();
        assert!(matches!(
            settings.visit(&host, &mut data, 1, Some("minecraft:overworld")),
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
        assert!(Settings::parse("timer_notify_ticks = -1").is_none());
        assert!(Settings::parse("timer_notify_ticks = soon").is_none());
    }

    #[test]
    fn opening_notices_track_the_actual_transition_without_changing_save_state() {
        let host = FakeHost::new();
        let settings =
            Settings::parse("refresh_ticks = 31\ndecay_ticks = 70\ntimer_notify_ticks = 25")
                .unwrap();
        let mut data = Compound::new();
        let mut plain = Compound::new();
        for (time, expected) in [
            (100, None), // Starts both, but neither is near enough.
            (106, Some(TimerNotice::Ongoing(Timer::Refresh, 2))),
            (130, Some(TimerNotice::Ongoing(Timer::Refresh, 1))),
            (131, Some(TimerNotice::Complete(Timer::Refresh))),
            (162, Some(TimerNotice::Complete(Timer::Refresh))),
            (170, Some(TimerNotice::Complete(Timer::Decay))),
        ] {
            let (observed, notice) =
                settings.visit_opening(&host, &mut data, time, "minecraft:overworld");
            let baseline = settings.visit(&host, &mut plain, time, Some("minecraft:overworld"));
            assert_eq!(
                std::mem::discriminant(&observed),
                std::mem::discriminant(&baseline)
            );
            assert_eq!(notice, expected, "at tick {time}");
            assert_eq!(data, plain, "at tick {time}");
        }
    }

    #[test]
    fn ties_prefer_decay_and_disabled_notices_do_not_change_expiry() {
        let host = FakeHost::new();
        let enabled = Settings::parse("refresh_ticks = 20\ndecay_ticks = 20").unwrap();
        let silent =
            Settings::parse("refresh_ticks = 20\ndecay_ticks = 20\ntimer_notify_ticks = 0")
                .unwrap();
        let mut data = Compound::new();
        assert_eq!(
            enabled
                .visit_opening(&host, &mut data, 100, "minecraft:overworld")
                .1,
            Some(TimerNotice::Started(Timer::Decay, 1))
        );
        assert_eq!(
            enabled
                .visit_opening(&host, &mut data, 101, "minecraft:overworld")
                .1,
            Some(TimerNotice::Ongoing(Timer::Decay, 1))
        );
        assert_eq!(
            enabled
                .visit_opening(&host, &mut data, 120, "minecraft:overworld")
                .1,
            Some(TimerNotice::Complete(Timer::Decay))
        );
        assert_eq!(generation(&data), 0, "due decay still suppresses refresh");
        let (visit, notice) = silent.visit_opening(&host, &mut data, 120, "minecraft:overworld");
        assert!(matches!(visit, Visit::Decayed));
        assert_eq!(notice, None);
        // Stored deadlines are not notices when their lifecycle rule is off.
        assert_eq!(
            Settings::default()
                .visit_opening(&host, &mut data, 121, "minecraft:overworld")
                .1,
            None
        );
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
