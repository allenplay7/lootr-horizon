//! A cosmetic confirmation of a new personal claim, not a shared world event.
use crate::api::{
    IPayloadContext, IPayloadHandler, Identifier, ParticleKey, ParticleOptions, PayloadBytes,
    PayloadHandleError, PayloadId, PlayerRef, Registrar, RegistrationContext, ServerHost,
};
use std::sync::Arc;

const CHANNEL: &str = "lootr:first_claim";
const MAX_DIMENSION_BYTES: usize = 128;
const OFFSETS: [[f64; 2]; 4] = [[0.25, 0.25], [0.25, 0.75], [0.75, 0.25], [0.75, 0.75]];

fn encode(dimension: &str, pos: [i32; 3]) -> Option<PayloadBytes> {
    if dimension.len() > MAX_DIMENSION_BYTES {
        return None;
    }
    let mut bytes = Vec::with_capacity(12 + dimension.len());
    for axis in pos {
        bytes.extend(axis.to_be_bytes());
    }
    bytes.extend(dimension.as_bytes());
    Some(PayloadBytes(bytes))
}

fn decode(bytes: &[u8]) -> Option<(&str, [i32; 3])> {
    let (coords, dimension) = bytes.split_at_checked(12)?;
    if dimension.len() > MAX_DIMENSION_BYTES {
        return None;
    }
    let dimension = std::str::from_utf8(dimension).ok()?;
    let (namespace, path) = dimension.split_once(':')?;
    if namespace.is_empty()
        || path.is_empty()
        || Identifier::parse(dimension).ok()?.to_string() != dimension
    {
        return None;
    }
    let pos =
        std::array::from_fn(|i| i32::from_be_bytes(coords[4 * i..4 * i + 4].try_into().unwrap()));
    Some((dimension, pos))
}

fn in_range(player: [f64; 3], block: [i32; 3]) -> bool {
    player
        .into_iter()
        .zip(block)
        .map(|(a, b)| (a - (f64::from(b) + 0.5)).powi(2))
        .sum::<f64>()
        <= 64.0
}

pub(crate) fn register(registrar: &mut dyn Registrar, context: &RegistrationContext) {
    let spark = registrar.particle_key("minecraft:happy_villager");
    // Older clients may decline the channel. Neither side replies on it.
    registrar
        .payload_handlers()
        .registrar("1")
        .optional()
        .play_to_client(
            PayloadId(CHANNEL.into()),
            Some(Arc::new(Receiver {
                spark,
                fixture: context.game_tests_enabled(),
            })),
        );
}

pub(crate) fn send(host: &mut dyn ServerHost, player: PlayerRef, dimension: &str, pos: [i32; 3]) {
    if let Some(bytes) = encode(dimension, pos) {
        // Do not fall back to the broadcast level particle API if the peer
        // does not support this optional packet.
        let _ = player.send_payload(host, &PayloadId(CHANNEL.into()), bytes);
    }
}

struct Receiver {
    spark: ParticleKey,
    fixture: bool,
}

impl IPayloadHandler for Receiver {
    fn handle(
        &self,
        bytes: PayloadBytes,
        context: &mut dyn IPayloadContext,
    ) -> Result<(), PayloadHandleError> {
        // An unrecognizable or stale cosmetic cue must not affect the session.
        let Some((dimension, pos)) = decode(&bytes.0) else {
            return Ok(());
        };
        let Ok(player) = context.player() else {
            return Ok(());
        };
        let Ok(host) = context.client_host() else {
            return Ok(());
        };
        if host.dimension() != dimension
            || !player
                .entity()
                .position(host)
                .is_some_and(|at| in_range(at, pos))
        {
            return Ok(());
        }
        let [x, y, z] = pos.map(f64::from);
        let options = ParticleOptions::simple(self.spark);
        let submitted = OFFSETS
            .into_iter()
            .filter(|[dx, dz]| {
                host.add_particle(&options, [x + dx, y + 1.05, z + dz], [0.0, 0.025, 0.0])
            })
            .count();
        if self.fixture {
            let line = format!(
                "Lootr first-claim cue {dimension} {} {} {} submitted {submitted}",
                pos[0], pos[1], pos[2]
            );
            #[cfg(not(target_arch = "wasm32"))]
            eprintln!("{line}");
            #[cfg(target_arch = "wasm32")]
            {
                // wasm32-unknown-unknown has no diagnostic stdout. Keep an
                // isolated, bounded receipt only when game-test mode is on.
                let path = crate::api::ConfigPath::new("qa-first-claim-cues.txt").unwrap();
                let files = host.data_files();
                let mut log = files.read(&path).unwrap_or_default();
                if log.len() + line.len() + 1 <= 4096 {
                    log.extend(line.as_bytes());
                    log.push(b'\n');
                    let _ = files.write(&path, &log);
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cue_contains_only_block_coordinates_and_dimension() {
        let pos = [i32::MIN, -48, i32::MAX];
        let data = encode("fixtures:other_floor", pos).unwrap();
        assert_eq!(data.0.len(), 12 + "fixtures:other_floor".len());
        assert_eq!(decode(&data.0), Some(("fixtures:other_floor", pos)));
        assert!(decode(&data.0[..12]).is_none());
        assert!(decode(&[0; 11]).is_none());
        assert!(decode(&[0; 12 + MAX_DIMENSION_BYTES + 1]).is_none());
        assert!(encode(&"x".repeat(MAX_DIMENSION_BYTES + 1), pos).is_none());
        let mut invalid = vec![0; 12];
        invalid.extend([0xff, 0xfe]);
        assert!(decode(&invalid).is_none());
        assert!(decode(&encode("Invalid:dimension", pos).unwrap().0).is_none());
        assert!(decode(&encode("overworld", pos).unwrap().0).is_none());
        assert!(decode(&encode("minecraft:", pos).unwrap().0).is_none());
    }

    #[test]
    fn stale_or_remote_position_is_not_near_enough_to_show_a_cue() {
        assert!(in_range([3.0, -50.0, 1.0], [1, -50, 1]));
        assert!(!in_range([20.0, -50.0, 1.0], [1, -50, 1]));
        assert!(!in_range([3.0, f64::NAN, 1.0], [1, -50, 1]));
    }
}
