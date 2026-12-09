use crate::{BARREL, CHEST, Container, SHULKER, TRAPPED_CHEST, api, center};
use api::{Identifier, LevelRef, ServerHost};
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Edge {
    FirstViewer,
    LastViewer,
}

#[derive(Default)]
pub(crate) struct Sounds {
    viewed: Mutex<HashMap<LevelRef, HashSet<Container>>>,
}

impl Sounds {
    pub(crate) fn flush(
        &self,
        host: &mut dyn ServerHost,
        level: LevelRef,
        holders: impl IntoIterator<Item = Container>,
    ) {
        let current: HashSet<_> = holders.into_iter().collect();
        let mut viewed = self.viewed.lock().unwrap();
        let previous = viewed.remove(&level).unwrap_or_default();
        // Only occupied holders are tracked. A same-tick open and close has
        // no stable viewing interval and does not produce an isolated cue.
        let edges = viewer_edges(&previous, &current);
        if !current.is_empty() {
            viewed.insert(level, current);
        }
        drop(viewed);
        for (holder, edge) in edges {
            play(host, holder, edge);
        }
    }

    pub(crate) fn level_unload(&self, dimension: &str) {
        self.viewed
            .lock()
            .unwrap()
            .retain(|level, _| level.dimension_id() != dimension);
    }
}

fn viewer_edges(
    previous: &HashSet<Container>,
    current: &HashSet<Container>,
) -> Vec<(Container, Edge)> {
    previous
        .difference(current)
        .map(|&holder| (holder, Edge::LastViewer))
        .chain(
            current
                .difference(previous)
                .map(|&holder| (holder, Edge::FirstViewer)),
        )
        .collect()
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

    use api::{prelude::BlockEntitiesHost, testing::FakeHost};

    fn holder(host: &mut FakeHost, pos: [i32; 3]) -> Container {
        let level = host.level.level();
        host.level.block_entity(pos);
        Container {
            level,
            pos,
            entity: host.block_entity(level, pos).unwrap(),
        }
    }

    #[test]
    fn occupancy_edges_only_follow_the_first_and_last_live_viewer() {
        let holder = holder(&mut FakeHost::new(), [4, 100, 0]);
        let empty = HashSet::new();
        let one = HashSet::from([holder]);
        let two = HashSet::from([holder, holder]);
        assert_eq!(viewer_edges(&empty, &one), [(holder, Edge::FirstViewer)]);
        assert!(viewer_edges(&one, &two).is_empty());
        assert!(viewer_edges(&two, &one).is_empty());
        assert_eq!(viewer_edges(&one, &empty), [(holder, Edge::LastViewer)]);
        assert!(viewer_edges(&empty, &empty).is_empty());
        assert_eq!(viewer_edges(&empty, &one), [(holder, Edge::FirstViewer)]);
    }

    #[test]
    fn switching_holders_does_not_reset_one_that_remains_viewed() {
        let host = &mut FakeHost::new();
        let a = holder(host, [4, 100, 0]);
        let b = holder(host, [6, 100, 0]);
        let c = holder(host, [8, 100, 0]);
        assert_eq!(
            viewer_edges(&HashSet::from([a, b]), &HashSet::from([b, c])),
            [(a, Edge::LastViewer), (c, Edge::FirstViewer)]
        );
    }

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
