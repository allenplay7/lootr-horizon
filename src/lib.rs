use mod_api as api;

use api::{
    BlockEntityRef, BlockUpdateFlags, Flow, Hand, Hooks, HostSide, HostTransaction,
    InteractionResult, ItemStack, LevelRef, MenuClickedEvent, MenuClosedEvent, MenuReplace,
    PlayerRef, Registrar, RegistrationContext, RightClickBlockEvent, ServerHost, Tag, Text,
};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

mod advancements;
mod ambient;
mod appearance;
mod appearance_light;
mod area_reset;
mod barrel_view;
mod chunk_conversion;
mod claim_feedback;
mod claim_view;
mod container_sounds;
#[cfg(test)]
mod drop_table_tests;
mod lifecycle;
mod prepare;
mod private_transfer;
mod shulker;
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

fn vanilla_entity_kind(target: &str) -> Option<&'static str> {
    match target {
        CHEST => Some("minecraft:chest"),
        TRAPPED_CHEST => Some("minecraft:trapped_chest"),
        BARREL => Some("minecraft:barrel"),
        SHULKER => Some("minecraft:shulker_box"),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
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
    redstone_live: bool,
}

type MenuSessions = Arc<Mutex<HashMap<u128, Session>>>;

fn opener_count(sessions: &MenuSessions, dimension: &str, pos: [i32; 3]) -> i32 {
    sessions
        .lock()
        .unwrap()
        .values()
        .filter(|session| {
            session.redstone_live
                && session.container.level.dimension_id() == dimension
                && session.container.pos == pos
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
    ambient: Arc<ambient::Queue>,
    settings: Arc<Mutex<Settings>>,
    menus: MenuSessions,
    appearance: Arc<appearance::Appearance>,
    barrel_view: Arc<barrel_view::BarrelView>,
}

#[api::horizon_part]
impl api::BlockPart for TimerPart {}

#[api::horizon_part]
impl api::BlockEntityPart for TimerPart {
    fn block_entity_update_tag(
        &self,
        event: &mut api::BlockEntityUpdateTagEvent<'_>,
    ) -> Option<api::Compound> {
        Some(appearance::Appearance::update_tag(&event.entity.nbt))
    }

    fn block_entity_submit(
        &self,
        host: &dyn api::ClientHost,
        event: &mut api::BlockEntitySubmitEvent<'_>,
    ) {
        self.appearance.draw(host, event);
    }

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
        let visit = settings.visit(host, &mut event.entity.nbt, now, None);
        if !matches!(visit, Visit::Decayed)
            && settings.ambient_policy().enabled()
            && let Some(entity) = host.block_entity_identity(level, event.pos)
        {
            self.ambient.offer(
                host,
                Container {
                    entity,
                    level,
                    pos: event.pos,
                },
                now,
            );
        }
        let appearance_changed = !matches!(visit, Visit::Decayed)
            && self
                .appearance
                .observe_tick(host, level, event.pos, &mut event.entity.nbt);
        if !matches!(visit, Visit::Decayed) {
            self.barrel_view
                .observe(host, &self.menus, level, event.pos);
        }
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
            Visit::Ready if !power_changed && !appearance_changed => {
                *event.reply = api::BlockEntityTickReply::Unchanged
            }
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

struct OpeningAward {
    holder: Container,
    window: i32,
    first_claim: bool,
}

#[derive(Default)]
struct Lootr {
    definitions: Arc<advancements::Definitions>,
    ambient: Arc<ambient::Queue>,
    client_cues: Arc<claim_feedback::ClientCueSettings>,
    menus: MenuSessions,
    claim_views: claim_view::Views,
    opening_awards: Mutex<HashMap<(LevelRef, u128), OpeningAward>>,
    pending: Mutex<HashMap<u128, (Container, i64)>>,
    settings: Arc<Mutex<Settings>>,
    chunk_recheck: chunk_conversion::Recheck,
    appearance: Arc<appearance::Appearance>,
    barrel_view: Arc<barrel_view::BarrelView>,
    container_sounds: container_sounds::Sounds,
}

impl Lootr {
    fn finish_area_reset(&self, host: &mut dyn ServerHost, owner: u128, targets: &[Container]) {
        let session = {
            let mut menus = self.menus.lock().unwrap();
            if menus
                .get(&owner)
                .is_some_and(|session| targets.contains(&session.container))
            {
                menus.remove(&owner)
            } else {
                None
            }
        };
        if let Some(session) = session {
            if host.menu(owner, session.window).is_some() {
                host.close_menu(owner);
            }
            notify_trapped_change(host, session.container.level, session.container.pos);
        }
    }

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
            Ok(Some((window, generation, first_claim))) => {
                let previous = self.menus.lock().unwrap().insert(
                    player.uuid(),
                    Session {
                        window,
                        generation,
                        redstone_live: true,
                        container,
                    },
                );
                if let Some(previous) = previous {
                    notify_trapped_change(host, previous.container.level, previous.container.pos);
                }
                notify_trapped_change(host, container.level, container.pos);
                // Newly converted holders already open from the level tick.
                // Wait for that same server context when use opens an existing
                // holder during a remote player's action.
                self.opening_awards.lock().unwrap().insert(
                    (container.level, player.uuid()),
                    OpeningAward {
                        holder: container,
                        window,
                        first_claim,
                    },
                );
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
    fn add_server_reload_listeners(
        &self,
        _: &dyn api::Host,
        event: &mut api::AddServerReloadListenersEvent<'_>,
    ) {
        event
            .listeners
            .add_listener(
                api::Identifier::parse("lootr:personal_advancements").unwrap(),
                api::FileToIdConverter::json("advancement").unwrap(),
                self.definitions.clone(),
            )
            .expect("unique Lootr server listener");
    }

    fn standalone_models(
        &self,
        _: &RegistrationContext,
        event: &mut api::StandaloneModelsEvent<'_>,
    ) {
        appearance::Appearance::standalone_models(event);
    }

    fn chunk_sent(&self, host: &mut dyn ServerHost, event: &mut api::ChunkSentEvent) {
        self.appearance.chunk_sent(host, event.player, event.chunk);
    }

    fn chunk_unwatch(&self, _: &mut dyn ServerHost, event: &mut api::ChunkUnwatchEvent) {
        self.appearance.unwatch(event.player.uuid(), event.chunk);
    }

    fn client_level_load(
        &self,
        host: &mut dyn api::ClientHost,
        _: &mut api::ClientLevelLoadEvent<'_>,
    ) {
        self.appearance.clear_client(host);
    }

    fn client_level_unload(
        &self,
        host: &mut dyn api::ClientHost,
        _: &mut api::ClientLevelUnloadEvent<'_>,
    ) {
        self.appearance.clear_client(host);
    }

    fn client_chunk_unload(
        &self,
        host: &mut dyn api::ClientHost,
        event: &mut api::ClientChunkUnloadEvent<'_>,
    ) {
        self.appearance
            .client_chunk_unload(host, event.dimension, event.chunk);
    }

    fn chunk_load(&self, _: &mut dyn ServerHost, event: &mut api::ChunkLoadEvent<'_>) {
        self.chunk_recheck.add(event.dimension, event.chunk);
    }

    fn chunk_unload(&self, _: &mut dyn ServerHost, event: &mut api::ChunkUnloadEvent<'_>) {
        self.chunk_recheck.forget(event.dimension, event.chunk);
        self.appearance.chunk_unload(event.dimension, event.chunk);
    }

    fn level_tick_pre(&self, host: HostSide<'_>, event: &mut api::LevelTickPreEvent) {
        if let HostSide::Server(host) = host {
            let settings = self.settings.lock().unwrap().clone();
            self.chunk_recheck.process(host, event.level, &settings);
        }
    }

    fn block_changed(&self, level: &dyn api::LevelHost, event: &mut api::BlockChangedEvent) {
        if event.old.block() != event.new.block()
            && level
                .state_block(event.old)
                .is_some_and(|block| matches!(block, CHEST | TRAPPED_CHEST | BARREL | SHULKER))
        {
            self.appearance.block_changed(
                event.dimension.key().id(),
                [event.pos.x, event.pos.y, event.pos.z],
            );
        }
        if event.old.block() == event.new.block()
            || level.state_block(event.old) != Some(TRAPPED_CHEST)
        {
            return;
        }
        // The committed block change arrives before neighbour updates but
        // cannot close windows. Stop old viewers driving redstone now and
        // leave their actual retirement to the writable menu/tick path.
        let dimension = event.dimension.key().id();
        let pos = [event.pos.x, event.pos.y, event.pos.z];
        for session in self.menus.lock().unwrap().values_mut() {
            if session.container.level.dimension_id() == dimension && session.container.pos == pos {
                session.redstone_live = false;
            }
        }
    }

    fn register(&self, registrar: &mut dyn Registrar, _: &RegistrationContext) {
        self.appearance.register(registrar);
        claim_feedback::register(registrar, Arc::clone(&self.client_cues));
        registrar
            .register_custom_stat("looted")
            .expect("registered Lootr looted statistic");
        let kind = registrar
            .block_entity_type("lootr:personal_loot")
            .blocks(&[CHEST, TRAPPED_CHEST, BARREL, SHULKER])
            .build();
        registrar
            .block_entity_part(
                &kind,
                TimerPart {
                    ambient: Arc::clone(&self.ambient),
                    settings: Arc::clone(&self.settings),
                    menus: Arc::clone(&self.menus),
                    appearance: Arc::clone(&self.appearance),
                    barrel_view: Arc::clone(&self.barrel_view),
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
        event.configs.push(claim_feedback::config());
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
            api::Command::op("lootr view-claim <pos:block_pos> <uuid:word>", 2),
            api::Command::op("lootr openers <pos:block_pos>", 2),
            api::Command::op("lootr openers <pos:block_pos> <after:word>", 2),
            api::Command::op("lootr reset-all <pos:block_pos>", 2),
            api::Command::op("lootr reset-player <pos:block_pos> <player:player>", 2),
            api::Command::op("lootr reset-uuid <pos:block_pos> <uuid:word>", 2),
            api::Command::op(
                "lootr preview-reset-area <from:block_pos> <to:block_pos> <uuid:word>",
                2,
            ),
            api::Command::op(
                "lootr reset-area-uuid <from:block_pos> <to:block_pos> <uuid:word>",
                2,
            ),
            api::Command::op("lootr prepare <pos:block_pos>", 2),
            api::Command::op("lootr force-chunk <pos:block_pos>", 2),
            api::Command::op("lootr force-radius <pos:block_pos> <radius:integer>", 2),
            api::Command::op("lootr inspect-area <from:block_pos> <to:block_pos>", 2),
            api::Command::op("lootr prepare-area <from:block_pos> <to:block_pos>", 2),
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
        let viewer = if action == "view-claim" {
            let api::CommandSource::Player { player, .. } = event.source else {
                respond(
                    host,
                    "Lootr claim views require an in-game operator.".into(),
                );
                return Flow::Cancel;
            };
            if player.permission_level(host).is_none_or(|level| level < 2) {
                respond(
                    host,
                    "Lootr claim views require an in-game operator.".into(),
                );
                return Flow::Cancel;
            }
            if !self.settings.lock().unwrap().allow_claim_views() {
                respond(
                    host,
                    "Lootr claim views are disabled on this server.".into(),
                );
                return Flow::Cancel;
            }
            Some(*player)
        } else {
            None
        };
        // Command blocks and carts may retain their feedback in world data.
        // Do not disclose owner markers through automation or functions.
        let area_command = matches!(action.as_str(), "preview-reset-area" | "reset-area-uuid");
        let prepare_area_command = matches!(action.as_str(), "inspect-area" | "prepare-area");
        if (area_command || matches!(action.as_str(), "inspect-claim" | "openers"))
            && !matches!(
                event.source,
                api::CommandSource::Player { .. } | api::CommandSource::Console { .. }
            )
        {
            respond(
                host,
                if area_command {
                    "Lootr area reset requires player chat or the server console."
                } else {
                    "Lootr inspection requires player chat or the server console."
                }
                .into(),
            );
            return Flow::Cancel;
        }
        if matches!(action.as_str(), "force-chunk" | "force-radius")
            && !matches!(
                event.source,
                api::CommandSource::Player { .. } | api::CommandSource::Console { .. }
            )
        {
            respond(
                host,
                format!("Lootr {action} requires player chat or the server console."),
            );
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
        if area_command || prepare_area_command {
            let (
                Some(api::CommandArgumentValue::BlockPos(from)),
                Some(api::CommandArgumentValue::BlockPos(to)),
            ) = (event.command.argument("from"), event.command.argument("to"))
            else {
                respond(host, "Two block positions are required.".into());
                return Flow::Cancel;
            };
            let Some(area) = area_reset::Area::new(*from, *to) else {
                respond(
                    host,
                    format!(
                        "{} is limited to {} positions. {}",
                        if area_command {
                            "Reset-area"
                        } else {
                            "Prepare-area"
                        },
                        area_reset::MAX_CELLS,
                        if area_command {
                            "No claims changed."
                        } else {
                            "No blocks changed."
                        }
                    ),
                );
                return Flow::Cancel;
            };
            if prepare_area_command {
                let settings = self.settings.lock().unwrap().clone();
                let message =
                    prepare::region(host, level, &area, &settings, action == "inspect-area");
                respond(host, message);
                return Flow::Cancel;
            }
            let Some(api::CommandArgumentValue::String(input)) = event.command.argument("uuid")
            else {
                respond(host, "A player UUID is required.".into());
                return Flow::Cancel;
            };
            let Some(owner) = parse_player_uuid(input) else {
                respond(host, "Enter a valid player UUID.".into());
                return Flow::Cancel;
            };
            let preview = action == "preview-reset-area";
            match area_reset::run(host, level, &area, owner, preview) {
                Ok(targets) if preview || targets.is_empty() => respond(
                    host,
                    format!(
                        "Lootr reset area in {dimension}: {} matching claims. No claims changed.",
                        targets.len()
                    ),
                ),
                Ok(targets) => {
                    self.finish_area_reset(host, owner, &targets);
                    respond(
                        host,
                        format!(
                            "Reset {} personal Lootr claims in {dimension}.",
                            targets.len()
                        ),
                    );
                }
                Err(reason) => respond(host, reason.message()),
            }
            return Flow::Cancel;
        }
        let Some(api::CommandArgumentValue::BlockPos(pos)) = event.command.argument("pos") else {
            respond(host, "A block position is required.".into());
            return Flow::Cancel;
        };
        if action == "force-radius" {
            let candidates = match event.command.argument("radius") {
                Some(api::CommandArgumentValue::Integer(radius)) => {
                    chunk_conversion::radius_chunks(*pos, *radius)
                }
                _ => None,
            };
            let message = if !self.settings.lock().unwrap().conversion_enabled() {
                "Lootr conversion is disabled. Nothing was queued.".into()
            } else if let Some(chunks) = candidates {
                let loaded: Vec<_> = chunks
                    .filter(|&at| {
                        level
                            .chunk_ref(host, at)
                            .is_some_and(|chunk| chunk.loaded(host))
                    })
                    .collect();
                if loaded.is_empty() {
                    "No chunks in the radius are loaded. Nothing was queued.".into()
                } else {
                    let count = loaded.len();
                    match self.chunk_recheck.queue_operator_batch(&dimension, loaded) {
                        Ok(added) => format!(
                            "Queued {added} new Lootr rechecks in {dimension} ({count} loaded in range). No claims were changed."
                        ),
                        Err(_) => "Lootr recheck queue is full. Nothing was queued.".into(),
                    }
                }
            } else {
                "Lootr force-radius requires a radius of 1 or 2 chunks.".into()
            };
            respond(host, message);
            return Flow::Cancel;
        }
        if action == "force-chunk" {
            let [x, z] = chunk_conversion::chunk_at(*pos);
            let message = if !self.settings.lock().unwrap().conversion_enabled() {
                "Lootr conversion is disabled. Nothing was queued.".into()
            } else if !level
                .chunk_ref(host, [x, z])
                .is_some_and(|chunk| chunk.loaded(host))
            {
                "The target chunk is not loaded. Nothing was queued.".into()
            } else {
                match self.chunk_recheck.queue_operator(&dimension, [x, z]) {
                    chunk_conversion::QueueResult::Added => {
                        format!(
                            "Queued Lootr recheck in {dimension} at chunk {x}, {z}. No claims were changed."
                        )
                    }
                    chunk_conversion::QueueResult::AlreadyQueued => {
                        format!("Lootr recheck already queued in {dimension} at chunk {x}, {z}.")
                    }
                    chunk_conversion::QueueResult::Full => {
                        "Lootr recheck queue is full. Try again after the next tick.".into()
                    }
                }
            };
            respond(host, message);
            return Flow::Cancel;
        }
        if action == "prepare" {
            let settings = self.settings.lock().unwrap().clone();
            let [x, y, z] = *pos;
            let message = match prepare::one(host, level, *pos, &settings) {
                Ok(()) => {
                    format!("Prepared Lootr at {dimension} {x} {y} {z}. No claim was created.")
                }
                Err(reason) => reason.into(),
            };
            respond(host, message);
            return Flow::Cancel;
        }
        if viewer.is_some() && !level.is_loaded(host, *pos) {
            respond(host, "The target block is not loaded.".into());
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
            "view-claim" => {
                let Some(viewer) = viewer else {
                    return Flow::Cancel;
                };
                let Some(api::CommandArgumentValue::String(input)) = event.command.argument("uuid")
                else {
                    respond(host, "A player UUID is required.".into());
                    return Flow::Cancel;
                };
                let Some(owner) = parse_player_uuid(input) else {
                    respond(host, "Enter a valid player UUID.".into());
                    return Flow::Cancel;
                };
                if let Err(reason) = self.claim_views.open(host, viewer, container, owner, &data) {
                    respond(host, reason.into());
                }
            }
            "inspect-claim" => {
                let Some(api::CommandArgumentValue::String(input)) = event.command.argument("uuid")
                else {
                    respond(host, "A player UUID is required.".into());
                    return Flow::Cancel;
                };
                let Some(uuid) = parse_player_uuid(input) else {
                    respond(host, "Enter a valid player UUID.".into());
                    return Flow::Cancel;
                };
                respond(host, storage::claim_status(&data, uuid).into());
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
                        "Lootr {location}: {} saved claim markers, {} shown.",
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
                if !lifecycle::try_reset_claims(host, &mut data) {
                    respond(
                        host,
                        "Lootr reset refused because saved claim data is unreadable.".into(),
                    );
                    return Flow::Cancel;
                }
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
                match storage::reset_owned_claim(host, &mut data, uuid) {
                    storage::TargetedReset::Missing => {
                        respond(host, "That player has not claimed this container.".into());
                    }
                    storage::TargetedReset::AmbiguousOwner => respond(
                        host,
                        "The saved Lootr owner key is ambiguous. No claim was reset.".into(),
                    ),
                    storage::TargetedReset::Unreadable => respond(
                        host,
                        "Lootr reset refused because saved claim data is unreadable.".into(),
                    ),
                    storage::TargetedReset::Removed => {
                        if storage::replace(host, entity, data).is_ok() {
                            self.close_container_menus(host, container, Some(uuid));
                            respond(
                                host,
                                format!("Reset that player's personal loot at {location}."),
                            );
                        } else {
                            respond(host, "The Lootr reset could not be saved.".into());
                        }
                    }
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
        match host {
            HostSide::Server(_)
                if event.config.kind == api::ConfigKind::Server
                    && event.config.mod_id == "lootr"
                    && event.config.file == lifecycle::CONFIG_FILE =>
            {
                self.apply_config(event.config, true)
            }
            HostSide::Client(_) => self.client_cues.apply(event.config, true),
            _ => {}
        }
    }

    fn config_reloading(&self, host: HostSide<'_>, event: &mut api::ConfigReloadingEvent<'_>) {
        match host {
            HostSide::Server(_)
                if event.config.kind == api::ConfigKind::Server
                    && event.config.mod_id == "lootr"
                    && event.config.file == lifecycle::CONFIG_FILE =>
            {
                self.apply_config(event.config, false)
            }
            HostSide::Client(_) => self.client_cues.apply(event.config, false),
            _ => {}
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
        // Native menus have no block backing for Horizon's own validity check. Retire the
        // viewers invalidated by block_changed before a pending open can replace their menu.
        let displaced: Vec<_> = self
            .menus
            .lock()
            .unwrap()
            .extract_if(|_, session| session.container.level == level && !session.redstone_live)
            .map(|(player, _)| player)
            .collect();
        for player in displaced {
            host.close_menu(player);
        }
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
        let earned: Vec<_> = self
            .opening_awards
            .lock()
            .unwrap()
            .extract_if(|(candidate, _), _| *candidate == level)
            .collect();
        for ((_, uuid), award) in earned {
            let OpeningAward {
                holder,
                window,
                first_claim,
            } = award;
            let matching_session = self
                .menus
                .lock()
                .unwrap()
                .get(&uuid)
                .is_some_and(|session| {
                    session.container == holder && session.window == window && session.redstone_live
                });
            if !matching_session {
                continue;
            }
            if let Some(player) = host.player(uuid)
                && player.level(host) == Some(level)
                && host.menu(uuid, window).is_some()
                && host.block_entity(level, holder.pos) == Some(holder.entity)
                && let Some(block) = level.block(host, holder.pos)
            {
                let kind = block.id(host);
                advancements::opened(host, player, &kind, first_claim, &self.definitions);
            }
        }
        self.barrel_view.flush(host, &self.menus, level);
        self.appearance.flush(host, level);
        let candidates: Vec<_> = self
            .menus
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, session)| session.redstone_live && session.container.level == level)
            .map(|(&player, session)| (player, session.window, session.container))
            .collect();
        let viewed: Vec<_> = candidates
            .into_iter()
            .filter(|&(player, window, holder)| {
                host.player(player).and_then(|player| player.level(host)) == Some(level)
                    && host.menu(player, window).is_some()
                    && host.block_entity(level, holder.pos) == Some(holder.entity)
            })
            .map(|(_, _, holder)| holder)
            .collect();
        self.container_sounds.flush(host, level, viewed);
        let views_enabled = self.settings.lock().unwrap().allow_claim_views();
        self.claim_views.tick(host, level, views_enabled);
        let policy = self.settings.lock().unwrap().ambient_policy();
        self.ambient.flush(host, level, tick, policy);
    }

    fn menu_clicked(&self, host: &mut dyn ServerHost, event: &mut MenuClickedEvent) {
        let views_enabled = self.settings.lock().unwrap().allow_claim_views();
        if self
            .claim_views
            .clicked(host, event.uuid, event.window, views_enabled)
        {
            return;
        }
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
            let result: Result<_, ()> = host.transaction(|host, _| {
                let inventory = player.inventory_slots(host).ok_or(())?;
                let limit = private_transfer::stack_limit(host, &stack).ok_or(())?;
                let transfer = private_transfer::plan(&stack, amount, limit, inventory);
                if transfer.taken == 0 {
                    return Ok(0);
                }
                storage::withdraw_slot(host, &mut data, event.uuid, slot, &stack, transfer.taken)?;
                storage::replace(host, session.container.entity, data)?;
                for (slot, stack) in transfer.writes {
                    player
                        .set_inventory_slot(host, slot, Some(stack))
                        .map_err(|_| ())?;
                }
                Ok(transfer.taken)
            });
            if let Ok(taken) = result
                && taken != 0
            {
                slots[slot] = stack.shrink(taken);
            }
        }
        // Send the authoritative contents, including the carried stack and player inventory.
        // This corrects client-side predictions for clicks the loot screen does not handle.
        if menu.container_id(host) == Some(event.window) {
            let _ = host.menu_set_items(event.uuid, event.window, slots);
        }
    }

    fn menu_closed(&self, host: &mut dyn ServerHost, event: &mut MenuClosedEvent) {
        self.claim_views.closed(event.uuid, event.window);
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
        self.claim_views.left(event.player);
        self.appearance.player_left(event.player);
        let closed = self.menus.lock().unwrap().remove(&event.player);
        self.pending.lock().unwrap().remove(&event.player);
        self.opening_awards
            .lock()
            .unwrap()
            .retain(|(_, owner), _| *owner != event.player);
        if let Some(closed) = closed {
            notify_trapped_change(host, closed.container.level, closed.container.pos);
        }
    }

    fn level_unload(&self, host: &mut dyn ServerHost, event: &mut api::LevelUnloadEvent<'_>) {
        self.claim_views.level_unload(host, event.dimension);
        self.chunk_recheck.clear_dimension(event.dimension);
        self.appearance.level_unload(event.dimension);
        self.barrel_view.level_unload(event.dimension);
        self.container_sounds.level_unload(event.dimension);
        self.ambient.unload(event.dimension);
        self.menus
            .lock()
            .unwrap()
            .retain(|_, entry| entry.container.level.dimension_id() != event.dimension);
        self.pending
            .lock()
            .unwrap()
            .retain(|_, (container, _)| container.level.dimension_id() != event.dimension);
        self.opening_awards
            .lock()
            .unwrap()
            .retain(|(level, _), _| level.dimension_id() != event.dimension);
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

fn conversion_state(
    host: &dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    target: &str,
) -> Option<api::BlockState> {
    let facing = level.block_property(host, pos, "facing")?;
    if target == SHULKER && !shulker::clear(host, level, pos, &facing) {
        return None;
    }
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
    let closed = if target == BARREL { ",open=false" } else { "" };
    host.block_state_id(&format!("{target}[facing={facing}{waterlogged}{closed}]"))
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
    let kind = vanilla_entity_kind(target)?;
    let title = storage::portable_conversion_title(&data, kind, pos, true).ok()?;
    let previous_state = level.block_state(host, pos)?;
    let next_state = conversion_state(host, level, pos, target)?;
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
    match settings.visit(
        host,
        &mut data,
        now,
        opening.then_some(container.level.dimension_id()),
    ) {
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
) -> Result<Option<(i32, i64, bool)>, ()> {
    let Some(block) = container.level.block(host, container.pos) else {
        return Ok(None);
    };
    if block.id(host) == SHULKER
        && !container
            .level
            .block_property(host, container.pos, "facing")
            .is_some_and(|facing| shulker::clear(host, container.level, container.pos, &facing))
    {
        return Ok(None);
    }
    let Some((mut data, changed)) = active_data(host, container, settings, true)? else {
        return Ok(None);
    };
    let table = storage::table(&data, storage::TABLE).ok_or(())?;
    let prior = storage::load_inventory(host, &data, player)?;
    let claimed = prior.is_some();
    let slots = if let Some(slots) = prior {
        slots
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
    .map(|window| window.map(|id| (id, generation, !claimed)))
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
        assert_eq!(commands.len(), 18);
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
        for usage in [
            "lootr inspect-claim <pos:block_pos> <uuid:word>",
            "lootr view-claim <pos:block_pos> <uuid:word>",
            "lootr openers <pos:block_pos>",
            "lootr openers <pos:block_pos> <after:word>",
            "lootr preview-reset-area <from:block_pos> <to:block_pos> <uuid:word>",
            "lootr reset-area-uuid <from:block_pos> <to:block_pos> <uuid:word>",
            "lootr prepare <pos:block_pos>",
            "lootr force-chunk <pos:block_pos>",
            "lootr force-radius <pos:block_pos> <radius:integer>",
            "lootr inspect-area <from:block_pos> <to:block_pos>",
            "lootr prepare-area <from:block_pos> <to:block_pos>",
        ] {
            assert!(commands.iter().any(|command| command.usage == usage));
        }
    }

    #[test]
    fn private_commands_are_refused_before_argument_or_world_lookup() {
        let mut host = FakeHost::new();
        let dimension = host.level.level().dimension();
        host.join(2, 2);
        let player = host.player(2).unwrap();
        let lootr = Lootr::default();
        for (source, denial) in [
            (
                api::CommandSource::Player {
                    player,
                    permission: api::PermissionLevel::All,
                },
                "Lootr commands require operator level 2.",
            ),
            (
                api::CommandSource::Player {
                    player,
                    permission: api::PermissionLevel::Moderators,
                },
                "Lootr commands require operator level 2.",
            ),
            (
                api::CommandSource::CommandBlock {
                    position: [0, 64, 0],
                    level: dimension,
                    permission: api::PermissionLevel::Gamemasters,
                },
                "Lootr inspection requires player chat or the server console.",
            ),
        ] {
            for action in [
                "inspect-claim",
                "view-claim",
                "openers",
                "preview-reset-area",
                "reset-area-uuid",
                "force-chunk",
                "force-radius",
            ] {
                let command = api::CommandInvocation::new(
                    vec!["lootr".into(), action.into()],
                    Vec::new(),
                    dimension,
                    [0.0; 3],
                );
                assert!(matches!(
                    lootr.run_mod_command(
                        &mut host,
                        &mut api::RunModCommandEvent {
                            source: &source,
                            command: &command,
                            cancelled: false,
                        }
                    ),
                    Flow::Cancel
                ));
                let denial = if matches!(source, api::CommandSource::CommandBlock { .. }) {
                    match action {
                        "view-claim" => "Lootr claim views require an in-game operator.",
                        "preview-reset-area" | "reset-area-uuid" => {
                            "Lootr area reset requires player chat or the server console."
                        }
                        "force-chunk" => {
                            "Lootr force-chunk requires player chat or the server console."
                        }
                        "force-radius" => {
                            "Lootr force-radius requires player chat or the server console."
                        }
                        _ => denial,
                    }
                } else {
                    denial
                };
                assert_eq!(host.commands.feedback.pop(), Some(Text::literal(denial)));
            }
        }
        assert!(host.messages.broadcast_lines().is_empty());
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
        assert_eq!(
            storage::reset_owned_claim(&FakeHost::new(), &mut data, id),
            storage::TargetedReset::Removed,
        );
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
                redstone_live: true,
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
    fn removed_trap_stops_powering_before_the_stale_menus_retire() {
        struct FixtureStates;
        impl api::LevelHost for FixtureStates {
            fn state_block(&self, state: api::BlockState) -> Option<&str> {
                match state.ordinal() {
                    0 | 1 => Some(TRAPPED_CHEST),
                    2 => Some("minecraft:air"),
                    3 => Some("minecraft:trapped_chest"),
                    _ => None,
                }
            }
        }
        let state = |value| {
            api::BlockState::from(api::BlockStateRecord::new(
                api::__private::parts_installation::block_key(if value < 2 {
                    0
                } else {
                    u32::from(value)
                }),
                value,
            ))
        };
        let mut host = FakeHost::new();
        let mut nether = FakeHost::new();
        nether.level = FakeLevel::new("minecraft:the_nether");
        let trap = container(&mut host, POS);
        let other_pos = [11, 64, -2];
        let neighbor = container(&mut host, other_pos);
        let elsewhere = container(&mut nether, POS);
        let lootr = Lootr::default();
        open_session(&lootr, 1, 3, trap);
        open_session(&lootr, 2, 3, trap);
        open_session(&lootr, 3, 3, neighbor);
        open_session(&lootr, 4, 3, elsewhere);
        let power = || opener_count(&lootr.menus, trap.level.dimension_id(), POS);
        let observe = |old, new| {
            lootr.block_changed(
                &FixtureStates,
                &mut api::BlockChangedEvent {
                    dimension: api::LevelDimension::Overworld,
                    pos: api::BlockPos::new(POS[0], POS[1], POS[2]),
                    old: state(old),
                    new: state(new),
                },
            )
        };
        // An unrelated vanilla removal or an in-kind change keeps the viewers.
        observe(3, 2);
        observe(0, 1);
        assert_eq!(power(), 2);
        // Horizon emits these two notifications before neighbour updates.
        observe(1, 2);
        observe(2, 0);
        assert_eq!(power(), 0);
        assert_eq!(
            opener_count(&lootr.menus, trap.level.dimension_id(), other_pos),
            1
        );
        assert_eq!(
            opener_count(&lootr.menus, elsewhere.level.dimension_id(), POS),
            1
        );
        assert_eq!(
            lootr.menus.lock().unwrap().len(),
            4,
            "read-only hook cannot close the windows"
        );
        open_session(&lootr, 5, 4, trap);
        assert_eq!(power(), 1, "only a new viewer powers the replacement");

        #[derive(Default)]
        struct MenuHost {
            closed: Vec<u128>,
        }
        impl api::Host for MenuHost {}
        api::impl_host_areas!(MenuHost);
        impl api::ServerHost for MenuHost {}
        impl api::prelude::MenusServerHost for MenuHost {
            fn close_menu(&mut self, player: u128) {
                self.closed.push(player);
            }
        }
        api::impl_server_host_areas!(MenuHost, except(menus));

        // A new conversion queued for an old viewer must survive closing their old menu.
        lootr.pending.lock().unwrap().insert(1, (trap, 50));
        let mut menus = MenuHost::default();
        lootr.level_tick_post(
            HostSide::Server(&mut menus),
            &mut api::LevelTickPostEvent { level: trap.level },
        );
        menus.closed.sort_unstable();
        assert_eq!(menus.closed, [1, 2]);
        let remaining = lootr.menus.lock().unwrap();
        assert_eq!(remaining.len(), 3);
        for player in [3, 4, 5] {
            assert!(remaining.contains_key(&player));
        }
        drop(remaining);
        assert!(lootr.pending.lock().unwrap().contains_key(&1));
        assert_eq!(power(), 1);
        lootr.level_tick_post(
            HostSide::Server(&mut menus),
            &mut api::LevelTickPostEvent { level: trap.level },
        );
        assert_eq!(menus.closed, [1, 2], "each stale menu closes only once");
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
