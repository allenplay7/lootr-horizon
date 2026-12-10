#![forbid(unsafe_code)]

use mod_api as api;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

mod chunk_catalog;

const COMMAND: &str = "lootr-structure-policy-probe";
const RECEIPTS: &str = "lootr-structure-policy-receipts";
const MAX_RECEIPTS: usize = 32;
const TABLE: &str = "minecraft:chests/buried_treasure";
const PAIR_RIGHT_TABLE: &str = "lootr_qa:chests/paired_right";
const STRUCTURE: &str = "minecraft:buried_treasure";
const OVERWORLD: &str = "minecraft:overworld";
const CONTROL_Y: i32 = 150;
const TREASURE_HEIGHT: std::ops::RangeInclusive<i32> = -64..=100;

fn target(dimension: &str, [x, y, z]: [i32; 3]) -> bool {
    dimension == OVERWORLD && x == 9 && z == 9 && (y == CONTROL_Y || TREASURE_HEIGHT.contains(&y))
}

// Separate the two fixture halves even though they are in one chunk.
fn paired_half(dimension: &str, pos: [i32; 3], table: &str) -> Option<&'static str> {
    if dimension != OVERWORLD {
        return None;
    }
    match (pos, table) {
        ([9, CONTROL_Y, 9], TABLE) => Some("left"),
        ([10, CONTROL_Y, 9], PAIR_RIGHT_TABLE) => Some("right"),
        _ => None,
    }
}

fn pending(host: &dyn api::ServerHost, level: api::LevelRef, pos: [i32; 3]) -> bool {
    let Some(data) = host.block_entity(level, pos).and_then(|be| be.data(host)) else {
        return false;
    };
    matches!(data.get(&"LootTable".into()), Some(api::Tag::String(id)) if id.to_string_lossy() == TABLE)
}

fn may_probe(permission: u8, enabled: impl FnOnce() -> bool) -> bool {
    permission >= 2 && enabled()
}

#[derive(Debug, PartialEq, Eq)]
enum Membership {
    Unavailable,
    Known { in_box: bool, in_piece: bool },
}

impl Membership {
    fn read(result: Option<Vec<api::StructureAt>>) -> Self {
        let Some(entries) = result else {
            return Self::Unavailable;
        };
        // Keep the two signals independent. A settled piece can contain the
        // target below its start's box. Other structures are irrelevant.
        let (in_box, in_piece) = entries
            .iter()
            .filter(|entry| entry.structure == STRUCTURE)
            .fold((false, false), |(in_box, in_piece), entry| {
                (in_box || entry.in_box, in_piece || entry.in_piece)
            });
        Self::Known { in_box, in_piece }
    }

    fn evidence(&self) -> String {
        match self {
            Self::Unavailable => "membership=unavailable".into(),
            Self::Known { in_box, in_piece } => {
                format!("membership=known box={in_box} piece={in_piece}")
            }
        }
    }
}

fn report(host: &dyn api::ServerHost, event: &api::RunModCommandEvent<'_>) -> Option<String> {
    let api::CommandArgumentValue::BlockPos(pos) = event.command.argument("pos")? else {
        return None;
    };
    let level = host.level(host.dimension())?;
    if level.dimension() != event.command.dimension
        || !target(level.dimension_id(), *pos)
        || !level.is_loaded(host, *pos)
        || !pending(host, level, *pos)
    {
        return None;
    }
    let evidence = Membership::read(level.structures_at(host, *pos)).evidence();
    Some(format!("Lootr structure probe pending=true {evidence}."))
}

#[derive(Default)]
struct ReceiptLog {
    entries: Vec<String>,
    overflow: bool,
}

impl ReceiptLog {
    fn push(&mut self, entry: String) {
        if self.entries.len() == MAX_RECEIPTS {
            self.overflow = true;
        } else {
            self.entries.push(entry);
        }
    }
}

#[derive(Default)]
struct StructurePolicyProbe {
    observe_fixture: AtomicBool,
    receipts: Mutex<ReceiptLog>,
    catalog: chunk_catalog::Catalog,
}

impl StructurePolicyProbe {
    fn record(&self, receipt: String) {
        eprintln!("{receipt}");
        self.receipts.lock().unwrap().push(receipt);
    }

    fn receipt_messages(&self) -> Vec<String> {
        let log = self.receipts.lock().unwrap();
        let mut messages = Vec::with_capacity(log.entries.len() + 1);
        messages.push(format!(
            "Lootr structure probe receipts count={} overflow={}",
            log.entries.len(),
            log.overflow
        ));
        messages.extend(log.entries.iter().cloned());
        messages
    }
}

#[api::horizon_mod]
impl api::Hooks for StructurePolicyProbe {
    fn register(&self, registrar: &mut dyn api::Registrar, _: &api::RegistrationContext) {
        self.catalog.register(registrar);
    }

    fn chunk_load(&self, host: &mut dyn api::ServerHost, event: &mut api::ChunkLoadEvent<'_>) {
        if host.game_tests_enabled()
            && let Some(receipt) =
                chunk_catalog::lifecycle(event.dimension, event.chunk, Some(event.new))
        {
            self.record(receipt);
        }
        if event.dimension != OVERWORLD || event.chunk != [0, 0] || !host.game_tests_enabled() {
            return;
        }
        let Some(level) = host
            .level(host.dimension())
            .filter(|l| l.dimension_id() == OVERWORLD)
        else {
            return;
        };
        // Arm even when a previous process already consumed the natural
        // chest. A quiet restart log is only evidence if the listener was
        // active, and the fixture remains limited to one column and table.
        self.observe_fixture.store(true, Relaxed);
        self.record(format!(
            "Lootr structure probe armed chunk=0 0 new={}",
            event.new
        ));
        for pos in TREASURE_HEIGHT.map(|y| [9, y, 9]) {
            if pending(host, level, pos) {
                let evidence = Membership::read(level.structures_at(host, pos)).evidence();
                self.record(format!(
                    "Lootr structure probe chunk new={} pending=true pos=9 {} 9 {evidence}",
                    event.new, pos[1]
                ));
                break;
            }
        }
    }

    fn chunk_unload(&self, host: &mut dyn api::ServerHost, event: &mut api::ChunkUnloadEvent<'_>) {
        if host.game_tests_enabled()
            && let Some(receipt) = chunk_catalog::lifecycle(event.dimension, event.chunk, None)
        {
            self.record(receipt);
        }
        if self.observe_fixture.load(Relaxed)
            && event.dimension == OVERWORLD
            && event.chunk == [0, 0]
        {
            self.record("Lootr structure probe unload chunk=0 0".into());
        }
    }

    fn server_stopped(&self, _: &mut dyn api::ServerHost, _: &mut api::ServerStoppedEvent) {
        self.observe_fixture.store(false, Relaxed);
        *self.receipts.lock().unwrap() = ReceiptLog::default();
    }

    fn container_loot_filled(
        &self,
        level: &dyn api::LevelHost,
        event: &mut api::ContainerLootFilledEvent<'_>,
    ) {
        let Some(pos) = event.context.block else {
            return;
        };
        if !self.observe_fixture.load(Relaxed) {
            return;
        }
        let ordinary = target(event.context.dimension, pos) && event.context.table == TABLE;
        let half = paired_half(event.context.dimension, pos, event.context.table);
        if !ordinary && half.is_none() {
            return;
        }
        let kind = level
            .block_state(pos)
            .and_then(|state| level.state_block(state));
        let count = match event.drops.as_slice() {
            [one] => one.count(),
            _ => 0,
        };
        if let Some(half) = half {
            let trap = kind == Some("minecraft:trapped_chest");
            self.record(format!(
                "Lootr pair fill half={half} vanilla_trap={trap} opener={} single_count={count}",
                event.context.opener.is_some()
            ));
        }
        if !ordinary {
            return;
        }
        let chest = kind == Some("minecraft:chest");
        self.record(format!(
            "Lootr structure probe roll pos=9 {} 9 vanilla={chest} opener={} single_count={count}",
            pos[1],
            event.context.opener.is_some()
        ));
        // Observe the existing list only. Do not edit it or add any item.
    }

    fn register_commands(
        &self,
        _: &mut dyn api::ServerHost,
        event: &mut api::RegisterCommandsEvent<'_>,
    ) {
        event.commands.push(api::Command::op(
            "lootr-structure-policy-probe <pos:block_pos>",
            2,
        ));
        event.commands.push(api::Command::op(RECEIPTS, 2));
        event.commands.push(api::Command::op(
            "lootr-chunk-catalog <fixture:word> <action:word>",
            2,
        ));
    }

    fn run_mod_command(
        &self,
        host: &mut dyn api::ServerHost,
        event: &mut api::RunModCommandEvent<'_>,
    ) -> api::Flow {
        if event.command.literals == [chunk_catalog::COMMAND] {
            let message = self
                .catalog
                .run(host, event)
                .unwrap_or_else(|| "Lootr chunk catalog fixture is unavailable.".into());
            let _ = host.commands().feedback(api::Text::literal(message));
            return api::Flow::Cancel;
        }
        let receipts = event.command.literals == [RECEIPTS];
        if !receipts && event.command.literals != [COMMAND] {
            return api::Flow::Continue;
        }
        if !may_probe(event.source.permission().level(), || {
            host.game_tests_enabled()
        }) {
            let _ = host.commands().feedback(api::Text::literal(
                "Lootr structure probe requires operator level 2 and --game-tests.",
            ));
        } else if receipts {
            // Copy first so no mod locks are held during callbacks into the host.
            for message in self.receipt_messages() {
                let _ = host.commands().feedback(api::Text::literal(message));
            }
        } else {
            let message = report(host, event)
                .unwrap_or_else(|| "Lootr structure probe fixture is unavailable.".into());
            let _ = host.commands().feedback(api::Text::literal(message));
        }
        api::Flow::Cancel
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn receipts_report_an_empty_trace_and_preserve_event_order_across_reads() {
        let probe = StructurePolicyProbe::default();
        assert_eq!(
            probe.receipt_messages(),
            ["Lootr structure probe receipts count=0 overflow=false"]
        );
        probe.record("cold".into());
        assert_eq!(probe.receipt_messages()[1..], ["cold"]);
        probe.record("unload".into());
        probe.record("reload".into());
        assert_eq!(probe.receipt_messages()[1..], ["cold", "unload", "reload"]);
        assert_eq!(StructurePolicyProbe::default().receipt_messages().len(), 1);
    }

    #[test]
    fn receipts_are_bounded_and_make_truncation_explicit() {
        let mut log = ReceiptLog::default();
        for index in 0..MAX_RECEIPTS {
            log.push(index.to_string());
        }
        assert!(!log.overflow);
        log.push("lost".into());
        assert!(log.overflow);
        assert_eq!(
            log.entries,
            (0..MAX_RECEIPTS).map(|i| i.to_string()).collect::<Vec<_>>()
        );
    }

    #[test]
    fn fixture_ignores_other_columns_heights_and_dimensions() {
        assert!(target(OVERWORLD, [9, -64, 9]));
        assert!(target(OVERWORLD, [9, 100, 9]));
        assert!(target(OVERWORLD, [9, CONTROL_Y, 9]));
        for pos in [
            [9, -65, 9],
            [9, 101, 9],
            [9, 151, 9],
            [8, 60, 9],
            [9, 60, 10],
        ] {
            assert!(!target(OVERWORLD, pos));
        }
        assert!(!target("minecraft:the_nether", [9, 60, 9]));
    }

    #[test]
    fn pair_fill_receipts_require_the_exact_half_table_and_dimension() {
        let left = [9, CONTROL_Y, 9];
        let right = [10, CONTROL_Y, 9];
        assert_eq!(paired_half(OVERWORLD, left, TABLE), Some("left"));
        assert_eq!(
            paired_half(OVERWORLD, right, PAIR_RIGHT_TABLE),
            Some("right")
        );
        assert_eq!(paired_half(OVERWORLD, right, TABLE), None);
        assert_eq!(paired_half(OVERWORLD, left, PAIR_RIGHT_TABLE), None);
        assert_eq!(paired_half(OVERWORLD, [9, 27, 9], TABLE), None);
        assert_eq!(
            paired_half("minecraft:the_nether", right, PAIR_RIGHT_TABLE),
            None
        );
    }

    #[test]
    fn refuses_normal_worlds_and_unprivileged_operators() {
        for permission in [0, 1] {
            assert!(!may_probe(permission, || panic!(
                "must refuse before host lookup"
            )));
        }
        assert!(!may_probe(2, || false));
        assert!(may_probe(2, || true));
    }

    #[test]
    fn membership_separates_missing_reads_from_known_nonmembers() {
        assert_eq!(Membership::read(None).evidence(), "membership=unavailable");
        for entries in [
            vec![],
            vec![api::StructureAt::new(
                "minecraft:mineshaft".into(),
                true,
                true,
            )],
        ] {
            assert_eq!(
                Membership::read(Some(entries)).evidence(),
                "membership=known box=false piece=false"
            );
        }
    }

    #[test]
    fn membership_does_not_confuse_the_start_box_with_a_placed_piece() {
        for (in_box, in_piece) in [(true, false), (false, true), (true, true)] {
            let target = api::StructureAt::new(STRUCTURE.into(), in_box, in_piece);
            assert_eq!(
                Membership::read(Some(vec![target])),
                Membership::Known { in_box, in_piece }
            );
        }
        let box_only = api::StructureAt::new(STRUCTURE.into(), true, false);
        let piece_only = api::StructureAt::new(STRUCTURE.into(), false, true);
        assert_eq!(
            Membership::read(Some(vec![box_only, piece_only])).evidence(),
            "membership=known box=true piece=true"
        );
    }
}
