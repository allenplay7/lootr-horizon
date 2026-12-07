//! Optional owner-scoped particle cues, not shared world events.
use crate::api::{
    Config, ConfigFile, ConfigKind, IPayloadContext, IPayloadHandler, Identifier, ParticleKey,
    ParticleOptions, PayloadBytes, PayloadHandleError, PayloadId, PlayerRef, Registrar,
    RegistrationContext, ServerHost,
};
use std::sync::{
    Arc,
    atomic::{AtomicU8, Ordering},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cue {
    FirstClaim,
    Unopened,
    Refresh,
    Decay,
}

impl Cue {
    fn channel(self) -> &'static str {
        match self {
            Self::FirstClaim => "lootr:first_claim",
            Self::Unopened => "lootr:unopened",
            Self::Refresh => "lootr:refresh_hint",
            Self::Decay => "lootr:decay_hint",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::FirstClaim => "first-claim",
            Self::Unopened => "unopened",
            Self::Refresh => "refresh-hint",
            Self::Decay => "decay-hint",
        }
    }

    fn bit(self) -> u8 {
        match self {
            Self::FirstClaim => 1,
            Self::Unopened => 2,
            Self::Refresh => 4,
            Self::Decay => 8,
        }
    }
}
const MAX_DIMENSION_BYTES: usize = 128;
const OFFSETS: [[f64; 2]; 4] = [[0.25, 0.25], [0.25, 0.75], [0.75, 0.25], [0.75, 0.75]];
const CONFIG_FILE: &str = "lootr-client.conf";
const DEFAULT_CONFIG: &str = "first_claim_particles = true\nunopened_particles = true\nrefresh_particles = true\ndecay_particles = true\n";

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
            "first_claim_particles" => Cue::FirstClaim.bit(),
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

pub(crate) fn register(
    registrar: &mut dyn Registrar,
    context: &RegistrationContext,
    settings: Arc<ClientCueSettings>,
) {
    for (cue, particle) in [
        (Cue::FirstClaim, "minecraft:happy_villager"),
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
                    fixture: context.game_tests_enabled(),
                    settings: Arc::clone(&settings),
                })),
            );
    }
}

pub(crate) fn send(host: &mut dyn ServerHost, player: PlayerRef, dimension: &str, pos: [i32; 3]) {
    send_cue(host, player, dimension, pos, Cue::FirstClaim);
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
        if self.cue != Cue::FirstClaim && !crate::ambient::is_holder(host, dimension, pos) {
            return Ok(());
        }
        let [x, y, z] = pos.map(f64::from);
        let options = ParticleOptions::simple(self.spark);
        let offsets: &[[f64; 2]] = if self.cue != Cue::FirstClaim {
            &[[0.5, 0.5]]
        } else {
            &OFFSETS
        };
        let submitted = offsets
            .iter()
            .copied()
            .filter(|[dx, dz]| {
                host.add_particle(&options, [x + dx, y + 1.05, z + dz], [0.0, 0.025, 0.0])
            })
            .count();
        if self.fixture {
            let line = format!(
                "Lootr {} cue {dimension} {} {} {} submitted {submitted}",
                self.cue.label(),
                pos[0],
                pos[1],
                pos[2]
            );
            #[cfg(not(target_arch = "wasm32"))]
            eprintln!("{line}");
            #[cfg(target_arch = "wasm32")]
            {
                // wasm32-unknown-unknown has no diagnostic stdout. Keep an
                // isolated, bounded receipt only when game-test mode is on.
                let path = crate::api::ConfigPath::new(match self.cue {
                    Cue::FirstClaim => "qa-first-claim-cues.txt",
                    Cue::Unopened => "qa-unopened-cues.txt",
                    Cue::Refresh => "qa-refresh-hint-cues.txt",
                    Cue::Decay => "qa-decay-hint-cues.txt",
                })
                .unwrap();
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
        assert_eq!(a.visible_cue(Cue::FirstClaim, &cue.0), visible);
        a.apply_text("first_claim_particles = false # quiet\r\n", true);
        assert_eq!(a.visible_cue(Cue::FirstClaim, &cue.0), None);
        assert_eq!(b.visible_cue(Cue::FirstClaim, &cue.0), visible);
        for malformed in [
            "first_claim_particles = on",
            "first_claim_particles = true\nfirst_claim_particles = false",
            "timer_notify_ticks = 0",
            "first_claim_particles",
        ] {
            a.apply_text(malformed, false);
            assert_eq!(a.visible_cue(Cue::FirstClaim, &cue.0), None, "{malformed}");
        }
        a.apply_text(DEFAULT_CONFIG, false);
        assert_eq!(a.visible_cue(Cue::FirstClaim, &cue.0), visible);
        assert_eq!(a.visible_cue(Cue::FirstClaim, &[0; 9]), None);
        a.apply_text("first_claim_particles = false", false);
        a.apply_text("invalid", true);
        assert_eq!(a.visible_cue(Cue::FirstClaim, &cue.0), visible);
        assert_eq!(parse_particles("# Default only\n"), Some(0));
    }

    #[test]
    fn unopened_preference_is_independent_and_keeps_first_claim_wire_contract() {
        let settings = ClientCueSettings::default();
        let cue = encode("minecraft:overworld", [7, 70, -1]).unwrap();
        settings.apply_text("unopened_particles = false", true);
        assert!(settings.visible_cue(Cue::FirstClaim, &cue.0).is_some());
        assert!(settings.visible_cue(Cue::Unopened, &cue.0).is_none());
        settings.apply_text(
            "unopened_particles = true\nunopened_particles = false",
            false,
        );
        assert!(settings.visible_cue(Cue::Unopened, &cue.0).is_none());
        settings.apply_text(
            "first_claim_particles = false\nunopened_particles = true",
            false,
        );
        assert!(settings.visible_cue(Cue::FirstClaim, &cue.0).is_none());
        assert!(settings.visible_cue(Cue::Unopened, &cue.0).is_some());
        assert_eq!(Cue::FirstClaim.channel(), "lootr:first_claim");
        assert_eq!(Cue::Unopened.channel(), "lootr:unopened");
    }

    #[test]
    fn timer_particle_preferences_do_not_change_existing_channels_or_each_other() {
        let settings = ClientCueSettings::default();
        let packet = encode("minecraft:overworld", [7, 68, -2]).unwrap();
        settings.apply_text("refresh_particles = false\ndecay_particles = true", true);
        assert!(settings.visible_cue(Cue::Refresh, &packet.0).is_none());
        assert!(settings.visible_cue(Cue::Decay, &packet.0).is_some());
        assert!(settings.visible_cue(Cue::FirstClaim, &packet.0).is_some());
        assert!(settings.visible_cue(Cue::Unopened, &packet.0).is_some());
        settings.apply_text("refresh_particles = true\ndecay_particles = false", false);
        assert!(settings.visible_cue(Cue::Refresh, &packet.0).is_some());
        assert!(settings.visible_cue(Cue::Decay, &packet.0).is_none());
        settings.apply_text("refresh_particles = true\ndecay_particles = unknown", false);
        assert!(settings.visible_cue(Cue::Refresh, &packet.0).is_some());
        assert!(settings.visible_cue(Cue::Decay, &packet.0).is_none());
        assert_eq!(Cue::FirstClaim.channel(), "lootr:first_claim");
        assert_eq!(Cue::Unopened.channel(), "lootr:unopened");
        assert_ne!(Cue::Refresh.channel(), Cue::Decay.channel());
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
        assert!(
            receiver_settings
                .visible_cue(Cue::FirstClaim, &cue.0)
                .is_some()
        );
        lootr.config_loading(
            HostSide::Client(&mut client),
            &mut api::ConfigLoadingEvent { config: &disabled },
        );
        assert!(
            receiver_settings
                .visible_cue(Cue::FirstClaim, &cue.0)
                .is_none()
        );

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
            assert!(
                receiver_settings
                    .visible_cue(Cue::FirstClaim, &cue.0)
                    .is_none()
            );
        }
        let enabled = config_file("lootr", ConfigKind::Client, CONFIG_FILE, DEFAULT_CONFIG);
        lootr.config_reloading(
            HostSide::Client(&mut client),
            &mut api::ConfigReloadingEvent { config: &enabled },
        );
        assert!(
            receiver_settings
                .visible_cue(Cue::FirstClaim, &cue.0)
                .is_some()
        );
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
