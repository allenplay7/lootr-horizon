use api::{
    BlockEntityItemError, ClientChunkLoadEvent, ClientDisconnectingEvent, ClientHost, Command,
    CommandArgumentValue, CommandEvent, Direction, Flow, Hooks, ITEMS, ItemResource, LevelRef,
    RegisterClientCommandsEvent, RegisterCommandsEvent, Registrar, RegistrationContext,
    RunModCommandEvent, STORAGE, ServerHost, StoragePage, Text,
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

fn accepts_page(
    expected: Expected,
    entries: &[(ItemResource, u64)],
    more: bool,
    diamond: Option<&ItemResource>,
) -> bool {
    !more
        && match expected {
            Expected::Private => entries.is_empty(),
            Expected::VanillaControl => matches!(
                (entries, diamond),
                ([(resource, 1)], Some(diamond)) if diamond.matches(resource.as_stack())
            ),
        }
}

fn accepts_control_slots(
    slots: impl IntoIterator<Item = (Option<ItemResource>, u32)>,
    diamond: &ItemResource,
) -> bool {
    let mut found = false;
    for (resource, quantity) in slots {
        match (resource, quantity) {
            (None, 0) => {}
            (Some(resource), 1) if !found && diamond.matches(resource.as_stack()) => found = true,
            _ => return false,
        }
    }
    found
}

fn require_access(
    permission: u8,
    write_probe: bool,
    test_mode: impl FnOnce() -> bool,
) -> Result<(), &'static str> {
    if permission < 2 {
        return Err("operator level 2 required");
    }
    if write_probe && !test_mode() {
        return Err("the rollback probe requires --game-tests in a disposable instance");
    }
    Ok(())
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
    let diamond = if expected == Expected::VanillaControl {
        Some(rollback::resource(host, "minecraft:diamond").ok_or("fixture diamond unavailable")?)
    } else {
        None
    };
    for side in SIDES {
        let items = level.capability(host, &ITEMS, pos, side);
        let slots = items.as_ref().map(|cap| cap.size(host));
        if !accepts_slots(expected, slots) {
            return Err(format!(
                "unexpected ITEMS slot count on {side:?}; contents not read"
            ));
        }
        if let (Some(cap), Some(diamond), Some(slots)) = (items, diamond.as_ref(), slots)
            && !accepts_control_slots(
                (0..slots).map(|slot| (cap.resource(host, slot), cap.amount(host, slot))),
                diamond,
            )
        {
            return Err(format!(
                "ITEMS control must expose exactly one plain diamond on {side:?}; contents not reported"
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
        if !accepts_page(expected, page.entries(), more, diamond.as_ref()) {
            return Err(format!(
                "unexpected STORAGE listing on {side:?}; contents not reported"
            ));
        }
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MenuEdge {
    Open,
    Close,
}

#[derive(Default)]
struct Fixture(
    packets::Shared,
    std::sync::Mutex<Option<(MenuEdge, [u128; 2])>>,
);

impl Fixture {
    fn open_race_control(
        &self,
        host: &mut dyn ServerHost,
        edge: MenuEdge,
        player: u128,
        menu: &str,
        has_position: bool,
    ) {
        if menu != "minecraft:generic_9x3" || has_position {
            return;
        }
        let other = {
            let mut race = self.1.lock().unwrap();
            match *race {
                Some((armed, [a, b])) if armed == edge && (player == a || player == b) => {
                    *race = None;
                    if player == a { b } else { a }
                }
                _ => return,
            }
        };
        let opened = matches!(
            host.open_menu(
                other,
                1,
                Text::literal("Lootr cross-player control"),
                Vec::new(),
                api::MenuReplace::CloseFirst,
            ),
            Ok(Some(_))
        );
        if let Some(recipient) = host.player(other) {
            let line = match (opened, edge) {
                (true, MenuEdge::Open) => {
                    "PASS: the newer control menu opened during the first player's open callback."
                }
                (true, MenuEdge::Close) => {
                    "PASS: the newer control menu opened during the first player's close callback."
                }
                (false, _) => "FAIL: the callback could not open the newer control menu.",
            };
            let _ = recipient.tell(host, Text::literal(line));
        }
    }
}

fn remote_level(host: &dyn ClientHost) -> Option<LevelRef> {
    let session = host.client_session().client_server()?;
    if session.integrated_local || session.address.is_none() {
        return None;
    }
    host.local_player()?.level(host)
}

fn absolute_positions(words: &[&str]) -> Option<[[i32; 3]; 2]> {
    let &[a, b, c, x, y, z] = words else {
        return None;
    };
    Some([
        [a.parse().ok()?, b.parse().ok()?, c.parse().ok()?],
        [x.parse().ok()?, y.parse().ok()?, z.parse().ok()?],
    ])
}

fn arm(host: &dyn ClientHost, coordinates: &[&str]) -> Result<packets::Scope, &'static str> {
    let positions =
        absolute_positions(coordinates).ok_or("Use six absolute integer coordinates.")?;
    let level = remote_level(host).ok_or("Arm from the remote TCP fixture guest.")?;
    let scope = packets::Scope::new(level, positions)
        .ok_or("The distinct target and control must share a chunk.")?;
    scope
        .still_unloaded(host)
        .then_some(scope)
        .ok_or("Unload the fixture chunk on this guest before arming.")
}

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
            Command::op("lootr-menu-handoff-probe", 2),
            Command::op("lootr-menu-race-probe <first:player> <second:player>", 2),
            Command::op(
                "lootr-menu-close-race-probe <first:player> <second:player>",
                2,
            ),
        ]);
    }

    fn player_container_open(
        &self,
        host: &mut dyn ServerHost,
        event: &mut api::PlayerContainerOpenEvent<'_>,
    ) {
        self.open_race_control(
            host,
            MenuEdge::Open,
            event.player,
            event.menu,
            event.pos.is_some(),
        );
    }

    fn player_container_close(
        &self,
        host: &mut dyn ServerHost,
        event: &mut api::PlayerContainerCloseEvent<'_>,
    ) {
        self.open_race_control(
            host,
            MenuEdge::Close,
            event.player,
            event.menu,
            event.pos.is_some(),
        );
    }

    fn register_client_commands(
        &self,
        _: &mut dyn ClientHost,
        event: &mut RegisterClientCommandsEvent<'_>,
    ) {
        event.commands.extend([
            Command::new("lootr-packet-probe reset"),
            Command::new("lootr-packet-probe report"),
            Command::new("lootr-packet-probe arm <control:block_pos> <target:block_pos>"),
        ]);
    }

    fn command(&self, host: &mut dyn ClientHost, event: &mut CommandEvent<'_>) -> Flow {
        let words: Vec<_> = event.command.split_whitespace().collect();
        let line = match words.as_slice() {
            ["lootr-packet-probe", "reset"] => {
                *self.0.lock().unwrap() = packets::Evidence::default();
                "Lootr fixture observations cleared."
            }
            ["lootr-packet-probe", "arm", coordinates @ ..] => match arm(host, coordinates) {
                Ok(scope) => {
                    *self.0.lock().unwrap() = packets::Evidence::armed(scope);
                    "Lootr fixture armed for the selected control and target."
                }
                Err(reason) => reason,
            },
            ["lootr-packet-probe", "report"] => {
                let seen = *self.0.lock().unwrap();
                let visible = seen
                    .scope
                    .and_then(|scope| scope.visible(host, remote_level(host)?));
                seen.report(visible)
            }
            _ => return Flow::Continue,
        };
        let _ = host.chat_line(Text::literal(line));
        Flow::Cancel
    }

    fn client_chunk_load(&self, host: &mut dyn ClientHost, event: &mut ClientChunkLoadEvent<'_>) {
        let Some(scope) = self.0.lock().unwrap().scope else {
            return;
        };
        let Some(level) = remote_level(host) else {
            return;
        };
        if scope.matches_chunk(level, event.chunk) {
            let visible = scope.visible(host, level);
            self.0.lock().unwrap().after_chunk(visible);
        }
    }

    fn client_disconnecting(&self, _: &dyn ClientHost, _: &mut ClientDisconnectingEvent) {
        *self.0.lock().unwrap() = packets::Evidence::default();
    }

    fn run_mod_command(
        &self,
        host: &mut dyn ServerHost,
        event: &mut RunModCommandEvent<'_>,
    ) -> Flow {
        let edge = if event.command.literals == ["lootr-menu-race-probe"] {
            Some(MenuEdge::Open)
        } else if event.command.literals == ["lootr-menu-close-race-probe"] {
            Some(MenuEdge::Close)
        } else {
            None
        };
        if let Some(edge) = edge {
            let line = if event.source.permission().level() < 2 || !host.game_tests_enabled() {
                "FAIL: the menu race probe requires operator level 2 and --game-tests."
            } else if let (
                Some(CommandArgumentValue::Player(a)),
                Some(CommandArgumentValue::Player(b)),
            ) = (
                event.command.argument("first"),
                event.command.argument("second"),
            ) && a.uuid() != b.uuid()
            {
                *self.1.lock().unwrap() = Some((edge, [a.uuid(), b.uuid()]));
                "PASS: armed the disposable cross-player menu probe."
            } else {
                "FAIL: expected two distinct online fixture players."
            };
            let _ = host.commands().feedback(Text::literal(line));
            return Flow::Cancel;
        }
        if event.command.literals == ["lootr-menu-handoff-probe"] {
            let line = if event.source.permission().level() < 2 || !host.game_tests_enabled() {
                "FAIL: the menu probe requires operator level 2 and --game-tests."
            } else if let api::CommandSource::Player { player, .. } = event.source {
                match host.open_menu(
                    player.uuid(),
                    1,
                    Text::literal("Lootr handoff control"),
                    Vec::new(),
                    api::MenuReplace::CloseFirst,
                ) {
                    Ok(Some(_)) => "PASS: the empty native control menu opened.",
                    _ => "FAIL: the native control menu did not open.",
                }
            } else {
                "FAIL: run the menu probe as the disposable fixture player."
            };
            let _ = host.commands().feedback(Text::literal(line));
            return Flow::Cancel;
        }
        let pulse = event.command.literals == ["lootr-packet-pulse"];
        let rollback = event.command.literals == ["lootr-storage-rollback"];
        if !pulse && !rollback && event.command.literals != ["lootr-storage-probe"] {
            return Flow::Continue;
        }
        let result = (|| {
            require_access(event.source.permission().level(), rollback, || {
                host.game_tests_enabled()
            })?;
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
    fn arm_requires_two_exact_absolute_positions() {
        assert_eq!(
            absolute_positions(&["-8", "80", "4", "-6", "80", "4"]),
            Some([[-8, 80, 4], [-6, 80, 4]])
        );
        assert!(absolute_positions(&["~", "80", "4", "-6", "80", "4"]).is_none());
        assert!(absolute_positions(&["2147483648", "80", "4", "-6", "80", "4"]).is_none());
        assert!(absolute_positions(&["-8", "80", "4"]).is_none());
    }

    #[test]
    fn unavailable_exports_do_not_falsely_pass_the_vanilla_control() {
        let mut host = FakeHost::new();
        host.registries
            .resolve_items(
                ["minecraft:diamond", "minecraft:emerald"].map(|id| Identifier::parse(id).unwrap()),
            )
            .unwrap();
        let diamond = rollback::resource(&host, "minecraft:diamond").unwrap();
        let emerald = rollback::resource(&host, "minecraft:emerald").unwrap();
        let clean = [(diamond.clone(), 1)];
        assert!(accepts_slots(Expected::Private, None));
        assert!(accepts_slots(Expected::Private, Some(0)));
        assert!(!accepts_slots(Expected::Private, Some(1)));
        assert!(!accepts_slots(Expected::VanillaControl, None));
        assert!(accepts_slots(Expected::VanillaControl, Some(27)));
        assert!(accepts_page(Expected::Private, &[], false, None));
        assert!(!accepts_page(Expected::Private, &[], true, None));
        assert!(!accepts_page(Expected::Private, &clean, false, None));
        let valid = |entries: &[(ItemResource, u64)], more| {
            accepts_page(Expected::VanillaControl, entries, more, Some(&diamond))
        };
        assert!(!valid(&[], false));
        assert!(!valid(&clean, true));
        assert!(valid(&clean, false));
        assert!(!valid(&[(emerald.clone(), 1)], false));
        assert!(!valid(&[(diamond.clone(), 2)], false));
        let mut named = diamond.as_stack().clone();
        named
            .set_components(api::Compound::from([(
                "minecraft:custom_name".into(),
                Tag::String("Fixture control".into()),
            )]))
            .unwrap();
        let named = ItemResource::of(&named);
        assert!(!valid(&[(named.clone(), 1)], false));
        assert!(!accepts_control_slots([(Some(named), 1)], &diamond));
        assert!(!accepts_control_slots([(Some(emerald), 1)], &diamond));
        assert!(!accepts_control_slots([(None, 1)], &diamond));
        assert!(!accepts_control_slots(
            [(Some(diamond.clone()), 1), (Some(diamond.clone()), 1)],
            &diamond
        ));
        assert!(accepts_control_slots(
            [(None, 0), (Some(diamond.clone()), 1)],
            &diamond
        ));
    }

    #[test]
    fn an_actual_capability_reply_is_read_without_changing_the_control() {
        let mut host = FakeHost::new();
        let diamond = Identifier::parse("minecraft:diamond").unwrap();
        let emerald = Identifier::parse("minecraft:emerald").unwrap();
        host.registries
            .resolve_items([diamond.clone(), emerald.clone()])
            .unwrap();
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
        let wrong = ItemStack::of(host.item_key(&emerald).unwrap());
        host.level.block_entity(pos).items.as_mut().unwrap().slots[3] = Some(wrong.clone());
        assert!(
            probe_exports(&mut host, level, pos, Expected::VanillaControl)
                .unwrap_err()
                .contains("exactly one plain diamond")
        );
        assert_eq!(
            host.level
                .block_entity_at(pos)
                .unwrap()
                .items
                .as_ref()
                .unwrap()
                .slots[3],
            Some(wrong)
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
        for permission in [0, 1] {
            assert_eq!(
                require_access(permission, true, || panic!("must reject operator first")),
                Err("operator level 2 required")
            );
        }
        assert_eq!(
            require_access(2, true, || false),
            Err("the rollback probe requires --game-tests in a disposable instance")
        );
        assert_eq!(require_access(2, true, || true), Ok(()));
        assert_eq!(
            require_access(2, false, || panic!("no flag needed for read-only probes")),
            Ok(())
        );
    }
}
