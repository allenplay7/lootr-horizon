#![forbid(unsafe_code)]

use mod_api as api;
use std::sync::Mutex;

mod brush_tick;

const COMMAND: &str = "lootr-archaeology-probe";
const REMOVALS: &str = "lootr-pot-removal-receipts";
const MARKER: [i32; 3] = [0, 100, 12];

fn brushable(id: &str) -> bool {
    matches!(
        id,
        "minecraft:suspicious_sand" | "minecraft:suspicious_gravel"
    )
}

fn probe_target(id: &str) -> bool {
    brushable(id) || matches!(id, "minecraft:decorated_pot" | "minecraft:chest")
}

fn fixture(dimension: &str, [x, y, z]: [i32; 3]) -> bool {
    dimension == "minecraft:overworld" && y == 100 && (0..16).contains(&x) && (0..16).contains(&z)
}

fn one_emerald<S: AsRef<str>>(drops: impl IntoIterator<Item = (S, u32)>) -> bool {
    let mut drops = drops.into_iter();
    drops
        .next()
        .is_some_and(|(id, count)| id.as_ref() == "minecraft:emerald" && count == 1)
        && drops.next().is_none()
}

fn may_probe(permission: u8, game_tests: impl FnOnce() -> bool) -> bool {
    permission >= 2 && game_tests()
}

fn shape(host: &mut dyn api::ServerHost, pos: [i32; 3]) -> Option<String> {
    let level = host.level(host.dimension())?;
    if !fixture(level.dimension_id(), pos) || !level.is_loaded(host, pos) {
        return None;
    }
    let kind = level.block(host, pos)?.id(host);
    if !probe_target(&kind) {
        return None;
    }
    let entity = host.block_entity(level, pos).is_some();
    // Look up slot counts only. Never read stack values or force a table roll.
    let [unsided, up, down] =
        [None, Some(api::Direction::Up), Some(api::Direction::Down)].map(|face| {
            level.capability(host, &api::ITEMS, pos, face).map_or_else(
                || "absent".to_string(),
                |items| items.size(host).to_string(),
            )
        });
    Some(format!(
        "Archaeology probe {kind}: entity={entity} ITEMS={unsided}/{up}/{down}."
    ))
}

fn removal_site(kind: &str, pos: [i32; 3]) -> Option<&'static str> {
    match (kind, pos) {
        ("minecraft:decorated_pot", [8, 100, 0]) => Some("fresh-pot"),
        ("minecraft:decorated_pot", [8, 100, 4]) => Some("saved-pot"),
        ("minecraft:chest", [12, 100, 4]) => Some("chest-control"),
        _ => None,
    }
}

fn snapshot_flags(data: Option<&api::Compound>) -> [bool; 4] {
    [
        data.is_some_and(|m| matches!(m.get(&"LootTable".into()), Some(api::Tag::String(_)))),
        data.is_some_and(|m| matches!(m.get(&"LootTableSeed".into()), Some(api::Tag::Long(_)))),
        data.is_some_and(|m| matches!(m.get(&"sherds".into()), Some(api::Tag::Compound(_)))),
        data.is_some_and(|m| matches!(m.get(&"Items".into()), Some(api::Tag::List(_)))),
    ]
}

fn removal_level(host: &dyn api::ServerHost) -> Option<api::LevelRef> {
    let level = host.level(host.dimension())?;
    (level.dimension_id() == "minecraft:overworld"
        && level.block(host, MARKER)?.id(host).as_str() == "minecraft:lime_wool")
        .then_some(level)
}

#[derive(Default)]
struct ArchaeologyProbe {
    removals: Mutex<Vec<String>>,
    brushes: Mutex<brush_tick::Probe>,
}

#[api::horizon_mod]
impl api::Hooks for ArchaeologyProbe {
    fn register_commands(
        &self,
        _: &mut dyn api::ServerHost,
        event: &mut api::RegisterCommandsEvent<'_>,
    ) {
        event.commands.push(api::Command::op(
            "lootr-archaeology-probe <pos:block_pos>",
            2,
        ));
        event.commands.push(api::Command::op(REMOVALS, 2));
        event.commands.push(api::Command::op(brush_tick::REPORT, 2));
    }

    fn run_mod_command(
        &self,
        host: &mut dyn api::ServerHost,
        event: &mut api::RunModCommandEvent<'_>,
    ) -> api::Flow {
        if event.command.literals == [brush_tick::REPORT] {
            let send = |host: &mut dyn api::ServerHost, message: String| {
                let _ = host.commands().feedback(api::Text::literal(message));
            };
            if !matches!(event.source, api::CommandSource::Console { .. })
                || event.source.permission().level() < 2
                || brush_tick::level(host).is_none()
            {
                send(host, "Lootr brush tick fixture is unavailable.".into());
                return api::Flow::Cancel;
            }
            let (header, lines) = self.brushes.lock().unwrap().report();
            send(host, header);
            for line in lines {
                send(host, line);
            }
            return api::Flow::Cancel;
        }
        if event.command.literals == [REMOVALS] {
            if may_probe(event.source.permission().level(), || {
                host.game_tests_enabled()
            }) && removal_level(host).is_some()
            {
                let lines = self.removals.lock().unwrap().clone();
                let _ = host.commands().feedback(api::Text::literal(format!(
                    "Lootr removal receipts count={}",
                    lines.len()
                )));
                for line in lines {
                    let _ = host.commands().feedback(api::Text::literal(line));
                }
            } else {
                let _ = host
                    .commands()
                    .feedback(api::Text::literal("Lootr removal fixture is unavailable."));
            }
            return api::Flow::Cancel;
        }
        if event.command.literals != [COMMAND] {
            return api::Flow::Continue;
        }
        let message = if !may_probe(event.source.permission().level(), || {
            host.game_tests_enabled()
        }) {
            "Archaeology probe requires operator level 2 and --game-tests.".into()
        } else if let Some(api::CommandArgumentValue::BlockPos(pos)) = event.command.argument("pos")
            && host
                .level(host.dimension())
                .is_some_and(|level| level.dimension() == event.command.dimension)
        {
            shape(host, *pos)
                .unwrap_or_else(|| "Archaeology probe target is outside the loaded fixture.".into())
        } else {
            "Archaeology probe target is unavailable.".into()
        };
        let _ = host.commands().feedback(api::Text::literal(message));
        api::Flow::Cancel
    }

    fn server_stopped(&self, _: &mut dyn api::ServerHost, _: &mut api::ServerStoppedEvent) {
        self.removals.lock().unwrap().clear();
        *self.brushes.lock().unwrap() = brush_tick::Probe::default();
    }

    fn right_click_block(
        &self,
        host: api::HostSide,
        event: &mut api::RightClickBlockEvent<'_>,
    ) -> api::Flow {
        if let api::HostSide::Server(host) = host {
            self.brushes.lock().unwrap().start(host, event.click);
        }
        api::Flow::Continue
    }

    fn living_entity_use_item_tick(
        &self,
        host: api::HostSide,
        event: &mut api::LivingEntityUseItemTickEvent<'_>,
    ) -> api::Flow {
        match host {
            api::HostSide::Server(host) => self.brushes.lock().unwrap().tick(host, event),
            api::HostSide::Client(_) => api::Flow::Continue,
        }
    }

    fn living_entity_use_item_stop(
        &self,
        host: api::HostSide,
        _: &mut api::LivingEntityUseItemStopEvent<'_>,
    ) -> api::Flow {
        if let api::HostSide::Server(host) = host
            && let Some(player) = host.players().acting_player()
        {
            self.brushes.lock().unwrap().forget(player.uuid());
        }
        api::Flow::Continue
    }

    fn player_logged_out(
        &self,
        _: &mut dyn api::ServerHost,
        event: &mut api::PlayerLoggedOutEvent<'_>,
    ) {
        self.brushes.lock().unwrap().forget(event.player);
    }

    fn player_destroyed_block(
        &self,
        host: &mut dyn api::ServerHost,
        event: &mut api::PlayerDestroyedBlockEvent,
    ) {
        if !host.game_tests_enabled() {
            return;
        }
        let Some(site) = removal_site(&event.state.block().id(host), event.pos) else {
            return;
        };
        let Some(level) = removal_level(host) else {
            return;
        };
        let removed = level
            .block(host, event.pos)
            .is_some_and(|block| block.id(host).as_str() == "minecraft:air");
        let actor = host.players().acting_player().is_some();
        let saved = event.block_entity.as_ref();
        let [table, seed, sherds, items] = snapshot_flags(saved);
        let mut receipts = self.removals.lock().unwrap();
        if receipts.len() < 12 {
            receipts.push(format!("Lootr removal site={site} after_air={removed} actor={actor} snapshot={} table={table} seed={seed} sherds={sherds} items={items}", saved.is_some()));
        }
    }

    fn loot_drops(&self, host: &mut dyn api::ServerHost, event: &mut api::LootDropsEvent<'_>) {
        let Some((pos @ [x, y, z], state)) = event.context.block else {
            return;
        };
        if !event.context.used
            || !fixture(event.context.dimension, pos)
            || !host.game_tests_enabled()
        {
            return;
        }
        let Some(level) = host.level(event.context.dimension) else {
            return;
        };
        let Some(kind) = level
            .block(host, pos)
            .map(|block| block.id(host))
            .filter(|kind| brushable(kind))
        else {
            return;
        };
        // Ensure this callback sees the original block rather than its replacement.
        let live = level.block_state(host, pos) == Some(state);
        let brush = event
            .context
            .tool
            .is_some_and(|tool| tool.item().id(host) == "minecraft:brush");
        let actor = event.context.player.is_some()
            && event.context.player == host.players().acting_player().map(|player| player.uuid());
        let exact = one_emerald(
            event
                .drops
                .iter()
                .map(|stack| (stack.item().id(host), stack.count())),
        );
        eprintln!(
            "Archaeology probe completion {kind} {x} {y} {z}: original={live} brush={brush} actor={actor} one_emerald={exact}"
        );
        if brush_tick::level(host).is_some() {
            self.brushes
                .lock()
                .unwrap()
                .completed(pos, &kind, live, brush, actor, exact);
        }
        // No changes to the drops, brush state, players or block.
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_fixed_pot_and_chest_sites_can_report_removals() {
        assert_eq!(
            removal_site("minecraft:decorated_pot", [8, 100, 0]),
            Some("fresh-pot")
        );
        assert_eq!(
            removal_site("minecraft:decorated_pot", [8, 100, 4]),
            Some("saved-pot")
        );
        assert_eq!(
            removal_site("minecraft:chest", [12, 100, 4]),
            Some("chest-control")
        );
        assert_eq!(removal_site("minecraft:decorated_pot", [8, 101, 4]), None);
        assert_eq!(removal_site("minecraft:chest", [8, 100, 4]), None);
    }

    #[test]
    fn snapshot_presence_uses_typed_metadata_without_inspecting_items() {
        use api::Tag;
        assert_eq!(snapshot_flags(None), [false; 4]);
        let mut data = api::Compound::from([
            (
                "LootTable".into(),
                Tag::String("lootr_qa:chests/sample".into()),
            ),
            ("LootTableSeed".into(), Tag::Long(-771)),
            ("sherds".into(), Tag::Compound(api::Compound::new())),
            ("Items".into(), Tag::String("not an inventory".into())),
        ]);
        assert_eq!(snapshot_flags(Some(&data)), [true, true, true, false]);
        data.insert("LootTableSeed".into(), Tag::Int(-771));
        assert_eq!(snapshot_flags(Some(&data)), [true, false, true, false]);
    }

    #[test]
    fn fixture_binds_world_height_and_target_kinds() {
        assert!(fixture("minecraft:overworld", [0, 100, 15]));
        assert!(!fixture("minecraft:overworld", [16, 100, 0]));
        assert!(!fixture("minecraft:overworld", [0, 101, 0]));
        assert!(!fixture("minecraft:the_end", [0, 100, 0]));
        for kind in ["minecraft:suspicious_sand", "minecraft:suspicious_gravel"] {
            assert!(brushable(kind) && probe_target(kind));
        }
        assert!(probe_target("minecraft:decorated_pot"));
        assert!(!brushable("minecraft:decorated_pot"));
        assert!(!probe_target("minecraft:sand"));
    }

    #[test]
    fn exactly_one_real_fixture_item_is_required() {
        let emerald = ("minecraft:emerald", 1);
        assert!(one_emerald([emerald]));
        assert!(!one_emerald([] as [(&str, u32); 0]));
        assert!(!one_emerald([("minecraft:emerald", 2)]));
        assert!(!one_emerald([("minecraft:diamond", 1)]));
        assert!(!one_emerald([emerald, emerald]));
    }

    #[test]
    fn matching_count_cannot_hide_an_extra_stack_or_wrong_item_namespace() {
        let emerald = ("minecraft:emerald", 1);
        let empty_diamond = ("minecraft:diamond", 0);
        assert!(!one_emerald([emerald, empty_diamond]));
        assert!(!one_emerald([empty_diamond, emerald]));
        assert!(!one_emerald([("lootr_qa:emerald", 1)]));
        assert!(!one_emerald([("minecraft:emerald", 0)]));
    }

    #[test]
    fn refuses_lower_permissions_without_accessing_world_phase() {
        for level in [0, 1] {
            assert!(!may_probe(level, || panic!(
                "must refuse before host lookup"
            )));
        }
        assert!(!may_probe(2, || false));
        assert!(may_probe(2, || true));
    }
}
