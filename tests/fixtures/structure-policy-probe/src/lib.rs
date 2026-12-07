#![forbid(unsafe_code)]

use mod_api as api;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

const COMMAND: &str = "lootr-structure-policy-probe";
const TABLE: &str = "minecraft:chests/buried_treasure";
const OVERWORLD: &str = "minecraft:overworld";
const CONTROL_Y: i32 = 150;
const TREASURE_HEIGHT: std::ops::RangeInclusive<i32> = -64..=100;

fn target(dimension: &str, [x, y, z]: [i32; 3]) -> bool {
    dimension == OVERWORLD && x == 9 && z == 9 && (y == CONTROL_Y || TREASURE_HEIGHT.contains(&y))
}

fn pending(host: &dyn api::ServerHost, level: api::LevelRef, pos: [i32; 3]) -> bool {
    let Some(data) = host.block_entity(level, pos).and_then(|be| be.data(host)) else {
        return false;
    };
    matches!(data.get(&"LootTable".into()), Some(api::Tag::String(id)) if id.to_string_lossy() == TABLE)
}

fn may_probe(permission: u8, enabled: impl FnOnce() -> bool) -> bool {
    permission >= 2 && enabled()
}

fn report(host: &dyn api::ServerHost, event: &api::RunModCommandEvent<'_>) -> Option<&'static str> {
    let api::CommandArgumentValue::BlockPos(pos) = event.command.argument("pos")? else {
        return None;
    };
    let level = host.level(host.dimension())?;
    if level.dimension() != event.command.dimension
        || !target(level.dimension_id(), *pos)
        || !level.is_loaded(host, *pos)
        || !pending(host, level, *pos)
    {
        return None;
    }
    Some("Lootr structure probe pending=true (table only).")
}

#[derive(Default)]
struct StructurePolicyProbe {
    observe_fixture: AtomicBool,
}

#[api::horizon_mod]
impl api::Hooks for StructurePolicyProbe {
    fn chunk_load(&self, host: &mut dyn api::ServerHost, event: &mut api::ChunkLoadEvent<'_>) {
        if event.dimension != OVERWORLD || event.chunk != [0, 0] || !host.game_tests_enabled() {
            return;
        }
        let Some(level) = host
            .level(host.dimension())
            .filter(|l| l.dimension_id() == OVERWORLD)
        else {
            return;
        };
        // Arm even when a previous process already consumed the natural
        // chest. A quiet restart log is only evidence if the listener was
        // active, and the fixture remains limited to one column and table.
        self.observe_fixture.store(true, Relaxed);
        eprintln!("Lootr structure probe armed chunk=0 0 new={}", event.new);
        for pos in TREASURE_HEIGHT.map(|y| [9, y, 9]) {
            if pending(host, level, pos) {
                eprintln!(
                    "Lootr structure probe chunk new={} pending=true pos=9 {} 9",
                    event.new, pos[1]
                );
                break;
            }
        }
    }

    fn server_stopped(&self, _: &mut dyn api::ServerHost, _: &mut api::ServerStoppedEvent) {
        self.observe_fixture.store(false, Relaxed);
    }

    fn container_loot_filled(
        &self,
        level: &dyn api::LevelHost,
        event: &mut api::ContainerLootFilledEvent<'_>,
    ) {
        let Some(pos) = event.context.block else {
            return;
        };
        if !self.observe_fixture.load(Relaxed)
            || !target(event.context.dimension, pos)
            || event.context.table != TABLE
        {
            return;
        }
        let chest = level
            .block_state(pos)
            .and_then(|state| level.state_block(state))
            == Some("minecraft:chest");
        let count = match event.drops.as_slice() {
            [one] => one.count(),
            _ => 0,
        };
        eprintln!(
            "Lootr structure probe roll pos=9 {} 9 vanilla={chest} opener={} single_count={count}",
            pos[1],
            event.context.opener.is_some()
        );
        // Observe the existing list only. Do not edit it or add any item.
    }

    fn register_commands(
        &self,
        _: &mut dyn api::ServerHost,
        event: &mut api::RegisterCommandsEvent<'_>,
    ) {
        event.commands.push(api::Command::op(
            "lootr-structure-policy-probe <pos:block_pos>",
            2,
        ));
    }

    fn run_mod_command(
        &self,
        host: &mut dyn api::ServerHost,
        event: &mut api::RunModCommandEvent<'_>,
    ) -> api::Flow {
        if event.command.literals != [COMMAND] {
            return api::Flow::Continue;
        }
        let message = if may_probe(event.source.permission().level(), || {
            host.game_tests_enabled()
        }) {
            report(host, event).unwrap_or("Lootr structure probe fixture is unavailable.")
        } else {
            "Lootr structure probe requires operator level 2 and --game-tests."
        };
        let _ = host.commands().feedback(api::Text::literal(message));
        api::Flow::Cancel
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixture_ignores_other_columns_heights_and_dimensions() {
        assert!(target(OVERWORLD, [9, -64, 9]));
        assert!(target(OVERWORLD, [9, 100, 9]));
        assert!(target(OVERWORLD, [9, CONTROL_Y, 9]));
        for pos in [
            [9, -65, 9],
            [9, 101, 9],
            [9, 151, 9],
            [8, 60, 9],
            [9, 60, 10],
        ] {
            assert!(!target(OVERWORLD, pos));
        }
        assert!(!target("minecraft:the_nether", [9, 60, 9]));
    }

    #[test]
    fn refuses_normal_worlds_and_unprivileged_operators() {
        for permission in [0, 1] {
            assert!(!may_probe(permission, || panic!(
                "must refuse before host lookup"
            )));
        }
        assert!(!may_probe(2, || false));
        assert!(may_probe(2, || true));
    }
}
