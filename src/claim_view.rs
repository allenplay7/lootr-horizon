//! Operator snapshots are never registered as playable claim menus.
use crate::{Container, api, lifecycle, storage};
use api::{Compound, ItemStack, LevelRef, MenuReplace, PlayerRef, ServerHost, Text};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

// Each view rechecks one saved record on the authoritative level tick.
const MAX_VIEWS: usize = 8;

struct View {
    window: i32,
    container: Container,
    owner: u128,
    generation: i64,
    record: Compound,
    slots: Vec<Option<ItemStack>>,
}

#[derive(Default)]
pub(super) struct Views(Mutex<HashMap<u128, Arc<View>>>);

fn record_matches(data: &Compound, owner: u128, generation: i64, record: &Compound) -> bool {
    lifecycle::read_generation(data) == Ok(generation)
        && storage::claim_record(data, owner) == Ok(Some(record))
}

fn allowed(player: PlayerRef, host: &dyn ServerHost) -> bool {
    player
        .permission_level(host)
        .is_some_and(|level| level >= 2)
}

impl View {
    fn current(&self, host: &dyn ServerHost, viewer: u128, enabled: bool) -> bool {
        enabled
            && host.player(viewer).is_some_and(|player| {
                allowed(player, host) && self.container.still_reachable(host, player)
            })
            && self.container.entity.data(host).is_some_and(|data| {
                record_matches(&data, self.owner, self.generation, &self.record)
            })
    }
}

impl Views {
    pub(super) fn open(
        &self,
        host: &mut dyn ServerHost,
        viewer: PlayerRef,
        container: Container,
        owner: u128,
        data: &Compound,
    ) -> Result<(), &'static str> {
        if !allowed(viewer, host) || !container.still_reachable(host, viewer) {
            return Err("Approach the converted Lootr container as an operator to view its claim.");
        }
        let generation = lifecycle::read_generation(data)
            .map_err(|_| "The saved Lootr generation is unreadable.")?;
        let record = storage::claim_record(data, owner)
            .map_err(|_| "The saved Lootr claim is ambiguous or unreadable.")?
            .ok_or("That UUID does not have a saved Lootr claim.")?;
        let slots = storage::decode(host, record)
            .map_err(|_| "The saved Lootr claim is ambiguous or unreadable.")?;
        let uuid = viewer.uuid();
        {
            let views = self.0.lock().unwrap();
            if views.len() >= MAX_VIEWS && !views.contains_key(&uuid) {
                return Err("Too many active Lootr claim views.");
            }
        }
        // The host validates every stack before it sends the unbacked window.
        let window = host
            .open_menu(
                uuid,
                3,
                Text::literal("Lootr Claim (Read Only)"),
                slots.clone(),
                MenuReplace::CloseFirst,
            )
            .map_err(|_| "Horizon cannot display the saved Lootr claim.")?
            .ok_or("Horizon could not open the Lootr claim view.")?;
        self.0.lock().unwrap().insert(
            uuid,
            Arc::new(View {
                window,
                container,
                owner,
                generation,
                record: record.clone(),
                slots,
            }),
        );
        Ok(())
    }

    fn retire(&self, host: &mut dyn ServerHost, viewer: u128, view: &Arc<View>) {
        let removed = {
            let mut views = self.0.lock().unwrap();
            views
                .get(&viewer)
                .is_some_and(|entry| Arc::ptr_eq(entry, view))
                && views.remove(&viewer).is_some()
        };
        // Never close a vanilla or private owner window which reused this viewer.
        if removed && host.menu(viewer, view.window).is_some() {
            host.close_menu(viewer);
        }
    }

    pub(super) fn clicked(
        &self,
        host: &mut dyn ServerHost,
        uuid: u128,
        window: i32,
        enabled: bool,
    ) -> bool {
        let view = self
            .0
            .lock()
            .unwrap()
            .get(&uuid)
            .filter(|v| v.window == window)
            .cloned();
        let Some(view) = view else {
            return false;
        };
        // No player, cursor, block or claim writes. Resend the same authoritative
        // contents for every click mode, not just the modes normal Lootr handles.
        if !view.current(host, uuid, enabled)
            || host
                .menu_set_items(uuid, window, view.slots.clone())
                .is_err()
        {
            self.retire(host, uuid, &view);
        }
        true
    }

    pub(super) fn tick(&self, host: &mut dyn ServerHost, level: LevelRef, enabled: bool) {
        let views = self.list(|view| view.container.level == level);
        for (uuid, view) in views {
            if host.menu(uuid, view.window).is_none() || !view.current(host, uuid, enabled) {
                self.retire(host, uuid, &view);
            }
        }
    }

    fn list(&self, matches: impl Fn(&View) -> bool) -> Vec<(u128, Arc<View>)> {
        self.0
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, view)| matches(view))
            .map(|(&uuid, view)| (uuid, Arc::clone(view)))
            .collect()
    }

    pub(super) fn level_unload(&self, host: &mut dyn ServerHost, dimension: &str) {
        for (uuid, view) in self.list(|v| v.container.level.dimension_id() == dimension) {
            self.retire(host, uuid, &view);
        }
    }

    pub(super) fn closed(&self, uuid: u128, window: i32) {
        let mut views = self.0.lock().unwrap();
        if views.get(&uuid).is_some_and(|entry| entry.window == window) {
            views.remove(&uuid);
        }
    }

    pub(super) fn left(&self, uuid: u128) {
        self.0.lock().unwrap().remove(&uuid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use api::Tag;

    #[test]
    fn existing_configs_do_not_authorize_disclosing_saved_items() {
        use lifecycle::Settings;
        assert!(!Settings::default().allow_claim_views());
        assert!(
            !Settings::parse("refresh_ticks = 15")
                .unwrap()
                .allow_claim_views()
        );
        assert!(
            Settings::parse("allow_claim_views = true")
                .unwrap()
                .allow_claim_views()
        );
        assert!(Settings::parse("allow_claim_views = yes").is_none());
    }

    #[test]
    fn stale_view_is_refused_on_claim_change_reset_alias_or_bad_generation() {
        let key = "lootr_player_000000000000000000000000000000ab";
        let mut data = Compound::new();
        let empty = Compound::new();
        assert!(!record_matches(&data, 0xab, 0, &empty));
        data.insert(key.into(), Tag::Compound(empty.clone()));
        assert!(record_matches(&data, 0xab, 0, &empty));
        data.insert("unrelated".into(), Tag::Int(1));
        assert!(record_matches(&data, 0xab, 0, &empty));
        let mut changed = empty.clone();
        changed.insert("0".into(), Tag::Compound(Compound::new()));
        data.insert(key.into(), Tag::Compound(changed));
        assert!(!record_matches(&data, 0xab, 0, &empty));
        data.insert(key.into(), Tag::Compound(empty.clone()));
        let alias = "lootr_player_000000000000000000000000000000AB";
        data.insert(alias.into(), Tag::Compound(empty.clone()));
        assert!(!record_matches(&data, 0xab, 0, &empty));
        data.remove(&alias.into());
        data.insert("lootr_generation".into(), Tag::Long(1));
        assert!(!record_matches(&data, 0xab, 0, &empty));
        assert!(record_matches(&data, 0xab, 1, &empty));
        data.insert("lootr_generation".into(), Tag::Int(0));
        assert!(!record_matches(&data, 0xab, 0, &empty));
    }
    #[test]
    fn same_slot_shape_does_not_hide_changes_to_item_count_or_components() {
        let owner = 0xab;
        let mut saved = Compound::new();
        let mut stack = Compound::new();
        stack.insert("id".into(), Tag::String("minecraft:emerald".into()));
        stack.insert("count".into(), Tag::Int(1));
        saved.insert("0".into(), Tag::Compound(stack.clone()));
        let key = "lootr_player_000000000000000000000000000000ab";
        let mut data = Compound::new();
        data.insert(key.into(), Tag::Compound(saved.clone()));
        assert!(record_matches(&data, owner, 0, &saved));

        let mut components = Compound::new();
        components.insert(
            "minecraft:custom_name".into(),
            Tag::String("Changed while viewed".into()),
        );
        for (field, replacement) in [
            ("id", Tag::String("minecraft:diamond".into())),
            ("count", Tag::Int(2)),
            ("components", Tag::Compound(components)),
        ] {
            let mut changed_stack = stack.clone();
            changed_stack.insert(field.into(), replacement);
            let mut changed_record = saved.clone();
            changed_record.insert("0".into(), Tag::Compound(changed_stack));
            data.insert(key.into(), Tag::Compound(changed_record));
            assert!(!record_matches(&data, owner, 0, &saved));
        }
    }

    #[test]
    fn another_owners_change_does_not_invalidate_this_view() {
        let mut data = Compound::new();
        let owner = "lootr_player_000000000000000000000000000000ab";
        let other = "lootr_player_000000000000000000000000000000ac";
        let saved = Compound::new();
        data.insert(owner.into(), Tag::Compound(saved.clone()));
        let mut different = Compound::new();
        different.insert("1".into(), Tag::Compound(Compound::new()));
        data.insert(other.into(), Tag::Compound(different));
        assert!(record_matches(&data, 0xab, 0, &saved));
        assert!(!record_matches(&data, 0xac, 0, &saved));
        data.remove(&other.into());
        assert!(record_matches(&data, 0xab, 0, &saved));
    }
}
