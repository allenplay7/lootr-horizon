//! Optional owner-scoped particle cues, not shared world events.
use crate::api::{
    Config, ConfigFile, ConfigKind, IPayloadContext, IPayloadHandler, Identifier, ParticleKey,
    ParticleOptions, PayloadBytes, PayloadHandleError, PayloadId, PlayerRef, Registrar, ServerHost,
};
use std::sync::{
    Arc,
    atomic::{AtomicU8, Ordering},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cue {
    Unopened,
    Refresh,
    Decay,
}

impl Cue {
    fn channel(self) -> &'static str {
        match self {
            Self::Unopened => "lootr:unopened",
            Self::Refresh => "lootr:refresh_hint",
            Self::Decay => "lootr:decay_hint",
        }
    }

    fn bit(self) -> u8 {
        match self {
            Self::Unopened => 2,
            Self::Refresh => 4,
            Self::Decay => 8,
        }
    }
}
const MAX_DIMENSION_BYTES: usize = 128;
const CONFIG_FILE: &str = "lootr-client.conf";
const DEFAULT_CONFIG: &str =
    "unopened_particles = true\nrefresh_particles = true\ndecay_particles = true\n";

pub(crate) fn config() -> Config {
    Config::new("lootr", ConfigKind::Client, DEFAULT_CONFIG).file(CONFIG_FILE)
}

#[derive(Default)]
pub(crate) struct ClientCueSettings {
    muted: AtomicU8,
}

impl ClientCueSettings {
    pub(crate) fn apply(&self, config: &ConfigFile, initial: bool) {
        if config.mod_id == "lootr"
            && config.kind == ConfigKind::Client
            && config.file == CONFIG_FILE
        {
            self.apply_text(&config.text, initial);
        }
    }

    fn apply_text(&self, text: &str, initial: bool) {
        if let Some(mask) = parse_particles(text) {
            self.muted.store(mask, Ordering::Relaxed);
        } else if initial {
            self.muted.store(0, Ordering::Relaxed);
        }
    }

    fn visible_cue<'a>(&self, cue: Cue, bytes: &'a [u8]) -> Option<(&'a str, [i32; 3])> {
        if self.muted.load(Ordering::Relaxed) & cue.bit() != 0 {
            return None;
        }
        decode(bytes)
    }
}

fn parse_particles(text: &str) -> Option<u8> {
    let mut seen = 0;
    let mut muted = 0;
    for line in text.lines() {
        let line = line.split('#').next()?.trim();
        if line.is_empty() {
            continue;
        }
        let (key, value) = line.split_once('=')?;
        let bit = match key.trim() {
            "unopened_particles" => Cue::Unopened.bit(),
            "refresh_particles" => Cue::Refresh.bit(),
            "decay_particles" => Cue::Decay.bit(),
            _ => return None,
        };
        if seen & bit != 0 {
            return None;
        }
        seen |= bit;
        if !value.trim().parse::<bool>().ok()? {
            muted |= bit;
        }
    }
    Some(muted)
}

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

pub(crate) fn in_range(player: [f64; 3], block: [i32; 3]) -> bool {
    player
        .into_iter()
        .zip(block)
        .map(|(a, b)| (a - (f64::from(b) + 0.5)).powi(2))
        .sum::<f64>()
        <= 64.0
}

pub(crate) fn register(registrar: &mut dyn Registrar, settings: Arc<ClientCueSettings>) {
    for (cue, particle) in [
        (Cue::Unopened, "minecraft:enchant"),
        (Cue::Refresh, "minecraft:happy_villager"),
        (Cue::Decay, "minecraft:smoke"),
    ] {
        let spark = registrar.particle_key(particle);
        // Older clients may decline any channel. Neither side replies on it.
        registrar
            .payload_handlers()
            .registrar("1")
            .optional()
            .play_to_client(
                PayloadId(cue.channel().into()),
                Some(Arc::new(Receiver {
                    cue,
                    spark,
                    settings: Arc::clone(&settings),
                })),
            );
    }
}

pub(crate) fn send_cue(
    host: &mut dyn ServerHost,
    player: PlayerRef,
    dimension: &str,
    pos: [i32; 3],
    cue: Cue,
) {
    if let Some(bytes) = encode(dimension, pos) {
        // Do not fall back to a world broadcast if the peer declines this channel.
        let _ = player.send_payload(host, &PayloadId(cue.channel().into()), bytes);
    }
}

struct Receiver {
    cue: Cue,
    spark: ParticleKey,
    settings: Arc<ClientCueSettings>,
}

impl IPayloadHandler for Receiver {
    fn handle(
        &self,
        bytes: PayloadBytes,
        context: &mut dyn IPayloadContext,
    ) -> Result<(), PayloadHandleError> {
        // Local rendering preference only: the sender, wire format and
        // authoritative claim/advancement accounting do not change.
        let Some((dimension, pos)) = self.settings.visible_cue(self.cue, &bytes.0) else {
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
        // An ambient pulse is only cosmetic. If the locally loaded block
        // was removed or replaced during packet transit, discard the pulse.
        if !crate::ambient::is_holder(host, dimension, pos) {
            return Ok(());
        }
        let [x, y, z] = pos.map(f64::from);
        let options = ParticleOptions::simple(self.spark);
        let _ = host.add_particle(&options, [x + 0.5, y + 1.05, z + 0.5], [0.0, 0.025, 0.0]);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_is_inclusive_at_the_holder_center_and_spherical_in_three_axes() {
        let block = [-4, 100, -3];
        let [x, y, z] = crate::center(block);
        assert!(in_range([x + 8.0, y, z], block));
        assert!(in_range([x, y - 8.0, z], block));
        assert!(!in_range([x + 8.001, y, z], block));
        assert!(!in_range([x + 5.0, y + 5.0, z + 5.0], block));
    }

    #[test]
    fn per_cue_preferences_keep_the_last_valid_reload() {
        let pos = [1, 64, -5];
        let payload = encode("minecraft:overworld", pos).unwrap();
        let a = ClientCueSettings::default();
        let b = ClientCueSettings::default();
        let visible = Some(("minecraft:overworld", pos));
        a.apply_text("refresh_particles = false # quiet\r\n", true);
        assert_eq!(a.visible_cue(Cue::Refresh, &payload.0), None);
        assert_eq!(b.visible_cue(Cue::Refresh, &payload.0), visible);
        assert_eq!(a.visible_cue(Cue::Decay, &payload.0), visible);
        for invalid in [
            "refresh_particles=on",
            "decay_particles=false\ndecay_particles=true",
            "stranger=false",
        ] {
            a.apply_text(invalid, false);
            assert_eq!(a.visible_cue(Cue::Refresh, &payload.0), None);
        }
        a.apply_text(DEFAULT_CONFIG, false);
        assert_eq!(a.visible_cue(Cue::Refresh, &payload.0), visible);
    }

    #[test]
    fn payload_contains_only_signed_coordinates_and_a_canonical_dimension() {
        let dim = "minecraft:the_nether";
        let pos = [i32::MIN, -42, i32::MAX];
        let payload = encode(dim, pos).unwrap();
        assert_eq!(payload.0.len(), 12 + dim.len());
        assert_eq!(decode(&payload.0), Some((dim, pos)));
        for bad in [
            "nether",
            "Minecraft:the_nether",
            "minecraft:",
            ":nether",
            "a:x#other",
        ] {
            assert_eq!(decode(&encode(bad, pos).unwrap().0), None);
        }
        let mut invalid = vec![0; 12];
        invalid.extend([255]);
        assert_eq!(decode(&invalid), None);
        assert!(encode(&"x".repeat(MAX_DIMENSION_BYTES + 1), pos).is_none());
        assert_eq!(decode(&[0; 11]), None);
        assert!(!in_range([f64::NAN, 64.0, 0.0], [0, 64, 0]));
    }
}
