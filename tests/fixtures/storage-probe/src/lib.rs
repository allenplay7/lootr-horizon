use api::{
    BlockEntityItemError, ClientHost, Command, CommandArgumentValue, CommandEvent, Direction, Flow,
    Hooks, ITEMS, LevelRef, RegisterClientCommandsEvent, RegisterCommandsEvent, Registrar,
    RegistrationContext, RunModCommandEvent, STORAGE, ServerHost, StoragePage, Text,
};

mod packets;
mod rollback;
use mod_api as api;

const SIDES: [Option<Direction>; 7] = [
    None,
    Some(Direction::Down),
    Some(Direction::Up),
    Some(Direction::North),
    Some(Direction::South),
    Some(Direction::West),
    Some(Direction::East),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Expected {
    Private,
    VanillaControl,
}

fn expectation(id: &str) -> Option<Expected> {
    match id {
        "lootr:lootr_chest"
        | "lootr:lootr_trapped_chest"
        | "lootr:lootr_barrel"
        | "lootr:lootr_shulker" => Some(Expected::Private),
        "minecraft:chest" => Some(Expected::VanillaControl),
        _ => None,
    }
}

fn accepts_slots(expected: Expected, slots: Option<usize>) -> bool {
    match expected {
        Expected::Private => matches!(slots, None | Some(0)),
        Expected::VanillaControl => slots == Some(27),
    }
}

fn accepts_page(expected: Expected, quantities: &[u64], more: bool) -> bool {
    !more
        && match expected {
            Expected::Private => quantities.is_empty(),
            Expected::VanillaControl => quantities == [1],
        }
}

fn probe(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Result<Expected, String> {
    if !level.in_place(host) || !level.is_loaded(host, pos) {
        return Err("target is not loaded in the current server dimension".into());
    }
    let block = level.block(host, pos).ok_or("missing target block")?;
    let expected = expectation(&block.id(host))
        .ok_or("expected a Lootr block or the vanilla fixture chest")?;
    let entity = host
        .block_entity(level, pos)
        .ok_or("missing target block entity")?;
    if expected == Expected::VanillaControl
        && (level.block_property(host, pos, "type").as_deref() != Some("single")
            || entity
                .data(host)
                .is_none_or(|data| data.contains_key(&"LootTable".into())))
    {
        return Err("control must be a single vanilla chest without pending loot".into());
    }
    if expected == Expected::Private
        && !matches!(
            entity.item_slot(host, 0),
            Err(BlockEntityItemError::SlotOutOfBounds { slot: 0, slots: 0 })
        )
    {
        return Err("Lootr internal item storage did not report zero declared slots".into());
    }
    probe_exports(host, level, pos, expected)?;
    Ok(expected)
}

fn probe_exports(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    expected: Expected,
) -> Result<(), String> {
    for side in SIDES {
        let slots = level
            .capability(host, &ITEMS, pos, side)
            .map(|cap| cap.size(host));
        if !accepts_slots(expected, slots) {
            return Err(format!(
                "unexpected ITEMS slot count on {side:?}; contents not read"
            ));
        }
        // Horizon's built-in cursor counts visited slots, not returned
        // nonempty entries. A page above 27 covers the whole control chest.
        let mut page = StoragePage::new(32).map_err(|_| "could not create probe page")?;
        let more = if let Some(cap) = level.capability(host, &STORAGE, pos, side) {
            cap.page(host, 0, &mut page)
                .map_err(|_| format!("STORAGE unavailable on {side:?}"))?
                .is_some()
        } else {
            false
        };
        let amounts: Vec<_> = page.entries().iter().map(|(_, count)| *count).collect();
        if !accepts_page(expected, &amounts, more) {
            return Err(format!(
                "unexpected STORAGE listing on {side:?}; contents not reported"
            ));
        }
    }
    Ok(())
}

#[derive(Default)]
struct Fixture(packets::Shared);

#[api::horizon_mod]
impl Hooks for Fixture {
    fn register(&self, registrar: &mut dyn Registrar, _: &RegistrationContext) {
        packets::register(registrar, &self.0);
    }

    fn register_commands(&self, _: &mut dyn ServerHost, event: &mut RegisterCommandsEvent<'_>) {
        event.commands.extend([
            Command::op("lootr-storage-probe <pos:block_pos>", 2),
            Command::op("lootr-storage-rollback <pos:block_pos>", 2),
            Command::op("lootr-packet-pulse <pos:block_pos>", 2),
        ]);
    }

    fn register_client_commands(
        &self,
        _: &mut dyn ClientHost,
        event: &mut RegisterClientCommandsEvent<'_>,
    ) {
        event.commands.extend([
            Command::new("lootr-packet-probe reset"),
            Command::new("lootr-packet-probe report"),
        ]);
    }

    fn command(&self, host: &mut dyn ClientHost, event: &mut CommandEvent<'_>) -> Flow {
        let line = match event.command {
            "lootr-packet-probe reset" => {
                *self.0.lock().unwrap() = packets::Evidence::default();
                "Lootr fixture observations cleared."
            }
            "lootr-packet-probe report" => self.0.lock().unwrap().report(),
            _ => return Flow::Continue,
        };
        let _ = host.chat_line(Text::literal(line));
        Flow::Cancel
    }

    fn run_mod_command(
        &self,
        host: &mut dyn ServerHost,
        event: &mut RunModCommandEvent<'_>,
    ) -> Flow {
        let pulse = event.command.literals == ["lootr-packet-pulse"];
        let rollback = event.command.literals == ["lootr-storage-rollback"];
        if !pulse && !rollback && event.command.literals != ["lootr-storage-probe"] {
            return Flow::Continue;
        }
        let result = (|| {
            if event.source.permission().level() < 2 {
                return Err("operator level 2 required".into());
            }
            if rollback && !host.game_tests_enabled() {
                return Err(
                    "the rollback probe requires --game-tests in a disposable instance".into(),
                );
            }
            let Some(CommandArgumentValue::BlockPos(pos)) = event.command.argument("pos") else {
                return Err("expected a block position".into());
            };
            let level = host.level(host.dimension()).ok_or("unavailable level")?;
            if level.dimension() != event.command.dimension {
                return Err("target is not in command dimension".into());
            }
            if pulse {
                if !level.in_place(host)
                    || !level.is_loaded(host, *pos)
                    || level
                        .block(host, *pos)
                        .is_none_or(|block| block.id(host) != packets::CONTROL)
                    || host.block_entity(level, *pos).is_none()
                {
                    return Err("pulse requires a loaded fixture sync-control block".into());
                }
                host.block_entity_sync(*pos);
                Ok("Fixture sync-control update queued.")
            } else if rollback {
                let expected = probe(host, level, *pos)?;
                rollback::try_public_moves(host, level, *pos, expected)?;
                if probe(host, level, *pos)? != expected {
                    return Err("target changed after the rollback probe".into());
                }
                Ok(match expected {
                    Expected::Private => {
                        "PASS: public Lootr moves refused or unavailable on all faces"
                    }
                    Expected::VanillaControl => {
                        "PASS: ordinary control accepted moves inside transactions and rolled them back"
                    }
                })
            } else {
                probe(host, level, *pos).map(|expected| match expected {
                    Expected::Private => "PASS: no shared Lootr storage on any face",
                    Expected::VanillaControl => "PASS: vanilla control exposes its one shared item",
                })
            }
        })();
        let line = match result {
            Ok(message) => message.into(),
            Err(reason) => format!("FAIL: {reason}"),
        };
        let _ = host.commands().feedback(Text::literal(line));
        Flow::Cancel
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use api::{Identifier, ItemStack, Tag, prelude::ItemsHost, testing::FakeHost};

    #[test]
    fn expected_targets_exclude_unknown_blocks() {
        assert_eq!(
            expectation("lootr:lootr_trapped_chest"),
            Some(Expected::Private)
        );
        assert_eq!(
            expectation("minecraft:chest"),
            Some(Expected::VanillaControl)
        );
        assert_eq!(expectation("other:lootr_chest"), None);
    }

    #[test]
    fn unavailable_exports_do_not_falsely_pass_the_vanilla_control() {
        assert!(accepts_slots(Expected::Private, None));
        assert!(accepts_slots(Expected::Private, Some(0)));
        assert!(!accepts_slots(Expected::Private, Some(1)));
        assert!(!accepts_slots(Expected::VanillaControl, None));
        assert!(accepts_slots(Expected::VanillaControl, Some(27)));
        assert!(accepts_page(Expected::Private, &[], false));
        assert!(!accepts_page(Expected::Private, &[], true));
        assert!(!accepts_page(Expected::Private, &[1], false));
        assert!(!accepts_page(Expected::VanillaControl, &[], false));
        assert!(!accepts_page(Expected::VanillaControl, &[1], true));
        assert!(accepts_page(Expected::VanillaControl, &[1], false));
    }

    #[test]
    fn an_actual_capability_reply_is_read_without_changing_the_control() {
        let mut host = FakeHost::new();
        let diamond = Identifier::parse("minecraft:diamond").unwrap();
        host.registries.resolve_items([diamond.clone()]).unwrap();
        host.registries.item_component(
            "minecraft:diamond",
            "minecraft:max_stack_size",
            Tag::Int(64),
        );
        let stack = ItemStack::new(host.item_key(&diamond).unwrap(), 1).unwrap();
        let pos = [5, 64, 5];
        host.level
            .block_entity(pos)
            .with_items(27)
            .items
            .as_mut()
            .unwrap()
            .slots[3] = Some(stack.clone());
        let level = host.level.level();
        assert_eq!(
            probe_exports(&mut host, level, pos, Expected::VanillaControl),
            Ok(())
        );
        assert!(probe_exports(&mut host, level, pos, Expected::Private).is_err());
        assert_eq!(
            host.level
                .block_entity_at(pos)
                .unwrap()
                .items
                .as_ref()
                .unwrap()
                .slots[3],
            Some(stack)
        );
    }

    #[test]
    fn real_sdk_handlers_abort_control_moves_and_refuse_private_moves() {
        let mut host = FakeHost::new();
        let diamond = Identifier::parse("minecraft:diamond").unwrap();
        let emerald = Identifier::parse("minecraft:emerald").unwrap();
        host.registries
            .resolve_items([diamond.clone(), emerald])
            .unwrap();
        host.registries.item_component(
            "minecraft:diamond",
            "minecraft:max_stack_size",
            Tag::Int(64),
        );
        let mut before = vec![None; 27];
        before[3] = Some(ItemStack::of(host.item_key(&diamond).unwrap()));
        let control = [5, 64, 5];
        let private = [7, 64, 5];
        host.level
            .block_entity(control)
            .with_items(27)
            .items
            .as_mut()
            .unwrap()
            .slots = before.clone();
        host.level.block_entity(private).with_items(0);
        let level = host.level.level();
        assert_eq!(
            rollback::try_public_moves(&mut host, level, private, Expected::Private),
            Ok(())
        );
        assert!(rollback::try_public_moves(&mut host, level, control, Expected::Private).is_err());
        assert_eq!(
            rollback::try_public_moves(&mut host, level, control, Expected::VanillaControl),
            Ok(())
        );
        assert_eq!(
            host.level
                .block_entity_at(control)
                .unwrap()
                .items
                .as_ref()
                .unwrap()
                .slots,
            before
        );
        assert!(
            host.level
                .block_entity_at(private)
                .unwrap()
                .items
                .as_ref()
                .unwrap()
                .slots
                .is_empty()
        );
    }

    #[test]
    fn write_probe_refuses_unprivileged_calls_and_operator_calls_outside_test_mode() {
        use api::{CommandArgument, CommandInvocation, CommandSource, PermissionLevel};
        let mut host = FakeHost::new();
        let command = CommandInvocation::new(
            vec!["lootr-storage-rollback".into()],
            vec![CommandArgument::new(
                "pos".into(),
                CommandArgumentValue::BlockPos([0, 64, 0]),
            )],
            host.level.level().dimension(),
            [0.0, 64.0, 0.0],
        );
        let fixture = Fixture::default();
        for (permission, expected) in [
            (PermissionLevel::All, "FAIL: operator level 2 required"),
            (
                PermissionLevel::Gamemasters,
                "FAIL: the rollback probe requires --game-tests in a disposable instance",
            ),
        ] {
            let result = fixture.run_mod_command(
                &mut host,
                &mut RunModCommandEvent {
                    source: &CommandSource::Console { permission },
                    command: &command,
                    cancelled: false,
                },
            );
            assert!(matches!(result, Flow::Cancel));
            assert_eq!(host.commands.feedback.pop(), Some(Text::literal(expected)));
        }
    }
}
