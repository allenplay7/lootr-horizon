use mod_api as api;

use api::{
    BlockEntityRef, BlockUpdateFlags, Flow, Hand, Hooks, HostSide, HostTransaction,
    InteractionResult, ItemStack, LevelRef, MenuClickedEvent, MenuClosedEvent, MenuReplace,
    PlayerRef, Registrar, RegistrationContext, RightClickBlockEvent, ServerHost, Tag, Text,
};
use std::collections::HashMap;
use std::sync::Mutex;

mod storage;

const CHEST: &str = "lootr:lootr_chest";
const TRAPPED_CHEST: &str = "lootr:lootr_trapped_chest";
const BARREL: &str = "lootr:lootr_barrel";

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
    container: Container,
}

#[derive(Default)]
struct Lootr {
    menus: Mutex<HashMap<u128, Session>>,
    pending: Mutex<HashMap<u128, (Container, i64)>>,
}

impl Lootr {
    fn open_for(&self, host: &mut dyn ServerHost, player: PlayerRef, container: Container) {
        if let Ok(Some(window)) = open(
            host,
            container.level,
            container.pos,
            player.uuid(),
            container.entity,
        ) {
            self.menus
                .lock()
                .unwrap()
                .insert(player.uuid(), Session { window, container });
        } else {
            let _ = player.tell(
                host,
                Text::literal("This Lootr container could not be opened."),
            );
        }
    }
}

#[api::horizon_mod]
impl Hooks for Lootr {
    fn register(&self, registrar: &mut dyn Registrar, _: &RegistrationContext) {
        registrar
            .block_entity_type("lootr:personal_loot")
            .blocks(&[CHEST, TRAPPED_CHEST, BARREL])
            .build();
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
            CHEST | TRAPPED_CHEST | BARREL => (host.block_entity(level, pos), false),
            "minecraft:chest" | "minecraft:trapped_chest" | "minecraft:barrel" => {
                (convert(host, level, pos, &block), true)
            }
            _ => (None, false),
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
        let Ok(mut slots) = storage::read_inventory(host, session.container.entity, event.uuid)
        else {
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
                storage::write_inventory(host, session.container.entity, event.uuid, &updated)?;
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

    fn menu_closed(&self, _: &mut dyn ServerHost, event: &mut MenuClosedEvent) {
        let mut menus = self.menus.lock().unwrap();
        if menus
            .get(&event.uuid)
            .is_some_and(|entry| entry.window == event.window)
        {
            menus.remove(&event.uuid);
        }
    }

    fn player_logged_out(&self, _: &mut dyn ServerHost, event: &mut api::PlayerLoggedOutEvent<'_>) {
        self.menus.lock().unwrap().remove(&event.player);
        self.pending.lock().unwrap().remove(&event.player);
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

fn convert(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    block: &str,
) -> Option<BlockEntityRef> {
    let original = host.block_entity(level, pos)?;
    let data = original.data(host)?;
    let table = storage::table(&data, "LootTable")?;
    if data.contains_key(&"lock".into())
        || data.contains_key(&"Lock".into())
        || matches!(data.get(&"Items".into()), Some(Tag::List(items)) if !items.is_empty())
    {
        return None;
    }
    let target = match block {
        "minecraft:barrel" => BARREL,
        _ => {
            if level.block_property(host, pos, "type").as_deref() != Some("single")
                || level.block_property(host, pos, "waterlogged").as_deref() != Some("false")
            {
                return None;
            }
            if block == "minecraft:trapped_chest" {
                TRAPPED_CHEST
            } else {
                CHEST
            }
        }
    };
    let facing = level.block_property(host, pos, "facing")?;
    let previous_state = level.block_state(host, pos)?;
    let next_state = host.block_state_id(&format!("{target}[facing={facing}]"))?;
    let title = original.name(host);
    let flags = BlockUpdateFlags::CLIENTS
        | BlockUpdateFlags::NEIGHBORS
        | BlockUpdateFlags::SKIP_BLOCK_ENTITY_SIDE_EFFECTS;
    if !level.set_block(host, pos, next_state, flags).ok()? {
        return None;
    }
    let installed = host
        .block_entity(level, pos)
        .filter(|entity| storage::initialize(host, *entity, &table, title.as_deref()).is_ok());
    if installed.is_none()
        && level.set_block(host, pos, previous_state, flags).ok() == Some(true)
        && let Some(restored) = host.block_entity(level, pos)
    {
        let _ = restored.replace_data(host, data);
    }
    installed
}

fn open(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    player: u128,
    entity: BlockEntityRef,
) -> Result<Option<i32>, ()> {
    let data = entity.data(host).ok_or(())?;
    let table = storage::table(&data, storage::TABLE).ok_or(())?;
    let slots = if storage::has_inventory(&data, player) {
        storage::read_inventory(host, entity, player)?
    } else {
        let stacks = level
            .roll_loot(host, &table, center(pos), None, None)
            .map_err(|_| ())?
            .ok_or(())?;
        let mut slots: Vec<Option<ItemStack>> =
            stacks.into_iter().take(storage::SLOTS).map(Some).collect();
        slots.resize_with(storage::SLOTS, || None);
        storage::write_inventory(host, entity, player, &slots)?;
        slots
    };
    let title = match data.get(&storage::TITLE.into()) {
        Some(Tag::String(title)) => title.to_string_lossy(),
        _ => "Personal Loot".into(),
    };
    host.open_menu(
        player,
        3,
        Text::literal(title),
        slots,
        MenuReplace::CloseFirst,
    )
    .map_err(|_| ())
}
