//! Sparse opt-in hints sourced from loaded holders, with no public claim data.
use crate::api::{Compound, Host, LevelRef, ServerHost};
use crate::{BARREL, CHEST, Container, SHULKER, TRAPPED_CHEST, claim_feedback, lifecycle, storage};
use std::sync::Mutex;

const INTERVAL: i64 = 20;
const GROUPS: i64 = 4;
const MAX_CANDIDATES: usize = 64;

#[derive(Default)]
pub(crate) struct Queue(Mutex<Vec<(Container, i64)>>);

fn phase([x, y, z]: [i32; 3]) -> i64 {
    // Stagger crowded rows of holders. Use i64 so full coordinate bounds are safe.
    let zig = |n: i32| i64::from(n) ^ (i64::from(n) >> 2);
    (zig(x) ^ zig(y) ^ zig(z)).rem_euclid(GROUPS) * INTERVAL
}

impl Queue {
    pub(crate) fn offer(&self, holder: Container, now: i64) {
        if phase(holder.pos) != now.rem_euclid(GROUPS * INTERVAL) {
            return;
        }
        let mut queued = self.0.lock().unwrap();
        queued.retain(|(entry, tick)| entry.level != holder.level || *tick == now);
        if queued.len() < MAX_CANDIDATES && !queued.contains(&(holder, now)) {
            queued.push((holder, now));
        }
    }

    fn drain(&self, level: LevelRef, now: i64) -> Vec<Container> {
        let mut queued = self.0.lock().unwrap();
        queued
            .extract_if(.., |(holder, _)| holder.level == level)
            .filter_map(|(holder, tick)| (tick == now).then_some(holder))
            .collect()
    }

    pub(crate) fn unload(&self, dimension: &str) {
        self.0
            .lock()
            .unwrap()
            .retain(|(holder, _)| holder.level.dimension_id() != dimension);
    }

    pub(crate) fn flush(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        now: i64,
        enabled: bool,
    ) {
        let holders = self.drain(level, now);
        if !enabled || holders.is_empty() {
            return;
        }
        let Some(players) = level.online_players(host) else {
            return;
        };
        let players: Vec<_> = players
            .into_iter()
            .filter(|player| player.is_spectator(host) == Some(false))
            .filter_map(|player| player.entity().position(host).map(|at| (player, at)))
            .collect();
        let candidates: Vec<_> = holders
            .into_iter()
            .filter(|holder| {
                players
                    .iter()
                    .any(|(_, at)| claim_feedback::in_range(*at, holder.pos))
                    && host.block_entity_identity(level, holder.pos) == Some(holder.entity)
                    && is_holder(host, level.dimension_id(), holder.pos)
            })
            .filter_map(|holder| {
                let data = holder.entity.data(host)?;
                storage::table(&data, storage::TABLE)?;
                if lifecycle::deadlines(&data).1.is_some_and(|at| at <= now) {
                    return None;
                }
                Some((holder.pos, data))
            })
            .collect();

        for (player, at) in players {
            if let Some(pos) = select(&candidates, player.uuid(), at) {
                claim_feedback::send_cue(
                    host,
                    player,
                    level.dimension_id(),
                    pos,
                    claim_feedback::Cue::Unopened,
                );
            }
        }
    }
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

fn select(candidates: &[([i32; 3], Compound)], player: u128, at: [f64; 3]) -> Option<[i32; 3]> {
    candidates
        .iter()
        .filter(|(pos, data)| {
            claim_feedback::in_range(at, *pos) && storage::unclaimed_for_cue(data, player)
        })
        .map(|(pos, _)| {
            let distance = at
                .into_iter()
                .zip(crate::center(*pos))
                .map(|(a, b)| (a - b).powi(2))
                .sum::<f64>();
            (*pos, distance)
        })
        .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)))
        .map(|(pos, _)| pos)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{Tag, testing::FakeHost};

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
        assert_eq!(select(&candidates, 11, at), None);
        assert_eq!(select(&candidates, 12, at), Some(nearest));
        assert_eq!(select(&candidates, 12, [0.0, f64::NAN, 0.0]), None);
        assert_eq!(candidates, before);

        let mut refreshed = candidates;
        assert!(storage::remove_inventory(&mut refreshed[2].1, 11));
        assert_eq!(select(&refreshed, 11, at), Some(nearest));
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
        for x in 0..1000 {
            let pos = [x, 64, 0];
            host.level.block_entity(pos);
            let holder = Container {
                level,
                pos,
                entity: host.block_entity(level, pos).unwrap(),
            };
            queue.offer(holder, 0);
            if phase(pos) == 0 && chosen.is_none() {
                chosen = Some(holder);
                queue.offer(holder, 0);
            }
        }
        let chosen = chosen.unwrap();
        let ready = queue.drain(level, 0);
        assert_eq!(ready.len(), MAX_CANDIDATES);
        assert_eq!(ready.iter().filter(|&&entry| entry == chosen).count(), 1);
        assert!(ready.iter().all(|entry| phase(entry.pos) == 0));

        queue.offer(chosen, 0);
        assert!(queue.drain(level, 1).is_empty());
        queue.offer(chosen, 80);
        queue.unload(level.dimension_id());
        assert!(queue.drain(level, 80).is_empty());
    }

    #[test]
    fn server_preference_is_opt_in_and_strict() {
        assert!(
            !lifecycle::Settings::parse("")
                .unwrap()
                .ambient_unopened_particles
        );
        assert!(
            lifecycle::Settings::parse("ambient_unopened_particles = true")
                .unwrap()
                .ambient_unopened_particles
        );
        assert!(lifecycle::Settings::parse("ambient_unopened_particles = on").is_none());
        assert!(
            lifecycle::Settings::parse(
                "ambient_unopened_particles = true\nambient_unopened_particles = false"
            )
            .is_none()
        );
    }
}
