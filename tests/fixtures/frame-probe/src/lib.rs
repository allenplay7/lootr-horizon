#![forbid(unsafe_code)]

use mod_api as api;
use std::sync::Mutex;

const MARK: &str = "lootr_frame_probe";
const REPORT: &str = "lootr-frame-probe-report";
const MAX_RECEIPTS: usize = 16;

fn frame_kind(kind: &str) -> bool {
    matches!(kind, "minecraft:item_frame" | "minecraft:glow_item_frame")
}

fn in_fixture(dimension: &str, [x, y, z]: [f64; 3]) -> bool {
    match dimension {
        "minecraft:overworld" => {
            (-32.0..32.0).contains(&x) && (90.0..145.0).contains(&y) && (-32.0..32.0).contains(&z)
        }
        // The naturally generated seed-42 ship and the explicit vanilla control.
        "minecraft:the_end" => {
            (2064.0..2112.0).contains(&x)
                && (80.0..132.0).contains(&y)
                && (688.0..736.0).contains(&z)
        }
        _ => false,
    }
}

fn appearance(tag: &api::Compound) -> Option<(i8, i8, &'static str)> {
    let (Some(api::Tag::Byte(face @ 0..=5)), Some(api::Tag::Byte(rotation @ 0..=7))) =
        (tag.get(&"Facing".into()), tag.get(&"ItemRotation".into()))
    else {
        return None;
    };
    let item = match tag.get(&"Item".into()) {
        None => "empty",
        Some(api::Tag::Compound(stack)) => {
            match (stack.get(&"id".into()), stack.get(&"count".into())) {
                (Some(api::Tag::String(id)), Some(api::Tag::Int(1)))
                    if *id == "minecraft:elytra".into() =>
                {
                    "elytra"
                }
                _ => "other",
            }
        }
        _ => return None,
    };
    Some((*face, *rotation, item))
}

static MARKER: api::AttachmentType<i32> = api::AttachmentType {
    namespace: "lootr_frame_probe",
    name: "clicks",
    default: || 0,
    codec: Some(api::AttachmentCodec {
        encode: |count| {
            if *count <= 0 {
                return Err(api::AttachmentError::Encode);
            }
            Ok([("clicks".into(), api::Tag::Int(*count))].into())
        },
        decode: |tag| match (tag.len(), tag.get(&"clicks".into())) {
            (1, Some(api::Tag::Int(count))) if *count > 0 => Ok(*count),
            _ => Err(api::AttachmentError::Decode),
        },
    }),
    copy_on_death: false,
    sync: false,
};

fn advance(
    store: &mut dyn api::AttachmentStore,
    holder: api::Holder,
) -> Result<(i32, i32), api::AttachmentError> {
    let old = MARKER.get_existing(store, holder)?.unwrap_or(0);
    let new = old.checked_add(1).ok_or(api::AttachmentError::Encode)?;
    MARKER.set(store, holder, new)?;
    Ok((old, new))
}

#[derive(Default)]
struct Receipts {
    lines: Vec<String>,
    overflow: bool,
}

impl Receipts {
    fn record(&mut self, line: String) {
        if self.lines.len() < MAX_RECEIPTS {
            self.lines.push(line);
        } else {
            self.overflow = true;
        }
    }

    fn header(&self) -> String {
        format!(
            "Frame probe records={} overflow={}",
            self.lines.len(),
            self.overflow
        )
    }
}

#[derive(Default)]
struct FrameProbe(Mutex<Receipts>);

#[api::horizon_mod]
impl api::Hooks for FrameProbe {
    fn register_commands(
        &self,
        _: &mut dyn api::ServerHost,
        event: &mut api::RegisterCommandsEvent<'_>,
    ) {
        event.commands.push(api::Command::op(REPORT, 2));
    }

    fn run_mod_command(
        &self,
        host: &mut dyn api::ServerHost,
        event: &mut api::RunModCommandEvent<'_>,
    ) -> api::Flow {
        if event.command.literals != [REPORT] {
            return api::Flow::Continue;
        }
        let send = |host: &mut dyn api::ServerHost, line: String| {
            let _ = host.commands().feedback(api::Text::literal(line));
        };
        if !matches!(event.source, api::CommandSource::Console { .. })
            || event.source.permission().level() < 2
            || !host.game_tests_enabled()
        {
            send(
                host,
                "Frame probe report requires a game-tests console.".into(),
            );
            return api::Flow::Cancel;
        }
        let (header, lines) = {
            let receipts = self.0.lock().unwrap();
            (receipts.header(), receipts.lines.clone())
        };
        send(host, header);
        for line in lines {
            send(host, line);
        }
        api::Flow::Cancel
    }

    fn entity_join_level(
        &self,
        host: &mut dyn api::ServerHost,
        event: &mut api::EntityJoinLevelEvent<'_>,
    ) -> api::Flow {
        if host.game_tests_enabled()
            && frame_kind(event.kind)
            && in_fixture(event.dimension, event.pos)
        {
            let snapshot = host
                .entity(event.entity)
                .and_then(|entity| entity.nbt(host).as_ref().and_then(appearance));
            let [x, y, z] = event.pos;
            let outcome = snapshot.map_or_else(
                || "appearance unavailable".into(),
                |(face, rotation, item)| format!("face={face} rotation={rotation} item={item}"),
            );
            let line = format!(
                "Frame probe join {} disk={} x={x:.3} y={y:.3} z={z:.3} {outcome} dimension={}",
                event.kind, event.loaded_from_disk, event.dimension
            );
            eprintln!("{line}");
            self.0.lock().unwrap().record(line);
        }
        api::Flow::Continue
    }

    fn entity_interact(
        &self,
        side: api::HostSide<'_>,
        event: &mut api::EntityInteractEvent<'_>,
    ) -> Option<api::InteractionResult> {
        let api::HostSide::Server(host) = side else {
            return None;
        };
        if !host.game_tests_enabled() || event.hand != api::Hand::Main || !frame_kind(event.kind) {
            return None;
        }
        let entity = host.entity(u32::try_from(event.entity).ok()?)?;
        if !in_fixture(host.dimension(), entity.position(host)?)
            || !entity.tags(host)?.iter().any(|tag| tag == MARK)
        {
            return None;
        }
        let actor = host.players().acting_player()?;
        let result = advance(host.attachments(), api::Holder::Entity(entity.id()));
        let message = match result {
            Ok((old, new)) => format!("Frame probe marker: {old} -> {new}"),
            Err(_) => "Frame probe marker: unavailable".into(),
        };
        let _ = actor.tell(host, api::Text::literal(message));
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_appearance_without_assuming_provenance_or_accepting_malformed_nbt() {
        let mut frame: api::Compound = [
            ("Facing".into(), api::Tag::Byte(4)),
            ("ItemRotation".into(), api::Tag::Byte(2)),
        ]
        .into();
        assert_eq!(appearance(&frame), Some((4, 2, "empty")));
        let mut stack: api::Compound = [
            ("id".into(), api::Tag::String("minecraft:elytra".into())),
            ("count".into(), api::Tag::Int(1)),
        ]
        .into();
        frame.insert("Item".into(), api::Tag::Compound(stack.clone()));
        assert_eq!(appearance(&frame), Some((4, 2, "elytra")));
        stack.insert("count".into(), api::Tag::Int(2));
        frame.insert("Item".into(), api::Tag::Compound(stack));
        assert_eq!(appearance(&frame), Some((4, 2, "other")));
        frame.insert("Facing".into(), api::Tag::Byte(6));
        assert_eq!(appearance(&frame), None);
    }

    #[test]
    fn fixture_area_is_bounded_and_excludes_non_frames() {
        assert!(in_fixture("minecraft:overworld", [-32.0, 90.0, 0.0]));
        assert!(!in_fixture("minecraft:overworld", [0.0, 145.0, 0.0]));
        assert!(!in_fixture("minecraft:overworld", [0.0, f64::NAN, 0.0]));
        assert!(!in_fixture("minecraft:the_end", [0.0, 100.0, 0.0]));
        assert!(in_fixture("minecraft:the_end", [2078.969, 93.5, 713.5]));
        assert!(in_fixture("minecraft:the_end", [2093.969, 117.5, 713.5]));
        assert!(!in_fixture("minecraft:the_end", [2112.0, 93.5, 713.5]));
        assert!(!in_fixture("minecraft:overworld", [2078.969, 93.5, 713.5]));
        assert!(frame_kind("minecraft:glow_item_frame"));
        assert!(!frame_kind("lootr:item_frame"));
        assert!(!frame_kind("minecraft:painting"));
    }

    #[test]
    fn receipt_overflow_is_visible_and_preserves_first_joins() {
        let mut receipts = Receipts::default();
        assert_eq!(receipts.header(), "Frame probe records=0 overflow=false");
        for index in 0..=MAX_RECEIPTS {
            receipts.record(format!("join {index}"));
        }
        assert_eq!(receipts.header(), "Frame probe records=16 overflow=true");
        assert_eq!(receipts.lines.first().unwrap(), "join 0");
        assert_eq!(receipts.lines.last().unwrap(), "join 15");
    }

    #[test]
    fn marker_persists_only_its_small_counter_and_refuses_overflow() {
        let mut store = api::Attachments::default();
        let holder = api::Holder::Entity(99);
        assert_eq!(advance(&mut store, holder), Ok((0, 1)));
        assert_eq!(advance(&mut store, holder), Ok((1, 2)));
        let codec = MARKER.codec.as_ref().unwrap();
        let tag = (codec.encode)(&2).unwrap();
        assert_eq!(tag.len(), 1);
        assert_eq!((codec.decode)(&tag), Ok(2));
        assert!((codec.encode)(&0).is_err());
        assert!((codec.decode)(&api::Compound::new()).is_err());
        // The persisted per-entity map is independent of the runtime handle.
        let mut reloaded = api::Attachments::from_nbt(store.to_nbt());
        let new_handle = api::Holder::Entity(100);
        assert_eq!(advance(&mut reloaded, new_handle), Ok((2, 3)));
        MARKER.set(&mut store, holder, i32::MAX).unwrap();
        assert!(advance(&mut store, holder).is_err());
        assert_eq!(MARKER.get_existing(&mut store, holder), Ok(Some(i32::MAX)));
    }
}
