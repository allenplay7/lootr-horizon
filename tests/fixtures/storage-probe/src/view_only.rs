//! A synthetic unbacked menu. Never consult claims, held blocks or player inventories.
use super::api;
use api::{CommandSource, Identifier, ItemStack, MenuClickedEvent, MenuReplace, ServerHost, Text};
use std::{collections::HashMap, sync::Mutex};

pub(super) const COMMAND: &str = "lootr-view-only-probe";
const TITLE: &str = "Lootr Read-only Fixture";

#[derive(Clone, Copy, Default)]
struct Session {
    window: i32,
    modes: u8,
}

#[derive(Default)]
pub(super) struct Views(Mutex<HashMap<u128, Session>>);

fn permitted(actual: Option<u8>, execution: u8) -> bool {
    actual.is_some_and(|level| level >= 2) && execution >= 2
}

fn slots(host: &dyn ServerHost) -> Option<Vec<Option<ItemStack>>> {
    let diamond = Identifier::parse("minecraft:diamond").ok()?;
    let mut slots = vec![None; 9];
    slots[0] = Some(ItemStack::of(host.item_key(&diamond)?));
    Some(slots)
}

impl Views {
    fn session(&self, uuid: u128, window: i32) -> Option<Session> {
        self.0
            .lock()
            .unwrap()
            .get(&uuid)
            .filter(|entry| entry.window == window)
            .copied()
    }

    pub(super) fn closed(&self, uuid: u128, window: i32) {
        let mut entries = self.0.lock().unwrap();
        if entries
            .get(&uuid)
            .is_some_and(|entry| entry.window == window)
        {
            entries.remove(&uuid);
        }
    }

    pub(super) fn run(
        &self,
        host: &mut dyn ServerHost,
        source: &CommandSource,
        open: bool,
    ) -> Result<String, &'static str> {
        let CommandSource::Player { player, permission } = source else {
            return Err("a real player must issue the view probe");
        };
        if !host.game_tests_enabled() {
            return Err("the view probe requires --game-tests in a disposable instance");
        }
        let uuid = player.uuid();
        if !permitted(player.permission_level(host), permission.level()) {
            return Err("an in-game operator level 2 is required");
        }
        if !open {
            // During a player command the host swaps the caller's state in.
            // The matching close hook retires this receipt. Exact host-menu
            // checks still run for clicks, where no caller state is swapped in.
            let session = self
                .0
                .lock()
                .unwrap()
                .get(&uuid)
                .copied()
                .ok_or("no view probe menu is active for this player")?;
            return Ok(format!(
                "PASS: view probe resynced modes={:02x}",
                session.modes
            ));
        }

        let window = host
            .open_menu(
                uuid,
                1,
                Text::literal(TITLE),
                slots(host).ok_or("fixture diamond unavailable")?,
                MenuReplace::CloseFirst,
            )
            .map_err(|_| "host refused fixture stack")?
            .ok_or("host did not open the fixture menu")?;
        self.0
            .lock()
            .unwrap()
            .insert(uuid, Session { window, modes: 0 });
        Ok("PASS: opened a synthetic read-only view".into())
    }

    pub(super) fn clicked(&self, host: &mut dyn ServerHost, event: &MenuClickedEvent) {
        let (uuid, window) = (event.uuid, event.window);
        if self.session(uuid, window).is_none() || host.menu(uuid, window).is_none() {
            return;
        }
        let actual = host
            .player(uuid)
            .and_then(|player| player.permission_level(host));
        if !host.game_tests_enabled() || !permitted(actual, 2) {
            host.close_menu(uuid);
            return;
        }
        let Some(items) = slots(host) else {
            host.close_menu(uuid);
            return;
        };
        // For an unbacked menu the host has moved nothing before this hook.
        // Resend authoritative contents without any transaction or real inventory write.
        if host.menu_set_items(uuid, window, items).is_err() {
            host.close_menu(uuid);
            return;
        }
        let mut entries = self.0.lock().unwrap();
        if let Some(entry) = entries
            .get_mut(&uuid)
            .filter(|entry| entry.window == window)
            && let Ok(mode) = u32::try_from(event.mode)
        {
            entry.modes |= 1_u8.checked_shl(mode).unwrap_or(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn borrowed_execution_permission_does_not_authorize_a_view() {
        assert!(!permitted(None, 4));
        assert!(!permitted(Some(1), 4));
        assert!(!permitted(Some(4), 1));
        assert!(permitted(Some(2), 2));
    }

    #[test]
    fn a_second_player_or_stale_window_cannot_match_or_close_a_view() {
        let views = Views::default();
        views.0.lock().unwrap().insert(
            10,
            Session {
                window: 21,
                modes: 0,
            },
        );
        assert!(views.session(20, 21).is_none());
        assert!(views.session(10, 20).is_none());
        views.closed(20, 21);
        views.closed(10, 20);
        assert!(views.session(10, 21).is_some());
        views.closed(10, 21);
        assert!(views.session(10, 21).is_none());
    }
}
