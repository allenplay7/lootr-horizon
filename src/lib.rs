use mod_api as api;

use api::{
    BlockEntityRef, BlockUpdateFlags, Flow, Hand, Hooks, HostSide, HostTransaction,
    InteractionResult, ItemStack, LevelRef, MenuClickedEvent, MenuClosedEvent, MenuReplace,
    PlayerRef, Registrar, RegistrationContext, RightClickBlockEvent, ServerHost, Tag, Text,
};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

mod advancements;
mod container_sounds;
mod lifecycle;
mod storage;
mod timer_feedback;

use container_sounds::Edge;
use lifecycle::{Settings, Timer, TimerNotice, Visit};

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
type ChangedViewers = (Container, Option<Edge>);

fn occupied(menus: &HashMap<u128, Session>, container: Container) -> bool {
    menus.values().any(|session| session.container == container)
}

fn insert_session(
    sessions: &MenuSessions,
    player: u128,
    session: Session,
) -> (Option<ChangedViewers>, Option<Edge>) {
    let mut menus = sessions.lock().unwrap();
    let was_occupied = occupied(&menus, session.container);
    let previous = menus
        .insert(player, session)
        .filter(|previous| previous.container != session.container)
        .map(|previous| {
            let old = previous.container;
            (old, (!occupied(&menus, old)).then_some(Edge::LastViewer))
        });
    (previous, (!was_occupied).then_some(Edge::FirstViewer))
}

fn remove_session(
    sessions: &MenuSessions,
    player: u128,
    window: Option<i32>,
) -> Option<ChangedViewers> {
    let mut menus = sessions.lock().unwrap();
    if !menus
        .get(&player)
        .is_some_and(|entry| window.is_none_or(|id| entry.window == id))
    {
        return None;
    }
    let container = menus.remove(&player)?.container;
    Some((
        container,
        (!occupied(&menus, container)).then_some(Edge::LastViewer),
    ))
}

fn notify_menu_change(
    host: &mut dyn ServerHost,
    sounds: &container_sounds::Queue,
    container: Container,
    edge: Option<Edge>,
) {
    notify_trapped_change(host, container.level, container.pos);
    if let Some(edge) = edge {
        container_sounds::enqueue(sounds, container, edge);
    }
}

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
    sounds: &container_sounds::Queue,
    level: LevelRef,
    pos: [i32; 3],
    selected: Option<u128>,
) {
    let current_entity = host.block_entity(level, pos);
    let mut menus = sessions.lock().unwrap();
    let players: Vec<_> = menus
        .iter()
        .filter(|(uuid, session)| {
            selected.is_none_or(|player| player == **uuid)
                && session.container.level == level
                && session.container.pos == pos
        })
        .map(|(uuid, session)| (*uuid, session.container))
        .collect();
    let closing_current = players
        .iter()
        .map(|(_, container)| *container)
        .find(|container| Some(container.entity) == current_entity);
    for (player, _) in &players {
        menus.remove(player);
    }
    drop(menus);
    for (player, _) in players {
        host.close_menu(player);
    }
    notify_trapped_change(host, level, pos);
    let emptied =
        closing_current.filter(|&container| !occupied(&sessions.lock().unwrap(), container));
    if let Some(container) = emptied {
        container_sounds::enqueue(sounds, container, Edge::LastViewer);
    }
}

struct TimerPart {
    settings: Arc<Mutex<Settings>>,
    menus: MenuSessions,
    sounds: container_sounds::Queue,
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
            Visit::Changed => {
                close_menus_at(host, &self.menus, &self.sounds, level, event.pos, None)
            }
            Visit::Decayed => {
                if level.remove_block(host, event.pos, false) {
                    close_menus_at(host, &self.menus, &self.sounds, level, event.pos, None);
                }
                *event.reply = api::BlockEntityTickReply::Unchanged;
            }
        }
    }
}

#[derive(Default)]
struct Lootr {
    menus: MenuSessions,
    sounds: container_sounds::Queue,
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
        close_menus_at(
            host,
            &self.menus,
            &self.sounds,
            container.level,
            container.pos,
            selected,
        );
    }

    fn open_for(&self, host: &mut dyn ServerHost, player: PlayerRef, container: Container) {
        let settings = self.settings.lock().unwrap().clone();
        match open(host, container, player.uuid(), &settings) {
            Ok(OpenOutcome::Opened(OpenedMenu {
                window,
                generation,
                count_first_open,
                notice,
            })) => {
                let (previous, opened) = insert_session(
                    &self.menus,
                    player.uuid(),
                    Session {
                        window,
                        generation,
                        container,
                    },
                );
                if let Some((previous, edge)) = previous {
                    notify_menu_change(host, &self.sounds, previous, edge);
                }
                notify_menu_change(host, &self.sounds, container, opened);
                if let Some(block) = container.level.block(host, container.pos) {
                    let id = block.id(host);
                    advancements::opened(host, player, &id);
                }
                if count_first_open {
                    advancements::count_first_open(host, player);
                }
                timer_feedback::send(host, player, notice);
            }
            Ok(OpenOutcome::Unavailable(notice)) => timer_feedback::send(host, player, notice),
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
        advancements::register(registrar);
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
                    sounds: Arc::clone(&self.sounds),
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
        let Some(api::CommandArgumentValue::BlockPos(pos)) = event.command.argument("pos") else {
            respond(host, "A block position is required.".into());
            return Flow::Cancel;
        };
        let dimension = host.dimension().to_owned();
        let Some(level) = host.level(&dimension) else {
            respond(host, "The command dimension is not loaded.".into());
            return Flow::Cancel;
        };
        if level.dimension() != event.command.dimension {
            respond(host, "The command dimension is unavailable.".into());
            return Flow::Cancel;
        }
        let Some(block) = level.block(host, *pos) else {
            respond(host, "The target block is not loaded.".into());
            return Flow::Cancel;
        };
        if !matches!(
            block.id(host).as_str(),
            CHEST | TRAPPED_CHEST | BARREL | SHULKER
        ) {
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
            "reset-player" | "reset-uuid" => {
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
                if !storage::remove_inventory(&mut data, uuid) {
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
        container_sounds::flush(host, &self.sounds, level);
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
        let Ok(ActiveData::Ready {
            mut data,
            changed: false,
            ..
        }) = active_data(host, session.container, &settings, false)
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
        if let Some((closed, edge)) = remove_session(&self.menus, event.uuid, Some(event.window)) {
            notify_menu_change(host, &self.sounds, closed, edge);
        }
    }

    fn player_logged_out(
        &self,
        host: &mut dyn ServerHost,
        event: &mut api::PlayerLoggedOutEvent<'_>,
    ) {
        let closed = remove_session(&self.menus, event.player, None);
        self.pending.lock().unwrap().remove(&event.player);
        if let Some((closed, edge)) = closed {
            notify_menu_change(host, &self.sounds, closed, edge);
        }
    }

    fn level_unload(&self, _: &mut dyn ServerHost, event: &mut api::LevelUnloadEvent<'_>) {
        self.sounds
            .lock()
            .unwrap()
            .retain(|(container, _)| container.level.dimension_id() != event.dimension);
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
    let facing = level.block_property(host, pos, "facing")?;
    let previous_state = level.block_state(host, pos)?;
    // Lootr turns each eligible half into a single chest. Neighbor shape updates
    // separate the other half without replacing its pending table or inventory.
    let waterlogged = if matches!(target, CHEST | TRAPPED_CHEST) {
        format!(
            ",type=single,waterlogged={}",
            level.block_property(host, pos, "waterlogged")?
        )
    } else {
        String::new()
    };
    let next_state = host.block_state_id(&format!("{target}[facing={facing}{waterlogged}]"))?;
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

enum ActiveData {
    Ready {
        data: api::Compound,
        changed: bool,
        notice: Option<TimerNotice>,
    },
    Unavailable(Option<TimerNotice>),
}

fn active_data(
    host: &mut dyn ServerHost,
    container: Container,
    settings: &Settings,
    opening: bool,
) -> Result<ActiveData, ()> {
    let mut data = container.entity.data(host).ok_or(())?;
    let now = container.level.game_time(host).ok_or(())?;
    let (visit, notice) = if opening {
        settings.visit_opening(&mut data, now)
    } else {
        (settings.visit(&mut data, now, false), None)
    };
    match visit {
        Visit::Decayed => container
            .level
            .remove_block(host, container.pos, false)
            .then_some(ActiveData::Unavailable(notice))
            .ok_or(()),
        Visit::Changed if !opening => {
            storage::replace(host, container.entity, data)?;
            Ok(ActiveData::Unavailable(None))
        }
        visit => Ok(ActiveData::Ready {
            data,
            changed: matches!(visit, Visit::Changed),
            notice,
        }),
    }
}

struct OpenedMenu {
    window: i32,
    generation: i64,
    count_first_open: bool,
    notice: Option<TimerNotice>,
}

enum OpenOutcome {
    Opened(OpenedMenu),
    Unavailable(Option<TimerNotice>),
}

fn open(
    host: &mut dyn ServerHost,
    container: Container,
    player: u128,
    settings: &Settings,
) -> Result<OpenOutcome, ()> {
    let (mut data, changed, notice) = match active_data(host, container, settings, true)? {
        ActiveData::Ready {
            data,
            changed,
            notice,
        } => (data, changed, notice),
        ActiveData::Unavailable(notice) => return Ok(OpenOutcome::Unavailable(notice)),
    };
    let table = storage::table(&data, storage::TABLE).ok_or(())?;
    let claimed = storage::has_inventory(&data, player);
    if !claimed {
        let stacks = container
            .level
            .roll_loot(host, &table, center(container.pos), None, None)
            .map_err(|_| ())?
            .ok_or(())?;
        let mut slots: Vec<Option<ItemStack>> =
            stacks.into_iter().take(storage::SLOTS).map(Some).collect();
        slots.resize_with(storage::SLOTS, || None);
        storage::set_inventory(host, &mut data, player, &slots)?;
    }
    let title = match data.get(&storage::TITLE.into()) {
        Some(Tag::String(title)) => title.to_string_lossy(),
        _ => "Personal Loot".into(),
    };
    let generation = lifecycle::generation(&data);
    let history_changed = storage::prepare_open_history(&mut data, player, claimed);
    // Keep a single roll even if the SDK refuses to open a window. Its saved
    // first-open credit is pending, so retrying cannot reroll or lose credit.
    if changed || !claimed || history_changed {
        storage::replace(host, container.entity, data)?;
    }
    let Some(window) = host
        .open_menu(
            player,
            3,
            Text::literal(title),
            // Replacing a window runs its close hooks before the host opens
            // the next one. Do not send the earlier snapshot across that gap.
            Vec::new(),
            MenuReplace::CloseFirst,
        )
        .map_err(|_| ())?
    else {
        return Ok(OpenOutcome::Unavailable(None));
    };
    let published = (|| {
        let current = container.entity.data(host).ok_or(())?;
        let credit = finish_open(host, current, player, generation, |host, slots| {
            if !host
                .player(player)
                .is_some_and(|player| container.still_reachable(host, player))
            {
                return Err(());
            }
            // The host refuses this update if a hook already replaced the window.
            host.menu_set_items(player, window, slots).map_err(|_| ())
        })?;
        if let Some(data) = credit {
            storage::replace(host, container.entity, data)?;
            Ok(true)
        } else {
            Ok(false)
        }
    })();
    let count_first_open = match published {
        Ok(credited) => credited,
        Err(()) => {
            // Do not close a different menu that took this window's place.
            if host.menu(player, window).is_some() {
                host.close_menu(player);
            }
            return Err(());
        }
    };
    Ok(OpenOutcome::Opened(OpenedMenu {
        window,
        generation,
        count_first_open,
        notice,
    }))
}

fn finish_open(
    host: &mut dyn ServerHost,
    mut current: api::Compound,
    player: u128,
    generation: i64,
    send: impl FnOnce(&mut dyn ServerHost, Vec<Option<ItemStack>>) -> Result<(), ()>,
) -> Result<Option<api::Compound>, ()> {
    if lifecycle::generation(&current) != generation {
        return Err(());
    }
    // Read the actual saved claim after open, even for previously accounted
    // owners. A reset can remove their inventory without changing generation.
    let slots = storage::read_inventory(host, &current, player)?;
    send(host, slots)?;
    Ok(storage::complete_first_open(&mut current, player).then_some(current))
}

#[cfg(test)]
mod open_publication_tests {
    use super::*;
    use api::prelude::ItemsHost;
    use api::testing::FakeHost;

    const OWNER: u128 = 11;
    const OTHER: u128 = 22;

    #[test]
    fn replacement_menu_cannot_publish_a_reset_legacy_claim_or_an_old_generation() {
        let mut host = FakeHost::new();
        let mut data = api::Compound::new();
        storage::set_inventory(&host, &mut data, OWNER, &[]).unwrap();
        storage::set_inventory(&host, &mut data, OTHER, &[]).unwrap();
        assert!(storage::prepare_open_history(&mut data, OWNER, true));
        assert!(storage::prepare_open_history(&mut data, OTHER, false));
        let generation = lifecycle::generation(&data);

        // A close hook ran after open prepared an already-accounted claim.
        // Resetting just this owner does not change the container generation.
        assert!(storage::remove_inventory(&mut data, OWNER));
        assert_eq!(
            finish_open(&mut host, data.clone(), OWNER, generation, |_, _| {
                panic!("invalidated claim was sent to the window")
            }),
            Err(())
        );
        assert!(storage::pending_first_open(&data, OTHER));

        lifecycle::advance_generation(&mut data);
        assert_eq!(
            finish_open(&mut host, data, OTHER, generation, |_, _| {
                panic!("claim from an old generation was sent to the window")
            }),
            Err(())
        );
    }

    #[test]
    fn refused_slot_sync_preserves_saved_credit_until_an_accepted_owner_only_update() {
        let mut host = FakeHost::new();
        let emerald = api::Identifier::parse("minecraft:emerald").unwrap();
        let diamond = api::Identifier::parse("minecraft:diamond").unwrap();
        host.registries
            .resolve_items([emerald.clone(), diamond.clone()])
            .unwrap();
        let mut data = api::Compound::new();
        let owner_stack = ItemStack::of(host.item_key(&emerald).unwrap());
        let other_stack = ItemStack::of(host.item_key(&diamond).unwrap());
        // The current save differs from the view prepared before switching
        // windows. Only the current slot contents may reach the new window.
        let mut owner_slots = vec![None; storage::SLOTS];
        owner_slots[9] = Some(owner_stack);
        storage::set_inventory(&host, &mut data, OWNER, &owner_slots).unwrap();
        storage::set_inventory(&host, &mut data, OTHER, &[Some(other_stack)]).unwrap();
        assert!(storage::prepare_open_history(&mut data, OWNER, false));
        let generation = lifecycle::generation(&data);

        let check_slots = |host: &mut dyn ServerHost, slots: Vec<Option<ItemStack>>| {
            assert_eq!(slots.len(), storage::SLOTS);
            assert_eq!(slots.iter().flatten().count(), 1);
            let item = slots[9].as_ref().unwrap();
            assert_eq!(item.item(), host.item_key(&emerald).unwrap());
            assert_eq!(item.count(), 1);
        };
        assert_eq!(
            finish_open(&mut host, data.clone(), OWNER, generation, |host, slots| {
                check_slots(host, slots);
                Err(())
            }),
            Err(())
        );

        let accept = |host: &mut dyn ServerHost, slots| {
            check_slots(host, slots);
            Ok(())
        };
        let saved = finish_open(&mut host, data, OWNER, generation, accept)
            .unwrap()
            .expect("accepted first update persists credit");
        assert_eq!(
            finish_open(&mut host, saved.clone(), OWNER, generation, accept),
            Ok(None)
        );
        assert!(!storage::pending_first_open(&saved, OWNER));
        let other = storage::read_inventory(&host, &saved, OTHER).unwrap();
        assert_eq!(
            other[0].as_ref().unwrap().item(),
            host.item_key(&diamond).unwrap()
        );
    }
}

#[cfg(test)]
mod viewer_tests {
    use super::*;
    use api::{prelude::BlockEntitiesHost, testing::FakeHost};

    fn fixture(host: &mut FakeHost, pos: [i32; 3]) -> Container {
        host.level.block_entity(pos);
        let level = host.level.level();
        Container {
            entity: host.block_entity(level, pos).unwrap(),
            level,
            pos,
        }
    }

    fn menu(container: Container, window: i32) -> Session {
        Session {
            window,
            generation: 0,
            container,
        }
    }

    #[test]
    fn multiple_viewers_only_signal_first_and_last_and_intolerant_of_stale_close() {
        let container = fixture(&mut FakeHost::new(), [10, 65, 0]);
        let sessions = MenuSessions::default();
        assert_eq!(
            insert_session(&sessions, 11, menu(container, 1)),
            (None, Some(Edge::FirstViewer))
        );
        assert_eq!(
            insert_session(&sessions, 22, menu(container, 3)),
            (None, None)
        );
        assert_eq!(
            insert_session(&sessions, 11, menu(container, 4)),
            (None, None)
        );
        assert_eq!(remove_session(&sessions, 11, Some(1)), None);
        assert_eq!(
            remove_session(&sessions, 11, Some(4)),
            Some((container, None))
        );
        assert_eq!(
            remove_session(&sessions, 22, None),
            Some((container, Some(Edge::LastViewer)))
        );
        assert_eq!(remove_session(&sessions, 22, Some(3)), None);
    }

    #[test]
    fn switching_containers_does_not_stop_a_second_viewers_session() {
        let mut host = FakeHost::new();
        let a = fixture(&mut host, [0, 65, 0]);
        let b = fixture(&mut host, [1, 65, 0]);
        let sessions = MenuSessions::default();
        insert_session(&sessions, 11, menu(a, 1));
        insert_session(&sessions, 22, menu(a, 1));
        assert_eq!(
            insert_session(&sessions, 11, menu(b, 2)),
            (Some((a, None)), Some(Edge::FirstViewer))
        );
        assert_eq!(
            insert_session(&sessions, 22, menu(b, 2)),
            (Some((a, Some(Edge::LastViewer))), None)
        );
        assert_eq!(remove_session(&sessions, 22, Some(2)), Some((b, None)));
        assert_eq!(
            remove_session(&sessions, 11, Some(2)),
            Some((b, Some(Edge::LastViewer)))
        );
    }
}

#[cfg(test)]
mod command_tests {
    use super::*;
    use api::testing::FakeHost;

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
        assert_eq!(commands.len(), 7);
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
        for action in ["schedule-refresh", "schedule-decay", "decay"] {
            assert!(
                commands
                    .iter()
                    .any(|command| command.usage == format!("lootr {action} <pos:block_pos>"))
            );
        }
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
