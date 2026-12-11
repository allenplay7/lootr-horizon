//! Owner-only claimed appearance. Shared update tags contain only an opaque holder token.
//! Private, complete chunk snapshots bind a claim bit to that token, so replacement and
//! packet ordering cannot lend an old container's appearance to a new one.
use crate::{BARREL, CHEST, SHULKER, TRAPPED_CHEST, api, storage};
use api::{BlockEntityRef, ClientHost, Compound, LevelRef, PlayerRef, ServerHost, Tag};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex};

pub(crate) const TOKEN: &str = "lootr_look_token";
const CHANNEL: &str = "lootr:appearance_v1";
const MAX_DIMENSION: usize = 128;
const MAX_ENTRIES: usize = 131_072;
const ROWS_PER_FRAME: usize = 2_048;
const MAX_FRAMES: usize = MAX_ENTRIES / ROWS_PER_FRAME;
const MAX_FRAME_BYTES: usize = 32_768;
const KINDS: [&str; 4] = [CHEST, TRAPPED_CHEST, BARREL, SHULKER];
const MODELS: [&str; 8] = [
    "lootr:block/lootr_chest_unclaimed",
    "lootr:block/lootr_chest_claimed",
    "lootr:block/lootr_trapped_chest_unclaimed",
    "lootr:block/lootr_trapped_chest_claimed",
    "lootr:block/lootr_barrel_unclaimed",
    "lootr:block/lootr_barrel_claimed",
    "lootr:block/lootr_shulker_unclaimed",
    "lootr:block/lootr_shulker_claimed",
];
const OPEN_BARREL_MODELS: [&str; 2] = [
    "lootr:block/lootr_barrel_unclaimed_open",
    "lootr:block/lootr_barrel_claimed_open",
];

fn draw_models(kind: usize, claimed: bool, state: &str) -> impl Iterator<Item = &'static str> {
    let index = kind * 2;
    let open = KINDS[kind] == BARREL && property(state, "open") == Some("true");
    // An incomplete resource pack can drop an open model. Prefer the
    // viewer's closed style to silently replacing their sides with another
    // style just to preserve the common open front.
    [
        open.then_some(OPEN_BARREL_MODELS[usize::from(claimed)]),
        Some(MODELS[index + usize::from(claimed)]),
        (open && claimed).then_some(OPEN_BARREL_MODELS[0]),
        claimed.then_some(MODELS[index]),
    ]
    .into_iter()
    .flatten()
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Chunk {
    dimension: String,
    pos: [i32; 2],
}
impl Chunk {
    fn at(dimension: &str, pos: [i32; 3]) -> Self {
        Self {
            dimension: dimension.into(),
            pos: [pos[0].div_euclid(16), pos[2].div_euclid(16)],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stamp {
    token: i64,
    kind: u8,
}
#[derive(Clone)]
struct Holder {
    entity: BlockEntityRef,
    stamp: Stamp,
    claims: BTreeSet<u128>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Snapshot {
    chunk: Chunk,
    sequence: u64,
    claimed: BTreeMap<[i32; 3], Stamp>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Frame {
    chunk: Chunk,
    sequence: u64,
    page: u16,
    pages: u16,
    claimed: BTreeMap<[i32; 3], Stamp>,
}
struct Outgoing {
    sequence: u64,
    frames: Vec<Vec<u8>>,
    next: usize,
}
struct Partial {
    sequence: u64,
    pages: u16,
    parts: BTreeMap<u16, BTreeMap<[i32; 3], Stamp>>,
}

#[derive(Default)]
struct State {
    // Counters survive level cleanup. Old connections cannot publish into a new one.
    next_token: i64,
    next_sequence: u64,
    holders: HashMap<(String, [i32; 3]), Holder>,
    watched: HashSet<(u128, Chunk)>,
    discovered: HashSet<Chunk>,
    dirty: HashSet<Chunk>,
    discover_retry: HashSet<Chunk>,
    outgoing: HashMap<(u128, Chunk), Outgoing>,
    // One native mod instance can serve several local split-screen clients.
    clients: HashMap<(u128, Chunk), Snapshot>,
    partial: HashMap<(u128, Chunk), Partial>,
}

impl State {
    fn observe(
        &mut self,
        dimension: &str,
        pos: [i32; 3],
        entity: BlockEntityRef,
        kind: u8,
        data: &mut Compound,
    ) -> bool {
        let key = (dimension.to_owned(), pos);
        let claims = claimants(data);
        let old = self.holders.get(&key);
        let token = if let Some(old) = old.filter(|old| old.entity == entity) {
            old.stamp.token
        } else {
            self.next_token = self
                .next_token
                .checked_add(1)
                .expect("Lootr appearance token exhausted");
            self.next_token
        };
        let stamp = Stamp { token, kind };
        if old.is_none_or(|old| old.stamp != stamp || old.claims != claims) {
            self.dirty.insert(Chunk::at(dimension, pos));
            self.holders.insert(
                key,
                Holder {
                    entity,
                    stamp,
                    claims,
                },
            );
        }
        let changed = token_from(data) != Some(token);
        if changed {
            data.insert(TOKEN.into(), Tag::Long(token));
        }
        changed
    }

    fn snapshot(&mut self, owner: u128, chunk: &Chunk) -> Snapshot {
        self.next_sequence = self
            .next_sequence
            .checked_add(1)
            .expect("Lootr appearance sequence exhausted");
        let claimed = self
            .holders
            .iter()
            .filter_map(|((dimension, pos), holder)| {
                (Chunk::at(dimension, *pos) == *chunk && holder.claims.contains(&owner))
                    .then_some((*pos, holder.stamp))
            })
            .collect();
        Snapshot {
            chunk: chunk.clone(),
            sequence: self.next_sequence,
            claimed,
        }
    }

    fn accept(&mut self, owner: u128, snapshot: Snapshot) {
        let key = (owner, snapshot.chunk.clone());
        if self
            .clients
            .get(&key)
            .is_none_or(|old| old.sequence < snapshot.sequence)
        {
            self.clients.insert(key, snapshot);
        }
    }

    fn accept_frame(&mut self, owner: u128, frame: Frame) -> Result<(), &'static str> {
        let key = (owner, frame.chunk.clone());
        if self
            .clients
            .get(&key)
            .is_some_and(|old| old.sequence >= frame.sequence)
            || self
                .partial
                .get(&key)
                .is_some_and(|old| old.sequence > frame.sequence)
        {
            return Ok(());
        }
        let partial = self.partial.entry(key.clone()).or_insert_with(|| Partial {
            sequence: frame.sequence,
            pages: frame.pages,
            parts: BTreeMap::new(),
        });
        if partial.sequence < frame.sequence {
            *partial = Partial {
                sequence: frame.sequence,
                pages: frame.pages,
                parts: BTreeMap::new(),
            };
        }
        if partial.pages != frame.pages {
            return Err("Inconsistent appearance page count");
        }
        if partial
            .parts
            .get(&frame.page)
            .is_some_and(|old| *old != frame.claimed)
        {
            return Err("Conflicting appearance page");
        }
        partial.parts.insert(frame.page, frame.claimed);
        if partial.parts.len() == usize::from(partial.pages) {
            let partial = self.partial.remove(&key).unwrap();
            let mut claimed = BTreeMap::new();
            for page in partial.parts.into_values() {
                for (pos, stamp) in page {
                    if claimed.insert(pos, stamp).is_some() {
                        return Err("Duplicate appearance position");
                    }
                }
            }
            self.accept(
                owner,
                Snapshot {
                    chunk: frame.chunk,
                    sequence: frame.sequence,
                    claimed,
                },
            );
        }
        Ok(())
    }

    fn claimed(&self, owner: u128, dimension: &str, pos: [i32; 3], stamp: Stamp) -> bool {
        self.clients
            .get(&(owner, Chunk::at(dimension, pos)))
            .and_then(|snapshot| snapshot.claimed.get(&pos))
            == Some(&stamp)
    }
}

#[derive(Default)]
pub(crate) struct Appearance {
    state: Arc<Mutex<State>>,
}

impl Appearance {
    pub(crate) fn register(&self, registrar: &mut dyn api::Registrar) {
        registrar.payload_handlers().registrar("1").play_to_client(
            api::PayloadId(CHANNEL.into()),
            Some(Arc::new(Receiver(Arc::clone(&self.state)))),
        );
    }

    pub(crate) fn standalone_models(event: &mut api::StandaloneModelsEvent<'_>) {
        event.models.extend(
            MODELS
                .into_iter()
                .chain(OPEN_BARREL_MODELS)
                .map(str::to_owned),
        );
    }

    /// Call after timer/claim changes in the BE tick. A true return means the added
    /// token must be saved/synced even when the timer otherwise reports Unchanged.
    pub(crate) fn observe_tick(
        &self,
        host: &dyn ServerHost,
        level: LevelRef,
        pos: [i32; 3],
        data: &mut Compound,
    ) -> bool {
        let Some(entity) = host.block_entity_identity(level, pos) else {
            return false;
        };
        let Some(kind) = kind_at(host, level, pos) else {
            return false;
        };
        self.state
            .lock()
            .unwrap()
            .observe(level.dimension_id(), pos, entity, kind, data)
    }

    /// Discover a newly watched chunk once. Subsequent updates come from BE ticks,
    /// so stationary viewers do not cause a full-world scan every server tick.
    pub(crate) fn chunk_sent(
        &self,
        host: &mut dyn ServerHost,
        player: PlayerRef,
        chunk: api::ChunkRef,
    ) {
        let level = chunk.level();
        let key = Chunk {
            dimension: level.dimension_id().into(),
            pos: chunk.pos(),
        };
        let discover = {
            let mut state = self.state.lock().unwrap();
            state.watched.insert((player.uuid(), key.clone()));
            state.dirty.insert(key.clone());
            state.discovered.insert(key)
        };
        if discover {
            self.discover(host, level, chunk.pos());
        }
        self.flush(host, level);
    }

    fn discover(&self, host: &mut dyn ServerHost, level: LevelRef, chunk: [i32; 2]) {
        let Some((bottom, height)) = level.height(host) else {
            return;
        };
        let Some(x) = chunk[0].checked_mul(16) else {
            return;
        };
        let Some(z) = chunk[1].checked_mul(16) else {
            return;
        };
        let (Some(right), Some(top), Some(back)) = (
            x.checked_add(16),
            bottom.checked_add(height),
            z.checked_add(16),
        ) else {
            return;
        };
        let Some(entities) = level.block_entities(host, [x, bottom, z], [right, top, back]) else {
            return;
        };
        for entry in entities {
            if entry.id != "lootr:personal_loot" {
                continue;
            }
            let Some(entity) = host.block_entity(level, entry.pos) else {
                continue;
            };
            let Some(mut data) = entity.data(host) else {
                continue;
            };
            if self.observe_tick(host, level, entry.pos, &mut data) {
                // Do not hold module locks while host writes dispatch other hooks.
                if entity.replace_data(host, data).ok() != Some(true) {
                    self.state.lock().unwrap().discover_retry.insert(Chunk {
                        dimension: level.dimension_id().into(),
                        pos: chunk,
                    });
                }
            }
        }
    }

    /// Call after all level ticks/claim work. Failed sends remain dirty for retry.
    pub(crate) fn flush(&self, host: &mut dyn ServerHost, level: LevelRef) {
        let retries: Vec<_> = self
            .state
            .lock()
            .unwrap()
            .discover_retry
            .extract_if(|key| key.dimension == level.dimension_id())
            .collect();
        for key in retries {
            self.discover(host, level, key.pos);
        }
        let pending = {
            let mut state = self.state.lock().unwrap();
            let dirty: HashSet<_> = state
                .dirty
                .extract_if(|key| key.dimension == level.dimension_id())
                .collect();
            let watchers: Vec<_> = state
                .watched
                .iter()
                .filter(|(_, key)| dirty.contains(key))
                .cloned()
                .collect();
            for (uuid, key) in watchers {
                let snapshot = state.snapshot(uuid, &key);
                if let Some(frames) = encode(&snapshot) {
                    state.outgoing.insert(
                        (uuid, key),
                        Outgoing {
                            sequence: snapshot.sequence,
                            frames,
                            next: 0,
                        },
                    );
                }
            }
            state
                .outgoing
                .keys()
                .filter(|(_, key)| key.dimension == level.dimension_id())
                .cloned()
                .collect::<Vec<_>>()
        };
        let mut budget = 128;
        for (uuid, chunk) in pending {
            let Some(player) = host
                .player(uuid)
                .filter(|player| player.level(host) == Some(level))
            else {
                continue;
            };
            let key = (uuid, chunk);
            // Ordinary chunks use one small frame. Large snapshots make progress
            // across ticks without restarting accepted pages on backpressure.
            for _ in 0..8 {
                if budget == 0 {
                    break;
                }
                let next = self
                    .state
                    .lock()
                    .unwrap()
                    .outgoing
                    .get(&key)
                    .and_then(|queued| {
                        queued
                            .frames
                            .get(queued.next)
                            .map(|bytes| (queued.sequence, bytes.clone()))
                    });
                let Some((sequence, bytes)) = next else {
                    break;
                };
                budget -= 1;
                if player
                    .send_payload(
                        host,
                        &api::PayloadId(CHANNEL.into()),
                        api::PayloadBytes(bytes),
                    )
                    .is_err()
                {
                    break;
                }
                let mut state = self.state.lock().unwrap();
                if let Some(queued) = state
                    .outgoing
                    .get_mut(&key)
                    .filter(|queued| queued.sequence == sequence)
                {
                    queued.next += 1;
                    if queued.next == queued.frames.len() {
                        state.outgoing.remove(&key);
                    }
                }
            }
        }
    }

    pub(crate) fn block_changed(&self, dimension: &str, pos: [i32; 3]) {
        let mut state = self.state.lock().unwrap();
        if state.holders.remove(&(dimension.into(), pos)).is_some() {
            state.dirty.insert(Chunk::at(dimension, pos));
        }
    }

    pub(crate) fn unwatch(&self, owner: u128, chunk: api::ChunkRef) {
        let key = Chunk {
            dimension: chunk.level().dimension_id().into(),
            pos: chunk.pos(),
        };
        let mut state = self.state.lock().unwrap();
        state.watched.remove(&(owner, key.clone()));
        state.outgoing.remove(&(owner, key));
    }

    pub(crate) fn player_left(&self, owner: u128) {
        let mut state = self.state.lock().unwrap();
        state.watched.retain(|(uuid, _)| *uuid != owner);
        state.clients.retain(|(uuid, _), _| *uuid != owner);
        state.partial.retain(|(uuid, _), _| *uuid != owner);
        state.outgoing.retain(|(uuid, _), _| *uuid != owner);
    }

    pub(crate) fn chunk_unload(&self, dimension: &str, chunk: [i32; 2]) {
        let key = Chunk {
            dimension: dimension.into(),
            pos: chunk,
        };
        let mut state = self.state.lock().unwrap();
        state
            .holders
            .retain(|(dim, pos), _| Chunk::at(dim, *pos) != key);
        state.discovered.remove(&key);
        state.dirty.remove(&key);
        state.discover_retry.remove(&key);
        state.outgoing.retain(|(_, chunk), _| *chunk != key);
    }

    pub(crate) fn level_unload(&self, dimension: &str) {
        let mut state = self.state.lock().unwrap();
        state.holders.retain(|(dim, _), _| dim != dimension);
        state.watched.retain(|(_, key)| key.dimension != dimension);
        state.discovered.retain(|key| key.dimension != dimension);
        state.dirty.retain(|key| key.dimension != dimension);
        state
            .discover_retry
            .retain(|key| key.dimension != dimension);
        state
            .outgoing
            .retain(|(_, key), _| key.dimension != dimension);
    }

    /// Use on client level load/unload/disconnect. Never clear another local seat.
    pub(crate) fn clear_client(&self, host: &dyn ClientHost) {
        if let Some(player) = host.local_player() {
            let mut state = self.state.lock().unwrap();
            state.clients.retain(|(uuid, _), _| *uuid != player.uuid());
            state.partial.retain(|(uuid, _), _| *uuid != player.uuid());
        }
    }

    pub(crate) fn client_chunk_unload(
        &self,
        host: &dyn ClientHost,
        dimension: &str,
        chunk: [i32; 2],
    ) {
        if let Some(player) = host.local_player() {
            let key = (
                player.uuid(),
                Chunk {
                    dimension: dimension.into(),
                    pos: chunk,
                },
            );
            let mut state = self.state.lock().unwrap();
            state.clients.remove(&key);
            state.partial.remove(&key);
        }
    }

    pub(crate) fn update_tag(data: &Compound) -> Compound {
        let mut tag = Compound::new();
        if let Some(token) = token_from(data) {
            tag.insert(TOKEN.into(), Tag::Long(token));
        }
        tag
    }

    pub(crate) fn draw(&self, host: &dyn ClientHost, event: &mut api::BlockEntitySubmitEvent<'_>) {
        let Some(kind) = KINDS.iter().position(|kind| *kind == event.block) else {
            return;
        };
        let claimed = host.local_player().is_some_and(|player| {
            // The integrated host draws its authoritative BE directly. Its own
            // saved claim can be read locally without sending it to anyone.
            if data_is_authoritative(&event.entity.nbt) {
                storage::has_inventory(&event.entity.nbt, player.uuid())
            } else {
                player.level(host).is_some_and(|level| {
                    token_from(&event.entity.nbt).is_some_and(|token| {
                        self.state.lock().unwrap().claimed(
                            player.uuid(),
                            level.dimension_id(),
                            event.pos,
                            Stamp {
                                token,
                                kind: kind as u8,
                            },
                        )
                    })
                })
            }
        });
        // RenderAssets is a published lookup, not a bake. Resolve against this
        // seat's current store rather than share opaque generations across Games.
        let state = host.block_state_string(event.state).unwrap_or_default();
        let Some(model) = draw_models(kind, claimed, &state).find_map(|id| {
            api::Identifier::parse(id)
                .ok()
                .and_then(|name| host.render_assets().model(&name).ok())
        }) else {
            return;
        };
        let (x, y) = turns(property(&state, "facing").unwrap_or("north"));
        if let Some(level) = host.local_player().and_then(|player| player.level(host)) {
            let light = crate::appearance_light::sample(host, level, event.pos, event.draw.light());
            event.draw.set_light(light);
        }
        event.draw.push();
        event.draw.rotate_about([0.0, 1.0, 0.0], y, [0.5; 3]);
        event.draw.rotate_about([1.0, 0.0, 0.0], x, [0.5; 3]);
        let _ = event
            .draw
            .terrain_model(model, api::TerrainModelOptions::default());
        event.draw.pop();
        // Payload-driven state is outside the engine's geometry cache key.
        // In particular, never keep geometry across a private snapshot update.
    }
}

fn kind_at(host: &dyn ServerHost, level: LevelRef, pos: [i32; 3]) -> Option<u8> {
    let block = level.block(host, pos)?.id(host);
    KINDS
        .iter()
        .position(|kind| *kind == block)
        .map(|kind| kind as u8)
}
fn data_is_authoritative(data: &Compound) -> bool {
    data.contains_key(&storage::TABLE.into())
}
fn token_from(data: &Compound) -> Option<i64> {
    match data.get(&TOKEN.into()) {
        Some(Tag::Long(token)) if *token > 0 => Some(*token),
        _ => None,
    }
}
fn claimants(data: &Compound) -> BTreeSet<u128> {
    data.keys()
        .filter_map(|key| {
            let key = key.to_string_lossy();
            let id = key.strip_prefix("lootr_player_")?;
            let owner = (id.len() == 32)
                .then(|| u128::from_str_radix(id, 16).ok())
                .flatten()?;
            (format!("{owner:032x}") == id).then_some(owner)
        })
        .collect()
}

struct Receiver(Arc<Mutex<State>>);
impl api::IPayloadHandler for Receiver {
    fn handle(
        &self,
        payload: api::PayloadBytes,
        context: &mut dyn api::IPayloadContext,
    ) -> Result<(), api::PayloadHandleError> {
        let frame = decode(&payload.0).ok_or_else(|| {
            api::PayloadHandleError::Failed("Invalid Lootr appearance snapshot".into())
        })?;
        let owner = context.player().map_err(|_| {
            api::PayloadHandleError::Failed("Appearance without receiving player".into())
        })?;
        let host = context
            .client_host()
            .map_err(|_| api::PayloadHandleError::Failed("Appearance on wrong side".into()))?;
        if owner
            .level(host)
            .is_some_and(|level| level.dimension_id() == frame.chunk.dimension)
        {
            self.0
                .lock()
                .unwrap()
                .accept_frame(owner.uuid(), frame)
                .map_err(|error| api::PayloadHandleError::Failed(error.into()))?;
        }
        Ok(())
    }
}

fn dimension_valid(dimension: &str) -> bool {
    !dimension.is_empty()
        && dimension.len() <= MAX_DIMENSION
        && dimension.contains(':')
        && api::Identifier::parse(dimension).is_ok_and(|id| id.to_string() == dimension)
}
fn encode(snapshot: &Snapshot) -> Option<Vec<Vec<u8>>> {
    if !dimension_valid(&snapshot.chunk.dimension)
        || snapshot.sequence == 0
        || snapshot.claimed.len() > MAX_ENTRIES
    {
        return None;
    }
    let rows: Vec<_> = snapshot.claimed.iter().collect();
    let pages = rows.len().div_ceil(ROWS_PER_FRAME).max(1);
    let mut frames = Vec::new();
    for page in 0..pages {
        let start = page * ROWS_PER_FRAME;
        let end = (start + ROWS_PER_FRAME).min(rows.len());
        let mut bytes = Vec::new();
        bytes.extend(snapshot.sequence.to_be_bytes());
        for coord in snapshot.chunk.pos {
            bytes.extend(coord.to_be_bytes());
        }
        bytes.extend(
            u16::try_from(snapshot.chunk.dimension.len())
                .ok()?
                .to_be_bytes(),
        );
        bytes.extend(u16::try_from(end - start).ok()?.to_be_bytes());
        bytes.extend(u16::try_from(page).ok()?.to_be_bytes());
        bytes.extend(u16::try_from(pages).ok()?.to_be_bytes());
        bytes.extend(snapshot.chunk.dimension.as_bytes());
        for (pos, stamp) in &rows[start..end] {
            if Chunk::at(&snapshot.chunk.dimension, **pos) != snapshot.chunk
                || stamp.token <= 0
                || stamp.kind >= 4
            {
                return None;
            }
            bytes.push((pos[0].rem_euclid(16) * 16 + pos[2].rem_euclid(16)) as u8);
            bytes.extend(pos[1].to_be_bytes());
            bytes.extend(stamp.token.to_be_bytes());
            bytes.push(stamp.kind);
        }
        if bytes.len() > MAX_FRAME_BYTES {
            return None;
        }
        frames.push(bytes);
    }
    Some(frames)
}
fn decode(bytes: &[u8]) -> Option<Frame> {
    if bytes.len() > MAX_FRAME_BYTES {
        return None;
    }
    let header = bytes.get(..24)?;
    let sequence = u64::from_be_bytes(header[..8].try_into().ok()?);
    if sequence == 0 {
        return None;
    }
    let chunk_pos = std::array::from_fn(|i| {
        i32::from_be_bytes(header[8 + i * 4..12 + i * 4].try_into().unwrap())
    });
    let dimension_len = usize::from(u16::from_be_bytes(header[16..18].try_into().ok()?));
    let count = usize::from(u16::from_be_bytes(header[18..20].try_into().ok()?));
    let page = u16::from_be_bytes(header[20..22].try_into().ok()?);
    let pages = u16::from_be_bytes(header[22..24].try_into().ok()?);
    if dimension_len > MAX_DIMENSION
        || count > ROWS_PER_FRAME
        || pages == 0
        || usize::from(pages) > MAX_FRAMES
        || page >= pages
        || bytes.len() != 24 + dimension_len + count * 14
    {
        return None;
    }
    let dimension = std::str::from_utf8(&bytes[24..24 + dimension_len]).ok()?;
    if !dimension_valid(dimension) {
        return None;
    }
    let x = chunk_pos[0].checked_mul(16)?;
    let z = chunk_pos[1].checked_mul(16)?;
    let mut claimed = BTreeMap::new();
    for row in bytes[24 + dimension_len..].as_chunks::<14>().0 {
        let pos = [
            x.checked_add(i32::from(row[0] >> 4))?,
            i32::from_be_bytes(row[1..5].try_into().ok()?),
            z.checked_add(i32::from(row[0] & 15))?,
        ];
        let stamp = Stamp {
            token: i64::from_be_bytes(row[5..13].try_into().ok()?),
            kind: row[13],
        };
        if stamp.token <= 0 || stamp.kind >= 4 || claimed.insert(pos, stamp).is_some() {
            return None;
        }
    }
    Some(Frame {
        chunk: Chunk {
            dimension: dimension.into(),
            pos: chunk_pos,
        },
        sequence,
        page,
        pages,
        claimed,
    })
}

fn property<'a>(state: &'a str, name: &str) -> Option<&'a str> {
    state
        .split_once('[')?
        .1
        .strip_suffix(']')?
        .split(',')
        .filter_map(|pair| pair.split_once('='))
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value)
}
fn turns(facing: &str) -> (f32, f32) {
    match facing {
        "east" => (0.0, -90.0),
        "south" => (0.0, -180.0),
        "west" => (0.0, -270.0),
        "up" => (90.0, 0.0),
        "down" => (-90.0, 0.0),
        _ => (0.0, 0.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn data(owners: &[u128]) -> Compound {
        let mut data = Compound::new();
        data.insert(
            storage::TABLE.into(),
            Tag::String("secret:loot_table".into()),
        );
        for owner in owners {
            data.insert(
                format!("lootr_player_{owner:032x}").as_str().into(),
                Tag::Compound(Compound::new()),
            );
        }
        data
    }
    fn entity(generation: u64) -> BlockEntityRef {
        use api::prelude::BlockEntitiesHost;
        let mut host = api::testing::FakeHost::new();
        // FakeLevel does not allocate new generations when a position is reused.
        // Distinct fake positions provide distinct opaque identities for this
        // state-machine test; the installed fixture replaces the actual position.
        let pos = [i32::try_from(generation).unwrap(), 64, 1];
        host.level.block_entity(pos);
        host.block_entity(host.level.level(), pos).unwrap()
    }
    fn roundtrip(snapshot: &Snapshot) -> Snapshot {
        let mut state = State::default();
        for bytes in encode(snapshot).unwrap() {
            state.accept_frame(1, decode(&bytes).unwrap()).unwrap();
        }
        state.clients.remove(&(1, snapshot.chunk.clone())).unwrap()
    }

    #[test]
    fn shared_tag_contains_only_opaque_holder_token() {
        let mut data = data(&[1, 2]);
        data.insert(TOKEN.into(), Tag::Long(17));
        let tag = Appearance::update_tag(&data);
        assert_eq!(tag.len(), 1);
        assert_eq!(token_from(&tag), Some(17));
        assert!(claimants(&tag).is_empty());
        assert!(!data_is_authoritative(&tag));
        assert!(Appearance::update_tag(&Compound::new()).is_empty());
    }

    #[test]
    fn snapshots_are_owner_only_and_depleted_claims_remain_claimed() {
        let mut state = State::default();
        let mut first = data(&[1]);
        state.observe("minecraft:overworld", [1, 64, 1], entity(1), 0, &mut first);
        let chunk = Chunk::at("minecraft:overworld", [1, 64, 1]);
        let one = state.snapshot(1, &chunk);
        let two = state.snapshot(2, &chunk);
        assert_eq!(one.claimed.len(), 1);
        assert!(two.claimed.is_empty());
        let bytes = encode(&one).unwrap();
        assert!(
            !bytes[0]
                .windows("secret:loot_table".len())
                .any(|part| part == b"secret:loot_table")
        );
        assert_eq!(roundtrip(&one), one);
        assert_eq!(roundtrip(&two), two);
        assert!(!state.observe("minecraft:overworld", [1, 64, 1], entity(1), 0, &mut first));
        state.dirty.clear();
        first.remove(&"lootr_player_00000000000000000000000000000001".into());
        state.observe("minecraft:overworld", [1, 64, 1], entity(1), 0, &mut first);
        assert!(state.dirty.contains(&chunk));
        assert!(state.snapshot(1, &chunk).claimed.is_empty());
    }

    #[test]
    fn replacement_never_inherits_claimed_appearance_even_before_new_snapshot() {
        let mut state = State::default();
        let pos = [1, 64, 1];
        let mut original = data(&[1]);
        state.observe("minecraft:overworld", pos, entity(1), 0, &mut original);
        let chunk = Chunk::at("minecraft:overworld", pos);
        let snapshot = state.snapshot(1, &chunk);
        let old = snapshot.claimed[&pos];
        state.accept(1, snapshot);
        assert!(state.claimed(1, "minecraft:overworld", pos, old));
        let mut replacement = data(&[]);
        state.observe("minecraft:overworld", pos, entity(2), 0, &mut replacement);
        let new = Stamp {
            token: token_from(&replacement).unwrap(),
            kind: 0,
        };
        assert_ne!(old, new);
        assert!(!state.claimed(1, "minecraft:overworld", pos, new));
        let cleared = state.snapshot(1, &chunk);
        state.accept(1, cleared);
        assert!(!state.claimed(1, "minecraft:overworld", pos, old));
    }

    #[test]
    fn receivers_are_separate_and_complete_newer_snapshots_clear_stale_positions() {
        let mut state = State::default();
        let pos = [-1, 100, -17];
        let chunk = Chunk::at("minecraft:overworld", pos);
        let stamp = Stamp { token: 1, kind: 3 };
        let old = Snapshot {
            chunk: chunk.clone(),
            sequence: 1,
            claimed: BTreeMap::from([(pos, stamp)]),
        };
        assert_eq!(roundtrip(&old), old);
        state.accept(1, old.clone());
        assert!(state.claimed(1, "minecraft:overworld", pos, stamp));
        assert!(!state.claimed(2, "minecraft:overworld", pos, stamp));
        state.accept(
            1,
            Snapshot {
                chunk,
                sequence: 2,
                claimed: BTreeMap::new(),
            },
        );
        state.accept(1, old);
        assert!(!state.claimed(1, "minecraft:overworld", pos, stamp));
    }

    #[test]
    fn decoder_rejects_malformed_duplicate_or_unbounded_snapshots() {
        let pos = [1, 64, 1];
        let snap = Snapshot {
            chunk: Chunk::at("minecraft:overworld", pos),
            sequence: 1,
            claimed: BTreeMap::from([(pos, Stamp { token: 1, kind: 0 })]),
        };
        let bytes = encode(&snap).unwrap().remove(0);
        for end in 0..bytes.len() {
            assert!(decode(&bytes[..end]).is_none());
        }
        let mut duplicate = bytes.clone();
        duplicate[18..20].copy_from_slice(&2u16.to_be_bytes());
        duplicate.extend_from_slice(&bytes[bytes.len() - 14..]);
        assert!(decode(&duplicate).is_none());
        let mut invalid = bytes.clone();
        *invalid.last_mut().unwrap() = 4;
        assert!(decode(&invalid).is_none());
        let mut invalid = bytes;
        invalid[18..20].copy_from_slice(&(ROWS_PER_FRAME as u16 + 1).to_be_bytes());
        assert!(decode(&invalid).is_none());
    }

    #[test]
    fn large_snapshot_pages_are_bounded_atomic_and_can_arrive_out_of_order() {
        let chunk = Chunk::at("minecraft:overworld", [0, 0, 0]);
        let claimed = (0..6000)
            .map(|n| {
                (
                    [n % 16, n / 256, (n / 16) % 16],
                    Stamp {
                        token: i64::from(n + 1),
                        kind: (n % 4) as u8,
                    },
                )
            })
            .collect();
        let snapshot = Snapshot {
            chunk: chunk.clone(),
            sequence: 10,
            claimed,
        };
        let frames = encode(&snapshot).unwrap();
        assert_eq!(frames.len(), 3);
        assert!(frames.iter().all(|bytes| bytes.len() < MAX_FRAME_BYTES));
        let mut state = State::default();
        state.accept_frame(1, decode(&frames[2]).unwrap()).unwrap();
        state.accept_frame(1, decode(&frames[0]).unwrap()).unwrap();
        assert!(
            !state.clients.contains_key(&(1, chunk.clone())),
            "partial snapshots never change the view"
        );
        state.accept_frame(1, decode(&frames[1]).unwrap()).unwrap();
        assert_eq!(state.clients[&(1, chunk.clone())], snapshot);
        assert!(state.partial.is_empty());
        let reset = Snapshot {
            chunk: chunk.clone(),
            sequence: 11,
            claimed: BTreeMap::new(),
        };
        state
            .accept_frame(1, decode(&encode(&reset).unwrap()[0]).unwrap())
            .unwrap();
        state.accept_frame(1, decode(&frames[0]).unwrap()).unwrap();
        assert!(state.clients[&(1, chunk)].claimed.is_empty());
    }

    #[test]
    fn claimant_keys_match_the_canonical_storage_lookup_even_for_bad_values() {
        let mut data = Compound::new();
        data.insert(
            "lootr_player_000000000000000000000000000000ab".into(),
            Tag::Int(0),
        );
        data.insert(
            "lootr_player_000000000000000000000000000000AC".into(),
            Tag::Compound(Compound::new()),
        );
        assert!(storage::has_inventory(&data, 0xab));
        assert!(!storage::has_inventory(&data, 0xac));
        assert_eq!(claimants(&data), BTreeSet::from([0xab]));
    }

    #[test]
    fn public_open_front_does_not_replace_private_barrel_style() {
        use serde_json::{Value, from_str};
        let kind = KINDS.iter().position(|&kind| kind == BARREL).unwrap();
        for (claimed, style, asset) in [
            (
                false,
                "unclaimed",
                include_str!("../assets/lootr/models/block/lootr_barrel_unclaimed_open.json"),
            ),
            (
                true,
                "claimed",
                include_str!("../assets/lootr/models/block/lootr_barrel_claimed_open.json"),
            ),
        ] {
            let asset: Value = from_str(asset).unwrap();
            assert_eq!(asset["parent"], format!("lootr:block/lootr_barrel_{style}"));
            assert_eq!(
                asset["textures"]["front"],
                "minecraft:block/barrel_top_open"
            );
            assert_eq!(asset["textures"].as_object().unwrap().len(), 1);
            let mut open = draw_models(kind, claimed, "lootr:lootr_barrel[facing=east,open=true]");
            let own_open = format!("lootr:block/lootr_barrel_{style}_open");
            let own_closed = format!("lootr:block/lootr_barrel_{style}");
            assert_eq!(open.next(), Some(own_open.as_str()));
            assert_eq!(open.next(), Some(own_closed.as_str()));
            if claimed {
                assert_eq!(open.next(), Some(OPEN_BARREL_MODELS[0]));
                assert_eq!(open.next(), Some(MODELS[kind * 2]));
            }
            assert_eq!(open.next(), None);
            let mut legacy = draw_models(kind, claimed, "lootr:lootr_barrel[facing=east]");
            assert_eq!(legacy.next(), Some(own_closed.as_str()));
        }
        assert_eq!(
            draw_models(0, true, "lootr:lootr_chest[open=true]").next(),
            Some(MODELS[1])
        );
    }

    #[test]
    fn all_eight_models_and_all_facings_use_existing_treasurework_conventions() {
        assert_eq!(MODELS.len(), KINDS.len() * 2);
        for pair in MODELS.as_chunks::<2>().0 {
            assert!(pair[0].ends_with("_unclaimed"));
            assert!(pair[1].ends_with("_claimed"));
        }
        assert_eq!(turns("north"), (0.0, 0.0));
        assert_eq!(turns("east"), (0.0, -90.0));
        assert_eq!(turns("up"), (90.0, 0.0));
        assert_eq!(turns("down"), (-90.0, 0.0));
        assert_eq!(
            property("lootr:lootr_barrel[facing=up]", "facing"),
            Some("up")
        );
    }
}
