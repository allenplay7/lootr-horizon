#![forbid(unsafe_code)]

use mod_api as api;
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering::Relaxed},
};

const TARGET_TAG: &str = "lootr_vehicle_probe";
const OVERWORLD: &str = "minecraft:overworld";
const FILL_TABLE: &str = "lootr_qa:chests/sample";
const FILL_MARKER: [i32; 3] = [0, 100, 0];
const RECEIPTS: &str = "lootr-vehicle-fill-receipts";
const MAX_RECEIPTS: usize = 16;
const BOAT_WOODS: &[&str] = &[
    "acacia", "birch", "cherry", "dark_oak", "jungle", "mangrove", "oak", "pale_oak", "spruce",
];

fn target_kind(kind: &str) -> bool {
    match kind.strip_prefix("minecraft:") {
        Some("chest_minecart" | "hopper_minecart" | "bamboo_chest_raft") => true,
        Some(path) => path
            .strip_suffix("_chest_boat")
            .is_some_and(|wood| BOAT_WOODS.contains(&wood)),
        None => false,
    }
}

fn encode(clicks: &i32) -> Result<api::Compound, api::AttachmentError> {
    if *clicks <= 0 {
        return Err(api::AttachmentError::Encode);
    }
    Ok([("clicks".into(), api::Tag::Int(*clicks))].into())
}

fn decode(nbt: &api::Compound) -> Result<i32, api::AttachmentError> {
    match (nbt.len(), nbt.get(&"clicks".into())) {
        (1, Some(api::Tag::Int(clicks))) if *clicks > 0 => Ok(*clicks),
        _ => Err(api::AttachmentError::Decode),
    }
}

static CLICKS: api::AttachmentType<i32> = api::AttachmentType {
    namespace: "lootr_vehicle_probe",
    name: "clicks",
    default: || 0,
    codec: Some(api::AttachmentCodec { encode, decode }),
    copy_on_death: false,
    sync: false,
};

fn increment(
    store: &mut dyn api::AttachmentStore,
    holder: api::Holder,
) -> Result<(i32, i32), api::AttachmentError> {
    let old = CLICKS.get_existing(store, holder)?.unwrap_or(0);
    let new = old.checked_add(1).ok_or(api::AttachmentError::Encode)?;
    CLICKS.set(store, holder, new)?;
    Ok((old, new))
}

fn eligible(enabled: bool, hand: api::Hand, kind: &str) -> bool {
    enabled && hand == api::Hand::Main && target_kind(kind)
}

fn fill_site(
    dimension: &str,
    table: &str,
    entity: Option<u32>,
    origin: [f64; 3],
) -> Option<&'static str> {
    if dimension != OVERWORLD
        || table != FILL_TABLE
        || entity.is_none()
        || !(0.0..8.0).contains(&origin[2])
    {
        return None;
    }
    match origin[0] {
        x if (2.0..4.0).contains(&x) && (99.0..102.0).contains(&origin[1]) => Some("tick"),
        x if (5.0..7.0).contains(&x) && origin[1] < -128.0 => Some("void"),
        x if (8.0..10.0).contains(&x) && (99.0..102.0).contains(&origin[1]) => Some("access"),
        _ => None,
    }
}

#[derive(Default)]
struct VehicleProbe {
    observe_fills: AtomicBool,
    fills: Mutex<Vec<String>>,
}

#[api::horizon_mod]
impl api::Hooks for VehicleProbe {
    fn chunk_load(&self, host: &mut dyn api::ServerHost, event: &mut api::ChunkLoadEvent<'_>) {
        if event.dimension == OVERWORLD && event.chunk == [0, 0] && host.game_tests_enabled() {
            self.observe_fills.store(true, Relaxed);
        }
    }

    fn server_stopped(&self, _: &mut dyn api::ServerHost, _: &mut api::ServerStoppedEvent) {
        self.observe_fills.store(false, Relaxed);
        self.fills.lock().unwrap().clear();
    }

    fn register_commands(
        &self,
        _: &mut dyn api::ServerHost,
        event: &mut api::RegisterCommandsEvent<'_>,
    ) {
        event.commands.push(api::Command::op(RECEIPTS, 2));
    }

    fn run_mod_command(
        &self,
        host: &mut dyn api::ServerHost,
        event: &mut api::RunModCommandEvent<'_>,
    ) -> api::Flow {
        if event.command.literals != [RECEIPTS] {
            return api::Flow::Continue;
        }
        if event.source.permission().level() < 2
            || !host.game_tests_enabled()
            || host
                .level(OVERWORLD)
                .and_then(|level| level.block(host, FILL_MARKER))
                .is_none_or(|block| block.id(host).as_str() != "minecraft:lime_wool")
        {
            let _ = host.commands().feedback(api::Text::literal(
                "Lootr vehicle fill fixture is unavailable.",
            ));
            return api::Flow::Cancel;
        }
        let fills = self.fills.lock().unwrap().clone();
        let _ = host.commands().feedback(api::Text::literal(format!(
            "Lootr vehicle fills armed={} count={}",
            self.observe_fills.load(Relaxed),
            fills.len()
        )));
        for fill in fills {
            let _ = host.commands().feedback(api::Text::literal(fill));
        }
        api::Flow::Cancel
    }

    fn container_loot_filled(
        &self,
        level: &dyn api::LevelHost,
        event: &mut api::ContainerLootFilledEvent<'_>,
    ) {
        let context = &event.context;
        let Some(site) = fill_site(
            context.dimension,
            context.table,
            context.entity,
            context.origin,
        ) else {
            return;
        };
        if !self.observe_fills.load(Relaxed)
            || context.block.is_some()
            || level
                .block_state(FILL_MARKER)
                .and_then(|state| level.state_block(state))
                != Some("minecraft:lime_wool")
        {
            return;
        }
        let count = match event.drops.as_slice() {
            [one] => one.count(),
            _ => 0,
        };
        // Guest stdio can be suppressed. Keep a bounded process-local witness
        // for the operator command, with no IDs and no persisted state.
        let mut fills = self.fills.lock().unwrap();
        if fills.len() < MAX_RECEIPTS {
            fills.push(format!(
                "Lootr vehicle fill site={site} opener={} single_count={count}",
                context.opener.is_some()
            ));
        }
        // Keep the host's list exactly as rolled. No item or identity is logged.
    }

    fn entity_interact(
        &self,
        side: api::HostSide<'_>,
        event: &mut api::EntityInteractEvent<'_>,
    ) -> Option<api::InteractionResult> {
        let api::HostSide::Server(host) = side else {
            return None;
        };
        if !eligible(host.game_tests_enabled(), event.hand, event.kind) {
            return None;
        }
        let entity = host.entity(u32::try_from(event.entity).ok()?)?;
        if !entity.tags(host)?.iter().any(|tag| tag == TARGET_TAG) {
            return None;
        }
        let Some(actor) = host.players().acting_player() else {
            eprintln!("Lootr vehicle probe: tagged vehicle interaction had no acting player");
            return None;
        };
        let outcome = increment(host.attachments(), api::Holder::Entity(entity.id()));
        let message = match outcome {
            Ok((old, new)) => format!("Vehicle probe {}: {old} -> {new}", event.kind),
            Err(_) => format!(
                "Vehicle probe {}: failed to store fixture marker",
                event.kind
            ),
        };
        let _ = actor.tell(host, api::Text::literal(message));
        // The observer never claims a click or changes any vanilla inventory.
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_observer_accepts_only_the_three_reserved_vehicle_sites() {
        for (pos, site) in [
            ([2.5, 100.0, 2.0], "tick"),
            ([5.5, -129.0, 2.0], "void"),
            ([8.5, 100.0, 2.0], "access"),
        ] {
            assert_eq!(fill_site(OVERWORLD, FILL_TABLE, Some(1), pos), Some(site));
            assert_eq!(fill_site(OVERWORLD, FILL_TABLE, None, pos), None);
            assert_eq!(
                fill_site("minecraft:the_nether", FILL_TABLE, Some(1), pos),
                None
            );
            assert_eq!(
                fill_site(OVERWORLD, "minecraft:chests/simple_dungeon", Some(1), pos),
                None
            );
        }
        for pos in [
            [2.5, 98.0, 2.0],
            [5.5, -128.0, 2.0],
            [8.5, 100.0, 8.0],
            [f64::NAN, 100.0, 2.0],
        ] {
            assert_eq!(fill_site(OVERWORLD, FILL_TABLE, Some(1), pos), None);
        }
    }

    #[test]
    fn marker_codec_is_strict_and_round_trips() {
        for value in [1, 42, i32::MAX] {
            assert_eq!(decode(&encode(&value).unwrap()), Ok(value));
        }
        for value in [0, -1, i32::MIN] {
            assert!(encode(&value).is_err());
            let bad = [("clicks".into(), api::Tag::Int(value))].into();
            assert!(decode(&bad).is_err());
        }
        assert!(decode(&api::Compound::new()).is_err());
        let wrong_type = [("clicks".into(), api::Tag::Long(1))].into();
        assert!(decode(&wrong_type).is_err());
        let mut surplus = encode(&1).unwrap();
        surplus.insert("other".into(), api::Tag::Int(1));
        assert!(decode(&surplus).is_err());
    }

    #[test]
    fn fixture_counts_one_click_without_replacing_an_exhausted_value() {
        let mut store = api::Attachments::default();
        let holder = api::Holder::Entity(17);
        assert_eq!(increment(&mut store, holder), Ok((0, 1)));
        assert_eq!(increment(&mut store, holder), Ok((1, 2)));
        CLICKS.set(&mut store, holder, i32::MAX).unwrap();
        assert_eq!(
            increment(&mut store, holder),
            Err(api::AttachmentError::Encode)
        );
        assert_eq!(CLICKS.get_existing(&mut store, holder), Ok(Some(i32::MAX)));
    }

    #[test]
    fn vehicle_markers_do_not_share_a_counter() {
        // A detached SDK Attachments map is one holder's data. The live host
        // resolves the holder before accessing its map, so mirror that boundary.
        #[derive(Default)]
        struct FixtureHost([api::Attachments; 3]);
        impl api::AttachmentHost for FixtureHost {
            fn attachments(
                &mut self,
                holder: api::Holder,
                _: api::AttachmentAccess,
            ) -> Result<&mut api::Attachments, api::AttachmentError> {
                match holder {
                    api::Holder::Entity(id @ 17..=19) => Ok(&mut self.0[(id - 17) as usize]),
                    _ => Err(api::AttachmentError::MissingHolder),
                }
            }
        }

        let mut store = FixtureHost::default();
        let cart = api::Holder::Entity(17);
        let boat = api::Holder::Entity(18);
        let untouched = api::Holder::Entity(19);

        assert_eq!(increment(&mut store, cart), Ok((0, 1)));
        assert_eq!(increment(&mut store, boat), Ok((0, 1)));
        assert_eq!(increment(&mut store, cart), Ok((1, 2)));
        let mut reloaded = FixtureHost(store.0.map(|map| api::Attachments::from_nbt(map.to_nbt())));
        assert_eq!(CLICKS.get_existing(&mut reloaded, boat), Ok(Some(1)));
        assert_eq!(CLICKS.get_existing(&mut reloaded, untouched), Ok(None));
        assert_eq!(increment(&mut reloaded, cart), Ok((2, 3)));
    }

    #[test]
    fn only_server_game_test_main_hand_vehicle_routes_are_eligible() {
        for kind in [
            "minecraft:chest_minecart",
            "minecraft:hopper_minecart",
            "minecraft:oak_chest_boat",
            "minecraft:bamboo_chest_raft",
        ] {
            assert!(eligible(true, api::Hand::Main, kind));
            assert!(!eligible(false, api::Hand::Main, kind));
            assert!(!eligible(true, api::Hand::Off, kind));
        }
        for kind in [
            "minecraft:minecart",
            "minecraft:oak_boat",
            "minecraft:command_block_minecart",
            "other:oak_chest_boat",
            "minecraft:fake_chest_boat",
        ] {
            assert!(!eligible(true, api::Hand::Main, kind));
        }
    }
}
