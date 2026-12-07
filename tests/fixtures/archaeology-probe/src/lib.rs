#![forbid(unsafe_code)]

use mod_api as api;

const COMMAND: &str = "lootr-archaeology-probe";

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

#[derive(Default)]
struct ArchaeologyProbe;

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
    }

    fn run_mod_command(
        &self,
        host: &mut dyn api::ServerHost,
        event: &mut api::RunModCommandEvent<'_>,
    ) -> api::Flow {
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
        // No changes to the drops, brush state, players or block.
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
