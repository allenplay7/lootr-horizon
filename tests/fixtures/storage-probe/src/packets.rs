//! Observe accepted chunk and update tags on the remote fixture client.
//! A control tag proves the callback actually ran on both packet routes.
use api::{
    BlockEntityDataReceivedEvent, BlockEntityDataSource, BlockEntityPart,
    BlockEntityUpdateTagEvent, BlockPart, ClientHost, Compound, Registrar, Tag,
};
use mod_api as api;
use std::sync::{Arc, Mutex};

pub(crate) const CONTROL: &str = "lootr_storage_probe:sync_control";
const CANARY: &str = "storage_probe_marker";

#[derive(Clone, Copy, Default)]
pub(crate) struct Evidence {
    control_chunk: bool,
    control_update: bool,
    nonempty_lootr_tag: bool,
    malformed_control: bool,
}

impl Evidence {
    fn observe(&mut self, control: bool, source: BlockEntityDataSource, tag: &Compound) {
        if !control {
            self.nonempty_lootr_tag |= !tag.is_empty();
        } else if tag.len() == 1 && tag.get(&CANARY.into()) == Some(&Tag::Byte(1)) {
            match source {
                BlockEntityDataSource::Chunk => self.control_chunk = true,
                BlockEntityDataSource::UpdatePacket => self.control_update = true,
            }
        } else {
            self.malformed_control = true;
        }
    }

    pub(crate) fn report(self) -> &'static str {
        if self.nonempty_lootr_tag {
            "FAIL: accepted a nonempty Lootr block-entity tag"
        } else if self.malformed_control {
            "FAIL: sync control received an unexpected tag"
        } else if self.control_chunk && self.control_update {
            "PASS: both control routes observed; no nonempty Lootr tags observed"
        } else {
            "INCONCLUSIVE: still need both control packet routes"
        }
    }
}

pub(crate) type Shared = Arc<Mutex<Evidence>>;

struct Control(Shared);

#[api::horizon_part]
impl BlockPart for Control {}

#[api::horizon_part]
impl BlockEntityPart for Control {
    fn block_entity_update_tag(&self, _: &mut BlockEntityUpdateTagEvent<'_>) -> Option<Compound> {
        Some(Compound::from([(CANARY.into(), Tag::Byte(1))]))
    }

    fn block_entity_data_received(
        &self,
        _: &dyn ClientHost,
        event: &mut BlockEntityDataReceivedEvent<'_>,
    ) {
        self.0
            .lock()
            .unwrap()
            .observe(true, event.source, event.tag);
    }
}

struct LootrObserver(Shared);

#[api::horizon_part]
impl BlockPart for LootrObserver {}

#[api::horizon_part]
impl BlockEntityPart for LootrObserver {
    fn block_entity_data_received(
        &self,
        _: &dyn ClientHost,
        event: &mut BlockEntityDataReceivedEvent<'_>,
    ) {
        self.0
            .lock()
            .unwrap()
            .observe(false, event.source, event.tag);
    }
}

pub(crate) fn register(registrar: &mut dyn Registrar, seen: &Shared) {
    let lootr = registrar.block_entity_type_key("lootr:personal_loot");
    registrar
        .block_entity_part(&lootr, LootrObserver(Arc::clone(seen)))
        .expect("attach read-only Lootr client observer");
    let control = registrar
        .block_entity_type("sync_control")
        .blocks(&[CONTROL])
        .build();
    registrar
        .block_entity_part(&control, Control(Arc::clone(seen)))
        .expect("attach fixture sync control");
}

#[cfg(test)]
mod tests {
    use super::*;
    use BlockEntityDataSource::{Chunk, UpdatePacket};

    #[test]
    fn needs_both_control_routes_and_detects_lootr_tags_without_retaining_them() {
        let mut evidence = Evidence::default();
        let empty = Compound::new();
        let canary = Compound::from([(CANARY.into(), Tag::Byte(1))]);
        evidence.observe(false, UpdatePacket, &empty);
        evidence.observe(true, Chunk, &canary);
        assert!(evidence.report().starts_with("INCONCLUSIVE"));
        evidence.observe(true, UpdatePacket, &canary);
        assert!(evidence.report().starts_with("PASS"));
        evidence.observe(
            false,
            Chunk,
            &Compound::from([("unknown_future_field".into(), Tag::Byte(1))]),
        );
        evidence.observe(false, UpdatePacket, &empty);
        assert!(evidence.report().starts_with("FAIL"));
    }

    #[test]
    fn a_missing_or_malformed_canary_cannot_pass() {
        let mut evidence = Evidence::default();
        evidence.observe(true, UpdatePacket, &Compound::new());
        assert!(evidence.report().starts_with("FAIL"));
    }
}
