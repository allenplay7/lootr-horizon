use super::{OVERWORLD, api};
use std::sync::Mutex;

pub(super) const COMMAND: &str = "lootr-chunk-catalog";
const CONTROLLER: &str = "catalog_fixture";
const MARKER: [i32; 3] = [30, 150, 30];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Site {
    Saved,
    Virgin,
}

impl Site {
    fn select(name: &str) -> Option<Self> {
        match name {
            "saved" => Some(Self::Saved),
            "virgin" => Some(Self::Virgin),
            _ => None,
        }
    }

    fn from_position(at: [i32; 2]) -> Option<Self> {
        [Self::Saved, Self::Virgin]
            .into_iter()
            .find(|site| site.position() == at)
    }

    fn position(self) -> [i32; 2] {
        match self {
            Self::Saved => [128, 128],
            Self::Virgin => [160, 160],
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Saved => "saved",
            Self::Virgin => "virgin",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Action {
    Read,
    Transient { operation: u128, hold: bool },
}

impl Action {
    fn select(word: &str) -> Option<Self> {
        let (operation, hold) = match word {
            "status" => return Some(Self::Read),
            "hold-one" => (1, true),
            "hold-two" => (2, true),
            "drop-one" => (1, false),
            "drop-two" => (2, false),
            _ => return None,
        };
        Some(Self::Transient { operation, hold })
    }
}

#[derive(Default)]
pub(super) struct Catalog {
    controller: Mutex<Option<api::TicketController>>,
}

impl Catalog {
    pub(super) fn register(&self, r: &mut dyn api::Registrar) {
        let controller = r.register_ticket_controller(CONTROLLER, false);
        *self.controller.lock().unwrap() = Some(controller);
    }

    fn input(event: &api::RunModCommandEvent<'_>) -> Option<(Site, Action)> {
        let (
            Some(api::CommandArgumentValue::String(site)),
            Some(api::CommandArgumentValue::String(action)),
        ) = (
            event.command.argument("fixture"),
            event.command.argument("action"),
        )
        else {
            return None;
        };
        Some((Site::select(site)?, Action::select(action)?))
    }

    pub(super) fn run(
        &self,
        host: &mut dyn api::ServerHost,
        event: &api::RunModCommandEvent<'_>,
    ) -> Option<String> {
        if !host.game_tests_enabled()
            || !matches!(event.source, api::CommandSource::Console { .. })
            || event.source.permission().level() < 2
        {
            return None;
        }
        let (site, action) = Self::input(event)?;
        let level = host.level(OVERWORLD)?;
        if level.dimension() != event.command.dimension
            || level.block(host, MARKER)?.id(host) != "minecraft:purple_wool"
        {
            return None;
        }
        let chunk = level.chunk_ref(host, site.position())?;
        let controller = *self.controller.lock().unwrap();
        let before = chunk.loaded(host);
        let changed = match action {
            Action::Read => false,
            Action::Transient { operation, hold } => controller
                .is_some_and(|key| chunk.set_transient_forced(host, key, operation, hold, false)),
        };
        let active = controller.is_some_and(|key| level.mod_forced_chunks(host, key).is_some());
        let persisted = controller
            .and_then(|key| level.mod_forced_chunks(host, key))
            .is_some_and(|tickets| tickets.iter().any(|(_, at, _)| *at == site.position()));
        let listed = level
            .loaded_chunks(host)
            .is_some_and(|list| list.iter().any(|entry| entry.pos() == site.position()));
        Some(format!(
            "Lootr chunk catalog {} before={before} loaded={} listed={listed} status={} forced={:?} controller={active} persistent={persisted} changed={changed}",
            site.label(),
            chunk.loaded(host),
            chunk.status(host).is_some(),
            chunk.forced(host),
        ))
    }
}

pub(super) fn lifecycle(dimension: &str, at: [i32; 2], new: Option<bool>) -> Option<String> {
    if dimension != OVERWORLD {
        return None;
    }
    let site = Site::from_position(at)?;
    Some(match new {
        Some(new) => format!("Lootr chunk catalog load {} new={new}", site.label()),
        None => format!("Lootr chunk catalog unload {}", site.label()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogue_never_accepts_arbitrary_chunk_coordinates_or_other_dimensions() {
        assert_eq!(Site::select("saved"), Some(Site::Saved));
        assert_eq!(Site::select("virgin"), Some(Site::Virgin));
        assert_eq!(Site::select("128 128"), None);
        assert_eq!(
            lifecycle(OVERWORLD, [128, 128], Some(false)).as_deref(),
            Some("Lootr chunk catalog load saved new=false")
        );
        assert_eq!(
            lifecycle(OVERWORLD, [160, 160], Some(true)).as_deref(),
            Some("Lootr chunk catalog load virgin new=true")
        );
        assert_eq!(
            lifecycle(OVERWORLD, [160, 160], None).as_deref(),
            Some("Lootr chunk catalog unload virgin")
        );
        assert_eq!(lifecycle(OVERWORLD, [129, 128], Some(false)), None);
        assert_eq!(
            lifecycle("minecraft:the_nether", [128, 128], Some(false)),
            None
        );
    }

    #[test]
    fn only_named_runtime_operations_are_available() {
        assert_eq!(Action::select("status"), Some(Action::Read));
        assert_eq!(
            Action::select("hold-one"),
            Some(Action::Transient {
                operation: 1,
                hold: true
            })
        );
        assert_eq!(
            Action::select("drop-one"),
            Some(Action::Transient {
                operation: 1,
                hold: false
            })
        );
        assert_eq!(
            Action::select("hold-two"),
            Some(Action::Transient {
                operation: 2,
                hold: true
            })
        );
        assert_eq!(
            Action::select("drop-two"),
            Some(Action::Transient {
                operation: 2,
                hold: false
            })
        );
        assert_eq!(Action::select("forceload"), None);
    }
}
