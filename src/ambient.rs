//! Sparse opt-in hints sourced from loaded holders, with no public claim data.
use crate::api::{Compound, Host, LevelRef, PlayerRef, ServerHost};
use crate::claim_feedback::Cue;
use crate::{BARREL, CHEST, Container, SHULKER, TRAPPED_CHEST, claim_feedback, lifecycle, storage};
use std::{collections::HashMap, sync::Mutex};

const INTERVAL: i64 = 20;
const GROUPS: i64 = 4;
const MAX_CANDIDATES_PER_VIEWER: usize = 64;

#[derive(Clone, Copy)]
pub(crate) struct Policy {
    pub unopened: bool,
    pub timers: bool,
    pub refresh_enabled: bool,
    pub decay_enabled: bool,
}

impl Policy {
    pub(crate) fn enabled(self) -> bool {
        self.unopened || (self.timers && (self.refresh_enabled || self.decay_enabled))
    }

    fn for_viewer(self, host: &dyn Host, data: &Compound, player: u128, now: i64) -> Option<Cue> {
        let (refresh, decay) = lifecycle::deadlines(data);
        // A retained holder with an enabled but overdue decay is no longer
        // shown as a fresh lot or a running timer. Disabled saved deadlines
        // are inert and should not mask an otherwise valid visual cue.
        if self.decay_enabled && decay.is_some_and(|at| at <= now) {
            return None;
        }
        if self.timers {
            let decay = decay.filter(|&at| self.decay_enabled && at > now);
            let refresh = refresh.filter(|&at| {
                // A present unreadable generation makes refresh ineligible.
                // Match that public guard without inspecting other owners.
                self.refresh_enabled
                    && at > now
                    && lifecycle::generation_is_readable(data)
                    && storage::resettable_claim(host, data, player) == Ok(true)
            });
            match (decay, refresh) {
                (Some(d), Some(r)) if r < d => return Some(Cue::Refresh),
                (Some(_), _) => return Some(Cue::Decay),
                (None, Some(_)) => return Some(Cue::Refresh),
                (None, None) => {}
            }
        }
        (self.unopened && storage::unclaimed_for_cue(data, player)).then_some(Cue::Unopened)
    }
}

#[derive(Default)]
pub(crate) struct Queue(Mutex<HashMap<LevelRef, Frame>>);

struct Frame {
    tick: i64,
    viewers: HashMap<u128, Nearby>,
}

struct Nearby {
    at: [f64; 3],
    holders: Vec<Container>,
}

fn phase([x, y, z]: [i32; 3]) -> i64 {
    // Stagger crowded rows of holders. Use i64 so full coordinate bounds are safe.
    let zig = |n: i32| i64::from(n) ^ (i64::from(n) >> 2);
    (zig(x) ^ zig(y) ^ zig(z)).rem_euclid(GROUPS) * INTERVAL
}

impl Queue {
    pub(crate) fn offer(&self, host: &dyn Host, holder: Container, now: i64) {
        self.offer_with_viewers(holder, now, || {
            viewers_in_level(host, holder.level)
                .into_iter()
                .map(|(player, at)| (player.uuid(), at))
                .collect()
        });
    }

    fn offer_with_viewers(
        &self,
        holder: Container,
        now: i64,
        viewers: impl FnOnce() -> Vec<(u128, [f64; 3])>,
    ) {
        if phase(holder.pos) != now.rem_euclid(GROUPS * INTERVAL) {
            return;
        }
        let mut queued = self.0.lock().unwrap();
        if queued
            .get(&holder.level)
            .is_none_or(|frame| frame.tick != now)
        {
            // Take one position snapshot per level and tick. A dense
            // group around one player cannot exhaust another's budget.
            queued.insert(
                holder.level,
                Frame {
                    tick: now,
                    viewers: viewers()
                        .into_iter()
                        .map(|(uuid, at)| {
                            (
                                uuid,
                                Nearby {
                                    at,
                                    holders: Vec::new(),
                                },
                            )
                        })
                        .collect(),
                },
            );
        }
        let frame = queued.get_mut(&holder.level).unwrap();
        for nearby in frame.viewers.values_mut() {
            if nearby.holders.len() < MAX_CANDIDATES_PER_VIEWER
                && claim_feedback::in_range(nearby.at, holder.pos)
                && !nearby.holders.contains(&holder)
            {
                nearby.holders.push(holder);
            }
        }
    }

    fn drain(&self, level: LevelRef, now: i64) -> HashMap<u128, Nearby> {
        self.0
            .lock()
            .unwrap()
            .remove(&level)
            .filter(|frame| frame.tick == now)
            .map(|frame| frame.viewers)
            .unwrap_or_default()
    }

    pub(crate) fn unload(&self, dimension: &str) {
        self.0
            .lock()
            .unwrap()
            .retain(|level, _| level.dimension_id() != dimension);
    }

    pub(crate) fn flush(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        now: i64,
        policy: Policy,
    ) {
        let viewers = self.drain(level, now);
        if !policy.enabled() || viewers.values().all(|nearby| nearby.holders.is_empty()) {
            return;
        }
        // A holder shared by many viewers needs only one live validation
        // and NBT read. Never reuse data across block-entity identities.
        let mut cache = HashMap::new();
        for (player, at) in viewers_in_level(host, level) {
            let Some(nearby) = viewers.get(&player.uuid()) else {
                continue;
            };
            for &holder in &nearby.holders {
                if !claim_feedback::in_range(at, holder.pos) {
                    continue;
                }
                cache.entry(holder).or_insert_with(|| {
                    if host.block_entity_identity(level, holder.pos) != Some(holder.entity)
                        || !is_holder(host, level.dimension_id(), holder.pos)
                    {
                        return None;
                    }
                    let data = holder.entity.data(host)?;
                    storage::table(&data, storage::TABLE)?;
                    Some(data)
                });
            }
            let candidates = nearby
                .holders
                .iter()
                .filter_map(|holder| Some((holder.pos, cache.get(holder)?.as_ref()?)));
            if let Some((pos, cue)) = select(host, candidates, player.uuid(), at, now, policy) {
                claim_feedback::send_cue(host, player, level.dimension_id(), pos, cue);
            }
        }
    }
}

fn viewers_in_level(host: &dyn Host, level: LevelRef) -> Vec<(PlayerRef, [f64; 3])> {
    level
        .online_players(host)
        .unwrap_or_default()
        .into_iter()
        .filter(|player| player.is_spectator(host) == Some(false))
        .filter_map(|player| player.entity().position(host).map(|at| (player, at)))
        .collect()
}

pub(crate) fn is_holder(host: &dyn Host, dimension: &str, pos: [i32; 3]) -> bool {
    host.level(dimension)
        .and_then(|level| level.block(host, pos))
        .is_some_and(|block| {
            matches!(
                block.id(host).as_str(),
                CHEST | TRAPPED_CHEST | BARREL | SHULKER
            )
        })
}

fn select<'a>(
    host: &dyn Host,
    candidates: impl Iterator<Item = ([i32; 3], &'a Compound)>,
    player: u128,
    at: [f64; 3],
    now: i64,
    policy: Policy,
) -> Option<([i32; 3], Cue)> {
    candidates
        .filter(|(pos, _)| claim_feedback::in_range(at, *pos))
        .filter_map(|(pos, data)| {
            let cue = policy.for_viewer(host, data, player, now)?;
            let distance = at
                .into_iter()
                .zip(crate::center(pos))
                .map(|(a, b)| (a - b).powi(2))
                .sum::<f64>();
            Some((pos, distance, cue))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)))
        .map(|(pos, _, cue)| (pos, cue))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{Tag, testing::FakeHost};

    fn choose(
        candidates: &[([i32; 3], Compound)],
        player: u128,
        at: [f64; 3],
        policy: Policy,
    ) -> Option<([i32; 3], Cue)> {
        select(
            &FakeHost::new(),
            candidates.iter().map(|(pos, data)| (*pos, data)),
            player,
            at,
            0,
            policy,
        )
    }

    #[test]
    fn a_nearby_hint_uses_only_the_receiving_players_claim_and_never_reveals_items() {
        let host = FakeHost::new();
        let nearest = [0, 64, 0];
        let next = [2, 64, 0];
        let far = [50, 64, 0];
        let at = [0.5, 64.5, 0.5];
        let mut depleted = Compound::new();
        storage::set_inventory(&host, &mut depleted, 11, &[]).unwrap();
        // Alias-only and unreadable data for this owner are not proof they
        // are unclaimed. They do not affect a different person's cue.
        let alias = Compound::from([(
            "lootr_player_0000000000000000000000000000000B".into(),
            Tag::Int(1),
        )]);
        let candidates = [(far, Compound::new()), (next, alias), (nearest, depleted)];
        let before = candidates.clone();
        let policy = lifecycle::Settings::parse("ambient_unopened_particles=true")
            .unwrap()
            .ambient_policy();
        assert_eq!(choose(&candidates, 11, at, policy), None);
        assert_eq!(
            choose(&candidates, 12, at, policy),
            Some((nearest, Cue::Unopened))
        );
        assert_eq!(choose(&candidates, 12, [0.0, f64::NAN, 0.0], policy), None);
        assert_eq!(candidates, before);

        let mut refreshed = candidates;
        assert_eq!(
            storage::reset_owned_claim(&host, &mut refreshed[2].1, 11),
            storage::TargetedReset::Removed
        );
        assert_eq!(
            choose(&refreshed, 11, at, policy),
            Some((nearest, Cue::Unopened))
        );
    }

    #[test]
    fn equidistant_holders_choose_the_same_visible_cue_regardless_of_tick_order() {
        let left = [-1, 64, 0];
        let right = [1, 64, 0];
        let at = [0.5, 64.5, 0.5];
        let policy = lifecycle::Settings::parse("ambient_unopened_particles=true")
            .unwrap()
            .ambient_policy();
        let mut candidates = [(right, Compound::new()), (left, Compound::new())];
        assert_eq!(
            choose(&candidates, 11, at, policy),
            Some((left, Cue::Unopened))
        );
        candidates.reverse();
        assert_eq!(
            choose(&candidates, 11, at, policy),
            Some((left, Cue::Unopened))
        );
        storage::set_inventory(&FakeHost::new(), &mut candidates[0].1, 11, &[]).unwrap();
        assert_eq!(
            choose(&candidates, 11, at, policy),
            Some((right, Cue::Unopened))
        );
        assert_eq!(
            choose(&candidates, 12, at, policy),
            Some((left, Cue::Unopened))
        );
    }

    #[test]
    fn timer_hints_respect_viewer_claims_earliest_deadlines_and_disabled_timers() {
        let host = FakeHost::new();
        let mut data = Compound::new();
        storage::set_inventory(&host, &mut data, 11, &[]).unwrap();
        data.insert(
            "lootr_player_0000000000000000000000000000000c".into(),
            Tag::Int(5),
        );
        data.insert(
            "lootr_player_0000000000000000000000000000000B".into(),
            Tag::Int(1),
        );
        let settings = lifecycle::Settings::parse(
            "refresh_ticks=300\ndecay_ticks=400\nambient_timer_particles=true\nambient_unopened_particles=true",
        ).unwrap();
        let policy = settings.ambient_policy();
        settings.schedule(&mut data, lifecycle::Timer::Refresh, 100);
        assert_eq!(
            policy.for_viewer(&host, &data, 11, 150),
            None,
            "ambiguous claimant"
        );
        data.remove(&"lootr_player_0000000000000000000000000000000B".into());
        assert_eq!(policy.for_viewer(&host, &data, 11, 150), Some(Cue::Refresh));
        assert_eq!(
            policy.for_viewer(&host, &data, 12, 150),
            None,
            "unreadable owner marker"
        );
        assert_eq!(
            policy.for_viewer(&host, &data, 13, 150),
            Some(Cue::Unopened)
        );
        let mut malformed = data.clone();
        malformed.insert(
            "lootr_player_0000000000000000000000000000000b".into(),
            Tag::compound([(
                "27",
                Tag::compound([
                    ("id", Tag::String("minecraft:emerald".into())),
                    ("count", Tag::Int(1)),
                ]),
            )]),
        );
        let original = malformed.clone();
        assert_eq!(policy.for_viewer(&host, &malformed, 11, 150), None);
        assert_eq!(
            policy.for_viewer(&host, &malformed, 13, 150),
            Some(Cue::Unopened)
        );
        assert_eq!(malformed, original);

        settings.schedule(&mut data, lifecycle::Timer::Decay, 100);
        let before = data.clone();
        assert_eq!(policy.for_viewer(&host, &data, 11, 150), Some(Cue::Refresh));
        assert_eq!(policy.for_viewer(&host, &data, 12, 150), Some(Cue::Decay));
        assert_eq!(policy.for_viewer(&host, &data, 13, 150), Some(Cue::Decay));
        assert_eq!(
            policy.for_viewer(&host, &data, 11, 400),
            Some(Cue::Decay),
            "refresh due"
        );
        assert_eq!(
            policy.for_viewer(&host, &data, 11, 500),
            None,
            "decay overdue"
        );
        assert_eq!(data, before);

        data.insert("lootr_refresh_at".into(), Tag::Long(500));
        assert_eq!(
            policy.for_viewer(&host, &data, 11, 150),
            Some(Cue::Decay),
            "tie"
        );
        let paused = lifecycle::Settings::parse(
            "ambient_timer_particles=true\nambient_unopened_particles=true",
        )
        .unwrap()
        .ambient_policy();
        assert_eq!(
            paused.for_viewer(&host, &data, 13, 600),
            Some(Cue::Unopened)
        );
        assert_eq!(paused.for_viewer(&host, &data, 11, 150), None);
        let visual_off = lifecycle::Settings::parse("refresh_ticks=300\ndecay_ticks=400")
            .unwrap()
            .ambient_policy();
        assert_eq!(visual_off.for_viewer(&host, &data, 11, 150), None);
    }

    #[test]
    fn unreadable_generation_suppresses_only_the_refresh_hint() {
        let host = FakeHost::new();
        let mut data = Compound::from([("lootr_refresh_at".into(), Tag::Long(150))]);
        for owner in [11, 12] {
            storage::set_inventory(&host, &mut data, owner, &[]).unwrap();
        }
        let policy = Policy {
            unopened: true,
            timers: true,
            refresh_enabled: true,
            decay_enabled: true,
        };
        // Missing generations in old saves are still supported.
        assert_eq!(policy.for_viewer(&host, &data, 11, 50), Some(Cue::Refresh));
        for invalid in [Tag::Int(42), Tag::String("future-data".into())] {
            data.insert("lootr_generation".into(), invalid);
            let before = data.clone();
            for owner in [11, 12] {
                assert_eq!(policy.for_viewer(&host, &data, owner, 50), None);
            }
            assert_eq!(policy.for_viewer(&host, &data, 13, 50), Some(Cue::Unopened));
            assert_eq!(data, before);
        }
        // Restore only the generation. Neither the deadline nor either
        // viewer's claim needs to be rewritten for their hints to return.
        data.insert("lootr_generation".into(), Tag::Long(42));
        assert_eq!(policy.for_viewer(&host, &data, 11, 50), Some(Cue::Refresh));
        assert_eq!(policy.for_viewer(&host, &data, 12, 50), Some(Cue::Refresh));
        assert_eq!(policy.for_viewer(&host, &data, 13, 50), Some(Cue::Unopened));
    }

    #[test]
    fn queue_is_staggered_bounded_and_discards_old_or_unloaded_candidates() {
        use crate::api::prelude::BlockEntitiesHost;
        let mut host = FakeHost::new();
        let level = host.level.level();
        let queue = Queue::default();
        let mut chosen = None;
        let pos = [1, 64, 0];
        assert_ne!(phase(pos), phase([0, 64, 0]));
        let positions =
            (-5..=5).flat_map(|x| (59..=69).flat_map(move |y| (-5..=5).map(move |z| [x, y, z])));
        let viewers = || vec![(11, crate::center([0, 64, 0]))];
        for pos in positions {
            host.level.block_entity(pos);
            let holder = Container {
                level,
                pos,
                entity: host.block_entity(level, pos).unwrap(),
            };
            queue.offer_with_viewers(holder, 0, viewers);
            if phase(pos) == 0 && claim_feedback::in_range(viewers()[0].1, pos) && chosen.is_none()
            {
                chosen = Some(holder);
                queue.offer_with_viewers(holder, 0, viewers);
            }
        }
        let chosen = chosen.unwrap();
        let mut other = FakeHost::new();
        other.level = crate::api::testing::FakeLevel::new("minecraft:the_nether");
        let other_level = other.level.level();
        other.level.block_entity(chosen.pos);
        let other_holder = Container {
            level: other_level,
            entity: other.block_entity(other_level, chosen.pos).unwrap(),
            pos: chosen.pos,
        };
        queue.offer_with_viewers(other_holder, 0, viewers);
        let other_ready = queue.drain(other_level, 0);
        assert_eq!(other_ready[&11].holders, [other_holder]);
        let drained = queue.drain(level, 0);
        let ready = &drained[&11].holders;
        assert_eq!(ready.len(), MAX_CANDIDATES_PER_VIEWER);
        assert_eq!(ready.iter().filter(|&&entry| entry == chosen).count(), 1);
        assert!(ready.iter().all(|entry| phase(entry.pos) == 0));

        queue.offer_with_viewers(chosen, 0, viewers);
        assert!(queue.drain(level, 1).is_empty());
        queue.offer_with_viewers(chosen, 80, viewers);
        queue.unload(level.dimension_id());
        assert!(queue.drain(level, 80).is_empty());
    }

    #[test]
    fn out_of_range_holders_do_not_starve_a_nearby_viewer() {
        use crate::api::prelude::BlockEntitiesHost;
        use std::cell::Cell;
        let mut host = FakeHost::new();
        let level = host.level.level();
        let queue = Queue::default();
        let nearby = [0, 64, 0];
        let now = phase(nearby);
        let scans = Cell::new(0);
        let viewers = || {
            scans.set(scans.get() + 1);
            vec![(11, crate::center(nearby))]
        };
        let mut sampled = 0;
        for x in 100..1000 {
            let pos = [x, 64, 0];
            if phase(pos) != now {
                continue;
            }
            host.level.block_entity(pos);
            queue.offer_with_viewers(
                Container {
                    level,
                    pos,
                    entity: host.block_entity(level, pos).unwrap(),
                },
                now,
                viewers,
            );
            sampled += 1;
        }
        assert!(sampled > MAX_CANDIDATES_PER_VIEWER);
        host.level.block_entity(nearby);
        let target = Container {
            level,
            pos: nearby,
            entity: host.block_entity(level, nearby).unwrap(),
        };
        queue.offer_with_viewers(target, now, viewers);
        let eligible = queue.drain(level, now);
        assert_eq!(eligible[&11].holders, [target]);
        assert_eq!(scans.get(), 1);
    }

    #[test]
    fn one_viewers_crowd_cannot_starve_the_other_viewers_holder() {
        use crate::api::prelude::BlockEntitiesHost;
        let mut host = FakeHost::new();
        let level = host.level.level();
        let queue = Queue::default();
        let a = [0, 64, 0];
        let b = [64, 64, 0];
        let now = phase(b);
        let viewers = || vec![(11, crate::center(a)), (22, crate::center(b))];
        let mut local = Vec::new();
        for x in -5..=5 {
            for y in 59..=69 {
                for z in -5..=5 {
                    let pos = [x, y, z];
                    if phase(pos) != now || !claim_feedback::in_range(viewers()[0].1, pos) {
                        continue;
                    }
                    host.level.block_entity(pos);
                    let holder = Container {
                        level,
                        pos,
                        entity: host.block_entity(level, pos).unwrap(),
                    };
                    local.push(holder);
                    queue.offer_with_viewers(holder, now, viewers);
                }
            }
        }
        assert!(local.len() > MAX_CANDIDATES_PER_VIEWER);
        host.level.block_entity(b);
        let target = Container {
            level,
            pos: b,
            entity: host.block_entity(level, b).unwrap(),
        };
        queue.offer_with_viewers(target, now, viewers);
        let ready = queue.drain(level, now);
        assert_eq!(ready[&11].holders, local[..MAX_CANDIDATES_PER_VIEWER]);
        assert_eq!(ready[&22].holders, [target]);
    }

    #[test]
    fn server_preferences_are_opt_in_and_strict() {
        let parse = lifecycle::Settings::parse;
        assert!(!parse("").unwrap().ambient_policy().enabled());
        assert!(
            parse("ambient_unopened_particles=true")
                .unwrap()
                .ambient_policy()
                .enabled()
        );
        assert!(
            !parse("ambient_timer_particles=true")
                .unwrap()
                .ambient_policy()
                .enabled()
        );
        assert!(
            parse("ambient_timer_particles=true\ndecay_ticks=1")
                .unwrap()
                .ambient_policy()
                .enabled()
        );
        for key in ["ambient_unopened_particles", "ambient_timer_particles"] {
            assert!(parse(&format!("{key}=on")).is_none());
            assert!(parse(&format!("{key}=true\n{key}=false")).is_none());
        }
    }
}
