use crate::api::{LevelRef, ServerHost};

struct LidSweep {
    bounds: [f64; 6],
    other_chunk: Option<[i32; 2]>,
}

/// Horizon's vanilla closed lid sweeps half a block and deflates the query
/// by 1e-6 so touching faces do not count as collisions.
fn lid_sweep(pos: [i32; 3], facing: &str) -> Option<LidSweep> {
    let (axis, forward) = match facing {
        "down" => (1, false),
        "up" => (1, true),
        "north" => (2, false),
        "south" => (2, true),
        "west" => (0, false),
        "east" => (0, true),
        _ => return None,
    };
    let [x, y, z] = pos.map(f64::from);
    let mut bounds = [x, y, z, x + 1.0, y + 1.0, z + 1.0];
    if forward {
        bounds[axis] = bounds[axis + 3];
        bounds[axis + 3] += 0.5;
    } else {
        bounds[axis + 3] = bounds[axis];
        bounds[axis] -= 0.5;
    }
    for axis in 0..3 {
        bounds[axis] += 1.0e-6;
        bounds[axis + 3] -= 1.0e-6;
    }
    let mut next = pos;
    next[axis] = next[axis].checked_add(if forward { 1 } else { -1 })?;
    let chunk = |point: [i32; 3]| [point[0].div_euclid(16), point[2].div_euclid(16)];
    let neighbor = chunk(next);
    let other_chunk = (neighbor != chunk(pos)).then_some(neighbor);
    Some(LidSweep {
        bounds,
        other_chunk,
    })
}

pub(super) fn clear(host: &dyn ServerHost, level: LevelRef, pos: [i32; 3], facing: &str) -> bool {
    let Some(sweep) = lid_sweep(pos, facing) else {
        return false;
    };
    // The server's block collision query can treat a missing column as air.
    // Require a loaded neighbor when the sweep actually crosses a chunk edge.
    if let Some(chunk) = sweep.other_chunk
        && !level
            .chunk_ref(host, chunk)
            .is_some_and(|chunk| chunk.loaded(host))
    {
        return false;
    }
    level.has_collisions(host, sweep.bounds) == Some(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_only_the_deflated_half_block_on_each_opening_face() {
        let pos = [-10, 64, 7];
        let origin = pos.map(f64::from);
        for (facing, axis, forward) in [
            ("down", 1, false),
            ("up", 1, true),
            ("north", 2, false),
            ("south", 2, true),
            ("west", 0, false),
            ("east", 0, true),
        ] {
            let sweep = lid_sweep(pos, facing).unwrap();
            for (i, offset) in origin.into_iter().enumerate() {
                let (min, max) = if i != axis {
                    (0.0, 1.0)
                } else if forward {
                    (1.0, 1.5)
                } else {
                    (-0.5, 0.0)
                };
                assert_eq!(sweep.bounds[i], offset + min + 1.0e-6);
                assert_eq!(sweep.bounds[i + 3], offset + max - 1.0e-6);
            }
            assert_eq!(sweep.other_chunk, None);
        }
    }

    #[test]
    fn detects_neighbor_chunks_and_rejects_invalid_sweeps() {
        let check = |pos, facing| lid_sweep(pos, facing).unwrap().other_chunk;
        assert_eq!(check([-1, 64, 15], "east"), Some([0, 0]));
        assert_eq!(check([0, 64, -16], "west"), Some([-1, -1]));
        assert_eq!(check([15, 64, 15], "south"), Some([0, 1]));
        assert_eq!(check([-17, 64, -16], "north"), Some([-2, -2]));
        assert_eq!(check([-1, 64, -1], "up"), None);
        assert!(lid_sweep([0, 64, 0], "unknown").is_none());
        assert!(lid_sweep([i32::MAX, 64, 0], "east").is_none());
    }
}
