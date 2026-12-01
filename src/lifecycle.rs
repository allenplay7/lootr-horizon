use crate::api::{Compound, Tag};

pub const CONFIG_FILE: &str = "lootr-server.conf";
pub const DEFAULT_CONFIG: &str = "# Durations in server ticks. Zero disables the timer.
# A timer starts when the container is first opened.
refresh_ticks = 0
decay_ticks = 0
# Upstream Lootr powers a comparator on a private container by default.
power_comparators = true
";

const REFRESH_AT: &str = "lootr_refresh_at";
const DECAY_AT: &str = "lootr_decay_at";
const GENERATION: &str = "lootr_generation";

#[derive(Clone, Copy)]
pub struct Settings {
    refresh_ticks: i64,
    decay_ticks: i64,
    power_comparators: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            refresh_ticks: 0,
            decay_ticks: 0,
            power_comparators: true,
        }
    }
}

pub enum Visit {
    Ready,
    Changed,
    Decayed,
}

impl Settings {
    pub fn parse(input: &str) -> Option<Self> {
        let mut refresh = None;
        let mut decay = None;
        let mut power_comparators = None;
        for line in input.lines() {
            let line = line.split('#').next()?.trim();
            if line.is_empty() {
                continue;
            }
            let (key, value) = line.split_once('=')?;
            if key.trim() == "power_comparators" {
                let enabled = match value.trim() {
                    "true" => true,
                    "false" => false,
                    _ => return None,
                };
                if power_comparators.replace(enabled).is_some() {
                    return None;
                }
                continue;
            }
            let setting = match key.trim() {
                "refresh_ticks" => &mut refresh,
                "decay_ticks" => &mut decay,
                _ => return None,
            };
            let ticks = i64::from(value.trim().parse::<u32>().ok()?);
            if setting.replace(ticks).is_some() {
                return None;
            }
        }
        Some(Self {
            refresh_ticks: refresh.unwrap_or_default(),
            decay_ticks: decay.unwrap_or_default(),
            power_comparators: power_comparators.unwrap_or(true),
        })
    }

    pub fn power_comparators(self) -> bool {
        self.power_comparators
    }

    pub fn visit(self, data: &mut Compound, now: i64, start: bool) -> Visit {
        let decay_at = read_tick(data, DECAY_AT);
        if self.decay_ticks > 0 && decay_at.is_some_and(|at| now >= at) {
            return Visit::Decayed;
        }

        let refresh_at = read_tick(data, REFRESH_AT);
        let refreshed = self.refresh_ticks > 0 && refresh_at.is_some_and(|at| now >= at);
        let mut changed = refreshed;
        if refreshed {
            crate::storage::clear_inventories(data);
            let next = generation(data).wrapping_add(1);
            data.insert(GENERATION.into(), Tag::Long(next));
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

pub fn generation(data: &Compound) -> i64 {
    read_tick(data, GENERATION).unwrap_or_default()
}

pub fn advance_generation(data: &mut Compound) {
    data.insert(
        GENERATION.into(),
        Tag::Long(generation(data).wrapping_add(1)),
    );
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

fn set_deadline(data: &mut Compound, field: &str, now: i64, ticks: i64) {
    data.insert(field.into(), Tag::Long(now.saturating_add(ticks)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refresh_clears_claims_and_decay_takes_precedence() {
        let settings = Settings::parse("refresh_ticks = 10\ndecay_ticks = 20").unwrap();
        let mut data = Compound::new();
        data.insert(
            "lootr_player_00000000000000000000000000000001".into(),
            Tag::Compound(Compound::new()),
        );
        assert!(matches!(
            settings.visit(&mut data, 100, true),
            Visit::Changed
        ));
        assert!(matches!(
            settings.visit(&mut data, 109, false),
            Visit::Ready
        ));
        assert!(crate::storage::has_inventory(&data, 1));
        assert!(matches!(
            settings.visit(&mut data, 110, true),
            Visit::Changed
        ));
        assert_eq!(generation(&data), 1);
        assert!(!crate::storage::has_inventory(&data, 1));
        assert!(matches!(
            settings.visit(&mut data, 120, true),
            Visit::Decayed
        ));
        assert_eq!(generation(&data), 1);
    }

    #[test]
    fn config_defaults_to_disabled_and_refuses_invalid_durations() {
        let mut data = Compound::new();
        let settings = Settings::parse(DEFAULT_CONFIG).unwrap();
        assert!(matches!(settings.visit(&mut data, 1, true), Visit::Ready));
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
}
