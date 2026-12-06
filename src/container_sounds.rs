use crate::{BARREL, CHEST, Container, SHULKER, TRAPPED_CHEST, api, center};
use api::{Identifier, LevelRef, ServerHost};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Edge {
    FirstViewer,
    LastViewer,
}

pub(crate) type Queue = Arc<Mutex<Vec<(Container, Edge)>>>;

pub(crate) fn enqueue(queue: &Queue, container: Container, edge: Edge) {
    queue.lock().unwrap().push((container, edge));
}

pub(crate) fn flush(host: &mut dyn ServerHost, queue: &Queue, level: LevelRef) {
    let ready: Vec<_> = queue
        .lock()
        .unwrap()
        .extract_if(.., |(container, _)| container.level == level)
        .collect();
    for (container, edge) in ready {
        play(host, container, edge);
    }
}

fn sound(kind: &str, edge: Edge) -> Option<&'static str> {
    match (kind, edge) {
        (CHEST | TRAPPED_CHEST, Edge::FirstViewer) => Some("minecraft:block.chest.open"),
        (CHEST | TRAPPED_CHEST, Edge::LastViewer) => Some("minecraft:block.chest.close"),
        (BARREL, Edge::FirstViewer) => Some("minecraft:block.barrel.open"),
        (BARREL, Edge::LastViewer) => Some("minecraft:block.barrel.close"),
        (SHULKER, Edge::FirstViewer) => Some("minecraft:block.shulker_box.open"),
        (SHULKER, Edge::LastViewer) => Some("minecraft:block.shulker_box.close"),
        _ => None,
    }
}

fn play(host: &mut dyn ServerHost, container: Container, edge: Edge) {
    // A reset or delayed close may race break/decay or replacement at the
    // same coordinates. Never make the replacement sound like the old block.
    if host.block_entity(container.level, container.pos) != Some(container.entity) {
        return;
    }
    let Some(block) = container.level.block(host, container.pos) else {
        return;
    };
    if let Some(sound) = sound(&block.id(host), edge) {
        // The pinned typed level sound sends through the remote LAN hub only.
        // The ordinary command sends the same positional sound to the window's
        // own player and remote viewers. Flush outside their individual turns
        // so the selector can see both. No player text or saved NBT is interpolated.
        let Ok(dimension) = Identifier::parse(container.level.dimension_id()) else {
            return;
        };
        let [x, y, z] = center(container.pos);
        let _ = host.commands().run_command(&format!(
            "execute in {dimension} run playsound {sound} block @a {x} {y} {z} 0.5 0.95 0"
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_converted_blocks_use_their_matching_vanilla_sounds() {
        for (kind, family) in [
            (CHEST, "chest"),
            (TRAPPED_CHEST, "chest"),
            (BARREL, "barrel"),
            (SHULKER, "shulker_box"),
        ] {
            let open = format!("minecraft:block.{family}.open");
            let close = format!("minecraft:block.{family}.close");
            assert_eq!(sound(kind, Edge::FirstViewer), Some(open.as_str()));
            assert_eq!(sound(kind, Edge::LastViewer), Some(close.as_str()));
        }
        for kind in ["minecraft:chest", "minecraft:barrel", "minecraft:air"] {
            assert_eq!(sound(kind, Edge::FirstViewer), None);
            assert_eq!(sound(kind, Edge::LastViewer), None);
        }
    }
}
