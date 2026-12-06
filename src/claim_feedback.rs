//! A cosmetic confirmation of a new personal claim, not a shared world event.
use crate::api::{
    Config, ConfigFile, ConfigKind, IPayloadContext, IPayloadHandler, Identifier, ParticleKey,
    ParticleOptions, PayloadBytes, PayloadHandleError, PayloadId, PlayerRef, Registrar,
    RegistrationContext, ServerHost,
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

const CHANNEL: &str = "lootr:first_claim";
const MAX_DIMENSION_BYTES: usize = 128;
const OFFSETS: [[f64; 2]; 4] = [[0.25, 0.25], [0.25, 0.75], [0.75, 0.25], [0.75, 0.75]];
const CONFIG_FILE: &str = "lootr-client.conf";
const DEFAULT_CONFIG: &str = "first_claim_particles = true\n";

pub(crate) fn config() -> Config {
    Config::new("lootr", ConfigKind::Client, DEFAULT_CONFIG).file(CONFIG_FILE)
}

#[derive(Default)]
pub(crate) struct ClientCueSettings {
    muted: AtomicBool,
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
        if let Some(enabled) = parse_particles(text) {
            self.muted.store(!enabled, Ordering::Relaxed);
        } else if initial {
            self.muted.store(false, Ordering::Relaxed);
        }
    }

    fn visible_cue<'a>(&self, bytes: &'a [u8]) -> Option<(&'a str, [i32; 3])> {
        if self.muted.load(Ordering::Relaxed) {
            return None;
        }
        decode(bytes)
    }
}

fn parse_particles(text: &str) -> Option<bool> {
    let mut enabled = None;
    for line in text.lines() {
        let line = line.split('#').next()?.trim();
        if line.is_empty() {
            continue;
        }
        let (key, value) = line.split_once('=')?;
        if key.trim() != "first_claim_particles" || enabled.is_some() {
            return None;
        }
        enabled = Some(value.trim().parse::<bool>().ok()?);
    }
    Some(enabled.unwrap_or(true))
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

fn in_range(player: [f64; 3], block: [i32; 3]) -> bool {
    player
        .into_iter()
        .zip(block)
        .map(|(a, b)| (a - (f64::from(b) + 0.5)).powi(2))
        .sum::<f64>()
        <= 64.0
}

pub(crate) fn register(
    registrar: &mut dyn Registrar,
    context: &RegistrationContext,
    settings: Arc<ClientCueSettings>,
) {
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
                settings,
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
        let Some((dimension, pos)) = self.settings.visible_cue(&bytes.0) else {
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
    fn client_preference_is_independent_and_keeps_the_last_valid_reload() {
        let pos = [1, 64, -5];
        let cue = encode("minecraft:overworld", pos).unwrap();
        let a = ClientCueSettings::default();
        let b = ClientCueSettings::default();
        let visible = Some(("minecraft:overworld", pos));
        assert_eq!(a.visible_cue(&cue.0), visible);
        a.apply_text("first_claim_particles = false # quiet\r\n", true);
        assert_eq!(a.visible_cue(&cue.0), None);
        assert_eq!(b.visible_cue(&cue.0), visible);
        for malformed in [
            "first_claim_particles = on",
            "first_claim_particles = true\nfirst_claim_particles = false",
            "timer_notify_ticks = 0",
            "first_claim_particles",
        ] {
            a.apply_text(malformed, false);
            assert_eq!(a.visible_cue(&cue.0), None, "{malformed}");
        }
        a.apply_text(DEFAULT_CONFIG, false);
        assert_eq!(a.visible_cue(&cue.0), visible);
        assert_eq!(a.visible_cue(&[0; 9]), None);
        a.apply_text("first_claim_particles = false", false);
        a.apply_text("invalid", true);
        assert_eq!(a.visible_cue(&cue.0), visible);
        assert_eq!(parse_particles("# Default only\n"), Some(true));
    }

    #[test]
    fn config_hooks_update_only_the_receivers_client_config() {
        use crate::api::{self, Hooks, HostSide, testing::FakeHost};

        let lootr = crate::Lootr::default();
        let receiver_settings = Arc::clone(&lootr.client_cues);
        let cue = encode("minecraft:overworld", [0, 64, 0]).unwrap();
        let mut client = FakeHost::new();
        let config_file = |mod_id: &str, kind, file: &str, text: &str| -> ConfigFile {
            api::__private::built::ConfigFile {
                mod_id: mod_id.into(),
                kind,
                file: file.into(),
                text: text.into(),
            }
            .into()
        };

        let mut registrations = Vec::new();
        lootr.register_configs(
            HostSide::Client(&mut client),
            &mut api::RegisterConfigsEvent {
                configs: &mut registrations,
            },
        );
        assert_eq!(
            registrations
                .iter()
                .filter(|spec| spec.kind == ConfigKind::Client)
                .count(),
            1
        );
        assert!(registrations.contains(&config()));

        let disabled = config_file(
            "lootr",
            ConfigKind::Client,
            CONFIG_FILE,
            "first_claim_particles = false",
        );
        lootr.config_loading(
            HostSide::Server(&mut client),
            &mut api::ConfigLoadingEvent { config: &disabled },
        );
        assert!(receiver_settings.visible_cue(&cue.0).is_some());
        lootr.config_loading(
            HostSide::Client(&mut client),
            &mut api::ConfigLoadingEvent { config: &disabled },
        );
        assert!(receiver_settings.visible_cue(&cue.0).is_none());

        for (id, kind, file) in [
            ("lootr", ConfigKind::Server, CONFIG_FILE),
            ("another_mod", ConfigKind::Client, CONFIG_FILE),
            ("lootr", ConfigKind::Client, "another-client.conf"),
        ] {
            let other = config_file(id, kind, file, DEFAULT_CONFIG);
            lootr.config_reloading(
                HostSide::Client(&mut client),
                &mut api::ConfigReloadingEvent { config: &other },
            );
            assert!(receiver_settings.visible_cue(&cue.0).is_none());
        }
        let enabled = config_file("lootr", ConfigKind::Client, CONFIG_FILE, DEFAULT_CONFIG);
        lootr.config_reloading(
            HostSide::Client(&mut client),
            &mut api::ConfigReloadingEvent { config: &enabled },
        );
        assert!(receiver_settings.visible_cue(&cue.0).is_some());
    }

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
