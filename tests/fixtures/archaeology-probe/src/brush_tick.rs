use super::{api, snapshot_flags};
use std::collections::HashMap;

pub(super) const REPORT: &str = "lootr-brush-tick-receipts";
const ARM: [i32; 3] = [0, 100, 13];
const GATE: [i32; 3] = [0, 100, 14];
const MAX_PLAYERS: usize = 8;
const MAX_LINES: usize = 32;

fn site(pos: [i32; 3], id: &str) -> Option<&'static str> {
    match (pos, id) {
        ([0, 100, 0], "minecraft:suspicious_sand") => Some("sand"),
        ([4, 100, 0], "minecraft:suspicious_gravel") => Some("gravel"),
        _ => None,
    }
}

pub(super) fn level(host: &dyn api::ServerHost) -> Option<api::LevelRef> {
    if !host.game_tests_enabled() {
        return None;
    }
    let level = host.level(host.dimension())?;
    (level.dimension_id() == "minecraft:overworld"
        && level.block(host, ARM)?.id(host) == "minecraft:orange_wool")
        .then_some(level)
}

#[derive(Clone, Copy)]
struct Start {
    pos: [i32; 3],
    hand: api::Hand,
}

impl Start {
    fn matches(self, entity: Option<i32>, hand: api::Hand) -> bool {
        // The SDK documents None for player item use. The host actor selects the start.
        entity.is_none() && hand == self.hand
    }
}

#[derive(Default)]
pub(super) struct Probe {
    starts: HashMap<u128, Start>,
    lines: Vec<String>,
    overflow: bool,
}

impl Probe {
    fn record(&mut self, line: String) {
        if self.lines.len() < MAX_LINES {
            self.lines.push(line);
        } else {
            self.overflow = true;
        }
    }

    pub(super) fn forget(&mut self, player: u128) {
        self.starts.remove(&player);
    }

    pub(super) fn report(&self) -> (String, Vec<String>) {
        (
            format!(
                "Lootr brush tick receipts count={} overflow={}",
                self.lines.len(),
                self.overflow
            ),
            self.lines.clone(),
        )
    }

    pub(super) fn start(&mut self, host: &dyn api::ServerHost, click: &api::BlockClick<'_>) {
        self.forget(click.player);
        let Some(level) = level(host).filter(|_| click.dimension == api::LevelDimension::Overworld)
        else {
            return;
        };
        if self.starts.len() >= MAX_PLAYERS
            || !click
                .stack
                .is_some_and(|stack| stack.item().id(host) == "minecraft:brush")
            || !level
                .block(host, click.pos)
                .is_some_and(|block| site(click.pos, &block.id(host)).is_some())
        {
            return;
        }
        self.starts.insert(
            click.player,
            Start {
                pos: click.pos,
                hand: click.hand,
            },
        );
    }

    pub(super) fn tick(
        &mut self,
        host: &dyn api::ServerHost,
        event: &api::LivingEntityUseItemTickEvent<'_>,
    ) -> api::Flow {
        let Some(actor) = host.players().acting_player() else {
            return api::Flow::Continue;
        };
        let Some(start) = self.starts.remove(&actor.uuid()) else {
            return api::Flow::Continue;
        };
        let Some(level) = level(host) else {
            return api::Flow::Continue;
        };
        if !start.matches(event.entity, event.hand)
            || event.stack.item().id(host) != "minecraft:brush"
        {
            return api::Flow::Continue;
        }
        let Some(site) = level
            .block(host, start.pos)
            .and_then(|block| site(start.pos, &block.id(host)))
        else {
            return api::Flow::Continue;
        };
        let gate = level
            .block(host, GATE)
            .is_some_and(|block| block.id(host) == "minecraft:blue_wool");
        let handle = host.block_entity(level, start.pos);
        let data = handle.and_then(|handle| handle.data(host));
        let [table, seed, ..] = snapshot_flags(data.as_ref());
        let dusted = level
            .block_property(host, start.pos, "dusted")
            .unwrap_or_else(|| "absent".into());
        self.record(format!(
            "Lootr brush tick start_site={site} hand={:?} duration={} gate={gate} holder={} data={} table={table} seed={seed} dusted={dusted}",
            event.hand, event.duration, handle.is_some(), data.is_some()
        ));
        if gate {
            api::Flow::Cancel
        } else {
            api::Flow::Continue
        }
    }

    pub(super) fn completed(
        &mut self,
        pos: [i32; 3],
        id: &str,
        original: bool,
        brush: bool,
        actor: bool,
        exact: bool,
    ) {
        if let Some(site) = site(pos, id) {
            self.record(format!("Lootr brush completion site={site} original={original} brush={brush} actor={actor} one_emerald={exact}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_exact_fixture_blocks_correlate_a_start() {
        assert_eq!(site([0, 100, 0], "minecraft:suspicious_sand"), Some("sand"));
        assert_eq!(
            site([4, 100, 0], "minecraft:suspicious_gravel"),
            Some("gravel")
        );
        assert_eq!(site([4, 100, 0], "minecraft:suspicious_sand"), None);
        assert_eq!(site([0, 100, 1], "minecraft:suspicious_sand"), None);
        assert_eq!(site([0, 100, 0], "minecraft:sand"), None);
    }

    #[test]
    fn only_a_player_tick_with_the_same_hand_matches_the_start() {
        let start = Start {
            pos: [0, 100, 0],
            hand: api::Hand::Main,
        };
        assert!(start.matches(None, api::Hand::Main));
        assert!(!start.matches(None, api::Hand::Off));
        assert!(!start.matches(Some(8), api::Hand::Main));
    }

    #[test]
    fn reports_are_bounded_and_signal_a_missing_tail() {
        let mut probe = Probe::default();
        for _ in 0..=MAX_LINES {
            probe.completed(
                [4, 100, 0],
                "minecraft:suspicious_gravel",
                true,
                true,
                true,
                true,
            );
        }
        let (header, lines) = probe.report();
        assert!(header.ends_with("overflow=true"));
        assert_eq!(lines.len(), MAX_LINES);
    }
}
