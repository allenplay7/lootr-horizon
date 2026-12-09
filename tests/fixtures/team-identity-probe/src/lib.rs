#![forbid(unsafe_code)]

use mod_api as api;
use std::sync::Mutex;

const COMMAND: &str = "lootr-team-identity-probe";
const LIFETIME: &str = "lootr-team-lifetime-probe";
const TARGET: &str = "qa_team";
const CONTROL: &str = "qa_other";
const MARKER: [i32; 3] = [0, 100, 0];

fn may_probe(permission: u8, game_tests: impl FnOnce() -> bool) -> bool {
    permission >= 2 && game_tests()
}

fn fixture(dimension: &str, marker: &str) -> bool {
    dimension == "minecraft:overworld" && marker == "minecraft:lime_wool"
}

fn report(a_to_b: Option<bool>, b_to_a: Option<bool>) -> &'static str {
    match (a_to_b, b_to_a) {
        (Some(true), Some(true)) => {
            "Lootr team probe: permitted both ways (not a membership result)."
        }
        (Some(false), Some(false)) => {
            "Lootr team probe: refused both ways (not a stable identity)."
        }
        _ => "Lootr team probe: inconclusive.",
    }
}

fn distinct(left: u128, right: u128) -> bool {
    left != right
}

fn marked_world(host: &dyn api::ServerHost, event: &api::RunModCommandEvent<'_>) -> Option<()> {
    let level = host.level(host.dimension())?;
    (level.dimension() == event.command.dimension
        && level.is_loaded(host, MARKER)
        && fixture(level.dimension_id(), &level.block(host, MARKER)?.id(host)))
    .then_some(())
}

fn compare_handle<T: Eq>(saved: Option<&T>, current: Option<&T>) -> &'static str {
    match (saved, current) {
        (None, _) => "Lootr team lifetime probe: no checkpoint.",
        (Some(_), None) => "Lootr team lifetime probe: no current team.",
        (Some(saved), Some(current)) if saved == current => {
            "Lootr team lifetime probe: same handle."
        }
        (Some(_), Some(_)) => "Lootr team lifetime probe: distinct handle.",
    }
}

fn observe(
    host: &mut dyn api::ServerHost,
    event: &api::RunModCommandEvent<'_>,
) -> Option<&'static str> {
    let api::CommandSource::Player { .. } = event.source else {
        return None;
    };
    let api::CommandArgumentValue::Player(left) = event.command.argument("left")? else {
        return None;
    };
    let api::CommandArgumentValue::Player(right) = event.command.argument("right")? else {
        return None;
    };
    if !distinct(left.uuid(), right.uuid()) {
        return None;
    }
    marked_world(host, event)?;
    // This only asks the policy predicate. No hit, claim, inventory or team changes.
    let left = left.entity();
    let right = right.entity();
    Some(report(
        right.entities_team_damage_allowed(host, left),
        left.entities_team_damage_allowed(host, right),
    ))
}

#[derive(Default)]
struct TeamIdentityProbe {
    checkpoint: Mutex<Option<api::TeamRef>>,
}

impl TeamIdentityProbe {
    fn lifetime(
        &self,
        host: &dyn api::ServerHost,
        event: &api::RunModCommandEvent<'_>,
    ) -> Option<&'static str> {
        marked_world(host, event)?;
        let api::CommandArgumentValue::String(action) = event.command.argument("checkpoint")?
        else {
            return None;
        };
        match action.as_str() {
            "remember" => {
                let Some(current) = host.team(TARGET) else {
                    return Some("Lootr team lifetime probe: no current team.");
                };
                *self.checkpoint.lock().unwrap() = Some(current);
                Some("Lootr team lifetime probe: checkpoint remembered.")
            }
            "compare" | "control" => {
                let current = host.team(if action == "control" { CONTROL } else { TARGET });
                Some(compare_handle(
                    self.checkpoint.lock().unwrap().as_ref(),
                    current.as_ref(),
                ))
            }
            _ => None,
        }
    }
}

#[api::horizon_mod]
impl api::Hooks for TeamIdentityProbe {
    fn register_commands(
        &self,
        _: &mut dyn api::ServerHost,
        event: &mut api::RegisterCommandsEvent<'_>,
    ) {
        event.commands.push(api::Command::op(
            "lootr-team-identity-probe <left:player> <right:player>",
            2,
        ));
        event.commands.push(api::Command::op(
            "lootr-team-lifetime-probe <checkpoint:word>",
            2,
        ));
    }

    fn server_stopped(&self, _: &mut dyn api::ServerHost, _: &mut api::ServerStoppedEvent) {
        *self.checkpoint.lock().unwrap() = None;
    }

    fn run_mod_command(
        &self,
        host: &mut dyn api::ServerHost,
        event: &mut api::RunModCommandEvent<'_>,
    ) -> api::Flow {
        let lifetime = event.command.literals == [LIFETIME];
        if !lifetime && event.command.literals != [COMMAND] {
            return api::Flow::Continue;
        }
        let message = if may_probe(event.source.permission().level(), || {
            host.game_tests_enabled()
        }) {
            let result = if lifetime {
                self.lifetime(host, event)
            } else {
                observe(host, event)
            };
            result.unwrap_or("Lootr team probe fixture is unavailable.")
        } else {
            "Lootr team probe requires operator level 2 and --game-tests."
        };
        let _ = host.commands().feedback(api::Text::literal(message));
        api::Flow::Cancel
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damage_answers_are_not_claim_identities() {
        assert!(report(Some(true), Some(true)).contains("not a membership result"));
        assert!(report(Some(false), Some(false)).contains("not a stable identity"));
        for (a, b) in [
            (None, None),
            (None, Some(true)),
            (Some(false), None),
            (Some(true), Some(false)),
            (Some(false), Some(true)),
        ] {
            assert!(report(a, b).contains("inconclusive"));
        }
    }

    #[test]
    fn scope_requires_two_distinct_players_and_the_fixture_marker() {
        assert!(!distinct(41, 41));
        assert!(distinct(41, 42));
        assert!(fixture("minecraft:overworld", "minecraft:lime_wool"));
        assert!(!fixture("minecraft:overworld", "minecraft:gold_block"));
        assert!(!fixture("minecraft:the_nether", "minecraft:lime_wool"));
    }

    #[test]
    fn refuse_non_operators_before_reading_the_game_test_flag() {
        for permission in [0, 1] {
            assert!(!may_probe(permission, || panic!("do not query host")));
        }
        assert!(!may_probe(2, || false));
        assert!(may_probe(2, || true));
    }

    #[test]
    fn lifetime_comparison_distinguishes_unavailable_and_unequal_handles() {
        assert!(compare_handle(None, Some(&"other")).contains("no checkpoint"));
        assert!(compare_handle(Some(&"target"), None).contains("no current team"));
        assert!(compare_handle(Some(&"target"), Some(&"target")).contains("same handle"));
        assert!(compare_handle(Some(&"target"), Some(&"other")).contains("distinct handle"));
    }
}
