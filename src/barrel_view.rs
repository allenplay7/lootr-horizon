//! Public viewer occupancy only. The claim-specific models are selected at draw time.
use crate::{BARREL, Container, MenuSessions, api};
use api::{BlockUpdateFlags, HostBlockStates, LevelRef, ServerHost};
use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Default)]
pub(crate) struct BarrelView(Mutex<HashMap<LevelRef, Vec<Container>>>);

fn changed(open: &str, viewed: bool) -> Option<&'static str> {
    match (open, viewed) {
        ("false", true) => Some("true"),
        ("true", false) => Some("false"),
        _ => None,
    }
}

fn has_live_viewer(
    menus: &MenuSessions,
    barrel: Container,
    window_exists: impl Fn(u128, i32) -> bool,
) -> bool {
    let viewers: Vec<_> = menus
        .lock()
        .unwrap()
        .iter()
        .filter(|(_, session)| session.redstone_live && session.container == barrel)
        .map(|(&uuid, session)| (uuid, session.window))
        .collect();
    viewers
        .into_iter()
        .any(|(uuid, window)| window_exists(uuid, window))
}

fn desired(host: &dyn ServerHost, menus: &MenuSessions, barrel: Container) -> Option<&'static str> {
    let open = barrel.level.block_property(host, barrel.pos, "open")?;
    changed(
        &open,
        has_live_viewer(menus, barrel, |uuid, window| {
            host.menu(uuid, window).is_some()
        }),
    )
}

impl BarrelView {
    pub(crate) fn observe(
        &self,
        host: &dyn ServerHost,
        menus: &MenuSessions,
        level: LevelRef,
        pos: [i32; 3],
    ) {
        if level.block(host, pos).is_none_or(|b| b.id(host) != BARREL) {
            return;
        }
        // The host is temporarily ticking the entity out of the level map.
        let Some(entity) = host.block_entity_identity(level, pos) else {
            return;
        };
        let barrel = Container { entity, level, pos };
        if desired(host, menus, barrel).is_some() {
            self.0
                .lock()
                .unwrap()
                .entry(level)
                .or_default()
                .push(barrel);
        }
    }

    pub(crate) fn flush(&self, host: &mut dyn ServerHost, menus: &MenuSessions, level: LevelRef) {
        let ready = self.0.lock().unwrap().remove(&level).unwrap_or_default();
        for barrel in ready {
            // A decay, menu close, or replacement can occur before the post tick.
            if host.block_entity_identity(level, barrel.pos) != Some(barrel.entity)
                || level
                    .block(host, barrel.pos)
                    .is_none_or(|b| b.id(host) != BARREL)
            {
                continue;
            }
            if let Some(open) = desired(host, menus, barrel)
                && let Some(state) = level.block_state(host, barrel.pos)
                && let Ok(state) = state.with(&host.block_states(), "open", open)
            {
                let _ = level.set_block(host, barrel.pos, state, BlockUpdateFlags::CLIENTS);
            }
        }
    }

    pub(crate) fn level_unload(&self, dimension: &str) {
        self.0
            .lock()
            .unwrap()
            .retain(|level, _| level.dimension_id() != dimension);
    }
}

#[cfg(test)]
mod tests {
    use super::changed;
    use serde_json::{Value, from_str};

    #[test]
    fn only_occupancy_edges_change_known_states() {
        assert_eq!(changed("false", true), Some("true"));
        assert_eq!(changed("true", true), None); // second viewer or first of two closes
        assert_eq!(changed("true", false), Some("false")); // last closes or loaded stale
        assert_eq!(changed("false", false), None);
        assert_eq!(changed("unknown", true), None);
    }

    #[test]
    fn only_a_live_window_for_the_exact_holder_counts() {
        use super::{Container, has_live_viewer};
        use crate::{
            Session,
            api::{
                prelude::BlockEntitiesHost,
                testing::{FakeHost, FakeLevel},
            },
        };
        use std::{
            collections::HashMap,
            sync::{Arc, Mutex},
        };
        let pos = [4, 100, 0];
        let mut world = FakeHost::new();
        world.level.block_entity(pos);
        let level = world.level.level();
        let barrel = Container {
            level,
            pos,
            entity: world.block_entity(level, pos).unwrap(),
        };
        let mut nether = FakeHost::new();
        nether.level = FakeLevel::new("minecraft:the_nether");
        nether.level.block_entity(pos);
        let other_level = nether.level.level();
        let other = Container {
            level: other_level,
            pos,
            entity: nether.block_entity(other_level, pos).unwrap(),
        };
        let active = Session {
            window: 5,
            generation: 0,
            container: barrel,
            redstone_live: true,
        };
        let menus = Arc::new(Mutex::new(HashMap::from([
            (1, active),
            (
                2,
                Session {
                    redstone_live: false,
                    ..active
                },
            ),
            (
                3,
                Session {
                    container: other,
                    ..active
                },
            ),
        ])));
        assert!(!has_live_viewer(&menus, barrel, |uuid, win| {
            (uuid == 1 && win == 9) || ([2, 3].contains(&uuid) && win == 5)
        }));
        assert!(has_live_viewer(&menus, barrel, |uuid, win| uuid == 1 && win == 5));
    }

    #[test]
    fn open_front_is_shared_without_overriding_the_private_sides() {
        let claimed: Value = from_str(include_str!(
            "../assets/lootr/models/block/lootr_barrel_claimed_open.json"
        ))
        .unwrap();
        let unclaimed: Value = from_str(include_str!(
            "../assets/lootr/models/block/lootr_barrel_unclaimed_open.json"
        ))
        .unwrap();
        assert_eq!(claimed["parent"], "lootr:block/lootr_barrel_claimed");
        assert_eq!(unclaimed["parent"], "lootr:block/lootr_barrel_unclaimed");
        for model in [claimed, unclaimed] {
            let textures = model["textures"].as_object().unwrap();
            assert_eq!(textures.len(), 1, "never override a viewer's side textures");
            assert_eq!(textures["front"], "minecraft:block/barrel_top_open");
        }
    }

    #[test]
    fn old_facing_only_states_default_closed_and_never_bake_private_geometry() {
        let block: Value = from_str(include_str!(
            "../data/lootr/horizon/block/lootr_barrel.json"
        ))
        .unwrap();
        assert_eq!(block["default_state"]["open"], "false");
        assert_eq!(block["state_properties"]["open"]["type"], "boolean");
        let world: Value = from_str(include_str!(
            "../assets/lootr/models/block/lootr_barrel_world.json"
        ))
        .unwrap();
        assert!(world.get("elements").is_none());
        let asset: Value = from_str(include_str!(
            "../assets/lootr/blockstates/lootr_barrel.json"
        ))
        .unwrap();
        let variants = asset["variants"].as_object().unwrap();
        assert_eq!(variants.len(), 12);
        for (facing, x, y) in [
            ("north", 0, 0),
            ("east", 0, 90),
            ("south", 0, 180),
            ("west", 0, 270),
            ("up", 270, 0),
            ("down", 90, 0),
        ] {
            let closed = &variants[&format!("facing={facing},open=false")];
            let open = &variants[&format!("facing={facing},open=true")];
            assert_eq!(closed, open);
            assert_eq!(closed["model"], "lootr:block/lootr_barrel_world");
            assert_eq!(closed["x"].as_i64().unwrap_or(0), x);
            assert_eq!(closed["y"].as_i64().unwrap_or(0), y);
        }
    }
}
