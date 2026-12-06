#![forbid(unsafe_code)]

use mod_api as api;

const MARK: &str = "lootr_frame_probe";

fn frame_kind(kind: &str) -> bool {
    matches!(kind, "minecraft:item_frame" | "minecraft:glow_item_frame")
}

fn in_fixture(dimension: &str, [x, y, z]: [f64; 3]) -> bool {
    dimension == "minecraft:overworld"
        && (-32.0..32.0).contains(&x)
        && (90.0..145.0).contains(&y)
        && (-32.0..32.0).contains(&z)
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
struct FrameProbe;

#[api::horizon_mod]
impl api::Hooks for FrameProbe {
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
            eprintln!(
                "Frame probe join {} disk={} x={x:.3} y={y:.3} z={z:.3} {outcome}",
                event.kind, event.loaded_from_disk
            );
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
        assert!(frame_kind("minecraft:glow_item_frame"));
        assert!(!frame_kind("lootr:item_frame"));
        assert!(!frame_kind("minecraft:painting"));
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
