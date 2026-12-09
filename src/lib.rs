use mod_api as api;

use api::{
    BlockEntityRef, BlockUpdateFlags, Flow, Hand, Hooks, HostBlockStates, HostSide,
    HostTransaction, InteractionResult, ItemStack, LevelRef, MenuClickedEvent, MenuClosedEvent,
    MenuReplace, PlayerRef, Registrar, RegistrationContext, RightClickBlockEvent, ServerHost, Tag,
    Text,
};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

mod advancements;
mod ambient;
mod claim_feedback;
mod container_sounds;
mod conversion_placement;
#[cfg(test)]
mod drop_table_tests;
mod lifecycle;
mod private_transfer;
mod storage;
mod timer_feedback;

use container_sounds::Edge;
use conversion_placement::Placement;
use lifecycle::{Settings, Timer, TimerNotice, Visit};

const CHEST: &str = "lootr:lootr_chest";
const TRAPPED_CHEST: &str = "lootr:lootr_trapped_chest";
const BARREL: &str = "lootr:lootr_barrel";
const SHULKER: &str = "lootr:lootr_shulker";
const LOOTR_BLOCK_ENTITY: &str = "lootr:personal_loot";
const RECOVERY_ITEMS: [&str; 4] = [
    "minecraft:chest",
    "minecraft:trapped_chest",
    "minecraft:barrel",
    "minecraft:shulker_box",
];

fn recovery_index(block: &str) -> Option<usize> {
    match block {
        CHEST => Some(0),
        TRAPPED_CHEST => Some(1),
        BARREL => Some(2),
        SHULKER => Some(3),
        _ => None,
    }
}

fn preserve_recovered_title(drops: &mut [api::ItemDrop], item: api::ItemKey, title: Option<&Tag>) {
    let Some(title @ Tag::String(_)) = title else {
        return;
    };
    let mut matching = drops.iter_mut().filter(|drop| drop.stack.item() == item);
    let Some(drop) = matching.next().filter(|drop| drop.stack.count() == 1) else {
        return;
    };
    if matching.next().is_some()
        || drop.stack.components().is_some_and(|patch| {
            let patch = patch.as_nbt();
            patch.contains_key(&"minecraft:custom_name".into())
                || patch.contains_key(&"!minecraft:custom_name".into())
        })
    {
        return;
    }
    // Change only the already-existing empty vanilla container drop. Never
    // add a drop or copy the saved claim, table, components or owner data.
    let _ = drop.stack.apply_components(&api::Compound::from([(
        "minecraft:custom_name".into(),
        title.clone(),
    )]));
}

#[cfg(test)]
mod recovered_title_tests {
    use super::*;
    use api::{prelude::ItemsHost, testing::FakeHost};

    #[test]
    fn recovered_item_only_copies_literal_title_without_adding_or_merging_drops() {
        let mut host = FakeHost::new();
        let chest = api::Identifier::parse(RECOVERY_ITEMS[0]).unwrap();
        let emerald = api::Identifier::parse("minecraft:emerald").unwrap();
        host.registries
            .resolve_items([chest.clone(), emerald.clone()])
            .unwrap();
        let chest = host.item_key(&chest).unwrap();
        let emerald = host.item_key(&emerald).unwrap();
        let drop = |item| api::ItemDrop::new(ItemStack::of(item), [1.0; 3], [0.0; 3], 10);
        let title = Tag::String("Saved title".into());
        let expected = api::Compound::from([("minecraft:custom_name".into(), title.clone())]);
        let mut drops = vec![drop(chest), drop(emerald)];
        preserve_recovered_title(&mut drops, chest, Some(&title));
        assert_eq!(drops.len(), 2);
        assert_eq!(drops[0].stack.count(), 1);
        assert_eq!(drops[0].stack.components().unwrap().as_nbt(), &expected);
        assert!(drops[1].stack.components().is_none());

        let mut ambiguous = vec![drop(chest), drop(chest)];
        preserve_recovered_title(&mut ambiguous, chest, Some(&title));
        assert!(ambiguous.iter().all(|d| d.stack.components().is_none()));
        let mut removed = vec![drop(chest)];
        let existing = api::Compound::from([(
            "!minecraft:custom_name".into(),
            Tag::Compound(api::Compound::new()),
        )]);
        removed[0].stack.apply_components(&existing).unwrap();
        let before = removed[0].stack.clone();
        preserve_recovered_title(&mut removed, chest, Some(&title));
        assert_eq!(removed[0].stack, before);
    }
}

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

/// Closed shulker lid's half-block sweep, deflated like Horizon's vanilla
/// shulker so faces touching the box itself are not tested as collisions.
fn shulker_lid_box(pos: [i32; 3], facing: &str) -> Option<[f64; 6]> {
    let (axis, forward) = match facing {
        "down" => (1, false),
        "up" => (1, true),
        "north" => (2, false),
        "south" => (2, true),
        "west" => (0, false),
        "east" => (0, true),
        _ => return None,
    };
    let [x, y, z] = pos.map(f64::from);
    let mut box_ = [x, y, z, x + 1.0, y + 1.0, z + 1.0];
    if forward {
        box_[axis] = box_[axis + 3];
        box_[axis + 3] += 0.5;
    } else {
        box_[axis + 3] = box_[axis];
        box_[axis] -= 0.5;
    }
    for axis in 0..3 {
        box_[axis] += 1.0e-6;
        box_[axis + 3] -= 1.0e-6;
    }
    Some(box_)
}

fn shulker_lid_clear(host: &dyn api::ServerHost, level: LevelRef, pos: [i32; 3]) -> bool {
    level
        .block_property(host, pos, "facing")
        .and_then(|facing| shulker_lid_box(pos, &facing))
        .and_then(|sweep| level.has_collisions(host, sweep))
        == Some(false)
}

#[cfg(test)]
#[test]
fn shulker_clearance_uses_only_the_deflated_half_block_on_its_opening_face() {
    let pos = [-10, 64, 7];
    let origin = pos.map(f64::from);
    for (facing, axis, forward) in [
        ("down", 1, false),
        ("up", 1, true),
        ("north", 2, false),
        ("south", 2, true),
        ("west", 0, false),
        ("east", 0, true),
    ] {
        let sweep = shulker_lid_box(pos, facing).unwrap();
        for i in 0..3 {
            let (min, max) = if i != axis {
                (0.0, 1.0)
            } else if forward {
                (1.0, 1.5)
            } else {
                (-0.5, 0.0)
            };
            assert_eq!(sweep[i], origin[i] + min + 1.0e-6);
            assert_eq!(sweep[i + 3], origin[i] + max - 1.0e-6);
        }
    }
    assert!(shulker_lid_box(pos, "unknown").is_none());
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Session {
    window: i32,
    generation: i64,
    container: Container,
    redstone_live: bool,
}

type MenuSessions = Arc<Mutex<HashMap<u128, Session>>>;
type ChangedViewers = (Container, Option<Edge>);
type BarrelVisuals = Arc<Mutex<Vec<Container>>>;

fn barrel_visual_change(block: &str, open: &str, occupied: bool) -> Option<&'static str> {
    match (block, open, occupied) {
        (BARREL, "false", true) => Some("true"),
        (BARREL, "true", false) => Some("false"),
        _ => None,
    }
}

#[cfg(test)]
#[test]
fn barrel_appearance_tracks_occupancy_without_touching_vanilla_or_unknown_states() {
    assert_eq!(barrel_visual_change(BARREL, "false", true), Some("true"));
    assert_eq!(barrel_visual_change(BARREL, "true", false), Some("false"));
    assert_eq!(barrel_visual_change(BARREL, "false", false), None);
    assert_eq!(barrel_visual_change(BARREL, "true", true), None);
    assert_eq!(barrel_visual_change(BARREL, "missing", true), None);
    assert_eq!(
        barrel_visual_change("minecraft:barrel", "false", true),
        None
    );
    assert_eq!(barrel_visual_change(CHEST, "true", false), None);
}

fn barrel_visual_target(
    host: &dyn ServerHost,
    menus: &MenuSessions,
    barrel: Container,
) -> Option<&'static str> {
    let block = barrel.level.block(host, barrel.pos)?.id(host);
    if block != BARREL {
        return None;
    }
    let open = barrel.level.block_property(host, barrel.pos, "open")?;
    barrel_visual_change(&block, &open, occupied(&menus.lock().unwrap(), barrel))
}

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
    remove_matching_session(sessions, player, |session| {
        window.is_none_or(|id| session.window == id)
    })
}

fn remove_matching_session(
    sessions: &MenuSessions,
    player: u128,
    matches: impl FnOnce(&Session) -> bool,
) -> Option<ChangedViewers> {
    let mut menus = sessions.lock().unwrap();
    if !menus.get(&player).is_some_and(matches) {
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

fn take_closing_sessions(
    sessions: &MenuSessions,
    level: LevelRef,
    pos: [i32; 3],
    selected: Option<u128>,
    current_entity: Option<BlockEntityRef>,
) -> (Vec<(u128, i32)>, Option<Container>) {
    let mut menus = sessions.lock().unwrap();
    let mut windows = Vec::new();
    let mut closing_current = None;
    menus.retain(|uuid, session| {
        let container = session.container;
        let close = selected.is_none_or(|player| player == *uuid)
            && container.level == level
            && container.pos == pos;
        if close {
            windows.push((*uuid, session.window));
            if Some(container.entity) == current_entity {
                closing_current = Some(container);
            }
        }
        !close
    });
    let emptied = closing_current.filter(|&container| !occupied(&menus, container));
    (windows, emptied)
}

fn close_menus_at(
    host: &mut dyn ServerHost,
    sessions: &MenuSessions,
    sounds: &container_sounds::Queue,
    level: LevelRef,
    pos: [i32; 3],
    selected: Option<u128>,
) {
    // The regular lookup cannot see an entity taken out of the world for its
    // own tick. The identity lookup keeps its generation without reading it.
    let current_entity = host.block_entity_identity(level, pos);
    let (windows, emptied) = take_closing_sessions(sessions, level, pos, selected, current_entity);
    for (player, window) in windows {
        // A close callback can replace another player's window. Check the
        // exact native window immediately before closing, without holding
        // the session lock across the host callback.
        if host.menu(player, window).is_some() {
            host.close_menu(player);
        }
    }
    notify_trapped_change(host, level, pos);
    if let Some(container) =
        emptied.filter(|&container| !occupied(&sessions.lock().unwrap(), container))
    {
        container_sounds::enqueue(sounds, container, Edge::LastViewer);
    }
}

struct TimerPart {
    barrel_visuals: BarrelVisuals,
    ambient: Arc<ambient::Queue>,
    settings: Arc<Mutex<Settings>>,
    menus: MenuSessions,
    sounds: container_sounds::Queue,
}

#[derive(Debug, PartialEq, Eq)]
enum TimerTick {
    Retained {
        dirty: bool,
        power_changed: bool,
        refreshed: bool,
    },
    Removed,
    Refused,
}

fn complete_timer_tick(
    settings: &Settings,
    data: &mut api::Compound,
    visit: Visit,
    decay: impl FnOnce(&api::Compound) -> DecayOutcome,
) -> TimerTick {
    let (timer_dirty, refreshed) = match visit {
        Visit::Ready => (false, false),
        Visit::Scheduled => (true, false),
        Visit::Changed => (true, true),
        Visit::Decayed => match decay(data) {
            DecayOutcome::Applied => return TimerTick::Removed,
            // Unrecognized holder data defers only the destructive action.
            // The retained block must still serve viewers and public redstone.
            DecayOutcome::UnreadableClaims | DecayOutcome::UnrecognizedHolderData => (false, false),
            DecayOutcome::UnexpectedSharedData | DecayOutcome::WriteRefused => {
                return TimerTick::Refused;
            }
        },
    };
    let power_changed = settings.sync_comparator_power(data);
    TimerTick::Retained {
        dirty: timer_dirty || power_changed,
        power_changed,
        refreshed,
    }
}

#[cfg(test)]
#[test]
fn overdue_unreadable_decay_still_reconciles_public_comparator_state() {
    let mut host = api::testing::FakeHost::new();
    let level = host.level.level();
    let on = Settings::parse("decay_ticks=20\npower_comparators=true").unwrap();
    let off = Settings::parse("decay_ticks=20\npower_comparators=false").unwrap();
    let mut saved = api::Compound::new();
    storage::set_inventory(&host, &mut saved, 1, &[]).unwrap();
    saved.insert(
        "lootr_player_00000000000000000000000000000002".into(),
        Tag::Int(1),
    );
    saved.insert("lootr_table_seed".into(), Tag::Long(-555));
    on.schedule(&mut saved, Timer::Decay, 100);
    let comparator = "lootr_comparator_power".into();
    saved.insert(comparator, Tag::Byte(1));
    let mut data = saved.clone();
    for (settings, now, changed, power) in [
        (&off, 120, true, 0),
        (&off, 121, false, 0),
        (&on, 122, true, 1),
    ] {
        let visit = settings.visit_tick(&host, &mut data, now, "minecraft:overworld");
        assert!(matches!(visit, Visit::Decayed));
        assert_eq!(
            complete_timer_tick(settings, &mut data, visit, |data| {
                finish_decay(
                    &mut host,
                    level,
                    [0, 64, 0],
                    data,
                    DecayMode::Timed { replace: true },
                )
            }),
            TimerTick::Retained {
                dirty: changed,
                power_changed: changed,
                refreshed: false
            },
        );
        let mut expected = saved.clone();
        expected.insert("lootr_comparator_power".into(), Tag::Byte(power));
        assert_eq!(data, expected);
        assert_eq!(lifecycle::deadlines(&data), (None, Some(120)));
    }
    for (attempt, expected) in [
        (DecayOutcome::Applied, TimerTick::Removed),
        (DecayOutcome::UnexpectedSharedData, TimerTick::Refused),
        (DecayOutcome::WriteRefused, TimerTick::Refused),
    ] {
        assert_eq!(
            complete_timer_tick(&off, &mut data, Visit::Decayed, |snapshot| {
                assert_eq!(
                    *snapshot, saved,
                    "do not change the snapshot before the decay write"
                );
                attempt
            }),
            expected,
        );
        assert_eq!(data, saved);
    }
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
        let visit = settings.visit_tick(host, &mut event.entity.nbt, now, level.dimension_id());
        let tick = complete_timer_tick(&settings, &mut event.entity.nbt, visit, |data| {
            finish_decay(
                host,
                level,
                event.pos,
                data,
                DecayMode::Timed {
                    replace: settings.replace_when_decayed(),
                },
            )
        });
        let TimerTick::Retained {
            dirty,
            power_changed,
            refreshed,
        } = tick
        else {
            if tick == TimerTick::Removed {
                close_menus_at(host, &self.menus, &self.sounds, level, event.pos, None);
            }
            *event.reply = api::BlockEntityTickReply::Unchanged;
            return;
        };
        // Reconcile the public barrel and queue the optional viewer cue
        // without changing the block while its entity is out for ticking.
        if let Some(entity) = host.block_entity_identity(level, event.pos) {
            let holder = Container {
                entity,
                level,
                pos: event.pos,
            };
            if barrel_visual_target(host, &self.menus, holder).is_some() {
                self.barrel_visuals.lock().unwrap().push(holder);
            }
            if settings.ambient_policy().enabled() {
                self.ambient.offer(host, holder, now);
            }
        }
        // Wake comparators through Horizon's output-signal update. Merely
        // changing an analog hook's answer does not queue an evaluation.
        if power_changed && let Some(state) = level.block_state(host, event.pos) {
            let _ =
                level.update_neighbors(host, event.pos, state, api::NeighbourUpdate::OutputSignal);
        }
        if refreshed {
            close_menus_at(host, &self.menus, &self.sounds, level, event.pos, None);
        }
        *event.reply = if dirty {
            api::BlockEntityTickReply::Changed
        } else {
            api::BlockEntityTickReply::Unchanged
        };
    }
}

#[derive(Default)]
struct Lootr {
    placement_writes: conversion_placement::Writes,
    barrel_visuals: BarrelVisuals,
    ambient: Arc<ambient::Queue>,
    menus: MenuSessions,
    client_cues: Arc<claim_feedback::ClientCueSettings>,
    sounds: container_sounds::Queue,
    pending: Mutex<HashMap<u128, (Container, i64)>>,
    settings: Arc<Mutex<Settings>>,
    recovery_items: Mutex<Option<[api::ItemKey; 4]>>,
}

impl Lootr {
    fn reset_area(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        area: &InspectArea,
        uuid: u128,
        preview: bool,
    ) -> String {
        let targets = match reset_plan(area, |pos| {
            reset_target(host, level, pos, uuid).map(|record| record.map(|(target, _)| target))
        }) {
            Ok(targets) => targets,
            Err(ResetPlanError::TooMany) => {
                return format!(
                    "Reset-area is limited to {AREA_PREPARE_LIMIT} matching claims. No claims changed."
                );
            }
            Err(ResetPlanError::Unreadable([x, y, z])) => {
                return format!("Reset-area cannot inspect {x} {y} {z}. No claims changed.");
            }
        };
        let count = targets.len();
        let dimension = level.dimension_id();
        if preview || targets.is_empty() {
            return format!(
                "Lootr reset area in {dimension}: {count} matching claims. No claims changed."
            );
        }

        // Only NBT writes are involved. Revalidate each identity inside the
        // same host journal. Do not close any menus before the batch commits.
        let result = host.transaction(|host, _| {
            for target in &targets {
                let (found, mut data) = reset_target(host, level, target.pos, uuid)
                    .and_then(|record| record.ok_or(()))
                    .map_err(|_| target.pos)?;
                if found != *target
                    || storage::remove_inventory(&mut data, uuid) != storage::ResetClaim::Removed
                {
                    return Err(target.pos);
                }
                storage::replace(host, target.entity, data).map_err(|_| target.pos)?;
            }
            Ok(())
        });
        if let Err([x, y, z]) = result {
            return format!("Reset-area could not save {x} {y} {z}. No claims changed.");
        }
        let session = self.menus.lock().unwrap().get(&uuid).copied();
        if let Some(session) = session
            && targets.contains(&session.container)
        {
            self.retire_session(host, uuid, session);
        }
        format!("Reset {count} personal Lootr claims in {dimension}.")
    }

    fn retire_session(&self, host: &mut dyn ServerHost, uuid: u128, session: Session) {
        if let Some((container, edge)) =
            remove_matching_session(&self.menus, uuid, |current| *current == session)
        {
            if host.menu(uuid, session.window).is_some() {
                host.close_menu(uuid);
            }
            let edge = edge.filter(|_| !occupied(&self.menus.lock().unwrap(), container));
            notify_menu_change(host, &self.sounds, container, edge);
        }
    }

    fn commit_interaction_decay(
        &self,
        host: &mut dyn ServerHost,
        container: Container,
        attempt: impl FnOnce(&mut dyn ServerHost) -> DecayOutcome,
        mut retire: impl FnMut(&mut dyn ServerHost, u128, Session),
    ) -> DecayOutcome {
        let outcome = attempt(host);
        if outcome == DecayOutcome::Applied {
            // The block no longer owns these SDK menus. An interaction
            // may decay it before the next level tick can retire them.
            let stale: Vec<_> = self
                .menus
                .lock()
                .unwrap()
                .iter()
                .filter(|(_, session)| session.container == container)
                .map(|(&uuid, &session)| (uuid, session))
                .collect();
            for (uuid, session) in stale {
                retire(host, uuid, session);
            }
        }
        outcome
    }

    fn save_claim_data(
        &self,
        host: &mut dyn ServerHost,
        container: Container,
        data: api::Compound,
        refreshed: bool,
    ) -> Result<(), ()> {
        self.commit_claim_data(
            host,
            container,
            data,
            refreshed,
            storage::replace,
            |host, uuid, session| {
                self.retire_session(host, uuid, session);
            },
        )
    }

    fn commit_claim_data(
        &self,
        host: &mut dyn ServerHost,
        container: Container,
        data: api::Compound,
        refreshed: bool,
        write: impl FnOnce(&mut dyn ServerHost, BlockEntityRef, api::Compound) -> Result<(), ()>,
        mut retire: impl FnMut(&mut dyn ServerHost, u128, Session),
    ) -> Result<(), ()> {
        let generation = lifecycle::generation(&data);
        write(host, container.entity, data)?;
        if refreshed {
            // The block-entity tick no longer sees this deadline after an
            // opening or inventory click commits it. Retire every old menu
            // for the refreshed holder now, after the write succeeds.
            let stale: Vec<_> = self
                .menus
                .lock()
                .unwrap()
                .iter()
                .filter(|(_, session)| {
                    session.container == container && session.generation != generation
                })
                .map(|(&uuid, &session)| (uuid, session))
                .collect();
            for (uuid, session) in stale {
                retire(host, uuid, session);
            }
        }
        Ok(())
    }

    fn flush_barrel_visuals(&self, host: &mut dyn ServerHost, level: LevelRef) {
        let ready: Vec<_> = self
            .barrel_visuals
            .lock()
            .unwrap()
            .extract_if(.., |barrel| barrel.level == level)
            .collect();
        for barrel in ready {
            // A queued position can be broken, replaced or closed before this hook.
            if host.block_entity_identity(level, barrel.pos) != Some(barrel.entity) {
                continue;
            }
            let Some(open) = barrel_visual_target(host, &self.menus, barrel) else {
                continue;
            };
            if let Some(state) = level.block_state(host, barrel.pos)
                && let Ok(state) = state.with(&host.block_states(), "open", open)
            {
                let _ = level.set_block(host, barrel.pos, state, BlockUpdateFlags::CLIENTS);
            }
        }
    }

    fn close_unreachable_menus(&self, host: &mut dyn ServerHost, level: LevelRef) {
        let viewers: Vec<_> = self
            .menus
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, session)| session.container.level == level)
            .map(|(&uuid, &session)| (uuid, session))
            .collect();
        for (uuid, session) in viewers {
            // A committed replacement invalidates this session even if the
            // host still reports the old position or an equivalent handle.
            if session.redstone_live
                && host.menu(uuid, session.window).is_some()
                && host
                    .player(uuid)
                    .is_some_and(|player| session.container.still_reachable(host, player))
            {
                continue;
            }
            // SDK native menus have no backing block for the host to check.
            // Retire only the observed session, not a replacement installed
            // during a close callback. Remove it before asking the host to
            // close so the corresponding callback cannot count it twice.
            self.retire_session(host, uuid, session);
        }
    }

    fn supersede_pending_open(&self, uuid: u128, level: LevelRef, pos: [i32; 3]) {
        let mut pending = self.pending.lock().unwrap();
        if pending
            .get(&uuid)
            .is_some_and(|(queued, _)| queued.level != level || queued.pos != pos)
        {
            pending.remove(&uuid);
        }
    }

    fn open_due(&self, level: LevelRef, tick: i64, mut open: impl FnMut(u128, Container)) {
        // Opening one window synchronously runs host and mod callbacks. Keep
        // other due requests in the queue until their turn so a newer menu
        // installed by a callback can still supersede one of those requests.
        let due: Vec<_> = self
            .pending
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, (container, at))| container.level == level && *at <= tick)
            .map(|(&player, &request)| (player, request))
            .collect();
        for (uuid, request) in due {
            let claimed = {
                let mut queue = self.pending.lock().unwrap();
                if queue.get(&uuid) == Some(&request) {
                    queue.remove(&uuid);
                    true
                } else {
                    false
                }
            };
            if claimed {
                open(uuid, request.0);
            }
        }
    }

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
        if container
            .level
            .block(host, container.pos)
            .is_some_and(|block| block.id(host) == SHULKER)
            && !shulker_lid_clear(host, container.level, container.pos)
        {
            return;
        }
        let settings = self.settings.lock().unwrap().clone();
        match open(self, host, container, player.uuid(), &settings) {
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
                        redstone_live: true,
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
                    claim_feedback::send(
                        host,
                        player,
                        container.level.dimension_id(),
                        container.pos,
                    );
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
    fn block_changed(&self, level: &dyn api::LevelHost, event: &mut api::BlockChangedEvent) {
        self.placement_writes.observe(event);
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

    fn register(&self, registrar: &mut dyn Registrar, context: &RegistrationContext) {
        *self.recovery_items.lock().unwrap() =
            Some(RECOVERY_ITEMS.map(|id| registrar.item_key(id)));
        advancements::register(registrar);
        claim_feedback::register(registrar, context, Arc::clone(&self.client_cues));
        let kind = registrar
            .block_entity_type(LOOTR_BLOCK_ENTITY)
            .blocks(&[CHEST, TRAPPED_CHEST, BARREL, SHULKER])
            .build();
        registrar
            .block_entity_part(
                &kind,
                TimerPart {
                    barrel_visuals: Arc::clone(&self.barrel_visuals),
                    ambient: Arc::clone(&self.ambient),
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
            api::Command::new("lootr notices"),
            api::Command::new("lootr notices <enabled:boolean>"),
            api::Command::op("lootr status <pos:block_pos>", 2),
            api::Command::op("lootr inspect-claim <pos:block_pos> <uuid:word>", 2),
            api::Command::op("lootr openers <pos:block_pos>", 2),
            api::Command::op("lootr openers <pos:block_pos> <after:word>", 2),
            api::Command::op("lootr opener-history <pos:block_pos>", 2),
            api::Command::op("lootr opener-history <pos:block_pos> <after:word>", 2),
            api::Command::op("lootr prepare <pos:block_pos>", 2),
            api::Command::op("lootr inspect-area <from:block_pos> <to:block_pos>", 2),
            api::Command::op("lootr prepare-area <from:block_pos> <to:block_pos>", 2),
            api::Command::op(
                "lootr preview-reset-area <from:block_pos> <to:block_pos> <uuid:word>",
                2,
            ),
            api::Command::op(
                "lootr reset-area-uuid <from:block_pos> <to:block_pos> <uuid:word>",
                2,
            ),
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
        if action == "notices" {
            let api::CommandSource::Player { player, .. } = event.source else {
                respond(
                    host,
                    "Only a player can change or inspect their timer notices.".into(),
                );
                return Flow::Cancel;
            };
            let enabled = match event.command.argument("enabled") {
                None => None,
                Some(api::CommandArgumentValue::Boolean(enabled)) => Some(*enabled),
                _ => return Flow::Cancel,
            };
            let message = match timer_feedback::preference(host, *player, enabled) {
                Ok(true) => "Your Lootr timer notices are enabled.",
                Ok(false) => "Your Lootr timer notices are muted.",
                Err(_) => "Your Lootr timer notice preference is unavailable.",
            };
            respond(host, message.into());
            return Flow::Cancel;
        }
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
        if matches!(
            action.as_str(),
            "inspect-area" | "prepare-area" | "preview-reset-area" | "reset-area-uuid"
        ) {
            let argument = |name| match event.command.argument(name) {
                Some(api::CommandArgumentValue::BlockPos(pos)) => Some(*pos),
                _ => None,
            };
            let (Some(from), Some(to)) = (argument("from"), argument("to")) else {
                respond(host, "Two block positions are required.".into());
                return Flow::Cancel;
            };
            let Some(area) = InspectArea::new(from, to) else {
                let name = match action.as_str() {
                    "inspect-area" => "Inspect-area",
                    "prepare-area" => "Prepare-area",
                    _ => "Reset-area",
                };
                respond(
                    host,
                    format!("{name} is limited to {AREA_BLOCK_LIMIT} block positions."),
                );
                return Flow::Cancel;
            };
            if matches!(action.as_str(), "preview-reset-area" | "reset-area-uuid") {
                let Some(api::CommandArgumentValue::String(input)) = event.command.argument("uuid")
                else {
                    respond(host, "A player UUID is required.".into());
                    return Flow::Cancel;
                };
                let Some(uuid) = parse_player_uuid(input) else {
                    respond(host, "Enter a valid player UUID.".into());
                    return Flow::Cancel;
                };
                let result =
                    self.reset_area(host, level, &area, uuid, action == "preview-reset-area");
                respond(host, result);
                return Flow::Cancel;
            }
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
                        prepare_conversion(
                            &self.placement_writes,
                            host,
                            level,
                            pos,
                            &block,
                            &settings,
                        )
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
            let message = match prepare_conversion(
                &self.placement_writes,
                host,
                level,
                *pos,
                &block,
                &settings,
            ) {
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
                respond(
                    host,
                    format!(
                        "Lootr {location}: {} claims, refresh at {}, decay at {}.",
                        storage::claimed_players(&data),
                        lifecycle::deadline_status(&data, Timer::Refresh),
                        lifecycle::deadline_status(&data, Timer::Decay)
                    ),
                );
            }
            "openers" | "opener-history" => {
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
                for line in
                    opener_listing(&data, &location, *pos, after, action == "opener-history")
                {
                    respond(host, line);
                }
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
                    let status = claim_status(host, &data, uuid);
                    respond(host, status.into());
                } else {
                    match storage::reset_owned_claim(host, &mut data, uuid) {
                        Ok(storage::ResetClaim::Missing) => {
                            respond(host, "That player has not claimed this container.".into());
                        }
                        Ok(storage::ResetClaim::AmbiguousOwner) => respond(
                            host,
                            "The saved Lootr owner key is ambiguous. No claim was reset.".into(),
                        ),
                        Ok(storage::ResetClaim::Removed) => {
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
                        Err(_) => respond(
                            host,
                            "Lootr reset refused because saved claim data is unreadable.".into(),
                        ),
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
            "decay" => match finish_decay(host, level, *pos, &data, DecayMode::Manual) {
                DecayOutcome::Applied => {
                    self.close_container_menus(host, container, None);
                    respond(host, format!("Removed Lootr container at {location}."));
                }
                DecayOutcome::UnexpectedSharedData => respond(
                    host,
                    "Lootr decay refused unexpected shared container data. No changes made.".into(),
                ),
                DecayOutcome::WriteRefused
                | DecayOutcome::UnreadableClaims
                | DecayOutcome::UnrecognizedHolderData => {
                    respond(host, "The Lootr container could not be removed.".into());
                }
            },
            _ => return Flow::Continue,
        }
        Flow::Cancel
    }

    fn config_loading(&self, host: HostSide<'_>, event: &mut api::ConfigLoadingEvent<'_>) {
        match host {
            HostSide::Server(_) => self.apply_config(event.config, true),
            HostSide::Client(_) => self.client_cues.apply(event.config, true),
        }
    }

    fn config_reloading(&self, host: HostSide<'_>, event: &mut api::ConfigReloadingEvent<'_>) {
        match host {
            HostSide::Server(_) => self.apply_config(event.config, false),
            HostSide::Client(_) => self.client_cues.apply(event.config, false),
        }
    }

    fn right_click_block(&self, host: HostSide<'_>, event: &mut RightClickBlockEvent<'_>) -> Flow {
        let HostSide::Server(host) = host else {
            return Flow::Continue;
        };
        let click = event.click;
        if click.hand != Hand::Main {
            return Flow::Continue;
        }
        let Some(player) = host.player(click.player) else {
            return Flow::Continue;
        };
        let Some(level) = player.level(host) else {
            return Flow::Continue;
        };
        let pos = click.pos;
        // The short conversion delay is for the original click only. A
        // newer target supersedes it even when Lootr leaves that use to
        // vanilla or to another mod. Never roll the old claim afterward.
        self.supersede_pending_open(click.player, level, pos);
        if *event.use_block == api::TriState::False {
            return Flow::Continue;
        }
        if player.is_spectator(host) != Some(false)
            || player.is_secondary_use_active(host) != Some(false)
        {
            return Flow::Continue;
        }
        let Some(block) = level.block(host, pos) else {
            return Flow::Continue;
        };
        let block = block.id(host);
        let (entity, converted) = match block.as_str() {
            CHEST | TRAPPED_CHEST | BARREL | SHULKER => (host.block_entity(level, pos), false),
            _ => match replacement(&block) {
                Some(SHULKER) if !shulker_lid_clear(host, level, pos) => return Flow::Continue,
                Some(target) => {
                    let settings = self.settings.lock().unwrap().clone();
                    (
                        convert(&self.placement_writes, host, level, pos, target, &settings),
                        true,
                    )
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

    fn player_container_open(
        &self,
        _: &mut dyn ServerHost,
        event: &mut api::PlayerContainerOpenEvent<'_>,
    ) {
        // Only retire the deferred click after the host actually installs
        // the newer menu. That can be a positionless vanilla or native
        // mod menu, and a refused provider never reaches this hook.
        self.pending.lock().unwrap().remove(&event.player);
    }

    fn level_tick_post(&self, host: HostSide<'_>, event: &mut api::LevelTickPostEvent) {
        let HostSide::Server(host) = host else {
            return;
        };
        let level = event.level;
        self.close_unreachable_menus(host, level);
        let Some(tick) = level.game_time(host) else {
            return;
        };
        self.open_due(level, tick, |uuid, container| {
            if let Some(player) = host.player(uuid)
                && container.still_reachable(host, player)
            {
                self.open_for(host, player, container);
            }
        });
        self.flush_barrel_visuals(host, level);
        let ambient_policy = self.settings.lock().unwrap().ambient_policy();
        self.ambient.flush(host, level, tick, ambient_policy);
        container_sounds::flush(host, &self.sounds, level);
    }

    fn menu_clicked(&self, host: &mut dyn ServerHost, event: &mut MenuClickedEvent) {
        let session = self.menus.lock().unwrap().get(&event.uuid).copied();
        let Some(session) = session.filter(|session| session.window == event.window) else {
            return;
        };
        if !session.redstone_live {
            self.retire_session(host, event.uuid, session);
            return;
        }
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
        }) = active_data(self, host, session.container, &settings, false)
        else {
            // A successful refresh already retired the clicked window. Do
            // not close an unrelated window installed by a close callback.
            if host.menu(event.uuid, event.window).is_some() {
                host.close_menu(event.uuid);
            }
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

    fn block_drops(
        &self,
        level: &dyn api::LevelHost,
        event: &mut api::BlockDropsEvent<'_>,
    ) -> Flow {
        if let Some(index) = level.state_block(event.state).and_then(recovery_index)
            && let Some(entity) = event.block_entity
            && let Some(saved) = level.block_entity_data(entity)
        {
            let item = self
                .recovery_items
                .lock()
                .unwrap()
                .map(|items| items[index]);
            if let Some(item) = item {
                preserve_recovered_title(event.drops, item, saved.get(&storage::TITLE.into()));
            }
        }
        Flow::Continue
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
        self.barrel_visuals
            .lock()
            .unwrap()
            .retain(|barrel| barrel.level.dimension_id() != event.dimension);
        self.ambient.unload(event.dimension);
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

// Do not expose any detail from the private save, or roll/reopen a claim.
fn claim_status(host: &dyn api::Host, data: &api::Compound, uuid: u128) -> &'static str {
    use storage::SavedClaimError as Problem;
    match storage::inspect_inventory(host, data, uuid) {
        Ok(()) => "That UUID has a saved Lootr claim.",
        Err(Problem::Missing) => "That UUID does not have a saved Lootr claim.",
        Err(Problem::OwnerKey) => "That UUID has saved Lootr data with an ambiguous owner key.",
        Err(Problem::Inventory) => {
            "That UUID has saved Lootr data, but its claim record is not an inventory."
        }
        Err(Problem::Slots) => "That UUID has a saved Lootr claim with an unsupported slot layout.",
        Err(Problem::StackFormat) => {
            "That UUID has a saved Lootr claim with an unsupported stack record."
        }
        Err(Problem::ItemRegistry) => {
            "That UUID has a saved Lootr claim that needs an item missing from this registry."
        }
        Err(Problem::ItemDecode) => {
            "That UUID has a saved Lootr claim the pinned item decoder cannot read."
        }
    }
}

fn opener_listing(
    data: &api::Compound,
    location: &str,
    [x, y, z]: [i32; 3],
    after: Option<u128>,
    history: bool,
) -> Vec<String> {
    let (page, count_label, uuid_label, command) = if history {
        (
            storage::history_page(data, after),
            "recorded openers",
            "Recorded opener UUID",
            "opener-history",
        )
    } else {
        (
            storage::claim_page(data, after),
            "saved claims",
            "Claim owner UUID",
            "openers",
        )
    };
    let mut lines = vec![format!(
        "Lootr {location}: {} {count_label}, {} shown.",
        page.total,
        page.owners.len()
    )];
    lines.extend(
        page.owners
            .iter()
            .map(|owner| format!("{uuid_label}: {owner:032x}")),
    );
    if page.has_more
        && let Some(owner) = page.owners.last()
    {
        lines.push(format!(
            "Next page: /lootr {command} {x} {y} {z} {owner:032x}"
        ));
    }
    lines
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
    if !portable_conversion_data(data) {
        return Err("Prepare will not replace shared items, custom data, or malformed metadata.");
    }
    let table = storage::table(data, "LootTable")
        .ok_or("Prepare requires a valid, unopened vanilla loot table.")?;
    settings
        .allows_conversion(dimension, &table)
        .then_some(())
        .ok_or("Lootr conversion filters exclude this container.")
}

fn portable_conversion_data(data: &api::Compound) -> bool {
    data.iter()
        .all(|(field, value)| match field.to_string_lossy().as_str() {
            "LootTable" => matches!(value, Tag::String(_)),
            "LootTableSeed" => matches!(value, Tag::Long(_)),
            "Items" => matches!(value, Tag::List(items) if items.is_empty()),
            "components" => matches!(value, Tag::Compound(parts) if parts.is_empty()),
            "keepPacked" => matches!(value, Tag::Byte(0)),
            // Lootr's saved title is a literal string. The host name accessor
            // flattens styled, translated and composite names, so accepting their
            // projection would silently lose the original title.
            "CustomName" => matches!(value, Tag::String(title) if title.to_string().is_ok()),
            _ => false,
        })
}

fn prepare_conversion(
    writes: &conversion_placement::Writes,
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
    convert(writes, host, level, pos, target, settings)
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

#[derive(Debug, PartialEq, Eq)]
enum ResetPlanError {
    TooMany,
    Unreadable([i32; 3]),
}

fn reset_plan<T>(
    area: &InspectArea,
    mut inspect: impl FnMut([i32; 3]) -> Result<Option<T>, ()>,
) -> Result<Vec<T>, ResetPlanError> {
    let mut targets = Vec::new();
    for pos in area.positions() {
        if let Some(target) = inspect(pos).map_err(|_| ResetPlanError::Unreadable(pos))? {
            if targets.len() == AREA_PREPARE_LIMIT {
                return Err(ResetPlanError::TooMany);
            }
            targets.push(target);
        }
    }
    Ok(targets)
}

fn reset_target(
    host: &dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    uuid: u128,
) -> Result<Option<(Container, api::Compound)>, ()> {
    if !level.is_loaded(host, pos) {
        return Err(());
    }
    let block = level.block(host, pos).ok_or(())?.id(host);
    if !matches!(block.as_str(), CHEST | TRAPPED_CHEST | BARREL | SHULKER) {
        return Ok(None);
    }
    let entity = host.block_entity(level, pos).ok_or(())?;
    let data = entity.data(host).ok_or(())?;
    Ok(storage::resettable_claim(host, &data, uuid)?
        .then_some((Container { entity, level, pos }, data)))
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
        for pos in self.positions() {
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
        report
    }

    fn positions(&self) -> impl Iterator<Item = [i32; 3]> + '_ {
        (self.min[0]..=self.max[0]).flat_map(move |x| {
            (self.min[1]..=self.max[1])
                .flat_map(move |y| (self.min[2]..=self.max[2]).map(move |z| [x, y, z]))
        })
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

fn decay_replacement_id(block: &str, facing: &str, waterlogged: Option<&str>) -> Option<String> {
    let vanilla = RECOVERY_ITEMS[recovery_index(block)?];
    let horizontal = matches!(facing, "north" | "south" | "east" | "west");
    if matches!(block, CHEST | TRAPPED_CHEST) {
        let waterlogged = waterlogged.filter(|value| matches!(*value, "true" | "false"))?;
        return horizontal
            .then(|| format!("{vanilla}[facing={facing},type=single,waterlogged={waterlogged}]"));
    }
    (horizontal || matches!(facing, "up" | "down")).then(|| format!("{vanilla}[facing={facing}]"))
}

fn may_decay(data: &api::Compound) -> bool {
    // Supported private holders expose no shared slots or pending vanilla
    // table. Never ask the host to discard, spill or roll unexpected data.
    !data.contains_key(&"LootTable".into())
        && !data.contains_key(&"LootTableSeed".into())
        && data
            .get(&"Items".into())
            .is_none_or(|value| matches!(value, Tag::List(items) if items.is_empty()))
}

#[cfg(test)]
#[test]
fn timed_decay_replacement_resolves_only_supported_vanilla_states() {
    let cases = [
        (
            CHEST,
            "east",
            Some("true"),
            "minecraft:chest[facing=east,type=single,waterlogged=true]",
        ),
        (
            TRAPPED_CHEST,
            "west",
            Some("false"),
            "minecraft:trapped_chest[facing=west,type=single,waterlogged=false]",
        ),
        (BARREL, "up", None, "minecraft:barrel[facing=up]"),
        (SHULKER, "down", None, "minecraft:shulker_box[facing=down]"),
    ];
    for (block, facing, waterlogged, expected) in cases {
        assert_eq!(
            decay_replacement_id(block, facing, waterlogged).as_deref(),
            Some(expected)
        );
    }
    for (block, facing, waterlogged) in [
        ("minecraft:chest", "east", Some("true")),
        (CHEST, "up", Some("false")),
        (CHEST, "east", None),
        (TRAPPED_CHEST, "west", Some("maybe")),
        (BARREL, "open", None),
    ] {
        assert_eq!(decay_replacement_id(block, facing, waterlogged), None);
    }
}

#[cfg(test)]
#[test]
fn decay_refuses_unexpected_shared_data_before_either_world_write() {
    let mut host = api::testing::FakeHost::new();
    let level = host.level.level();
    let mut private = api::Compound::from([
        (
            storage::TABLE.into(),
            Tag::String("minecraft:chests/simple_dungeon".into()),
        ),
        ("lootr_table_seed".into(), Tag::Long(-555)),
        (
            "lootr_player_00000000000000000000000000000001".into(),
            Tag::Compound(api::Compound::new()),
        ),
        ("Items".into(), Tag::List(Vec::new())),
    ]);
    let before = private.clone();
    assert!(may_decay(&private));
    assert_eq!(private, before);
    for (key, value) in [
        (
            "LootTable",
            Tag::String("minecraft:chests/simple_dungeon".into()),
        ),
        ("LootTableSeed", Tag::Long(-555)),
        (
            "Items",
            Tag::List(vec![Tag::Compound(api::Compound::new())]),
        ),
        ("Items", Tag::Int(0)),
    ] {
        private = before.clone();
        private.insert(key.into(), value);
        let mixed = private.clone();
        // FakeHost does not implement these world writes. Both routes must
        // return before invoking either one.
        for mode in [
            DecayMode::Manual,
            DecayMode::Timed { replace: false },
            DecayMode::Timed { replace: true },
        ] {
            assert_eq!(
                finish_decay(&mut host, level, [0, 64, 0], &private, mode),
                DecayOutcome::UnexpectedSharedData,
                "{key}, mode={mode:?}"
            );
            assert_eq!(private, mixed);
        }
    }
}

#[cfg(test)]
#[test]
fn timed_decay_does_not_discard_unrecognized_holder_metadata() {
    use api::prelude::ItemsHost;
    let mut host = api::testing::FakeHost::new();
    let level = host.level.level();
    let settings = Settings::parse("decay_ticks=20\nstart_decay_while_ticking=true").unwrap();
    let item = api::Identifier::parse("minecraft:emerald").unwrap();
    host.registries.resolve_items([item.clone()]).unwrap();
    let emerald = ItemStack::of(host.item_key(&item).unwrap());
    let mut base = api::Compound::from([
        (
            storage::TABLE.into(),
            Tag::String("lootr_qa:chests/sample".into()),
        ),
        ("lootr_table_seed".into(), Tag::Long(-555)),
        (storage::TITLE.into(), Tag::String("Private cache".into())),
        ("lootr_generation".into(), Tag::Long(8)),
        ("Items".into(), Tag::List(Vec::new())),
        ("components".into(), Tag::Compound(api::Compound::new())),
    ]);
    storage::set_inventory(&host, &mut base, 1, &[Some(emerald.clone())]).unwrap();
    storage::set_inventory(&host, &mut base, 2, &[]).unwrap();
    storage::prepare_open_history(&mut base, 2, true);
    let mut clean = base.clone();
    assert!(matches!(
        settings.visit_tick(&host, &mut clean, 100, "minecraft:overworld"),
        Visit::Scheduled
    ));
    settings.sync_comparator_power(&mut clean);
    assert_eq!(
        check_decay(&host, &clean, DecayMode::Timed { replace: true }),
        Ok(())
    );

    for (key, value) in [
        (
            "fixture:add_on_state",
            Tag::compound([("version", Tag::Int(1))]),
        ),
        ("lootr_future_data", Tag::Int(1)),
        ("lootr_refresh_at", Tag::String("fixture-unknown".into())),
        ("lootr_generation", Tag::Int(8)),
        ("lootr_table", Tag::Int(1)),
        ("lootr_table_seed", Tag::Int(-555)),
        ("lootr_title", Tag::compound([("text", Tag::Int(1))])),
        (
            "lootr_opened_00000000000000000000000000000001",
            Tag::Byte(2),
        ),
        (
            "components",
            Tag::compound([("fixture:custom_data", Tag::Int(1))]),
        ),
    ] {
        let mut data = base.clone();
        data.insert(key.into(), value);
        let unarmed = data.clone();
        assert!(
            matches!(
                settings.visit_tick(&host, &mut data, 100, "minecraft:overworld"),
                Visit::Ready
            ),
            "{key}"
        );
        assert!(
            matches!(
                settings.visit(&host, &mut data, 100, Some("minecraft:overworld")),
                Visit::Ready
            ),
            "{key}"
        );
        assert_eq!(data, unarmed);
        // Represents a saved timer from before the payload was written.
        assert_eq!(settings.schedule(&mut data, Timer::Decay, 100), Some(120));
        settings.sync_comparator_power(&mut data);
        let saved = data.clone();
        assert!(matches!(
            settings.visit(&host, &mut data, 120, None),
            Visit::Decayed
        ));
        for replace in [false, true] {
            let mode = DecayMode::Timed { replace };
            assert_eq!(
                check_decay(&host, &data, mode),
                Err(DecayOutcome::UnrecognizedHolderData),
                "{key}"
            );
            assert_eq!(
                complete_timer_tick(&settings, &mut data, Visit::Decayed, |data| {
                    finish_decay(&mut host, level, [0, 64, 0], data, mode)
                }),
                TimerTick::Retained {
                    dirty: false,
                    power_changed: false,
                    refreshed: false
                }
            );
        }
        assert_eq!(data, saved);
        assert_eq!(check_decay(&host, &data, DecayMode::Manual), Ok(()));
        assert_eq!(
            storage::read_inventory(&host, &data, 1).unwrap()[0],
            Some(emerald.clone())
        );
        assert!(
            storage::read_inventory(&host, &data, 2)
                .unwrap()
                .iter()
                .all(Option::is_none)
        );
        data.remove(&key.into());
        assert_eq!(
            check_decay(&host, &data, DecayMode::Timed { replace: false }),
            Ok(())
        );
    }
}

#[cfg(test)]
#[test]
fn automatic_decay_preserves_both_claims_when_an_item_is_missing() {
    use api::prelude::ItemsHost;
    let mut host = api::testing::FakeHost::new();
    let level = host.level.level();
    let item = api::Identifier::parse("minecraft:emerald").unwrap();
    host.registries.resolve_items([item.clone()]).unwrap();
    let emerald = ItemStack::of(host.item_key(&item).unwrap());
    let mut data = api::Compound::from([
        (
            storage::TABLE.into(),
            Tag::String("minecraft:chests/simple_dungeon".into()),
        ),
        ("lootr_table_seed".into(), Tag::Long(-555)),
    ]);
    storage::set_inventory(&host, &mut data, 1, &[Some(emerald.clone())]).unwrap();
    storage::set_inventory(&host, &mut data, 2, &[]).unwrap();
    let settings = Settings::parse("decay_ticks=20\nrefresh_ticks=20").unwrap();
    settings.schedule(&mut data, Timer::Decay, 100);
    settings.schedule(&mut data, Timer::Refresh, 100);
    let normal = data.clone();
    let unknown = Tag::Compound(
        [(
            "0".into(),
            Tag::Compound(
                [
                    ("id".into(), Tag::String("fixture:missing_item".into())),
                    ("count".into(), Tag::Int(1)),
                ]
                .into(),
            ),
        )]
        .into(),
    );
    data.insert(
        "lootr_player_00000000000000000000000000000002".into(),
        unknown,
    );
    assert!(storage::validate_inventory_layout(&data, 2).is_ok());
    assert!(storage::read_inventory(&host, &data, 2).is_err());
    let saved = data.clone();
    assert!(matches!(
        settings.visit(&host, &mut data, 120, None),
        Visit::Decayed
    ));
    for replace in [false, true] {
        let mode = DecayMode::Timed { replace };
        // Neither world-write operation is available on the test double.
        assert_eq!(
            finish_decay(&mut host, level, [0, 64, 0], &data, mode),
            DecayOutcome::UnreadableClaims
        );
        assert_eq!(data, saved);
        assert_eq!(check_decay(&host, &normal, mode), Ok(()));
    }
    assert_eq!(lifecycle::deadlines(&data), (Some(120), Some(120)));
    assert_eq!(
        storage::read_inventory(&host, &data, 1).unwrap()[0],
        Some(emerald)
    );
    assert_eq!(check_decay(&host, &data, DecayMode::Manual), Ok(()));
}

#[derive(Clone, Copy, Debug)]
enum DecayMode {
    Manual,
    Timed { replace: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DecayOutcome {
    Applied,
    UnexpectedSharedData,
    UnreadableClaims,
    UnrecognizedHolderData,
    WriteRefused,
}

fn check_decay(
    host: &dyn api::Host,
    data: &api::Compound,
    mode: DecayMode,
) -> Result<(), DecayOutcome> {
    if !may_decay(data) {
        return Err(DecayOutcome::UnexpectedSharedData);
    }
    if matches!(mode, DecayMode::Timed { .. }) {
        if !storage::decay_metadata_is_known(data) {
            return Err(DecayOutcome::UnrecognizedHolderData);
        }
        if !storage::claims_readable(host, data) {
            return Err(DecayOutcome::UnreadableClaims);
        }
    }
    Ok(())
}

fn finish_decay(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    data: &api::Compound,
    mode: DecayMode,
) -> DecayOutcome {
    if let Err(refusal) = check_decay(host, data, mode) {
        return refusal;
    }
    let applied = if matches!(mode, DecayMode::Timed { replace: true }) {
        let replacement = (|| {
            let block = level.block(host, pos)?.id(host);
            let facing = level.block_property(host, pos, "facing")?;
            let waterlogged = level.block_property(host, pos, "waterlogged");
            let id = decay_replacement_id(&block, &facing, waterlogged.as_deref())?;
            host.block_state_id(&id)
        })();
        let Some(state) = replacement else {
            // Do not turn a refused replacement into an unexpected removal.
            return DecayOutcome::WriteRefused;
        };
        let flags = BlockUpdateFlags::CLIENTS
            | BlockUpdateFlags::NEIGHBORS
            | BlockUpdateFlags::SKIP_BLOCK_ENTITY_SIDE_EFFECTS;
        // One state write with no old block-entity data attached. During a
        // block-entity tick the pinned host only restores its original placeholder,
        // not a new vanilla entity, when the old tick returns Unchanged.
        level.set_block(host, pos, state, flags).ok() == Some(true)
    } else {
        level.remove_block(host, pos, false)
    };
    if applied {
        DecayOutcome::Applied
    } else {
        DecayOutcome::WriteRefused
    }
}

fn convert(
    writes: &conversion_placement::Writes,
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
    if !portable_conversion_data(&data) {
        return None;
    }
    let previous_state = level.block_state(host, pos)?;
    let original_kind = original.kind(host).map(|key| key.id(host));
    // Lootr turns each eligible half into a single chest. Neighbor shape updates
    // separate the other half without replacing its pending table or inventory.
    let next_state = replacement_state(host, level, pos, target)?;
    let title = match data.get(&"CustomName".into()) {
        Some(Tag::String(title)) => Some(title.to_string().ok()?),
        _ => None,
    };
    let flags = BlockUpdateFlags::CLIENTS
        | BlockUpdateFlags::NEIGHBORS
        | BlockUpdateFlags::SKIP_BLOCK_ENTITY_SIDE_EFFECTS;
    // The pinned host unpacks the old pending table while removing the old
    // entity, even with SKIP_BLOCK_ENTITY_SIDE_EFFECTS. Detach its metadata
    // before replacement, without consuming it through the loot engine.
    let placement = writes.begin(level.dimension_id(), pos, previous_state, next_state)?;
    host.transaction(|host, _| {
        storage::replace(host, original, storage::without_pending_loot(&data))?;
        // Only the saved data is journaled. On refusal no block was replaced
        // and the abort restores its pending table and seed.
        matches!(level.set_block(host, pos, next_state, flags), Ok(true))
            .then_some(())
            .ok_or(())
    })
    .ok()?;
    let uncontested = placement.uncontested();
    drop(placement);
    if !uncontested {
        // A changed-and-restored cell can look fresh again. Its current
        // occupant is not attributable to this write, including for rollback.
        return None;
    }
    let placed = conversion_placement::inspect(host, level, pos, next_state, LOOTR_BLOCK_ENTITY);
    match placed {
        Placement::Fresh(entity)
            if storage::initialize(host, entity, &table, title.as_deref(), &data).is_ok() =>
        {
            return Some(entity);
        }
        Placement::Superseded => return None,
        _ => {}
    }
    // Block updates run before set_block returns and are not journaled by
    // the NBT transaction. Never blindly restore over a different occupant.
    if let Some(kind) = original_kind
        && placed == conversion_placement::inspect(host, level, pos, next_state, LOOTR_BLOCK_ENTITY)
        && let Some(recovery) = writes.begin(level.dimension_id(), pos, next_state, previous_state)
        && level.set_block(host, pos, previous_state, flags).ok() == Some(true)
        && recovery.uncontested()
        && let Placement::Fresh(restored) =
            conversion_placement::inspect(host, level, pos, previous_state, &kind)
    {
        let _ = restored.replace_data(host, data);
    }
    None
}

enum ActiveData {
    Ready {
        data: api::Compound,
        changed: bool,
        refreshed: bool,
        notice: Option<TimerNotice>,
    },
    Unavailable(Option<TimerNotice>),
}

fn active_data(
    lootr: &Lootr,
    host: &mut dyn ServerHost,
    container: Container,
    settings: &Settings,
    opening: bool,
) -> Result<ActiveData, ()> {
    let mut data = container.entity.data(host).ok_or(())?;
    let now = container.level.game_time(host).ok_or(())?;
    let previous_generation = lifecycle::generation(&data);
    let (visit, notice) = if opening {
        settings.visit_opening(host, &mut data, now, container.level.dimension_id())
    } else {
        (settings.visit(host, &mut data, now, None), None)
    };
    let refreshed = lifecycle::generation(&data) != previous_generation;
    match visit {
        Visit::Decayed => match lootr.commit_interaction_decay(
            host,
            container,
            |host| {
                finish_decay(
                    host,
                    container.level,
                    container.pos,
                    &data,
                    DecayMode::Timed {
                        replace: settings.replace_when_decayed(),
                    },
                )
            },
            |host, uuid, session| lootr.retire_session(host, uuid, session),
        ) {
            DecayOutcome::Applied => Ok(ActiveData::Unavailable(notice)),
            DecayOutcome::UnreadableClaims | DecayOutcome::UnrecognizedHolderData => {
                Ok(ActiveData::Ready {
                    data,
                    changed: false,
                    refreshed: false,
                    notice: None,
                })
            }
            _ => Err(()),
        },
        Visit::Changed if !opening => {
            lootr.save_claim_data(host, container, data, refreshed)?;
            Ok(ActiveData::Unavailable(None))
        }
        visit => Ok(ActiveData::Ready {
            data,
            changed: matches!(visit, Visit::Changed),
            refreshed,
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
    lootr: &Lootr,
    host: &mut dyn ServerHost,
    container: Container,
    player: u128,
    settings: &Settings,
) -> Result<OpenOutcome, ()> {
    let (mut data, changed, refreshed, notice) =
        match active_data(lootr, host, container, settings, true)? {
            ActiveData::Ready {
                data,
                changed,
                refreshed,
                notice,
            } => (data, changed, refreshed, notice),
            ActiveData::Unavailable(notice) => return Ok(OpenOutcome::Unavailable(notice)),
        };
    let table = storage::table(&data, storage::TABLE).ok_or(())?;
    let claimed = storage::has_inventory(&data, player);
    if claimed {
        storage::validate_inventory_layout(&data, player)?;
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
        lootr.save_claim_data(host, container, data, refreshed)?;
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
    fn a_changed_slot_layout_cannot_publish_or_charge_first_open_credit() {
        let mut host = FakeHost::new();
        let item = api::Identifier::parse("minecraft:emerald").unwrap();
        host.registries.resolve_items([item.clone()]).unwrap();
        let stack = ItemStack::of(host.item_key(&item).unwrap());
        let mut data = api::Compound::new();
        for player in [OWNER, OTHER] {
            storage::set_inventory(&host, &mut data, player, &[Some(stack.clone())]).unwrap();
            assert!(storage::prepare_open_history(&mut data, player, false));
        }
        let generation = lifecycle::generation(&data);
        // A different hook changed this save between open and publication.
        let key = format!("lootr_player_{OWNER:032x}");
        let Some(Tag::Compound(slots)) = data.get_mut(&key.as_str().into()) else {
            unreachable!();
        };
        slots.insert("27".into(), Tag::Compound(stack.to_nbt(&host).unwrap()));
        let original = data.get(&key.as_str().into()).cloned();
        assert_eq!(
            finish_open(&mut host, data.clone(), OWNER, generation, |_, _| {
                panic!("ambiguous inventory must not reach its player's window")
            }),
            Err(())
        );
        let saved = finish_open(&mut host, data, OTHER, generation, |_, slots| {
            assert_eq!(slots[0], Some(stack));
            assert_eq!(slots.iter().flatten().count(), 1);
            Ok(())
        })
        .unwrap()
        .unwrap();
        assert_eq!(saved.get(&key.as_str().into()), original.as_ref());
        assert!(storage::pending_first_open(&saved, OWNER));
        assert!(!storage::pending_first_open(&saved, OTHER));
    }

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
        assert_eq!(
            storage::remove_inventory(&mut data, OWNER),
            storage::ResetClaim::Removed
        );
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
            redstone_live: true,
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

    #[test]
    fn interaction_decay_retires_all_old_viewers_only_after_a_successful_write() {
        let mut host = FakeHost::new();
        let chest = fixture(&mut host, [0, 65, 0]);
        let neighbor = fixture(&mut host, [1, 65, 0]);
        let replacement = Container {
            entity: neighbor.entity,
            ..chest
        };
        let lootr = Lootr::default();
        insert_session(&lootr.menus, 11, menu(chest, 2));
        insert_session(&lootr.menus, 22, menu(chest, 3));
        insert_session(&lootr.menus, 33, menu(neighbor, 4));
        // The SDK fake has no menu backend. Track the exact sessions the
        // production callback would close instead.
        let retire = |_: &mut dyn ServerHost, uuid, session| {
            assert!(
                remove_matching_session(&lootr.menus, uuid, |current| *current == session)
                    .is_some()
            );
        };
        for refused in [DecayOutcome::UnreadableClaims, DecayOutcome::WriteRefused] {
            assert_eq!(
                lootr.commit_interaction_decay(&mut host, chest, |_| refused, retire),
                refused
            );
            assert_eq!(lootr.menus.lock().unwrap().len(), 3);
        }

        assert_eq!(
            lootr.commit_interaction_decay(
                &mut host,
                chest,
                |_| {
                    assert_eq!(lootr.menus.lock().unwrap().len(), 3);
                    // A new identity at these coordinates must not lose its
                    // viewer because the old holder's windows are retired.
                    insert_session(&lootr.menus, 44, menu(replacement, 5));
                    DecayOutcome::Applied
                },
                retire,
            ),
            DecayOutcome::Applied
        );
        let viewers = lootr.menus.lock().unwrap();
        assert!(!viewers.contains_key(&11));
        assert!(!viewers.contains_key(&22));
        assert_eq!(viewers[&33], menu(neighbor, 4));
        assert_eq!(viewers[&44], menu(replacement, 5));
    }

    #[test]
    fn committing_an_interaction_refresh_retires_only_old_windows_at_that_holder() {
        for opening in [None, Some("minecraft:overworld")] {
            let mut host = FakeHost::new();
            let chest = fixture(&mut host, [0, 65, 0]);
            let neighbor = fixture(&mut host, [1, 65, 0]);
            let lootr = Lootr::default();
            insert_session(&lootr.menus, 11, menu(chest, 2));
            insert_session(&lootr.menus, 22, menu(chest, 3));
            insert_session(&lootr.menus, 33, menu(neighbor, 4));
            let settings = Settings::parse("refresh_ticks=20").unwrap();
            let mut data = api::Compound::new();
            for owner in [11, 22] {
                storage::set_inventory(&host, &mut data, owner, &[]).unwrap();
            }
            data.insert("lootr_table_seed".into(), Tag::Long(-555));
            settings.schedule(&mut data, Timer::Refresh, 100);
            let scheduled = data.clone();
            assert!(matches!(
                settings.visit(&host, &mut data, 120, opening),
                Visit::Changed
            ));
            let generation = lifecycle::generation(&data);
            assert_eq!(generation, 1);
            let power = || opener_count(&lootr.menus, chest.level.dimension_id(), chest.pos);
            // The host test double has no menu backend. Use the same tracked
            // session removal and assert which windows the game would close.
            let retire = |_: &mut dyn ServerHost, uuid, session| {
                assert!(
                    remove_matching_session(&lootr.menus, uuid, |current| *current == session)
                        .is_some()
                );
            };

            // A refused save must not close windows. A scheduling-only
            // write must not close them either, even from the same caller.
            assert_eq!(
                lootr.commit_claim_data(
                    &mut host,
                    chest,
                    data.clone(),
                    true,
                    |_, _, _| Err(()),
                    retire
                ),
                Err(())
            );
            assert_eq!(power(), 2);
            lootr
                .commit_claim_data(&mut host, chest, scheduled, false, |_, _, _| Ok(()), retire)
                .unwrap();
            assert_eq!(power(), 2);

            // Model a window already published on the new generation.
            let fresh = Session {
                generation,
                ..menu(chest, 5)
            };
            insert_session(&lootr.menus, 44, fresh);
            let mut accepted = None;
            lootr
                .commit_claim_data(
                    &mut host,
                    chest,
                    data.clone(),
                    true,
                    |_, entity, saved| {
                        assert_eq!(entity, chest.entity);
                        assert_eq!(power(), 3, "do not evict before the write");
                        accepted = Some(saved);
                        Ok(())
                    },
                    retire,
                )
                .unwrap();
            assert_eq!(accepted, Some(data));
            assert_eq!(power(), 1);
            let viewers = lootr.menus.lock().unwrap();
            assert!(!viewers.contains_key(&11));
            assert!(!viewers.contains_key(&22));
            assert_eq!(viewers[&33], menu(neighbor, 4));
            assert_eq!(viewers[&44], fresh);
        }
    }

    #[test]
    fn owner_reset_and_refresh_share_the_same_sound_and_power_viewers() {
        let container = fixture(&mut FakeHost::new(), [0, 65, 0]);
        let sessions = MenuSessions::default();
        let take = |owner| {
            take_closing_sessions(
                &sessions,
                container.level,
                container.pos,
                owner,
                Some(container.entity),
            )
        };
        let power = || opener_count(&sessions, container.level.dimension_id(), container.pos);
        insert_session(&sessions, 11, menu(container, 1));
        insert_session(&sessions, 22, menu(container, 3));
        assert_eq!(power(), 2);

        assert_eq!(take(Some(22)), (vec![(22, 3)], None));
        assert_eq!(power(), 1);
        assert_eq!(
            insert_session(&sessions, 22, menu(container, 4)),
            (None, None)
        );
        assert_eq!(remove_session(&sessions, 22, Some(3)), None);
        assert_eq!(power(), 2);

        let (mut players, emptied) = take(None);
        players.sort_unstable();
        assert_eq!(players, [(11, 1), (22, 4)]);
        assert_eq!(emptied, Some(container));
        assert_eq!(power(), 0);
        assert_eq!(remove_session(&sessions, 11, Some(1)), None);
        assert_eq!(remove_session(&sessions, 22, Some(4)), None);
        assert_eq!(take(None), (vec![], None));
    }

    #[test]
    fn a_close_callback_cannot_make_the_batch_close_a_newer_menu() {
        struct MenuHost {
            fake: FakeHost,
            container: Container,
            windows: HashMap<u128, i32>,
            closed: Vec<u128>,
        }
        impl api::Host for MenuHost {
            fn backend(&self) -> Option<api::BackendRef<'_>> {
                self.fake.backend()
            }
        }
        api::impl_host_areas!(MenuHost, except(block_entities));
        impl api::prelude::BlockEntitiesHost for MenuHost {
            fn block_entity_identity(
                &self,
                level: LevelRef,
                pos: [i32; 3],
            ) -> Option<BlockEntityRef> {
                (self.container.level == level && self.container.pos == pos)
                    .then_some(self.container.entity)
            }
        }
        impl api::ServerHost for MenuHost {}
        api::impl_server_host_areas!(MenuHost, except(menus));
        impl api::prelude::MenusServerHost for MenuHost {
            fn menu(&self, uuid: u128, window: i32) -> Option<api::MenuRef> {
                (self.windows.get(&uuid) == Some(&window)).then(|| {
                    let entity = api::EntityRef::new(self.container.level.epoch(), uuid as u32);
                    let player = api::__private::game::player_ref(entity, uuid);
                    api::__private::game::menu_ref(player, window, 1)
                })
            }
            fn close_menu(&mut self, uuid: u128) {
                self.closed.push(uuid);
                self.windows.remove(&uuid);
                if self.closed.len() == 1 {
                    // The first close synchronously replaces the other player's
                    // old window, regardless of the HashMap iteration order.
                    let other = if uuid == 11 { 22 } else { 11 };
                    self.windows.insert(other, 44);
                }
            }
        }

        let mut fake = FakeHost::new();
        let container = fixture(&mut fake, [0, 65, 0]);
        let neighbor = fixture(&mut fake, [1, 65, 0]);
        let mut host = MenuHost {
            fake,
            container,
            windows: HashMap::from([(11, 1), (22, 3), (33, 7)]),
            closed: Vec::new(),
        };
        let sessions = MenuSessions::default();
        insert_session(&sessions, 11, menu(container, 1));
        insert_session(&sessions, 22, menu(container, 3));
        insert_session(&sessions, 33, menu(neighbor, 7));
        close_menus_at(
            &mut host,
            &sessions,
            &container_sounds::Queue::default(),
            container.level,
            container.pos,
            None,
        );
        assert_eq!(host.closed.len(), 1, "the later close hit a newer window");
        let other = if host.closed[0] == 11 { 22 } else { 11 };
        assert_eq!(host.windows, HashMap::from([(other, 44), (33, 7)]));
        assert_eq!(
            *sessions.lock().unwrap(),
            HashMap::from([(33, menu(neighbor, 7))])
        );
    }

    #[test]
    fn detached_or_replaced_container_has_no_forced_close_sound() {
        let mut host = FakeHost::new();
        let container = fixture(&mut host, [0, 65, 0]);
        let other = fixture(&mut host, [1, 65, 0]);
        for identity in [None, Some(other.entity)] {
            let sessions = MenuSessions::default();
            insert_session(&sessions, 11, menu(container, 1));
            assert_eq!(
                take_closing_sessions(&sessions, container.level, container.pos, None, identity),
                (vec![(11, 1)], None)
            );
        }
    }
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
        assert_eq!(commands.len(), 19);
        for command in &commands {
            let public = matches!(
                command.usage.as_str(),
                "lootr notices" | "lootr notices <enabled:boolean>"
            );
            assert_eq!(command.level, if public { 0 } else { 2 });
        }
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
        for action in ["preview-reset-area", "reset-area-uuid"] {
            assert!(commands.iter().any(|command| {
                command.usage
                    == format!("lootr {action} <from:block_pos> <to:block_pos> <uuid:word>")
            }));
        }
        for usage in [
            "lootr openers <pos:block_pos>",
            "lootr openers <pos:block_pos> <after:word>",
            "lootr opener-history <pos:block_pos>",
            "lootr opener-history <pos:block_pos> <after:word>",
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
    fn personal_preference_uses_the_player_source_and_cannot_be_set_from_console() {
        let mut host = FakeHost::new();
        let dimension = host.level.level().dimension();
        host.join(1, 1);
        host.join(2, 2);
        let a = host.player(1).unwrap();
        let b = host.player(2).unwrap();
        let command = api::CommandInvocation::new(
            vec!["lootr".into(), "notices".into()],
            vec![api::CommandArgument::new(
                "enabled".into(),
                api::CommandArgumentValue::Boolean(false),
            )],
            dimension,
            [0.0, 64.0, 0.0],
        );
        let lootr = Lootr::default();
        let run = |host: &mut FakeHost, source: api::CommandSource| {
            assert!(matches!(
                lootr.run_mod_command(
                    host,
                    &mut api::RunModCommandEvent {
                        source: &source,
                        command: &command,
                        cancelled: false,
                    }
                ),
                Flow::Cancel
            ));
        };
        run(
            &mut host,
            api::CommandSource::Console {
                permission: api::PermissionLevel::Owners,
            },
        );
        assert_eq!(timer_feedback::preference(&mut host, a, None), Ok(true));
        assert_eq!(timer_feedback::preference(&mut host, b, None), Ok(true));
        run(
            &mut host,
            api::CommandSource::Player {
                player: b,
                permission: api::PermissionLevel::All,
            },
        );
        assert_eq!(timer_feedback::preference(&mut host, b, None), Ok(false));
        assert!(host.messages.broadcast_lines().is_empty());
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
                ("opener-history", vec![pos.clone()]),
                ("opener-history", vec![pos.clone(), after.clone()]),
                ("reset-uuid", vec![pos.clone(), uuid.clone()]),
                ("reset-player", vec![pos.clone(), target.clone()]),
                ("reset-all", vec![pos.clone()]),
                ("prepare", vec![pos.clone()]),
                ("inspect-area", vec![from.clone(), to.clone()]),
                ("prepare-area", vec![from.clone(), to.clone()]),
                (
                    "preview-reset-area",
                    vec![from.clone(), to.clone(), uuid.clone()],
                ),
                (
                    "reset-area-uuid",
                    vec![from.clone(), to.clone(), uuid.clone()],
                ),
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
    fn reset_plan_refuses_bad_cells_and_excess_matching_targets() {
        let area = InspectArea::new([32, 64, 0], [0, 64, 0]).unwrap();
        let ordered = reset_plan(&area, |pos| Ok((pos[0] % 16 == 0).then_some(pos))).unwrap();
        assert_eq!(ordered, [[0, 64, 0], [16, 64, 0], [32, 64, 0]]);
        assert_eq!(
            reset_plan(&area, |pos| Ok(Some(pos))),
            Err(ResetPlanError::TooMany)
        );
        assert_eq!(
            reset_plan(&area, |pos| if pos[0] == 17 {
                Err(())
            } else {
                Ok(Some(pos))
            }),
            Err(ResetPlanError::Unreadable([17, 64, 0])),
        );
    }

    #[test]
    fn bulk_reset_refuses_the_entire_batch_if_one_selected_claim_is_malformed() {
        let host = FakeHost::new();
        let area = InspectArea::new([0, 64, 0], [1, 64, 0]).unwrap();
        let owner = 11_u128;
        let unaffected = 22_u128;
        let key = |uuid| format!("lootr_player_{uuid:032x}");
        for (slot, stack) in [
            ("27", api::Compound::new()),
            (
                "0",
                api::Compound::from([("id".into(), Tag::String("minecraft:diamond".into()))]),
            ),
        ] {
            let containers = [
                api::Compound::from([(
                    key(owner).as_str().into(),
                    Tag::Compound(api::Compound::new()),
                )]),
                api::Compound::from([
                    (
                        key(owner).as_str().into(),
                        Tag::Compound(api::Compound::from([(slot.into(), Tag::Compound(stack))])),
                    ),
                    (
                        key(unaffected).as_str().into(),
                        Tag::Compound(api::Compound::new()),
                    ),
                ]),
            ];
            let read = |uuid, pos: [i32; 3]| {
                storage::resettable_claim(&host, &containers[pos[0] as usize], uuid)
                    .map(|matches| matches.then_some(pos))
            };
            assert_eq!(
                reset_plan(&area, |pos| read(owner, pos)),
                Err(ResetPlanError::Unreadable([1, 64, 0]))
            );
            assert!(storage::has_inventory(&containers[0], owner));
            assert!(storage::has_inventory(&containers[1], owner));
            assert_eq!(
                reset_plan(&area, |pos| read(unaffected, pos)),
                Ok(vec![[1, 64, 0]])
            );
        }
    }

    #[test]
    fn bulk_reset_preserves_an_entire_plan_if_a_later_claim_cannot_decode() {
        let mut host = FakeHost::new();
        let emerald = api::Identifier::parse("minecraft:emerald").unwrap();
        host.registries.resolve_items([emerald]).unwrap();
        let owner = 17_u128;
        let unaffected = 18_u128;
        let ordinary = 19_u128;
        let key = |uuid| format!("lootr_player_{uuid:032x}");
        let area = InspectArea::new([0, 64, 0], [2, 64, 0]).unwrap();
        let stack = |id| {
            api::Compound::from([
                ("id".into(), Tag::String(id)),
                ("count".into(), Tag::Int(1)),
            ])
        };
        let claims = |stack| Tag::compound([("0", Tag::Compound(stack))]);
        let registered = stack("minecraft:emerald".into());
        let first = api::Compound::from([(
            key(owner).as_str().into(),
            Tag::Compound(api::Compound::new()),
        )]);
        let mut bad_patch = registered.clone();
        bad_patch.insert(
            "components".into(),
            Tag::compound([("minecraft:damage", Tag::Int(-1))]),
        );
        for unreadable in [stack("fixture:private_item_sentinel".into()), bad_patch] {
            let mut saved = [
                first.clone(),
                api::Compound::from([
                    (key(owner).as_str().into(), claims(unreadable)),
                    (key(unaffected).as_str().into(), claims(registered.clone())),
                ]),
                api::Compound::from([(
                    "Items".into(),
                    Tag::List(vec![Tag::Compound(registered.clone())]),
                )]),
            ];
            let before = saved.clone();
            let plan = |rows: &[api::Compound; 3], uuid| {
                reset_plan(&area, |pos| {
                    storage::resettable_claim(&host, &rows[pos[0] as usize], uuid)
                        .map(|has| has.then_some(pos))
                })
            };
            assert!(storage::validate_inventory_layout(&saved[1], owner).is_ok());
            assert!(storage::inspect_inventory(&host, &saved[1], owner).is_err());
            assert_eq!(
                plan(&saved, owner),
                Err(ResetPlanError::Unreadable([1, 64, 0]))
            );
            assert_eq!(plan(&saved, unaffected), Ok(vec![[1, 64, 0]]));
            assert_eq!(plan(&saved, ordinary), Ok(vec![]));
            assert_eq!(saved, before);
            saved[1].insert(key(owner).as_str().into(), claims(registered.clone()));
            assert_eq!(plan(&saved, owner), Ok(vec![[0, 64, 0], [1, 64, 0]]));
        }
    }

    #[test]
    fn bulk_reset_refuses_a_later_owner_alias_without_changing_the_plan_for_other_owners() {
        let host = FakeHost::new();
        let area = InspectArea::new([0, 64, 0], [1, 64, 0]).unwrap();
        let first = [0, 64, 0];
        let second = [1, 64, 0];
        let owner = 0xabcd_u128;
        let other = 0xabce_u128;
        let canonical = format!("lootr_player_{owner:032x}");
        let other_key = format!("lootr_player_{other:032x}");
        let alias = format!("lootr_player_{owner:032X}");
        let spent = Tag::Compound(api::Compound::new());
        let mut containers = [
            api::Compound::from([(canonical.as_str().into(), spent.clone())]),
            api::Compound::from([
                (alias.as_str().into(), spent.clone()),
                (other_key.as_str().into(), spent.clone()),
            ]),
        ];
        let plan = |containers: &[api::Compound; 2], uuid| {
            reset_plan(&area, |pos| {
                storage::resettable_claim(&host, &containers[pos[0] as usize], uuid)
                    .map(|matches| matches.then_some(pos))
            })
        };
        // Alias-only used to be skipped, allowing a partial owner reset.
        assert_eq!(
            plan(&containers, owner),
            Err(ResetPlanError::Unreadable(second))
        );
        // A canonical entry beside the alias must not make the holder safe.
        containers[1].insert(canonical.as_str().into(), spent.clone());
        assert_eq!(
            plan(&containers, owner),
            Err(ResetPlanError::Unreadable(second))
        );
        assert_eq!(plan(&containers, other), Ok(vec![second]));
        assert_eq!(containers[0].get(&canonical.as_str().into()), Some(&spent));
        assert_eq!(containers[1].remove(&alias.as_str().into()), Some(spent));
        assert_eq!(plan(&containers, owner), Ok(vec![first, second]));
    }

    #[test]
    fn opener_listing_keeps_the_existing_claim_command_and_pages_history_separately() {
        let host = FakeHost::new();
        let mut data = api::Compound::new();
        for owner in (1..=9).rev() {
            assert!(storage::prepare_open_history(&mut data, owner, true));
        }
        assert!(storage::prepare_open_history(&mut data, 10, false));
        storage::set_inventory(&host, &mut data, 11, &[]).unwrap();
        let saved = data.clone();
        let pos = [3, 64, -2];
        let location = "minecraft:overworld 3 64 -2";
        assert_eq!(
            opener_listing(&data, location, pos, None, false),
            [
                format!("Lootr {location}: 1 saved claims, 1 shown."),
                format!("Claim owner UUID: {:032x}", 11),
            ]
        );
        let history = opener_listing(&data, location, pos, None, true);
        assert_eq!(
            history[0],
            format!("Lootr {location}: 9 recorded openers, 8 shown.")
        );
        assert_eq!(history[1], format!("Recorded opener UUID: {:032x}", 1));
        assert_eq!(
            history.last().unwrap(),
            &format!("Next page: /lootr opener-history 3 64 -2 {:032x}", 8)
        );
        assert_eq!(
            opener_listing(&data, location, pos, Some(8), true),
            [
                format!("Lootr {location}: 9 recorded openers, 1 shown."),
                format!("Recorded opener UUID: {:032x}", 9),
            ]
        );
        assert_eq!(data, saved);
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
        // A non-inventory record is not an absent or usable claim.
        data.insert(
            "lootr_player_00000000000000000000000000000002".into(),
            Tag::Int(7),
        );
        let before = data.clone();

        assert_eq!(
            claim_status(&host, &data, 1),
            "That UUID has a saved Lootr claim."
        );
        assert_eq!(
            claim_status(&host, &data, 2),
            "That UUID has saved Lootr data, but its claim record is not an inventory."
        );
        assert_eq!(
            claim_status(&host, &data, 3),
            "That UUID does not have a saved Lootr claim."
        );
        assert_eq!(data, before);
    }

    #[test]
    fn claim_inspection_redacts_distinct_saved_data_failures_and_does_not_touch_other_owners() {
        let mut host = FakeHost::new();
        let emerald = api::Identifier::parse("minecraft:emerald").unwrap();
        host.registries.resolve_items([emerald.clone()]).unwrap();
        let key = |owner: u128| format!("lootr_player_{owner:032x}");
        let payload = |slot: &str, stack: Tag| Tag::compound([(slot, stack)]);
        let stack =
            |item: &str| Tag::compound([("id", Tag::String(item.into())), ("count", Tag::Int(1))]);
        let mut data = api::Compound::new();
        let valid = stack("minecraft:emerald");
        data.insert(key(2).as_str().into(), payload("0", valid.clone()));
        storage::set_inventory(&host, &mut data, 3, &[]).unwrap();
        let controls = [
            (
                payload("27", valid.clone()),
                "That UUID has a saved Lootr claim with an unsupported slot layout.",
            ),
            (
                payload(
                    "0",
                    Tag::compound([("id", Tag::String("minecraft:emerald".into()))]),
                ),
                "That UUID has a saved Lootr claim with an unsupported stack record.",
            ),
            (
                payload("0", stack("fixture:private_item_sentinel")),
                "That UUID has a saved Lootr claim that needs an item missing from this registry.",
            ),
            (
                payload(
                    "0",
                    Tag::compound([
                        ("id", Tag::String("minecraft:emerald".into())),
                        ("count", Tag::Int(1)),
                        (
                            "components",
                            Tag::compound([("minecraft:damage", Tag::Int(-1))]),
                        ),
                    ]),
                ),
                "That UUID has a saved Lootr claim the pinned item decoder cannot read.",
            ),
        ];
        let original = data.clone();
        for (claim, expected) in controls {
            data.insert(key(1).as_str().into(), claim);
            let before = data.clone();
            assert_eq!(claim_status(&host, &data, 1), expected);
            assert!(storage::read_inventory(&host, &data, 1).is_err());
            for other in [2, 3] {
                assert_eq!(
                    claim_status(&host, &data, other),
                    "That UUID has a saved Lootr claim."
                );
                assert!(storage::read_inventory(&host, &data, other).is_ok());
            }
            assert_eq!(data, before);
        }
        data.remove(&key(1).as_str().into());
        assert_eq!(data, original);

        let alias = "lootr_player_0000000000000000000000000000000A";
        data.insert(alias.into(), payload("0", valid.clone()));
        let expected = "That UUID has saved Lootr data with an ambiguous owner key.";
        assert_eq!(claim_status(&host, &data, 10), expected);
        data.insert(key(10).as_str().into(), payload("0", valid));
        let before = data.clone();
        assert_eq!(claim_status(&host, &data, 10), expected);
        assert_eq!(data, before);
        assert!(!expected.contains(alias));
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

        let Tag::String(mut malformed_title) = Tag::String("".into()) else {
            unreachable!();
        };
        malformed_title.0.push(0xd800);
        for (key, value) in [
            (
                "Items",
                Tag::List(vec![Tag::Compound(api::Compound::new())]),
            ),
            ("Items", Tag::Int(0)),
            ("lock", Tag::Compound(api::Compound::new())),
            ("Lock", Tag::String("key".into())),
            (
                "CustomName",
                Tag::Compound(api::Compound::from([
                    ("text".into(), Tag::String("Do not flatten".into())),
                    ("color".into(), Tag::String("gold".into())),
                ])),
            ),
            ("CustomName", Tag::String(malformed_title)),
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
            assert!(!portable_conversion_data(&changed), "{key}");
        }
        data.insert("CustomName".into(), Tag::String("Keep this — Δ".into()));
        let before = data.clone();
        assert_eq!(validate_prepare_data(&data, dimension, &stock), Ok(()));
        assert_eq!(data, before);
        data.remove(&"LootTable".into());
        assert!(validate_prepare_data(&data, dimension, &stock).is_err());
    }

    #[test]
    fn automatic_conversion_does_not_flatten_a_structured_vanilla_title() {
        let mut data = api::Compound::from([(
            "LootTable".into(),
            Tag::String("minecraft:chests/simple_dungeon".into()),
        )]);
        assert!(portable_conversion_data(&data));
        data.insert(
            "CustomName".into(),
            Tag::Compound(api::Compound::from([
                ("text".into(), Tag::String("Styled".into())),
                ("color".into(), Tag::String("aqua".into())),
            ])),
        );
        assert!(!portable_conversion_data(&data));
        data.insert("CustomName".into(), Tag::String("Plain".into()));
        assert!(portable_conversion_data(&data));
        assert_eq!(
            validate_prepare_data(&data, "minecraft:overworld", &Settings::default()),
            Ok(())
        );
        let Tag::String(mut invalid) = Tag::String("Control ".into()) else {
            unreachable!()
        };
        invalid.0.push(0xd800);
        data.insert("CustomName".into(), Tag::String(invalid));
        assert!(!portable_conversion_data(&data));
        assert!(validate_prepare_data(&data, "minecraft:overworld", &Settings::default()).is_err());
        data.insert("CustomName".into(), Tag::String("Control 🧭".into()));
        assert!(portable_conversion_data(&data));
        assert_eq!(
            validate_prepare_data(&data, "minecraft:overworld", &Settings::default()),
            Ok(())
        );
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
            storage::remove_inventory(&mut data, id),
            storage::ResetClaim::Removed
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
    fn retired_snapshot_does_not_close_a_reopened_view_or_the_other_owner() {
        let mut host = FakeHost::new();
        let chest = container(&mut host, POS);
        let lootr = Lootr::default();
        open_session(&lootr, 1, 3, chest);
        open_session(&lootr, 2, 3, chest);
        let original = lootr.menus.lock().unwrap()[&1];

        open_session(&lootr, 1, 4, chest);
        assert_eq!(
            remove_matching_session(&lootr.menus, 1, |current| *current == original),
            None
        );
        assert_eq!(
            opener_count(&lootr.menus, chest.level.dimension_id(), POS),
            2
        );
        let replacement = lootr.menus.lock().unwrap()[&1];
        assert_eq!(
            remove_matching_session(&lootr.menus, 1, |current| *current == replacement),
            Some((chest, None))
        );
        assert_eq!(
            opener_count(&lootr.menus, chest.level.dimension_id(), POS),
            1
        );
        assert_eq!(
            remove_session(&lootr.menus, 2, Some(3)),
            Some((chest, Some(Edge::LastViewer)))
        );
    }

    #[test]
    fn a_new_block_target_supersedes_only_that_players_deferred_open() {
        let mut host = FakeHost::new();
        let mut nether = FakeHost::new();
        nether.level = FakeLevel::new("minecraft:the_nether");
        let chest = container(&mut host, POS);
        let nether_chest = container(&mut nether, POS);
        let lootr = Lootr::default();
        lootr
            .pending
            .lock()
            .unwrap()
            .extend([(1, (chest, 42)), (2, (chest, 43))]);

        // Retrying the same target leaves its original deadline unchanged.
        lootr.supersede_pending_open(1, chest.level, POS);
        assert_eq!(lootr.pending.lock().unwrap().get(&1), Some(&(chest, 42)));

        // A different block does not need to belong to Lootr. A second
        // player at the same target keeps their own queued interaction.
        lootr.supersede_pending_open(1, chest.level, [11, 64, -2]);
        assert_eq!(
            *lootr.pending.lock().unwrap(),
            HashMap::from([(2, (chest, 43))])
        );

        // Equal coordinates in a different dimension are not the same target.
        lootr.supersede_pending_open(2, nether_chest.level, POS);
        assert!(lootr.pending.lock().unwrap().is_empty());
    }

    #[test]
    fn only_a_successfully_opened_menu_supersedes_that_players_deferred_open() {
        let mut host = FakeHost::new();
        let chest = container(&mut host, POS);
        let lootr = Lootr::default();
        let both = HashMap::from([(1, (chest, 42)), (2, (chest, 43))]);
        *lootr.pending.lock().unwrap() = both.clone();

        // The earlier provider check is not an open, even if another hook
        // has yet to cancel it or the host later fails construction.
        for cancelled in [true, false] {
            let mut attempt = api::ContainerOpenedEvent {
                player: 1,
                name: "CartViewer",
                kind: "minecraft:generic_9x3",
                pos: None,
                cancelled,
            };
            assert!(matches!(
                lootr.container_opened(&mut host, &mut attempt),
                Flow::Continue
            ));
            assert_eq!(attempt.cancelled, cancelled);
            assert_eq!(*lootr.pending.lock().unwrap(), both);
        }

        // Neither a vehicle nor a menu opened by another mod needs a block
        // position. Their committed open must not cancel the other player.
        for menu in ["minecraft:generic_9x3", "lootr_qa:custom_menu"] {
            *lootr.pending.lock().unwrap() = both.clone();
            lootr.player_container_open(
                &mut host,
                &mut api::PlayerContainerOpenEvent {
                    player: 1,
                    name: "NewViewer",
                    dimension: chest.level.dimension_id(),
                    menu,
                    pos: None,
                },
            );
            assert_eq!(
                *lootr.pending.lock().unwrap(),
                HashMap::from([(2, (chest, 43))])
            );
        }
    }

    #[test]
    fn a_committed_menu_during_one_open_can_retire_another_due_open() {
        let mut host = FakeHost::new();
        let chest = container(&mut host, POS);
        let lootr = Lootr::default();
        for replace in [false, true] {
            *lootr.pending.lock().unwrap() = HashMap::from([(1, (chest, 42)), (2, (chest, 42))]);
            let mut opened = Vec::new();
            lootr.open_due(chest.level, 42, |uuid, _| {
                opened.push(uuid);
                if opened.len() != 1 {
                    return;
                }
                let other = if uuid == 1 { 2 } else { 1 };
                lootr.player_container_open(
                    &mut host,
                    &mut api::PlayerContainerOpenEvent {
                        player: other,
                        name: "OtherViewer",
                        dimension: chest.level.dimension_id(),
                        menu: "minecraft:generic_9x1",
                        pos: None,
                    },
                );
                if replace {
                    lootr.pending.lock().unwrap().insert(other, (chest, 44));
                }
            });
            assert_eq!(opened.len(), 1, "the older open replaced a newer menu");
            let other = if opened[0] == 1 { 2 } else { 1 };
            lootr.open_due(chest.level, 43, |_, _| panic!("opened before its deadline"));
            let mut later = Vec::new();
            lootr.open_due(chest.level, 44, |uuid, _| later.push(uuid));
            assert_eq!(later, if replace { vec![other] } else { vec![] });
        }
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

        struct MenuHost {
            trap: Container,
            adjacent: Container,
            windows: HashMap<u128, i32>,
            closed: Vec<u128>,
        }
        impl MenuHost {
            fn player_ref(&self, uuid: u128) -> PlayerRef {
                api::__private::game::player_ref(
                    api::EntityRef::new(self.trap.level.epoch(), uuid as u32),
                    uuid,
                )
            }
        }
        impl api::Host for MenuHost {
            fn backend(&self) -> Option<api::BackendRef<'_>> {
                Some(api::__private::game::BackendRefOf::of(self))
            }
        }
        api::impl_host_areas!(MenuHost, except(block_entities, players));
        impl api::prelude::BlockEntitiesHost for MenuHost {
            fn block_entity(&self, level: LevelRef, pos: [i32; 3]) -> Option<BlockEntityRef> {
                [self.trap, self.adjacent]
                    .into_iter()
                    .find(|holder| holder.level == level && holder.pos == pos)
                    .map(|holder| holder.entity)
            }
        }
        impl api::Backend for MenuHost {}
        api::impl_backend_areas!(MenuHost, except(entities, levels, players));
        impl api::prelude::EntitiesBackend for MenuHost {
            fn entity_position(&self, _: api::EntityRef) -> Option<[f64; 3]> {
                Some(center(self.trap.pos))
            }
        }
        impl api::prelude::LevelsBackend for MenuHost {
            fn level_block(&self, _: LevelRef, _: [i32; 3]) -> Option<api::BlockKey> {
                None
            }
            fn level_game_time(&self, _: LevelRef) -> Option<i64> {
                None
            }
        }
        impl api::prelude::PlayersHost for MenuHost {
            fn player(&self, uuid: u128) -> Option<PlayerRef> {
                self.windows
                    .contains_key(&uuid)
                    .then(|| self.player_ref(uuid))
            }
        }
        impl api::prelude::PlayersBackend for MenuHost {
            fn player_level(&self, _: PlayerRef) -> Option<LevelRef> {
                Some(self.trap.level)
            }
            fn player_is_spectator(&self, _: PlayerRef) -> Option<bool> {
                Some(false)
            }
        }
        impl api::prelude::PlayersClientBackend for MenuHost {}
        impl api::ServerHost for MenuHost {}
        impl api::prelude::MenusServerHost for MenuHost {
            fn menu(&self, player: u128, window: i32) -> Option<api::MenuRef> {
                (self.windows.get(&player) == Some(&window))
                    .then(|| api::__private::game::menu_ref(self.player_ref(player), window, 1))
            }
            fn close_menu(&mut self, player: u128) {
                self.closed.push(player);
                self.windows.remove(&player);
            }
        }
        api::impl_server_host_areas!(MenuHost, except(menus));

        // The old handles still resolve in this model. The committed state
        // change, not an assumed generation change, must invalidate them.
        // Player 2 already has a newer menu which must not be closed.
        // A deferred click for player 1 survives closing their old menu.
        lootr.pending.lock().unwrap().insert(1, (trap, 50));
        let mut menus = MenuHost {
            trap,
            adjacent: neighbor,
            windows: HashMap::from([(1, 3), (2, 9), (3, 3), (4, 3), (5, 4), (6, 8)]),
            closed: Vec::new(),
        };
        open_session(&lootr, 6, 8, trap);
        let mut sessions = lootr.menus.lock().unwrap();
        sessions.get_mut(&6).unwrap().redstone_live = false;
        drop(sessions);
        lootr.menu_clicked(
            &mut menus,
            &mut MenuClickedEvent {
                uuid: 6,
                window: 8,
                slot: 0,
                button: 0,
                mode: 0,
            },
        );
        assert_eq!(
            menus.closed,
            [6],
            "a stale click is refused before storage is read"
        );
        lootr.level_tick_post(
            HostSide::Server(&mut menus),
            &mut api::LevelTickPostEvent { level: trap.level },
        );
        menus.closed.sort_unstable();
        assert_eq!(menus.closed, [1, 6]);
        assert_eq!(menus.windows.get(&2), Some(&9));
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
        assert_eq!(menus.closed, [1, 6], "each stale menu closes only once");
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
