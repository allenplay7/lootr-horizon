//! A block-entity model can occupy an opaque block whose interior has no light.
//! Use the brightest stored sky and block light touching its surface, without
//! making a container emit light or making a genuinely dark room full-bright.
use crate::api::{ClientHost, LevelRef, LightLayer};

pub(crate) fn sample(host: &dyn ClientHost, level: LevelRef, pos: [i32; 3], current: u32) -> u32 {
    sample_with(pos, current, |layer, at| level.brightness(host, layer, at))
}

fn sample_with(
    pos: [i32; 3],
    current: u32,
    mut brightness: impl FnMut(LightLayer, [i32; 3]) -> Option<i32>,
) -> u32 {
    // Horizon's vertex_light packs 16 * sky in the low byte and
    // 16 * block in the next byte (not vanilla's LightTexture bit layout).
    let mut sky = current & 0xff;
    let mut block = (current >> 8) & 0xff;
    for offset in [
        [0, 0, 0],
        [-1, 0, 0],
        [1, 0, 0],
        [0, -1, 0],
        [0, 1, 0],
        [0, 0, -1],
        [0, 0, 1],
    ] {
        let (Some(x), Some(y), Some(z)) = (
            pos[0].checked_add(offset[0]),
            pos[1].checked_add(offset[1]),
            pos[2].checked_add(offset[2]),
        ) else {
            continue;
        };
        let at = [x, y, z];
        if let Some(value) = brightness(LightLayer::Sky, at) {
            sky = sky.max(value.clamp(0, 15) as u32 * 16);
        }
        if let Some(value) = brightness(LightLayer::Block, at) {
            block = block.max(value.clamp(0, 15) as u32 * 16);
        }
    }
    (current & !0xffff) | sky | (block << 8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opaque_interior_uses_adjacent_daylight_without_inventing_block_light() {
        let pos = [6, 100, 0];
        let light = sample_with(pos, 0, |layer, at| {
            Some(i32::from(layer == LightLayer::Sky && at == [6, 101, 0]) * 15)
        });
        assert_eq!(light, 0x00f0);
    }

    #[test]
    fn neighboring_torch_keeps_its_real_light_level_in_a_skyless_room() {
        let light = sample_with([0, 64, 0], 0, |layer, at| {
            Some(if layer == LightLayer::Block && at == [-1, 64, 0] {
                13
            } else {
                0
            })
        });
        assert_eq!(light, 0xd000);
    }

    #[test]
    fn true_darkness_and_unavailable_neighbors_do_not_create_light() {
        assert_eq!(sample_with([0; 3], 0, |_, _| Some(0)), 0);
        assert_eq!(sample_with([0; 3], 0, |_, _| None), 0);
        assert_eq!(sample_with([0; 3], 0xa070, |_, _| None), 0xa070);
    }

    #[test]
    fn existing_light_is_preserved_and_layers_are_combined_independently() {
        assert_eq!(sample_with([0; 3], 0xd0e0, |_, _| Some(2)), 0xd0e0);
        let light = sample_with([0; 3], 0xa070, |layer, at| {
            Some(match (layer, at) {
                (LightLayer::Sky, [0, 0, 0]) => 12,
                (LightLayer::Block, [0, 0, 1]) => 14,
                _ => 0,
            })
        });
        assert_eq!(light, 0xe0c0);
    }

    #[test]
    fn coordinate_extremes_skip_overflowing_neighbors() {
        let pos = [i32::MAX, i32::MIN, i32::MAX];
        let mut sampled = std::collections::HashSet::new();
        assert_eq!(
            sample_with(pos, 0, |_, at| {
                sampled.insert(at);
                Some(0)
            }),
            0
        );
        assert_eq!(
            sampled,
            std::collections::HashSet::from([
                pos,
                [i32::MAX - 1, i32::MIN, i32::MAX],
                [i32::MAX, i32::MIN + 1, i32::MAX],
                [i32::MAX, i32::MIN, i32::MAX - 1],
            ])
        );
    }
}
