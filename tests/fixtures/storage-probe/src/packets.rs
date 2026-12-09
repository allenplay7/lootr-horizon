//! Observe accepted chunk and update tags on the remote fixture client.
//! A control tag proves the callback actually ran on both packet routes.
use api::{
    BlockEntityDataReceivedEvent, BlockEntityDataSource, BlockEntityPart, BlockEntityRef,
    BlockEntityUpdateTagEvent, BlockPart, ClientHost, Compound, LevelRef, Registrar, Tag,
};
use mod_api as api;
use std::sync::{Arc, Mutex};

pub(crate) const CONTROL: &str = "lootr_storage_probe:sync_control";
const LOOTR_ENTITY: &str = "lootr:personal_loot";
const CANARY: &str = "storage_probe_marker";
const LOOK_TOKEN: &str = "lootr_look_token";

#[derive(PartialEq, Eq)]
enum TargetTag {
    Empty,
    OpaqueToken,
    Unexpected,
}

fn target_tag(tag: &Compound) -> TargetTag {
    if tag.is_empty() {
        TargetTag::Empty
    } else if tag.len() == 1
        && matches!(tag.get(&LOOK_TOKEN.into()), Some(Tag::Long(token)) if *token > 0)
    {
        TargetTag::OpaqueToken
    } else {
        TargetTag::Unexpected
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Scope {
    level: LevelRef,
    control: [i32; 3],
    target: [i32; 3],
}

fn chunk([x, _, z]: [i32; 3]) -> [i32; 2] {
    [x.div_euclid(16), z.div_euclid(16)]
}

impl Scope {
    pub(crate) fn new(level: LevelRef, [control, target]: [[i32; 3]; 2]) -> Option<Self> {
        (control != target && chunk(control) == chunk(target)).then_some(Self {
            level,
            control,
            target,
        })
    }

    pub(crate) fn still_unloaded(self, host: &dyn ClientHost) -> bool {
        !self.level.is_loaded(host, self.control) && !self.level.is_loaded(host, self.target)
    }

    pub(crate) fn matches_chunk(self, level: LevelRef, at: [i32; 2]) -> bool {
        self.level == level && chunk(self.control) == at
    }

    pub(crate) fn visible(
        self,
        host: &dyn ClientHost,
        level: LevelRef,
    ) -> Option<(BlockEntityRef, BlockEntityRef)> {
        if self.level != level {
            return None;
        }
        let block = level.block(host, self.control)?;
        if block.id(host) != CONTROL {
            return None;
        }
        let block = level.block(host, self.target)?;
        if super::expectation(&block.id(host)) != Some(super::Expected::Private) {
            return None;
        }
        let target = host.block_entity(level, self.target)?;
        if target.kind(host)?.id(host) != LOOTR_ENTITY {
            return None;
        }
        Some((host.block_entity(level, self.control)?, target))
    }
}

#[derive(Clone, Copy)]
struct Site {
    level: LevelRef,
    pos: [i32; 3],
    entity: BlockEntityRef,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Evidence {
    pub(crate) scope: Option<Scope>,
    control_chunk: Option<BlockEntityRef>,
    control_update: bool,
    target_at_load: Option<BlockEntityRef>,
    pending_chunk_token: Option<BlockEntityRef>,
    target_chunk_token: bool,
    unexpected_lootr_tag: bool,
    malformed_control: bool,
    appearance: super::appearance::Receipts,
}

impl Evidence {
    pub(crate) fn observe_appearance(&mut self, level: LevelRef, bytes: &[u8]) {
        if let Some(scope) = self.scope.filter(|scope| scope.level == level) {
            self.appearance
                .observe(bytes, level.dimension_id(), scope.target);
        }
    }

    pub(crate) fn appearance_report(self, level: Option<LevelRef>) -> &'static str {
        if self.scope.is_some_and(|scope| Some(scope.level) == level) {
            self.appearance.report()
        } else {
            "INCONCLUSIVE: arm the appearance probe in the current remote level first"
        }
    }

    pub(crate) fn armed(scope: Scope) -> Self {
        Self {
            scope: Some(scope),
            ..Self::default()
        }
    }

    fn observe(
        &mut self,
        control: bool,
        site: Site,
        source: BlockEntityDataSource,
        tag: &Compound,
    ) {
        let Some(scope) = self.scope else { return };
        if site.level != scope.level
            || site.pos != if control { scope.control } else { scope.target }
        {
            return;
        }
        if !control {
            let policy = target_tag(tag);
            self.unexpected_lootr_tag |= policy == TargetTag::Unexpected;
            if source == BlockEntityDataSource::Chunk {
                self.pending_chunk_token =
                    (policy == TargetTag::OpaqueToken).then_some(site.entity);
            }
        } else if tag.len() == 1 && tag.get(&CANARY.into()) == Some(&Tag::Byte(1)) {
            match source {
                BlockEntityDataSource::Chunk => {
                    self.control_chunk = Some(site.entity);
                    self.control_update = false;
                    self.target_at_load = None;
                }
                BlockEntityDataSource::UpdatePacket => {
                    self.control_update |= self.control_chunk == Some(site.entity);
                }
            }
        } else {
            self.malformed_control = true;
        }
    }

    pub(crate) fn after_chunk(&mut self, visible: Option<(BlockEntityRef, BlockEntityRef)>) {
        self.target_at_load = visible
            .filter(|(control, _)| Some(*control) == self.control_chunk)
            .map(|(_, target)| target);
        self.target_chunk_token = self
            .pending_chunk_token
            .take()
            .is_some_and(|entity| Some(entity) == self.target_at_load);
    }

    pub(crate) fn report(self, visible: Option<(BlockEntityRef, BlockEntityRef)>) -> &'static str {
        if self.unexpected_lootr_tag {
            "FAIL: accepted a Lootr block-entity tag outside the public allowlist"
        } else if self.malformed_control {
            "FAIL: sync control received an unexpected tag"
        } else if self.scope.is_none() {
            "INCONCLUSIVE: arm the probe for one disposable target first"
        } else if self.control_update
            && visible.is_some_and(|(control, target)| {
                Some(control) == self.control_chunk && Some(target) == self.target_at_load
            })
        {
            if self.target_chunk_token {
                "PASS: scoped chunk and control update verified; opaque target chunk token observed"
            } else {
                "PASS: scoped chunk and control update verified; no target chunk token observed"
            }
        } else {
            "INCONCLUSIVE: need the target and control in one guest chunk load and a control update"
        }
    }
}

pub(crate) type Shared = Arc<Mutex<Evidence>>;

fn observe(
    shared: &Shared,
    host: &dyn ClientHost,
    event: &BlockEntityDataReceivedEvent<'_>,
    control: bool,
) {
    let (Some(level), Some(pos)) = (event.entity.level(host), event.entity.position(host)) else {
        return;
    };
    let site = Site {
        level,
        pos,
        entity: event.entity,
    };
    shared
        .lock()
        .unwrap()
        .observe(control, site, event.source, event.tag);
}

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
        host: &dyn ClientHost,
        event: &mut BlockEntityDataReceivedEvent<'_>,
    ) {
        observe(&self.0, host, event, true);
    }
}

struct LootrObserver(Shared);

#[api::horizon_part]
impl BlockPart for LootrObserver {}

#[api::horizon_part]
impl BlockEntityPart for LootrObserver {
    fn block_entity_data_received(
        &self,
        host: &dyn ClientHost,
        event: &mut BlockEntityDataReceivedEvent<'_>,
    ) {
        observe(&self.0, host, event, false);
    }
}

pub(crate) fn register(registrar: &mut dyn Registrar, seen: &Shared) {
    let lootr = registrar.block_entity_type_key(LOOTR_ENTITY);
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
    use api::{prelude::BlockEntitiesHost, testing::FakeHost};

    fn fixture() -> (Evidence, Site, Site, Site) {
        let mut host = FakeHost::new();
        let level = host.level.level();
        let mut site = |pos| {
            host.level.block_entity(pos);
            Site {
                level,
                pos,
                entity: host.block_entity(level, pos).unwrap(),
            }
        };
        let control = site([-8, 80, 4]);
        let target = site([-6, 80, 4]);
        let unrelated = site([16, 80, 4]);
        let scope = Scope::new(level, [control.pos, target.pos]).unwrap();
        assert!(scope.matches_chunk(level, [-1, 0]));
        assert!(!scope.matches_chunk(level, [0, 0]));
        assert!(Scope::new(level, [control.pos; 2]).is_none());
        assert!(Scope::new(level, [control.pos, unrelated.pos]).is_none());
        (Evidence::armed(scope), control, target, unrelated)
    }

    fn canary() -> Compound {
        Compound::from([(CANARY.into(), Tag::Byte(1))])
    }

    #[test]
    fn needs_both_control_routes_and_detects_lootr_tags_without_retaining_them() {
        let (mut evidence, control, target, _) = fixture();
        let visible = Some((control.entity, target.entity));
        let empty = Compound::new();
        evidence.observe(false, target, UpdatePacket, &empty);
        evidence.observe(true, control, Chunk, &canary());
        evidence.after_chunk(visible);
        assert!(evidence.report(visible).starts_with("INCONCLUSIVE"));
        evidence.observe(true, control, UpdatePacket, &canary());
        assert!(
            evidence
                .report(visible)
                .ends_with("no target chunk token observed")
        );
        evidence.observe(
            false,
            target,
            Chunk,
            &Compound::from([("unknown_future_field".into(), Tag::Byte(1))]),
        );
        evidence.observe(false, target, UpdatePacket, &empty);
        assert!(evidence.report(visible).starts_with("FAIL"));
    }

    #[test]
    fn only_the_positive_single_long_is_allowed_on_either_route() {
        let (armed, control, target, _) = fixture();
        let visible = Some((control.entity, target.entity));
        let token = Compound::from([(LOOK_TOKEN.into(), Tag::Long(i64::MAX))]);
        assert!(target_tag(&Compound::new()) == TargetTag::Empty);

        for source in [Chunk, UpdatePacket] {
            let mut evidence = armed;
            evidence.observe(true, control, Chunk, &canary());
            evidence.observe(false, target, source, &token);
            evidence.after_chunk(visible);
            evidence.observe(true, control, UpdatePacket, &canary());
            assert!(evidence.report(visible).starts_with("PASS"));
            assert_eq!(
                evidence
                    .report(visible)
                    .ends_with("opaque target chunk token observed"),
                matches!(source, Chunk)
            );

            for value in [Tag::Long(0), Tag::Long(-1), Tag::Int(1)] {
                let mut rejected = evidence;
                rejected.observe(
                    false,
                    target,
                    source,
                    &Compound::from([(LOOK_TOKEN.into(), value)]),
                );
                assert!(rejected.report(visible).starts_with("FAIL"));
            }
            let mut mixed = token.clone();
            mixed.insert("lootr_table_seed".into(), Tag::Long(123));
            evidence.observe(false, target, source, &mixed);
            evidence.observe(false, target, source, &token);
            assert!(evidence.report(visible).starts_with("FAIL"));
        }
    }

    #[test]
    fn token_receipt_needs_the_scoped_target_in_this_chunk_load() {
        let (mut evidence, control, target, unrelated) = fixture();
        let visible = Some((control.entity, target.entity));
        let replacement = Site {
            entity: unrelated.entity,
            ..target
        };
        let token = Compound::from([(LOOK_TOKEN.into(), Tag::Long(1))]);
        evidence.observe(false, replacement, Chunk, &token);
        evidence.observe(true, control, Chunk, &canary());
        evidence.after_chunk(visible);
        evidence.observe(true, control, UpdatePacket, &canary());
        assert!(
            evidence
                .report(visible)
                .ends_with("no target chunk token observed")
        );

        evidence.observe(false, target, Chunk, &token);
        evidence.after_chunk(visible);
        assert!(
            evidence
                .report(visible)
                .ends_with("opaque target chunk token observed")
        );
        evidence.after_chunk(visible);
        assert!(
            evidence
                .report(visible)
                .ends_with("no target chunk token observed")
        );
    }

    #[test]
    fn another_control_or_a_missing_target_at_chunk_load_cannot_pass() {
        let (mut evidence, control, target, unrelated) = fixture();
        let visible = Some((control.entity, target.entity));
        evidence.observe(true, unrelated, Chunk, &canary());
        evidence.observe(true, unrelated, UpdatePacket, &canary());
        evidence.after_chunk(visible);
        assert!(evidence.report(visible).starts_with("INCONCLUSIVE"));

        evidence.observe(true, control, Chunk, &canary());
        evidence.after_chunk(None);
        evidence.observe(true, control, UpdatePacket, &canary());
        assert!(evidence.report(visible).starts_with("INCONCLUSIVE"));

        evidence.observe(true, control, Chunk, &canary());
        evidence.after_chunk(visible);
        assert!(
            evidence.report(visible).starts_with("INCONCLUSIVE"),
            "a fresh chunk needs a fresh update"
        );
        evidence.observe(true, control, UpdatePacket, &canary());
        assert!(evidence.report(visible).starts_with("PASS"));
        assert!(evidence.report(None).starts_with("INCONCLUSIVE"));
        assert!(
            evidence
                .report(Some((control.entity, unrelated.entity)))
                .starts_with("INCONCLUSIVE")
        );
    }

    #[test]
    fn malformed_scoped_control_fails_and_reset_loses_the_previous_pass() {
        let (mut evidence, control, target, unrelated) = fixture();
        let visible = Some((control.entity, target.entity));
        evidence.observe(true, unrelated, Chunk, &Compound::new());
        evidence.observe(true, control, Chunk, &canary());
        evidence.after_chunk(visible);
        evidence.observe(true, control, UpdatePacket, &canary());
        assert!(evidence.report(visible).starts_with("PASS"));
        assert!(
            Evidence::default()
                .report(visible)
                .starts_with("INCONCLUSIVE")
        );
        evidence.observe(true, control, UpdatePacket, &Compound::new());
        assert!(evidence.report(visible).starts_with("FAIL"));
    }

    #[test]
    fn replacement_control_at_the_same_position_needs_its_own_chunk_and_update() {
        let (mut evidence, control, target, unrelated) = fixture();
        let replacement = Site {
            entity: unrelated.entity,
            ..control
        };
        let old_visible = Some((control.entity, target.entity));
        let new_visible = Some((replacement.entity, target.entity));

        evidence.observe(true, control, Chunk, &canary());
        evidence.after_chunk(old_visible);
        evidence.observe(true, control, UpdatePacket, &canary());
        assert!(evidence.report(old_visible).starts_with("PASS"));

        evidence.observe(true, replacement, Chunk, &canary());
        evidence.after_chunk(new_visible);
        evidence.observe(true, control, UpdatePacket, &canary());
        assert!(evidence.report(new_visible).starts_with("INCONCLUSIVE"));

        evidence.observe(true, replacement, UpdatePacket, &canary());
        assert!(evidence.report(new_visible).starts_with("PASS"));
    }
}
