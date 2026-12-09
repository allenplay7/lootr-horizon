#![forbid(unsafe_code)]

use mod_api as api;

const COMMAND: &str = "lootr-roll-context-probe";
const POS: [i32; 3] = [0, 100, 0];
const SEED: &str = "lootr_roll_qa:chests/seed";
const LUCK: &str = "lootr_roll_qa:chests/luck";
const EQUIPMENT: &str = "lootr_roll_qa:chests/equipment";

fn fixture_table(argument: &str) -> Option<&'static str> {
    match argument {
        "seed" => Some(SEED),
        "luck" => Some(LUCK),
        "equipment" => Some(EQUIPMENT),
        _ => None,
    }
}

fn may_probe(permission: u8, game_tests: impl FnOnce() -> bool) -> bool {
    permission >= 2 && game_tests()
}

fn fixture(dimension: &str, block_id: &str) -> bool {
    dimension == "minecraft:overworld" && block_id == "minecraft:gold_block"
}

fn signature<S: AsRef<str>>(
    table: &str,
    drops: impl IntoIterator<Item = (S, u32)>,
) -> Option<String> {
    let mut drops = drops.into_iter();
    let (item, count) = drops.next()?;
    let item = item.as_ref();
    let valid = match table {
        SEED => item == "minecraft:emerald" && (1..=64).contains(&count),
        LUCK | EQUIPMENT => matches!(item, "minecraft:emerald" | "minecraft:diamond") && count == 1,
        _ => false,
    };
    (valid && drops.next().is_none()).then(|| format!("{item} x{count}"))
}

fn roll(host: &mut dyn api::ServerHost, event: &api::RunModCommandEvent<'_>) -> Option<String> {
    let api::CommandSource::Player { player, .. } = event.source else {
        return None;
    };
    let api::CommandArgumentValue::String(argument) = event.command.argument("table")? else {
        return None;
    };
    let table = fixture_table(argument)?;
    let level = host.level(host.dimension())?;
    if level.dimension() != event.command.dimension || !level.is_loaded(host, POS) {
        return None;
    }
    if !fixture(level.dimension_id(), &level.block(host, POS)?.id(host)) {
        return None;
    }
    // Validate the live opener through the exact SDK route Lootr would need.
    // Do not install drops or mutate any inventory. The engine still advances its RNG.
    let drops = level
        .roll_loot(host, table, [0.5, 100.5, 0.5], None, Some(player.entity()))
        .ok()??;
    let result = signature(
        table,
        drops
            .iter()
            .map(|stack| (stack.item().id(host), stack.count())),
    );
    Some(match result {
        Some(result) => {
            format!("Lootr roll-context probe {argument} with player handle = {result}")
        }
        None => format!("Lootr roll-context probe {argument} returned unexpected stacks."),
    })
}

#[derive(Default)]
struct RollContextProbe;

#[api::horizon_mod]
impl api::Hooks for RollContextProbe {
    fn register_commands(
        &self,
        _: &mut dyn api::ServerHost,
        event: &mut api::RegisterCommandsEvent<'_>,
    ) {
        event
            .commands
            .push(api::Command::op("lootr-roll-context-probe <table:word>", 2));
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
            roll(host, event).unwrap_or_else(|| "Roll-context probe fixture is unavailable.".into())
        } else {
            "Roll-context probe requires operator level 2 and --game-tests.".into()
        };
        let _ = host.commands().feedback(api::Text::literal(message));
        api::Flow::Cancel
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_named_tables_and_loaded_marker_kind_are_eligible() {
        assert_eq!(fixture_table("seed"), Some(SEED));
        assert_eq!(fixture_table("luck"), Some(LUCK));
        assert_eq!(fixture_table("equipment"), Some(EQUIPMENT));
        assert_eq!(fixture_table(LUCK), None);
        assert_eq!(fixture_table(EQUIPMENT), None);
        assert_eq!(fixture_table("minecraft:chests/simple_dungeon"), None);
        assert!(fixture("minecraft:overworld", "minecraft:gold_block"));
        assert!(!fixture("minecraft:overworld", "minecraft:chest"));
        assert!(!fixture("minecraft:the_nether", "minecraft:gold_block"));
    }

    #[test]
    fn probe_requires_exact_stack_signatures() {
        let emerald = "minecraft:emerald";
        let diamond = "minecraft:diamond";
        assert_eq!(
            signature(SEED, [(emerald, 41)]).as_deref(),
            Some("minecraft:emerald x41")
        );
        for drops in [[(emerald, 0)], [(emerald, 65)], [(diamond, 41)]] {
            assert_eq!(signature(SEED, drops), None);
        }
        assert_eq!(
            signature(LUCK, [(diamond, 1)]).as_deref(),
            Some("minecraft:diamond x1")
        );
        assert!(signature(LUCK, [(emerald, 1)]).is_some());
        assert_eq!(signature(LUCK, [(emerald, 1), (diamond, 1)]), None);
        assert_eq!(signature(LUCK, [(diamond, 2)]), None);
        assert_eq!(signature(LUCK, [] as [(&str, u32); 0]), None);
    }

    #[test]
    fn only_game_test_operators_can_reach_the_roll() {
        for level in [0, 1] {
            assert!(!may_probe(level, || panic!("do not query host")));
        }
        assert!(!may_probe(2, || false));
        assert!(may_probe(2, || true));
    }

    #[test]
    fn equipment_probe_rejects_ambiguous_or_unrelated_results() {
        for item in ["minecraft:emerald", "minecraft:diamond"] {
            assert_eq!(
                signature(EQUIPMENT, [(item, 1)]),
                Some(format!("{item} x1"))
            );
            assert_eq!(signature(EQUIPMENT, [(item, 2)]), None);
        }
        assert_eq!(signature(EQUIPMENT, [("minecraft:golden_sword", 1)]), None);
        assert_eq!(
            signature(
                EQUIPMENT,
                [("minecraft:emerald", 1), ("minecraft:diamond", 1)]
            ),
            None
        );
    }
}
