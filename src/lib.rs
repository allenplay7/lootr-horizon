use mod_api as api;

use api::{
    BlockEntityRef, BlockUpdateFlags, Flow, Hand, Hooks, HostSide, HostTransaction,
    InteractionResult, ItemStack, LevelRef, MenuClickedEvent, MenuClosedEvent, MenuReplace,
    PlayerRef, Registrar, RegistrationContext, RightClickBlockEvent, ServerHost, Tag, Text,
};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

#[cfg(test)]
mod drop_table_tests;
mod lifecycle;
mod storage;

use lifecycle::{Settings, Timer, Visit};

const CHEST: &str = "lootr:lootr_chest";
const TRAPPED_CHEST: &str = "lootr:lootr_trapped_chest";
const BARREL: &str = "lootr:lootr_barrel";
const SHULKER: &str = "lootr:lootr_shulker";

fn replacement(block: &str) -> Option<&'static str> {
    match block {
        "minecraft:chest" => Some(CHEST),
        "minecraft:trapped_chest" => Some(TRAPPED_CHEST),
        "minecraft:barrel" => Some(BARREL),
        name if name == "minecraft:shulker_box"
            || name
                .strip_prefix("minecraft:")
                .is_some_and(|id| id.ends_with("_shulker_box")) =>
        {
            Some(SHULKER)
        }
        _ => None,
    }
}

#[derive(Clone, Copy)]
struct Container {
    entity: BlockEntityRef,
    level: LevelRef,
    pos: [i32; 3],
}

impl Container {
    fn still_reachable(self, host: &dyn ServerHost, player: PlayerRef) -> bool {
        player.level(host) == Some(self.level)
            && player.is_spectator(host) == Some(false)
            && host.block_entity(self.level, self.pos) == Some(self.entity)
            && player.entity().position(host).is_some_and(|position| {
                position
                    .into_iter()
                    .zip(center(self.pos))
                    .map(|(player, container)| (player - container).powi(2))
                    .sum::<f64>()
                    <= 64.0
            })
    }
}

#[derive(Clone, Copy)]
struct Session {
    window: i32,
    generation: i64,
    container: Container,
}

type MenuSessions = Arc<Mutex<HashMap<u128, Session>>>;

fn opener_count(sessions: &MenuSessions, dimension: &str, pos: [i32; 3]) -> i32 {
    sessions
        .lock()
        .unwrap()
        .values()
        .filter(|session| {
            session.container.level.dimension_id() == dimension && session.container.pos == pos
        })
        .count()
        .min(15) as i32
}

fn notify_trapped_change(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) {
    if level
        .block(host, pos)
        .is_none_or(|block| block.id(host) != TRAPPED_CHEST)
    {
        return;
    }
    if let Some(state) = level.block_state(host, pos) {
        let _ = level.update_neighbors(host, pos, state, api::NeighbourUpdate::Neighbours);
        if let Some(y) = pos[1].checked_sub(1) {
            let _ = level.update_neighbors(
                host,
                [pos[0], y, pos[2]],
                state,
                api::NeighbourUpdate::Neighbours,
            );
        }
    }
}

struct TrappedRedstone {
    menus: MenuSessions,
}

#[api::horizon_part]
impl api::BlockPart for TrappedRedstone {
    fn is_signal_source(&self, _: &dyn api::LevelHost, event: &mut api::IsSignalSourceEvent) {
        event.source = true;
    }

    fn block_signal(&self, _: &dyn api::LevelHost, event: &mut api::BlockSignalEvent) {
        let count = opener_count(
            &self.menus,
            event.dimension.key().id(),
            [event.pos.x, event.pos.y, event.pos.z],
        );
        event.signal = if !event.direct || event.face == api::Direction::Up {
            count
        } else {
            0
        };
    }
}

struct ComparatorPart {
    settings: Arc<Mutex<Settings>>,
}

#[api::horizon_part]
impl api::BlockPart for ComparatorPart {
    fn has_analog_output(&self, _: &dyn api::LevelHost, event: &mut api::HasAnalogOutputEvent) {
        event.output = true;
    }

    fn analog_output(&self, _: &dyn api::LevelHost, event: &mut api::AnalogOutputEvent) {
        event.output = i32::from(self.settings.lock().unwrap().power_comparators());
    }
}

fn close_menus_at(
    host: &mut dyn ServerHost,
    sessions: &MenuSessions,
    level: LevelRef,
    pos: [i32; 3],
    selected: Option<u128>,
) {
    let mut menus = sessions.lock().unwrap();
    let players: Vec<_> = menus
        .iter()
        .filter(|(uuid, session)| {
            selected.is_none_or(|player| player == **uuid)
                && session.container.level == level
                && session.container.pos == pos
        })
        .map(|(uuid, _)| *uuid)
        .collect();
    for player in &players {
        menus.remove(player);
    }
    drop(menus);
    for player in players {
        host.close_menu(player);
    }
    notify_trapped_change(host, level, pos);
}

struct TimerPart {
    settings: Arc<Mutex<Settings>>,
    menus: MenuSessions,
}

#[api::horizon_part]
impl api::BlockPart for TimerPart {}

#[api::horizon_part]
impl api::BlockEntityPart for TimerPart {
    fn block_entity_ticks(&self, _: &dyn api::Host, event: &mut api::BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_tick(
        &self,
        host: &mut dyn ServerHost,
        event: &mut api::BlockEntityTickEvent<'_>,
    ) {
        let Some(level) = host.level(host.dimension()) else {
            *event.reply = api::BlockEntityTickReply::Unchanged;
            return;
        };
        let Some(now) = level.game_time(host) else {
            *event.reply = api::BlockEntityTickReply::Unchanged;
            return;
        };
        let settings = self.settings.lock().unwrap().clone();
        let power_changed = settings.sync_comparator_power(&mut event.entity.nbt);
        let visit = settings.visit(&mut event.entity.nbt, now, false);
        // Wake comparators through Horizon's output-signal update. Merely
        // changing an analog hook's answer does not queue an evaluation.
        if power_changed
            && !matches!(visit, Visit::Decayed)
            && let Some(state) = level.block_state(host, event.pos)
        {
            let _ =
                level.update_neighbors(host, event.pos, state, api::NeighbourUpdate::OutputSignal);
        }
        match visit {
            Visit::Ready if !power_changed => *event.reply = api::BlockEntityTickReply::Unchanged,
            Visit::Ready => *event.reply = api::BlockEntityTickReply::Changed,
            Visit::Changed => close_menus_at(host, &self.menus, level, event.pos, None),
            Visit::Decayed => {
                if level.remove_block(host, event.pos, false) {
                    close_menus_at(host, &self.menus, level, event.pos, None);
                }
                *event.reply = api::BlockEntityTickReply::Unchanged;
            }
        }
    }
}

#[derive(Default)]
struct Lootr {
    menus: MenuSessions,
    pending: Mutex<HashMap<u128, (Container, i64)>>,
    settings: Arc<Mutex<Settings>>,
}

impl Lootr {
    fn close_container_menus(
        &self,
        host: &mut dyn ServerHost,
        container: Container,
        selected: Option<u128>,
    ) {
        close_menus_at(host, &self.menus, container.level, container.pos, selected);
    }

    fn open_for(&self, host: &mut dyn ServerHost, player: PlayerRef, container: Container) {
        let settings = self.settings.lock().unwrap().clone();
        match open(host, container, player.uuid(), &settings) {
            Ok(Some((window, generation))) => {
                let previous = self.menus.lock().unwrap().insert(
                    player.uuid(),
                    Session {
                        window,
                        generation,
                        container,
                    },
                );
                if let Some(previous) = previous {
                    notify_trapped_change(host, previous.container.level, previous.container.pos);
                }
                notify_trapped_change(host, container.level, container.pos);
            }
            Ok(None) => {}
            Err(()) => {
                let _ = player.tell(
                    host,
                    Text::literal("This Lootr container could not be opened."),
                );
            }
        }
    }

    fn apply_config(&self, config: &api::ConfigFile, initial: bool) {
        if config.mod_id == "lootr"
            && config.kind == api::ConfigKind::Server
            && config.file == lifecycle::CONFIG_FILE
        {
            let parsed = Settings::parse(&config.text);
            if let Some(settings) = parsed {
                *self.settings.lock().unwrap() = settings;
            } else if initial {
                *self.settings.lock().unwrap() = Settings::invalid_config();
            }
        }
    }
}

#[api::horizon_mod]
impl Hooks for Lootr {
    fn register(&self, registrar: &mut dyn Registrar, _: &RegistrationContext) {
        let kind = registrar
            .block_entity_type("lootr:personal_loot")
            .blocks(&[CHEST, TRAPPED_CHEST, BARREL, SHULKER])
            .build();
        registrar
            .block_entity_part(
                &kind,
                TimerPart {
                    settings: Arc::clone(&self.settings),
                    menus: Arc::clone(&self.menus),
                },
            )
            .expect("registered Lootr timer part");
        let trapped = registrar.block_key(TRAPPED_CHEST);
        registrar.block_part(
            trapped,
            TrappedRedstone {
                menus: Arc::clone(&self.menus),
            },
        );
        for block in [CHEST, TRAPPED_CHEST, BARREL, SHULKER] {
            let key = registrar.block_key(block);
            // Personal inventories belong to players, not to the block entity.
            // Expose no shared slots to hoppers or other item capabilities.
            registrar.block_container(&key, api::ModContainer::default());
            registrar.block_part(
                key,
                ComparatorPart {
                    settings: Arc::clone(&self.settings),
                },
            );
        }
    }

    fn register_configs(&self, _: HostSide<'_>, event: &mut api::RegisterConfigsEvent<'_>) {
        event.configs.push(
            api::Config::new("lootr", api::ConfigKind::Server, lifecycle::DEFAULT_CONFIG)
                .file(lifecycle::CONFIG_FILE),
        );
    }

    fn register_commands(
        &self,
        _: &mut dyn ServerHost,
        event: &mut api::RegisterCommandsEvent<'_>,
    ) {
        event.commands.extend([
            api::Command::op("lootr status <pos:block_pos>", 2),
            api::Command::op("lootr inspect-claim <pos:block_pos> <uuid:word>", 2),
            api::Command::op("lootr openers <pos:block_pos>", 2),
            api::Command::op("lootr openers <pos:block_pos> <after:word>", 2),
            api::Command::op("lootr prepare <pos:block_pos>", 2),
            api::Command::op("lootr inspect-area <from:block_pos> <to:block_pos>", 2),
            api::Command::op("lootr prepare-area <from:block_pos> <to:block_pos>", 2),
            api::Command::op("lootr reset-all <pos:block_pos>", 2),
            api::Command::op("lootr reset-player <pos:block_pos> <player:player>", 2),
            api::Command::op("lootr reset-uuid <pos:block_pos> <uuid:word>", 2),
            api::Command::op("lootr schedule-refresh <pos:block_pos>", 2),
            api::Command::op("lootr schedule-decay <pos:block_pos>", 2),
            api::Command::op("lootr decay <pos:block_pos>", 2),
        ]);
    }

    fn run_mod_command(
        &self,
        host: &mut dyn ServerHost,
        event: &mut api::RunModCommandEvent<'_>,
    ) -> Flow {
        let [root, action] = &event.command.literals[..] else {
            return Flow::Continue;
        };
        if root != "lootr" {
            return Flow::Continue;
        }
        let respond = |host: &mut dyn ServerHost, message: String| {
            let _ = host.commands().feedback(Text::literal(message));
        };
        if event.source.permission().level() < 2 {
            respond(host, "Lootr commands require operator level 2.".into());
            return Flow::Cancel;
        }
        let dimension = host.dimension().to_owned();
        let Some(level) = host.level(&dimension) else {
            respond(host, "The command dimension is not loaded.".into());
            return Flow::Cancel;
        };
        if level.dimension() != event.command.dimension {
            respond(host, "The command dimension is unavailable.".into());
            return Flow::Cancel;
        }
        if matches!(action.as_str(), "inspect-area" | "prepare-area") {
            let argument = |name| match event.command.argument(name) {
                Some(api::CommandArgumentValue::BlockPos(pos)) => Some(*pos),
                _ => None,
            };
            let (Some(from), Some(to)) = (argument("from"), argument("to")) else {
                respond(host, "Two block positions are required.".into());
                return Flow::Cancel;
            };
            let Some(area) = InspectArea::new(from, to) else {
                let name = if action == "inspect-area" {
                    "Inspect-area"
                } else {
                    "Prepare-area"
                };
                respond(
                    host,
                    format!("{name} is limited to {AREA_BLOCK_LIMIT} block positions."),
                );
                return Flow::Cancel;
            };
            let settings = self.settings.lock().unwrap().clone();
            let report = area.inspect(|pos| inspect_prepare_at(host, level, pos, &settings));
            let result = if action == "inspect-area" {
                report.summary(&dimension)
            } else {
                report
                    .prepare(|pos| {
                        if !level.is_loaded(host, pos) {
                            return Err("The candidate block became unavailable.");
                        }
                        let block = level
                            .block(host, pos)
                            .ok_or("The candidate block became unavailable.")?
                            .id(host);
                        prepare_conversion(host, level, pos, &block, &settings)
                    })
                    .summary(&dimension, &report)
            };
            respond(host, result);
            return Flow::Cancel;
        }
        let Some(api::CommandArgumentValue::BlockPos(pos)) = event.command.argument("pos") else {
            respond(host, "A block position is required.".into());
            return Flow::Cancel;
        };
        let Some(block) = level.block(host, *pos) else {
            respond(host, "The target block is not loaded.".into());
            return Flow::Cancel;
        };
        let block = block.id(host);
        if action == "prepare" {
            let settings = self.settings.lock().unwrap().clone();
            let message = match prepare_conversion(host, level, *pos, &block, &settings) {
                Ok(()) => format!(
                    "Prepared Lootr at {dimension} {} {} {}. No claim was created.",
                    pos[0], pos[1], pos[2]
                ),
                Err(reason) => reason.into(),
            };
            respond(host, message);
            return Flow::Cancel;
        }
        if !matches!(block.as_str(), CHEST | TRAPPED_CHEST | BARREL | SHULKER) {
            respond(
                host,
                "The target is not a converted Lootr container.".into(),
            );
            return Flow::Cancel;
        }
        let Some(entity) = host.block_entity(level, *pos) else {
            respond(host, "The Lootr block entity is unavailable.".into());
            return Flow::Cancel;
        };
        let Some(mut data) = entity.data(host) else {
            respond(host, "The Lootr data could not be read.".into());
            return Flow::Cancel;
        };
        let container = Container {
            entity,
            level,
            pos: *pos,
        };
        let location = format!("{dimension} {} {} {}", pos[0], pos[1], pos[2]);
        match action.as_str() {
            "status" => {
                let (refresh, decay) = lifecycle::deadlines(&data);
                respond(
                    host,
                    format!(
                        "Lootr {location}: {} claims, refresh at {}, decay at {}.",
                        storage::claimed_players(&data),
                        refresh.map_or("disabled".into(), |tick| tick.to_string()),
                        decay.map_or("disabled".into(), |tick| tick.to_string())
                    ),
                );
            }
            "openers" => {
                let after = match event.command.argument("after") {
                    None => None,
                    Some(api::CommandArgumentValue::String(input)) => {
                        let Some(uuid) = parse_player_uuid(input) else {
                            respond(host, "Enter a valid opener cursor UUID.".into());
                            return Flow::Cancel;
                        };
                        Some(uuid)
                    }
                    _ => return Flow::Cancel,
                };
                let page = storage::claim_page(&data, after);
                respond(
                    host,
                    format!(
                        "Lootr {location}: {} saved claims, {} shown.",
                        page.total,
                        page.owners.len()
                    ),
                );
                for owner in &page.owners {
                    respond(host, format!("Claim owner UUID: {owner:032x}"));
                }
                if page.has_more
                    && let Some(owner) = page.owners.last()
                {
                    respond(
                        host,
                        format!(
                            "Next page: /lootr openers {} {} {} {owner:032x}",
                            pos[0], pos[1], pos[2]
                        ),
                    );
                }
            }
            "reset-all" => {
                storage::clear_inventories(&mut data);
                lifecycle::advance_generation(&mut data);
                if storage::replace(host, entity, data).is_ok() {
                    self.close_container_menus(host, container, None);
                    respond(host, format!("Reset all personal loot at {location}."));
                } else {
                    respond(host, "The Lootr reset could not be saved.".into());
                }
            }
            "inspect-claim" | "reset-player" | "reset-uuid" => {
                let uuid = if action == "reset-player" {
                    let Some(api::CommandArgumentValue::Player(player)) =
                        event.command.argument("player")
                    else {
                        respond(host, "An online player is required.".into());
                        return Flow::Cancel;
                    };
                    player.uuid()
                } else {
                    let Some(api::CommandArgumentValue::String(input)) =
                        event.command.argument("uuid")
                    else {
                        respond(host, "A player UUID is required.".into());
                        return Flow::Cancel;
                    };
                    let Some(uuid) = parse_player_uuid(input) else {
                        respond(host, "Enter a valid player UUID.".into());
                        return Flow::Cancel;
                    };
                    uuid
                };
                if action == "inspect-claim" {
                    respond(host, claim_status(&data, uuid).into());
                } else if !storage::remove_inventory(&mut data, uuid) {
                    respond(host, "That player has not claimed this container.".into());
                } else if storage::replace(host, entity, data).is_ok() {
                    self.close_container_menus(host, container, Some(uuid));
                    respond(
                        host,
                        format!("Reset that player's personal loot at {location}."),
                    );
                } else {
                    respond(host, "The Lootr reset could not be saved.".into());
                }
            }
            "schedule-refresh" | "schedule-decay" => {
                let (timer, name) = if action == "schedule-refresh" {
                    (Timer::Refresh, "refresh")
                } else {
                    (Timer::Decay, "decay")
                };
                if storage::table(&data, storage::TABLE).is_none() {
                    respond(host, "The Lootr container has no valid loot table.".into());
                    return Flow::Cancel;
                }
                let Some(now) = level.game_time(host) else {
                    respond(
                        host,
                        "The command dimension's game time is unavailable.".into(),
                    );
                    return Flow::Cancel;
                };
                let deadline = self
                    .settings
                    .lock()
                    .unwrap()
                    .schedule(&mut data, timer, now);
                if let Some(deadline) = deadline {
                    if storage::replace(host, entity, data).is_ok() {
                        respond(
                            host,
                            format!("Scheduled Lootr {name} at {location} for tick {deadline}."),
                        );
                    } else {
                        respond(host, "The Lootr deadline could not be saved.".into());
                    }
                } else {
                    respond(
                        host,
                        format!("Lootr {name} is disabled. Set {name}_ticks above zero first."),
                    );
                }
            }
            "decay" => {
                if level.remove_block(host, *pos, false) {
                    self.close_container_menus(host, container, None);
                    respond(host, format!("Removed Lootr container at {location}."));
                } else {
                    respond(host, "The Lootr container could not be removed.".into());
                }
            }
            _ => return Flow::Continue,
        }
        Flow::Cancel
    }

    fn config_loading(&self, host: HostSide<'_>, event: &mut api::ConfigLoadingEvent<'_>) {
        if matches!(host, HostSide::Server(_)) {
            self.apply_config(event.config, true);
        }
    }

    fn config_reloading(&self, host: HostSide<'_>, event: &mut api::ConfigReloadingEvent<'_>) {
        if matches!(host, HostSide::Server(_)) {
            self.apply_config(event.config, false);
        }
    }

    fn right_click_block(&self, host: HostSide<'_>, event: &mut RightClickBlockEvent<'_>) -> Flow {
        let HostSide::Server(host) = host else {
            return Flow::Continue;
        };
        let click = event.click;
        if click.hand != Hand::Main || *event.use_block == api::TriState::False {
            return Flow::Continue;
        }
        let Some(player) = host.player(click.player) else {
            return Flow::Continue;
        };
        if player.is_spectator(host) != Some(false)
            || player.is_secondary_use_active(host) != Some(false)
        {
            return Flow::Continue;
        }
        let Some(level) = player.level(host) else {
            return Flow::Continue;
        };
        let pos = click.pos;
        let Some(block) = level.block(host, pos) else {
            return Flow::Continue;
        };
        let block = block.id(host);
        let (entity, converted) = match block.as_str() {
            CHEST | TRAPPED_CHEST | BARREL | SHULKER => (host.block_entity(level, pos), false),
            _ => match replacement(&block) {
                Some(target) => {
                    let settings = self.settings.lock().unwrap().clone();
                    (convert(host, level, pos, target, &settings), true)
                }
                None => (None, false),
            },
        };
        let Some(entity) = entity else {
            return Flow::Continue;
        };
        let container = Container { entity, level, pos };
        *event.cancellation_result = InteractionResult::SuccessServer;
        let mut pending = self.pending.lock().unwrap();
        if converted {
            if let Some(tick) = level.game_time(host) {
                // Horizon's generic chest screen binds to the last clicked block if it still
                // looks like a chest. Broadcast the conversion before sending the open screen.
                pending.insert(click.player, (container, tick.saturating_add(2)));
            }
        } else if !pending
            .get(&click.player)
            .is_some_and(|(queued, _)| queued.entity == entity)
        {
            pending.remove(&click.player);
            drop(pending);
            self.open_for(host, player, container);
        }
        Flow::Cancel
    }

    fn level_tick_post(&self, host: HostSide<'_>, event: &mut api::LevelTickPostEvent) {
        let HostSide::Server(host) = host else {
            return;
        };
        let level = event.level;
        let Some(tick) = level.game_time(host) else {
            return;
        };
        let due: Vec<_> = self
            .pending
            .lock()
            .unwrap()
            .extract_if(|_, (container, at)| container.level == level && *at <= tick)
            .map(|(player, (container, _))| (player, container))
            .collect();
        for (uuid, container) in due {
            if let Some(player) = host.player(uuid)
                && container.still_reachable(host, player)
            {
                self.open_for(host, player, container);
            }
        }
    }

    fn menu_clicked(&self, host: &mut dyn ServerHost, event: &mut MenuClickedEvent) {
        let session = self.menus.lock().unwrap().get(&event.uuid).copied();
        let Some(session) = session.filter(|session| session.window == event.window) else {
            return;
        };
        let Some(player) = host.player(event.uuid) else {
            return;
        };
        if !session.container.still_reachable(host, player) {
            host.close_menu(event.uuid);
            return;
        }
        let Some(menu) = host.menu(event.uuid, event.window) else {
            return;
        };
        let settings = self.settings.lock().unwrap().clone();
        let Ok(Some((mut data, false))) = active_data(host, session.container, &settings, false)
        else {
            host.close_menu(event.uuid);
            return;
        };
        if session.generation != lifecycle::generation(&data) {
            host.close_menu(event.uuid);
            return;
        }
        let Ok(mut slots) = storage::read_inventory(host, &data, event.uuid) else {
            host.close_menu(event.uuid);
            return;
        };

        if let Ok(slot) = usize::try_from(event.slot)
            && slot < storage::SLOTS
            && matches!(event.mode, 0 | 1)
            && matches!(event.button, 0 | 1)
            && let Some(stack) = slots[slot].clone()
        {
            let amount = if event.mode == 0 && event.button == 1 {
                1
            } else {
                stack.count()
            };
            let split = stack.split(amount);
            let mut updated = slots.clone();
            updated[slot] = split.remainder;
            let result = host.transaction(|host, _| {
                storage::set_inventory(host, &mut data, event.uuid, &updated)?;
                storage::replace(host, session.container.entity, data)?;
                player
                    .give_stack(host, split.taken.ok_or(())?)
                    .map_err(|_| ())
            });
            if result.is_ok() {
                slots = updated;
            }
        }
        // Send the authoritative contents, including the carried stack and player inventory.
        // This corrects client-side predictions for clicks the loot screen does not handle.
        if menu.container_id(host) == Some(event.window) {
            let _ = host.menu_set_items(event.uuid, event.window, slots);
        }
    }

    fn menu_closed(&self, host: &mut dyn ServerHost, event: &mut MenuClosedEvent) {
        let mut menus = self.menus.lock().unwrap();
        let closed = if menus
            .get(&event.uuid)
            .is_some_and(|entry| entry.window == event.window)
        {
            menus.remove(&event.uuid)
        } else {
            None
        };
        drop(menus);
        if let Some(closed) = closed {
            notify_trapped_change(host, closed.container.level, closed.container.pos);
        }
    }

    fn player_logged_out(
        &self,
        host: &mut dyn ServerHost,
        event: &mut api::PlayerLoggedOutEvent<'_>,
    ) {
        let closed = self.menus.lock().unwrap().remove(&event.player);
        self.pending.lock().unwrap().remove(&event.player);
        if let Some(closed) = closed {
            notify_trapped_change(host, closed.container.level, closed.container.pos);
        }
    }

    fn level_unload(&self, _: &mut dyn ServerHost, event: &mut api::LevelUnloadEvent<'_>) {
        self.menus
            .lock()
            .unwrap()
            .retain(|_, entry| entry.container.level.dimension_id() != event.dimension);
        self.pending
            .lock()
            .unwrap()
            .retain(|_, (container, _)| container.level.dimension_id() != event.dimension);
    }
}

fn center(pos: [i32; 3]) -> [f64; 3] {
    pos.map(|coordinate| f64::from(coordinate) + 0.5)
}

// Inspect the saved marker only. A depleted claim still exists, and inspection
// must never decode its contents, roll an inventory, or open a menu as its owner.
fn claim_status(data: &api::Compound, uuid: u128) -> &'static str {
    if storage::has_inventory(data, uuid) {
        "That UUID has a saved Lootr claim."
    } else {
        "That UUID does not have a saved Lootr claim."
    }
}

fn parse_player_uuid(input: &str) -> Option<u128> {
    let bytes = input.as_bytes();
    if bytes.len() == 36
        && [8, 13, 18, 23]
            .into_iter()
            .any(|index| bytes[index] != b'-')
    {
        return None;
    }
    if !matches!(bytes.len(), 32 | 36) {
        return None;
    }
    let hex: String = bytes
        .iter()
        .copied()
        .filter(|byte| *byte != b'-')
        .map(char::from)
        .collect();
    if hex.len() != 32 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    u128::from_str_radix(&hex, 16).ok()
}

/// Operator pre-conversion is deliberately narrower than automatic conversion:
/// it must not touch the neighbor of a paired chest or discard custom data.
fn prepare_target(block: &str, pairing: Option<&str>) -> Result<&'static str, &'static str> {
    match block {
        "minecraft:chest" | "minecraft:trapped_chest" if pairing != Some("single") => {
            Err("Prepare requires an unpaired chest.")
        }
        "minecraft:chest"
        | "minecraft:trapped_chest"
        | "minecraft:barrel"
        | "minecraft:shulker_box" => replacement(block).ok_or("No Lootr replacement is available."),
        _ => Err("Prepare requires a supported vanilla container, not an existing Lootr block."),
    }
}

fn validate_prepare_data(
    data: &api::Compound,
    dimension: &str,
    settings: &Settings,
) -> Result<(), &'static str> {
    for (field, value) in data {
        let safe = match field.to_string_lossy().as_str() {
            "LootTable" => matches!(value, Tag::String(_)),
            "LootTableSeed" => matches!(value, Tag::Long(_)),
            "Items" => matches!(value, Tag::List(items) if items.is_empty()),
            "components" => matches!(value, Tag::Compound(parts) if parts.is_empty()),
            "keepPacked" => matches!(value, Tag::Byte(0)),
            // Do not re-create custom names, locks, mod data or arbitrary
            // contents on a different block type during an operator command.
            _ => false,
        };
        if !safe {
            return Err(
                "Prepare will not replace shared items, custom data, or malformed metadata.",
            );
        }
    }
    let table = storage::table(data, "LootTable")
        .ok_or("Prepare requires a valid, unopened vanilla loot table.")?;
    settings
        .allows_conversion(dimension, &table)
        .then_some(())
        .ok_or("Lootr conversion filters exclude this container.")
}

fn prepare_conversion(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    block: &str,
    settings: &Settings,
) -> Result<(), &'static str> {
    if !level.is_loaded(host, pos) {
        return Err("Prepare requires a loaded block.");
    }
    let target = check_prepare_candidate(host, level, pos, block, settings)?;
    // Reuse the existing pending-table conversion. No call to open or roll
    // loot, no pending menu, and no timer or owner claim is created here.
    convert(host, level, pos, target, settings)
        .map(|_| ())
        .ok_or("Lootr could not prepare the target block.")
}

fn check_prepare_candidate(
    host: &dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    block: &str,
    settings: &Settings,
) -> Result<&'static str, &'static str> {
    let target = prepare_target(block, level.block_property(host, pos, "type").as_deref())?;
    let entity = host
        .block_entity(level, pos)
        .ok_or("The target block entity is unavailable.")?;
    let data = entity
        .data(host)
        .ok_or("The target block data could not be read.")?;
    validate_prepare_data(&data, level.dimension_id(), settings)?;
    replacement_state(host, level, pos, target).ok_or("The replacement state is unavailable.")?;
    Ok(target)
}

const AREA_BLOCK_LIMIT: i128 = 4096;
const AREA_PREVIEW_LIMIT: usize = 8;
const AREA_PREPARE_LIMIT: usize = 32;

struct InspectArea {
    min: [i32; 3],
    max: [i32; 3],
}

enum AreaCell {
    Ready,
    NotReady,
    Converted,
    Other,
    Unavailable,
}

#[derive(Default)]
struct InspectReport {
    ready: usize,
    not_ready: usize,
    converted: usize,
    other: usize,
    unavailable: usize,
    candidates: Vec<[i32; 3]>,
}

#[derive(Debug, PartialEq, Eq)]
enum PrepareReport {
    Unavailable,
    TooMany,
    Complete(usize),
    Stopped {
        prepared: usize,
        at: [i32; 3],
        reason: &'static str,
    },
}

impl InspectArea {
    fn new(from: [i32; 3], to: [i32; 3]) -> Option<Self> {
        let min = std::array::from_fn(|i| from[i].min(to[i]));
        let max = std::array::from_fn(|i| from[i].max(to[i]));
        // Full signed-coordinate widths fit individually and as a volume in i128.
        let positions: i128 = (0..3)
            .map(|i| i128::from(max[i]) - i128::from(min[i]) + 1)
            .product();
        (positions <= AREA_BLOCK_LIMIT).then_some(Self { min, max })
    }

    fn inspect(&self, mut inspect: impl FnMut([i32; 3]) -> AreaCell) -> InspectReport {
        let mut report = InspectReport::default();
        for x in self.min[0]..=self.max[0] {
            for y in self.min[1]..=self.max[1] {
                for z in self.min[2]..=self.max[2] {
                    let pos = [x, y, z];
                    match inspect(pos) {
                        AreaCell::Ready => {
                            report.ready += 1;
                            if report.candidates.len() < AREA_PREPARE_LIMIT {
                                report.candidates.push(pos);
                            }
                        }
                        AreaCell::NotReady => report.not_ready += 1,
                        AreaCell::Converted => report.converted += 1,
                        AreaCell::Other => report.other += 1,
                        AreaCell::Unavailable => report.unavailable += 1,
                    }
                }
            }
        }
        report
    }
}

impl InspectReport {
    fn summary(&self, dimension: &str) -> String {
        let mut out = format!(
            "Lootr area in {dimension}: {} ready, {} ineligible vanilla containers, {} already Lootr, {} other, {} unavailable. No blocks changed.",
            self.ready, self.not_ready, self.converted, self.other, self.unavailable
        );
        if !self.candidates.is_empty() {
            let points = self
                .candidates
                .iter()
                .take(AREA_PREVIEW_LIMIT)
                .map(|[x, y, z]| format!("{x} {y} {z}"))
                .collect::<Vec<_>>();
            out.push_str(&format!(" Prepare candidates: {}.", points.join(" | ")));
            if self.ready > AREA_PREVIEW_LIMIT {
                out.push_str(" Only the first eight are listed.");
            }
        }
        out
    }

    fn prepare(
        &self,
        mut apply: impl FnMut([i32; 3]) -> Result<(), &'static str>,
    ) -> PrepareReport {
        if self.unavailable != 0 {
            return PrepareReport::Unavailable;
        }
        if self.ready > AREA_PREPARE_LIMIT {
            return PrepareReport::TooMany;
        }
        // This is a sequence of individually revalidated prepares, not a
        // transaction over block states. Stop at the first write refusal.
        for (prepared, &at) in self.candidates.iter().enumerate() {
            if let Err(reason) = apply(at) {
                return PrepareReport::Stopped {
                    prepared,
                    at,
                    reason,
                };
            }
        }
        PrepareReport::Complete(self.candidates.len())
    }
}

impl PrepareReport {
    fn summary(self, dimension: &str, plan: &InspectReport) -> String {
        match self {
            Self::Unavailable => format!(
                "Prepare-area requires all positions to be available. {} unavailable. No blocks changed.",
                plan.unavailable
            ),
            Self::TooMany => format!(
                "Prepare-area is limited to {AREA_PREPARE_LIMIT} ready containers. {} ready. No blocks changed.",
                plan.ready
            ),
            Self::Complete(count) => format!(
                "Prepared {count} Lootr containers in {dimension}. Skipped {} ineligible vanilla containers, {} already Lootr and {} other. No claims were created.",
                plan.not_ready, plan.converted, plan.other
            ),
            Self::Stopped {
                prepared,
                at: [x, y, z],
                reason,
            } => format!(
                "Prepare-area stopped at {dimension} {x} {y} {z} after preparing {prepared} of {} candidates. {reason} Later targets were not attempted. Use inspect-area to check the current state.",
                plan.ready
            ),
        }
    }
}

fn inspect_prepare_at(
    host: &dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    settings: &Settings,
) -> AreaCell {
    // Do not fetch a block or its NBT when its chunk or Y is unavailable.
    if !level.is_loaded(host, pos) {
        return AreaCell::Unavailable;
    }
    let Some(block) = level.block(host, pos) else {
        return AreaCell::Unavailable;
    };
    let block = block.id(host);
    match block.as_str() {
        CHEST | TRAPPED_CHEST | BARREL | SHULKER => AreaCell::Converted,
        "minecraft:chest"
        | "minecraft:trapped_chest"
        | "minecraft:barrel"
        | "minecraft:shulker_box" => {
            if check_prepare_candidate(host, level, pos, &block, settings).is_ok() {
                AreaCell::Ready
            } else {
                AreaCell::NotReady
            }
        }
        _ => AreaCell::Other,
    }
}

fn replacement_state(
    host: &dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    target: &str,
) -> Option<api::BlockState> {
    let facing = level.block_property(host, pos, "facing")?;
    let waterlogged = if matches!(target, CHEST | TRAPPED_CHEST) {
        format!(
            ",type=single,waterlogged={}",
            level.block_property(host, pos, "waterlogged")?
        )
    } else {
        String::new()
    };
    host.block_state_id(&format!("{target}[facing={facing}{waterlogged}]"))
}

fn convert(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    target: &str,
    settings: &Settings,
) -> Option<BlockEntityRef> {
    let original = host.block_entity(level, pos)?;
    let data = original.data(host)?;
    let table = storage::table(&data, "LootTable")?;
    if !settings.allows_conversion(level.dimension_id(), &table) {
        return None;
    }
    if data.contains_key(&"lock".into())
        || data.contains_key(&"Lock".into())
        || matches!(data.get(&"Items".into()), Some(Tag::List(items)) if !items.is_empty())
    {
        return None;
    }
    let previous_state = level.block_state(host, pos)?;
    // Lootr turns each eligible half into a single chest. Neighbor shape updates
    // separate the other half without replacing its pending table or inventory.
    let next_state = replacement_state(host, level, pos, target)?;
    let title = original.name(host);
    let flags = BlockUpdateFlags::CLIENTS
        | BlockUpdateFlags::NEIGHBORS
        | BlockUpdateFlags::SKIP_BLOCK_ENTITY_SIDE_EFFECTS;
    // The pinned host unpacks the old pending table while removing the old
    // entity, even with SKIP_BLOCK_ENTITY_SIDE_EFFECTS. Detach its metadata
    // before replacement, without consuming it through the loot engine.
    host.transaction(|host, _| {
        storage::replace(host, original, storage::without_pending_loot(&data))?;
        // Only the saved data is journaled. On refusal no block was replaced
        // and the abort restores its pending table and seed.
        matches!(level.set_block(host, pos, next_state, flags), Ok(true))
            .then_some(())
            .ok_or(())
    })
    .ok()?;
    let installed = host.block_entity(level, pos).filter(|entity| {
        storage::initialize(host, *entity, &table, title.as_deref(), &data).is_ok()
    });
    if installed.is_none()
        && level.set_block(host, pos, previous_state, flags).ok() == Some(true)
        && let Some(restored) = host.block_entity(level, pos)
    {
        let _ = restored.replace_data(host, data);
    }
    installed
}

fn active_data(
    host: &mut dyn ServerHost,
    container: Container,
    settings: &Settings,
    opening: bool,
) -> Result<Option<(api::Compound, bool)>, ()> {
    let mut data = container.entity.data(host).ok_or(())?;
    let now = container.level.game_time(host).ok_or(())?;
    match settings.visit(&mut data, now, opening) {
        Visit::Decayed => container
            .level
            .remove_block(host, container.pos, false)
            .then_some(None)
            .ok_or(()),
        Visit::Changed if !opening => {
            storage::replace(host, container.entity, data)?;
            Ok(None)
        }
        visit => Ok(Some((data, matches!(visit, Visit::Changed)))),
    }
}

fn open(
    host: &mut dyn ServerHost,
    container: Container,
    player: u128,
    settings: &Settings,
) -> Result<Option<(i32, i64)>, ()> {
    let Some((mut data, changed)) = active_data(host, container, settings, true)? else {
        return Ok(None);
    };
    let table = storage::table(&data, storage::TABLE).ok_or(())?;
    let claimed = storage::has_inventory(&data, player);
    let slots = if claimed {
        storage::read_inventory(host, &data, player)?
    } else {
        let stacks = container
            .level
            .roll_loot(host, &table, center(container.pos), None, None)
            .map_err(|_| ())?
            .ok_or(())?;
        let mut slots: Vec<Option<ItemStack>> =
            stacks.into_iter().take(storage::SLOTS).map(Some).collect();
        slots.resize_with(storage::SLOTS, || None);
        storage::set_inventory(host, &mut data, player, &slots)?;
        slots
    };
    let title = match data.get(&storage::TITLE.into()) {
        Some(Tag::String(title)) => title.to_string_lossy(),
        _ => "Personal Loot".into(),
    };
    let generation = lifecycle::generation(&data);
    if changed || !claimed {
        storage::replace(host, container.entity, data)?;
    }
    host.open_menu(
        player,
        3,
        Text::literal(title),
        slots,
        MenuReplace::CloseFirst,
    )
    .map(|window| window.map(|id| (id, generation)))
    .map_err(|_| ())
}

#[cfg(test)]
mod command_tests {
    use super::*;
    use api::{prelude::PlayersHost, testing::FakeHost};

    #[test]
    fn operator_commands_are_registered_at_level_two() {
        let mut host = FakeHost::new();
        let mut commands = Vec::new();
        Lootr::default().register_commands(
            &mut host,
            &mut api::RegisterCommandsEvent {
                commands: &mut commands,
            },
        );
        assert_eq!(commands.len(), 13);
        assert!(commands.iter().all(|command| command.level == 2));
        assert!(
            commands.iter().any(
                |command| command.usage == "lootr reset-player <pos:block_pos> <player:player>"
            )
        );
        assert!(
            commands
                .iter()
                .any(|command| command.usage == "lootr reset-uuid <pos:block_pos> <uuid:word>")
        );
        assert!(
            commands
                .iter()
                .any(|command| command.usage == "lootr inspect-claim <pos:block_pos> <uuid:word>")
        );
        for action in ["inspect-area", "prepare-area"] {
            assert!(commands.iter().any(|command| {
                command.usage == format!("lootr {action} <from:block_pos> <to:block_pos>")
            }));
        }
        for usage in [
            "lootr openers <pos:block_pos>",
            "lootr openers <pos:block_pos> <after:word>",
        ] {
            assert!(commands.iter().any(|command| command.usage == usage));
        }
        for action in ["prepare", "schedule-refresh", "schedule-decay", "decay"] {
            assert!(
                commands
                    .iter()
                    .any(|command| command.usage == format!("lootr {action} <pos:block_pos>"))
            );
        }
    }

    #[test]
    fn every_lootr_command_refuses_non_operators_before_world_lookup() {
        let mut host = FakeHost::new();
        let dimension = host.level.level().dimension();
        host.join(2, 2);
        host.join(1, 1);
        let player = host.player(2).unwrap();
        let owner = host.player(1).unwrap();
        let uuid = api::CommandArgument::new(
            "uuid".into(),
            api::CommandArgumentValue::String(format!("{:032x}", owner.uuid())),
        );
        let target =
            api::CommandArgument::new("player".into(), api::CommandArgumentValue::Player(owner));
        let pos = api::CommandArgument::new(
            "pos".into(),
            api::CommandArgumentValue::BlockPos([1, 64, 1]),
        );
        let after = api::CommandArgument::new(
            "after".into(),
            api::CommandArgumentValue::String(format!("{:032x}", owner.uuid())),
        );
        let from = api::CommandArgument::new(
            "from".into(),
            api::CommandArgumentValue::BlockPos([0, 64, 0]),
        );
        let to =
            api::CommandArgument::new("to".into(), api::CommandArgumentValue::BlockPos([1, 64, 1]));
        let lootr = Lootr::default();

        for permission in [api::PermissionLevel::All, api::PermissionLevel::Moderators] {
            for (action, arguments) in [
                ("status", vec![pos.clone()]),
                ("inspect-claim", vec![pos.clone(), uuid.clone()]),
                ("openers", vec![pos.clone()]),
                ("openers", vec![pos.clone(), after.clone()]),
                ("reset-uuid", vec![pos.clone(), uuid.clone()]),
                ("reset-player", vec![pos.clone(), target.clone()]),
                ("reset-all", vec![pos.clone()]),
                ("prepare", vec![pos.clone()]),
                ("inspect-area", vec![from.clone(), to.clone()]),
                ("prepare-area", vec![from.clone(), to.clone()]),
                ("schedule-refresh", vec![pos.clone()]),
                ("schedule-decay", vec![pos.clone()]),
                ("decay", vec![pos.clone()]),
            ] {
                let command = api::CommandInvocation::new(
                    vec!["lootr".into(), action.into()],
                    arguments,
                    dimension,
                    [0.0, 64.0, 0.0],
                );
                let result = lootr.run_mod_command(
                    &mut host,
                    &mut api::RunModCommandEvent {
                        source: &api::CommandSource::Player { player, permission },
                        command: &command,
                        cancelled: false,
                    },
                );
                assert!(matches!(result, Flow::Cancel));
                assert_eq!(
                    host.commands.feedback.pop(),
                    Some(Text::literal("Lootr commands require operator level 2.")),
                    "{action}"
                );
            }
        }
        assert!(host.messages.broadcast_lines().is_empty());
    }

    #[test]
    fn area_bounds_are_inclusive_reversible_and_safe_at_coordinate_limits() {
        let mut visited = Vec::new();
        InspectArea::new([0, 65, 1], [-1, 64, 0])
            .unwrap()
            .inspect(|pos| {
                visited.push(pos);
                AreaCell::Other
            });
        assert_eq!(visited.len(), 8);
        assert_eq!(visited[0], [-1, 64, 0]);
        assert_eq!(visited[7], [0, 65, 1]);
        assert!(InspectArea::new([0, 0, 0], [15, 15, 15]).is_some());
        assert!(InspectArea::new([0, 0, 0], [15, 16, 15]).is_none());
        assert!(InspectArea::new([i32::MIN; 3], [i32::MAX; 3]).is_none());
        for corner in [[i32::MIN; 3], [i32::MAX; 3]] {
            let result = InspectArea::new(corner, corner).unwrap().inspect(|pos| {
                assert_eq!(pos, corner);
                AreaCell::Unavailable
            });
            assert_eq!(result.unavailable, 1);
        }
    }

    #[test]
    fn area_preview_only_lists_ready_cells_and_caps_output() {
        let report = InspectArea::new([0, 64, 0], [14, 64, 0])
            .unwrap()
            .inspect(|pos| match pos[0] {
                0 => AreaCell::NotReady,
                1 => AreaCell::Converted,
                2 => AreaCell::Other,
                3 => AreaCell::Unavailable,
                _ => AreaCell::Ready,
            });
        assert_eq!(
            (
                report.ready,
                report.not_ready,
                report.converted,
                report.other,
                report.unavailable
            ),
            (11, 1, 1, 1, 1)
        );
        assert_eq!(
            report.candidates,
            (4..15).map(|x| [x, 64, 0]).collect::<Vec<_>>()
        );
        let summary = report.summary("minecraft:overworld");
        assert!(summary.contains("1 unavailable. No blocks changed."));
        assert!(summary.contains("Only the first eight are listed."));
        assert!(!summary.contains("12 64 0"));
    }

    #[test]
    fn applying_a_batch_does_not_write_when_any_position_is_unavailable_or_the_plan_is_too_large() {
        let partial = InspectArea::new([0, 64, 0], [4, 64, 0])
            .unwrap()
            .inspect(|[x, _, _]| {
                if x == 3 {
                    AreaCell::Unavailable
                } else {
                    AreaCell::Ready
                }
            });
        let never = |_| panic!("refused preflight must not attempt a write");
        assert_eq!(partial.prepare(never), PrepareReport::Unavailable);
        let big = InspectArea::new([0, 64, 0], [32, 64, 0])
            .unwrap()
            .inspect(|_| AreaCell::Ready);
        assert_eq!(big.ready, 33);
        assert_eq!(big.candidates.len(), AREA_PREPARE_LIMIT);
        assert_eq!(big.prepare(never), PrepareReport::TooMany);
    }

    #[test]
    fn apply_visits_only_ready_cells_in_order_and_leaves_later_cells_untouched_after_refusal() {
        let plan = InspectArea::new([6, 64, 0], [0, 64, 0])
            .unwrap()
            .inspect(|[x, _, _]| match x {
                1 => AreaCell::NotReady,
                3 => AreaCell::Converted,
                5 => AreaCell::Other,
                _ => AreaCell::Ready,
            });
        let mut writes = Vec::new();
        let result = plan.prepare(|pos| {
            writes.push(pos);
            if pos[0] == 4 {
                Err("Candidate changed.")
            } else {
                Ok(())
            }
        });
        assert_eq!(writes, [[0, 64, 0], [2, 64, 0], [4, 64, 0]]);
        assert_eq!(
            result,
            PrepareReport::Stopped {
                prepared: 2,
                at: [4, 64, 0],
                reason: "Candidate changed."
            }
        );
        assert!(
            result
                .summary("minecraft:overworld", &plan)
                .contains("2 of 4 candidates")
        );
        assert_eq!(plan.prepare(|_| Ok(())), PrepareReport::Complete(4));
        let empty = InspectArea::new([0, 64, 0], [0, 64, 0])
            .unwrap()
            .inspect(|_| AreaCell::Converted);
        assert_eq!(
            empty.prepare(|_| panic!("nothing pending")),
            PrepareReport::Complete(0)
        );
    }

    #[test]
    fn claim_status_is_read_only_and_distinguishes_an_empty_claim_from_absence() {
        let mut data = api::Compound::new();
        let host = FakeHost::new();
        storage::set_inventory(&host, &mut data, 1, &[]).unwrap();
        // A saved marker can be inspected without decoding any private slots.
        data.insert(
            "lootr_player_00000000000000000000000000000002".into(),
            Tag::Int(7),
        );
        let before = data.clone();

        for uuid in [1, 2] {
            assert_eq!(
                claim_status(&data, uuid),
                "That UUID has a saved Lootr claim."
            );
        }
        assert_eq!(
            claim_status(&data, 3),
            "That UUID does not have a saved Lootr claim."
        );
        assert_eq!(data, before);
    }

    #[test]
    fn prepare_only_targets_single_plain_vanilla_containers() {
        for (source, pairing, target) in [
            ("minecraft:chest", Some("single"), CHEST),
            ("minecraft:trapped_chest", Some("single"), TRAPPED_CHEST),
            ("minecraft:barrel", None, BARREL),
            ("minecraft:shulker_box", None, SHULKER),
        ] {
            assert_eq!(prepare_target(source, pairing), Ok(target));
        }
        for (source, pairing) in [
            ("minecraft:chest", Some("left")),
            ("minecraft:trapped_chest", Some("right")),
            ("minecraft:chest", None),
            ("minecraft:red_shulker_box", None),
            ("minecraft:hopper", None),
            (CHEST, Some("single")),
        ] {
            assert!(prepare_target(source, pairing).is_err(), "{source}");
        }
    }

    #[test]
    fn prepare_requires_pending_table_and_refuses_shared_or_unpreserved_data() {
        let table = "lootr_qa:chests/sample";
        let dimension = "minecraft:overworld";
        let stock = Settings::default();
        let mut data = api::Compound::from([
            ("LootTable".into(), Tag::String(table.into())),
            ("LootTableSeed".into(), Tag::Long(-1234567890123)),
            ("Items".into(), Tag::List(vec![])),
            ("components".into(), Tag::Compound(api::Compound::new())),
            ("keepPacked".into(), Tag::Byte(0)),
        ]);
        assert_eq!(validate_prepare_data(&data, dimension, &stock), Ok(()));
        let filtered = Settings::parse(&format!("loot_table_blacklist = {table}")).unwrap();
        assert!(validate_prepare_data(&data, dimension, &filtered).is_err());
        let disabled = Settings::parse("disable_conversion = true").unwrap();
        assert!(validate_prepare_data(&data, dimension, &disabled).is_err());

        for (key, value) in [
            (
                "Items",
                Tag::List(vec![Tag::Compound(api::Compound::new())]),
            ),
            ("Items", Tag::Int(0)),
            ("lock", Tag::Compound(api::Compound::new())),
            ("Lock", Tag::String("key".into())),
            ("CustomName", Tag::String("Keep this".into())),
            ("LootTableSeed", Tag::Int(-99)),
            ("keepPacked", Tag::Byte(1)),
            (
                "components",
                Tag::Compound(api::Compound::from([(
                    "minecraft:custom_data".into(),
                    Tag::Compound(api::Compound::new()),
                )])),
            ),
            (
                "lootr_player_00000000000000000000000000000001",
                Tag::Compound(api::Compound::new()),
            ),
        ] {
            let mut changed = data.clone();
            changed.insert(key.into(), value);
            let before = changed.clone();
            assert!(
                validate_prepare_data(&changed, dimension, &stock).is_err(),
                "{key}"
            );
            assert_eq!(changed, before);
        }
        data.remove(&"LootTable".into());
        assert!(validate_prepare_data(&data, dimension, &stock).is_err());
    }

    #[test]
    fn offline_uuid_reset_uses_the_same_saved_claim_key_as_online_reset() {
        let id = parse_player_uuid("123e4567-e89b-12d3-a456-426614174000").unwrap();
        assert_eq!(
            parse_player_uuid("123E4567E89B12D3A456426614174000"),
            Some(id)
        );
        let mut data = api::Compound::new();
        storage::set_inventory(&FakeHost::new(), &mut data, id, &[]).unwrap();
        assert!(storage::has_inventory(&data, id));
        assert!(storage::remove_inventory(&mut data, id));
        assert!(!storage::has_inventory(&data, id));
        for invalid in [
            "123e4567-e89b-12d3-a456-42661417400",
            "123e4567-e89b-12d3-a456_426614174000",
            "123e4567e89b-12d3-a456-426614174000",
            "123e4567-e89b-12d3-a456-42661417400g",
        ] {
            assert_eq!(parse_player_uuid(invalid), None);
        }
    }
}

#[cfg(test)]
mod trapped_redstone_tests {
    use super::*;
    use api::prelude::BlockEntitiesHost;
    use api::testing::{FakeHost, FakeLevel};

    const POS: [i32; 3] = [10, 64, -2];

    fn container(host: &mut FakeHost, pos: [i32; 3]) -> Container {
        let level = host.level.level();
        host.level.block_entity(pos);
        Container {
            entity: host.block_entity(level, pos).unwrap(),
            level,
            pos,
        }
    }

    fn open_session(lootr: &Lootr, player: u128, window: i32, container: Container) {
        lootr.menus.lock().unwrap().insert(
            player,
            Session {
                window,
                generation: 0,
                container,
            },
        );
    }

    #[test]
    fn simultaneous_viewers_close_and_disconnect_independently() {
        let mut host = FakeHost::new();
        let chest = container(&mut host, POS);
        let lootr = Lootr::default();
        let count = || opener_count(&lootr.menus, chest.level.dimension_id(), POS);
        let close = |host: &mut FakeHost, uuid, window| {
            lootr.menu_closed(host, &mut MenuClosedEvent { uuid, window });
        };

        assert_eq!(count(), 0);
        open_session(&lootr, 1, 3, chest);
        assert_eq!(count(), 1);
        open_session(&lootr, 2, 3, chest); // Window IDs are per player.
        assert_eq!(count(), 2);

        // A queued close for an older window must not affect either current menu.
        close(&mut host, 1, 2);
        assert_eq!(count(), 2);
        close(&mut host, 1, 3);
        assert_eq!(count(), 1);

        lootr.player_logged_out(
            &mut host,
            &mut api::PlayerLoggedOutEvent {
                player: 2,
                name: "Guest",
            },
        );
        assert_eq!(count(), 0);
        close(&mut host, 2, 3); // A close after logout is harmless.
        assert_eq!(count(), 0);
    }

    #[test]
    fn signal_counts_only_the_matching_dimension_and_position_and_caps_at_fifteen() {
        let mut host = FakeHost::new();
        let mut nether = FakeHost::new();
        nether.level = FakeLevel::new("minecraft:the_nether");
        let chest = container(&mut host, POS);
        let neighbor = container(&mut host, [11, 64, -2]);
        let same_pos_nether = container(&mut nether, POS);
        let lootr = Lootr::default();

        open_session(&lootr, 100, 1, neighbor);
        open_session(&lootr, 101, 1, same_pos_nether);
        for player in 1..=14 {
            open_session(&lootr, player, 1, chest);
        }
        assert_eq!(
            opener_count(&lootr.menus, chest.level.dimension_id(), POS),
            14
        );
        for player in 15..=16 {
            open_session(&lootr, player, 1, chest);
        }
        assert_eq!(
            opener_count(&lootr.menus, chest.level.dimension_id(), POS),
            15
        );
        assert_eq!(
            opener_count(&lootr.menus, nether.level.level().dimension_id(), POS),
            1
        );
    }
}
