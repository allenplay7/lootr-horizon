use super::{OVERWORLD, api};

pub(super) const COMMAND: &str = "lootr-chunk-catalog";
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

pub(super) fn read(
    host: &dyn api::ServerHost,
    event: &api::RunModCommandEvent<'_>,
) -> Option<String> {
    if !host.game_tests_enabled()
        || !matches!(event.source, api::CommandSource::Console { .. })
        || event.source.permission().level() < 2
    {
        return None;
    }
    let Some(api::CommandArgumentValue::String(site)) = event.command.argument("fixture") else {
        return None;
    };
    let site = Site::select(site)?;
    let level = host.level(OVERWORLD)?;
    if level.dimension() != event.command.dimension
        || level.block(host, MARKER)?.id(host) != "minecraft:purple_wool"
    {
        return None;
    }
    let chunk = level.chunk_ref(host, site.position())?;
    let listed = level
        .loaded_chunks(host)
        .is_some_and(|list| list.iter().any(|entry| entry.pos() == site.position()));
    Some(report(
        site,
        chunk.loaded(host),
        listed,
        chunk.status(host).is_some(),
        chunk.forced(host),
    ))
}

fn report(site: Site, loaded: bool, listed: bool, status: bool, forced: Option<bool>) -> String {
    format!(
        "Lootr chunk catalog {} loaded={loaded} listed={listed} status={status} forced={forced:?}",
        site.label(),
    )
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
    fn neither_cold_sample_is_claimed_as_a_saved_chunk() {
        assert_eq!(
            report(Site::Saved, false, false, false, Some(false)),
            "Lootr chunk catalog saved loaded=false listed=false status=false forced=Some(false)",
        );
        assert_eq!(
            report(Site::Virgin, false, false, false, Some(false)),
            "Lootr chunk catalog virgin loaded=false listed=false status=false forced=Some(false)",
        );
        assert!(
            report(Site::Saved, false, false, false, None).ends_with("forced=None"),
            "an unavailable force flag is not an observed false"
        );
    }
}
