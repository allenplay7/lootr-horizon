use crate::api::{BlockEntityRef, Compound, Host, Identifier, ItemStack, ServerHost, Tag};
use std::collections::BTreeSet;

pub const TABLE: &str = "lootr_table";
const TABLE_SEED: &str = "lootr_table_seed";
pub const TITLE: &str = "lootr_title";
pub const SLOTS: usize = 27;
const PLAYER_PREFIX: &str = "lootr_player_";
const OPENED_PREFIX: &str = "lootr_opened_";
const OPEN_PENDING: Tag = Tag::Byte(0);
const OPEN_ACCOUNTED: Tag = Tag::Byte(1);
const CLAIM_PAGE_SIZE: usize = 8;

pub fn table(data: &Compound, field: &str) -> Option<String> {
    let Tag::String(value) = data.get(&field.into())? else {
        return None;
    };
    let value = value.to_string_lossy();
    let id = Identifier::parse(&value).ok()?;
    Some(id.to_string())
}

pub fn initialize(
    host: &mut dyn ServerHost,
    entity: BlockEntityRef,
    table: &str,
    title: Option<&str>,
    original: &Compound,
) -> Result<(), ()> {
    entity
        .merge_data(host, initial_data(table, title, original))
        .map_err(|_| ())?
        .then_some(())
        .ok_or(())
}

pub fn without_pending_loot(original: &Compound) -> Compound {
    let mut detached = original.clone();
    detached.remove(&"LootTable".into());
    detached.remove(&"LootTableSeed".into());
    detached
}

fn initial_data(table: &str, title: Option<&str>, original: &Compound) -> Compound {
    let mut data = Compound::new();
    data.insert(TABLE.into(), Tag::String(table.into()));
    if let Some(title) = title {
        data.insert(TITLE.into(), Tag::String(title.into()));
    }
    // Preserve the vanilla signed seed verbatim for future host API support.
    // The current host cannot use this metadata when it rolls the table.
    if let Some(Tag::Long(seed)) = original.get(&"LootTableSeed".into()) {
        data.insert(TABLE_SEED.into(), Tag::Long(*seed));
    }
    data
}

fn player_key(player: u128) -> String {
    format!("{PLAYER_PREFIX}{player:032x}")
}

#[derive(Debug, PartialEq, Eq)]
pub enum ResetClaim {
    Removed,
    Missing,
    AmbiguousOwner,
}

/// Reset one readable claim without touching its neighbors. Never treat
/// an unsupported slot or an item the host cannot decode as permission to
/// discard that owner's saved state and grant a fresh roll.
pub(crate) fn reset_owned_claim(
    host: &dyn Host,
    data: &mut Compound,
    player: u128,
) -> Result<ResetClaim, SavedClaimError> {
    match inspect_inventory(host, data, player) {
        Ok(()) => Ok(remove_inventory(data, player)),
        Err(SavedClaimError::Missing) => Ok(ResetClaim::Missing),
        Err(SavedClaimError::OwnerKey) => Ok(ResetClaim::AmbiguousOwner),
        Err(error) => Err(error),
    }
}

pub fn remove_inventory(data: &mut Compound, player: u128) -> ResetClaim {
    let key = player_key(player);
    // A targeted reset cannot safely choose between two spellings of the
    // same owner. Do not delete one record or rewrite its history marker.
    if has_owner_alias(data, &key) {
        return ResetClaim::AmbiguousOwner;
    }
    if data.remove(&key.as_str().into()).is_none() {
        return ResetClaim::Missing;
    }
    prepare_open_history(data, player, true);
    ResetClaim::Removed
}

fn claim_owner(name: &str) -> Option<u128> {
    let id = name.strip_prefix(PLAYER_PREFIX)?;
    if id.len() != 32 || !id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    u128::from_str_radix(id, 16).ok()
}

pub fn claimed_players(data: &Compound) -> usize {
    data.keys()
        .filter(|name| claim_owner(&name.to_string_lossy()).is_some())
        .count()
}

pub fn has_inventory(data: &Compound, player: u128) -> bool {
    let key = player_key(player);
    data.contains_key(&key.as_str().into()) || has_owner_alias(data, &key)
}

// Claim IDs are hex UUIDs. Case variants denote the same owner, not an
// absent inventory or a second claim. Compare the saved UTF-16 units
// directly, without allocating or lossy-decoding another owner's key.
fn has_owner_alias(data: &Compound, key: &str) -> bool {
    if !key.as_bytes()[PLAYER_PREFIX.len()..]
        .iter()
        .any(u8::is_ascii_alphabetic)
    {
        return false;
    }
    data.keys().any(|name| {
        name.0.len() == key.len()
            && name
                .0
                .iter()
                .zip(key.bytes())
                .enumerate()
                .all(|(index, (&saved, expected))| {
                    saved == u16::from(expected)
                        || (index >= PLAYER_PREFIX.len()
                            && saved == u16::from(expected.to_ascii_uppercase()))
                })
            && name.0.iter().copied().ne(key.encode_utf16())
    })
}

/// A bulk reset may remove only a claim the running host can open. Use
/// the menu's decoder without exposing stacks or changing the save.
pub fn resettable_claim(host: &dyn Host, data: &Compound, player: u128) -> Result<bool, ()> {
    match inspect_inventory(host, data, player) {
        Ok(()) => Ok(true),
        Err(SavedClaimError::Missing) => Ok(false),
        Err(_) => Err(()),
    }
}

#[cfg(test)]
#[test]
fn bulk_reset_matches_depleted_claims_but_not_malformed_or_absent_ones() {
    let host = crate::api::testing::FakeHost::new();
    let mut data = Compound::new();
    data.insert(
        player_key(1).as_str().into(),
        Tag::Compound(Compound::new()),
    );
    data.insert(player_key(2).as_str().into(), Tag::Int(5));
    data.insert(
        player_key(4).as_str().into(),
        Tag::Compound(Compound::from([(
            "27".into(),
            Tag::Compound(Compound::new()),
        )])),
    );
    assert_eq!(resettable_claim(&host, &data, 1), Ok(true));
    assert_eq!(resettable_claim(&host, &data, 2), Err(()));
    assert_eq!(resettable_claim(&host, &data, 3), Ok(false));
    assert_eq!(resettable_claim(&host, &data, 4), Err(()));
    assert_eq!(remove_inventory(&mut data, 1), ResetClaim::Removed);
    assert_eq!(resettable_claim(&host, &data, 1), Ok(false));
    assert_eq!(resettable_claim(&host, &data, 2), Err(()));
}

/// A cosmetic cue must not guess that an ambiguous or pending claim is new.
pub(crate) fn unclaimed_for_cue(data: &Compound, player: u128) -> bool {
    !has_inventory(data, player)
}

/// A refresh cue is only for a viewer with a current claim. Pending
/// rolls, malformed records and owner aliases do not prove a real opening.
pub(crate) fn claimed_for_cue(data: &Compound, player: u128) -> bool {
    matches!(
        data.get(&opened_key(player).as_str().into()),
        None | Some(&OPEN_ACCOUNTED)
    ) && validate_inventory_layout(data, player).is_ok()
}

fn opened_key(player: u128) -> String {
    format!("{OPENED_PREFIX}{player:032x}")
}

/// Mark a new roll pending until the host opens the menu. A legacy claim
/// proves a prior open but must not award retroactive credit. Existing and
/// unknown markers are left alone on open, refresh and operator reset.
pub fn prepare_open_history(data: &mut Compound, player: u128, legacy_claim: bool) -> bool {
    let key = opened_key(player);
    if data.contains_key(&key.as_str().into()) {
        return false;
    }
    data.insert(
        key.as_str().into(),
        if legacy_claim {
            OPEN_ACCOUNTED
        } else {
            OPEN_PENDING
        },
    );
    true
}

pub fn pending_first_open(data: &Compound, player: u128) -> bool {
    data.get(&opened_key(player).as_str().into()) == Some(&OPEN_PENDING)
}

/// Consume credit only once, after a successful opening. Save this change
/// before sending the statistic. A refused menu leaves the saved roll pending.
pub fn complete_first_open(data: &mut Compound, player: u128) -> bool {
    if !pending_first_open(data, player) {
        return false;
    }
    data.insert(opened_key(player).as_str().into(), OPEN_ACCOUNTED);
    true
}

pub struct ClaimPage {
    pub total: usize,
    pub owners: Vec<u128>,
    pub has_more: bool,
}

/// Enumerate current saved claims without decoding a single inventory.
pub fn claim_page(data: &Compound, after: Option<u128>) -> ClaimPage {
    owner_page(data, after, PLAYER_PREFIX, |value| {
        matches!(value, Tag::Compound(_))
    })
}

/// History is independent of claims and includes only canonical, accounted
/// markers. Pending, absent and unknown markers do not imply an opening.
pub fn history_page(data: &Compound, after: Option<u128>) -> ClaimPage {
    owner_page(data, after, OPENED_PREFIX, |value| value == &OPEN_ACCOUNTED)
}

fn owner_page(
    data: &Compound,
    after: Option<u128>,
    prefix: &str,
    include: impl Fn(&Tag) -> bool,
) -> ClaimPage {
    let mut total = 0;
    // Keep only one page and one lookahead, regardless of saved owner count.
    let mut owners = BTreeSet::new();
    for (name, value) in data {
        if !include(value) {
            continue;
        }
        let name = name.to_string_lossy();
        let Some(id) = name.strip_prefix(prefix) else {
            continue;
        };
        if id.len() != 32
            || !id
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            continue;
        }
        let Ok(uuid) = u128::from_str_radix(id, 16) else {
            continue;
        };
        total += 1;
        if after.is_none_or(|cursor| uuid > cursor) {
            owners.insert(uuid);
            if owners.len() > CLAIM_PAGE_SIZE + 1 {
                owners.pop_last();
            }
        }
    }
    ClaimPage {
        total,
        has_more: owners.len() > CLAIM_PAGE_SIZE,
        owners: owners.into_iter().take(CLAIM_PAGE_SIZE).collect(),
    }
}

fn slot_index(key: &str) -> Option<usize> {
    match key.as_bytes() {
        [digit @ b'0'..=b'9'] => Some(usize::from(digit - b'0')),
        [tens @ b'1'..=b'9', units @ b'0'..=b'9'] => {
            let index = usize::from(tens - b'0') * 10 + usize::from(units - b'0');
            (index < SLOTS).then_some(index)
        }
        _ => None,
    }
}

// The SDK's generic reader defaults a missing count to one and ignores
// unknown top-level fields. Neither is safe for a stored private claim that
// will be replaced after withdrawal. A supported component patch stays opaque.
fn portable_saved_stack(stack: &Compound) -> bool {
    if !stack.keys().all(|key| {
        matches!(
            key.to_string().as_deref(),
            Ok("id" | "count" | "components")
        )
    }) || !matches!(stack.get(&"id".into()), Some(Tag::String(id))
        if id.to_string().is_ok_and(|id| Identifier::parse(&id).is_ok()))
        || stack
            .get(&"components".into())
            .is_some_and(|patch| !matches!(patch, Tag::Compound(_)))
    {
        return false;
    }
    // Accept the same positive integral counts as the SDK, but not its
    // implicit default. Horizon's writer uses Int or Long.
    let count = match stack.get(&"count".into()) {
        Some(Tag::Byte(value)) => i64::from(*value),
        Some(Tag::Short(value)) => i64::from(*value),
        Some(Tag::Int(value)) => i64::from(*value),
        Some(Tag::Long(value)) => *value,
        _ => return false,
    };
    (1..=i64::from(u32::MAX)).contains(&count)
}

/// Redacted categories for operator inspection. Never include a slot,
/// item ID, component, owner key or count in command feedback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SavedClaimError {
    Missing,
    OwnerKey,
    Inventory,
    Slots,
    StackFormat,
    ItemRegistry,
    ItemDecode,
}

// Refuse an ambiguous layout instead of treating unrecognized keys as empty.
fn saved_slots(
    data: &Compound,
    player: u128,
) -> Result<[Option<&Compound>; SLOTS], SavedClaimError> {
    let key = player_key(player);
    if has_owner_alias(data, &key) {
        return Err(SavedClaimError::OwnerKey);
    }
    let inventory = match data.get(&key.as_str().into()) {
        Some(Tag::Compound(inventory)) => inventory,
        Some(_) => return Err(SavedClaimError::Inventory),
        None => return Err(SavedClaimError::Missing),
    };
    portable_slots(inventory)
}

fn portable_slots(inventory: &Compound) -> Result<[Option<&Compound>; SLOTS], SavedClaimError> {
    if inventory.len() > SLOTS {
        return Err(SavedClaimError::Slots);
    }
    let mut slots = [None; SLOTS];
    for (key, value) in inventory {
        let index = key
            .to_string()
            .ok()
            .and_then(|key| slot_index(&key))
            .ok_or(SavedClaimError::Slots)?;
        let Tag::Compound(stack) = value else {
            return Err(SavedClaimError::StackFormat);
        };
        if !portable_saved_stack(stack) {
            return Err(SavedClaimError::StackFormat);
        }
        slots[index] = Some(stack);
    }
    Ok(slots)
}

pub fn validate_inventory_layout(data: &Compound, player: u128) -> Result<(), ()> {
    saved_slots(data, player).map(|_| ()).map_err(|_| ())
}

/// Apply the same format and item decode checks as the private menu, using
/// only a snapshot. A usable depleted claim is indistinguishable from a
/// usable stocked claim in the report.
pub(crate) fn inspect_inventory(
    host: &dyn Host,
    data: &Compound,
    player: u128,
) -> Result<(), SavedClaimError> {
    for stack in saved_slots(data, player)?.into_iter().flatten() {
        if ItemStack::from_nbt(host, stack).is_some() {
            continue;
        }
        let Some(Tag::String(id)) = stack.get(&"id".into()) else {
            return Err(SavedClaimError::StackFormat);
        };
        let id = id.to_string().map_err(|_| SavedClaimError::StackFormat)?;
        let id = Identifier::parse(&id).map_err(|_| SavedClaimError::StackFormat)?;
        return Err(if host.item_key(&id).is_none() {
            SavedClaimError::ItemRegistry
        } else {
            SavedClaimError::ItemDecode
        });
    }
    Ok(())
}

fn readable_claim_owners<'a>(
    host: &'a dyn Host,
    data: &'a Compound,
) -> impl Iterator<Item = Result<u128, ()>> + 'a {
    data.iter().filter_map(move |(name, inventory)| {
        // An invalid UTF-16 suffix cannot be a canonical UUID, but a
        // recognizable prefix still marks it as a claim we cannot interpret.
        let key = name.to_string_lossy();
        if !key.starts_with(PLAYER_PREFIX) {
            return None;
        }
        let Some(owner) = claim_owner(&key).filter(|owner| key == player_key(*owner)) else {
            return Some(Err(()));
        };
        let Tag::Compound(inventory) = inventory else {
            return Some(Err(()));
        };
        Some(portable_slots(inventory).map_err(|_| ()).and_then(|slots| {
            // Use the same codec as private inventory reads. A well-formed
            // ID may not resolve after a mod is removed. Do not discard its
            // saved slot (or anyone else's) while the current host refuses it.
            slots
                .into_iter()
                .flatten()
                .all(|saved| ItemStack::from_nbt(host, saved).is_some())
                .then_some(owner)
                .ok_or(())
        }))
    })
}

/// A new background deadline needs a current confirmed claim, not just an
/// operator-prepared holder, migrated history, or an inventory whose first
/// menu never opened. Refuse the entire schedule on any unclear owner record.
pub fn can_start_tick_timer(host: &dyn Host, data: &Compound) -> bool {
    let mut confirmed = false;
    for owner in readable_claim_owners(host, data) {
        let Ok(owner) = owner else { return false };
        // v0.4.3 wrote inventories without an open-history key. Once
        // present, only an accounted open is admissible for background timing.
        if data
            .get(&opened_key(owner).as_str().into())
            .is_some_and(|marker| marker != &OPEN_ACCOUNTED)
        {
            return false;
        }
        confirmed = true;
    }
    confirmed
}

pub fn claims_readable(host: &dyn Host, data: &Compound) -> bool {
    readable_claim_owners(host, data).all(|owner| owner.is_ok())
}

/// Automatic removal discards the whole holder, unlike a refresh or reset.
/// Do not claim ownership of extension fields that happen to use our prefix.
/// Shared slots and private inventories are validated by their existing guards.
pub(crate) fn decay_metadata_is_known(data: &Compound) -> bool {
    data.iter().all(|(key, value)| {
        let Ok(key) = key.to_string() else {
            return false;
        };
        match key.as_str() {
            TABLE | TITLE => matches!(value, Tag::String(_)),
            TABLE_SEED => matches!(value, Tag::Long(_)),
            "Items" => true,
            "components" => matches!(value, Tag::Compound(patch) if patch.is_empty()),
            name if crate::lifecycle::known_decay_timer_field(name, value)
                || name.starts_with(PLAYER_PREFIX) =>
            {
                true
            }
            name => name.strip_prefix(OPENED_PREFIX).is_some_and(|id| {
                id.len() == 32
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                    && matches!(value, &OPEN_PENDING | &OPEN_ACCOUNTED)
            }),
        }
    })
}

/// A timed refresh must not erase private records the current host cannot
/// read. Check all saved claims before changing any claim or open history.
pub fn try_refresh_inventories(host: &dyn Host, data: &mut Compound) -> bool {
    if !claims_readable(host, data) {
        return false;
    }
    clear_inventories(data);
    true
}

pub fn clear_inventories(data: &mut Compound) {
    let owners: Vec<_> = data
        .keys()
        .filter_map(|name| claim_owner(&name.to_string_lossy()))
        .collect();
    data.retain(|name, _| claim_owner(&name.to_string_lossy()).is_none());
    for owner in owners {
        prepare_open_history(data, owner, true);
    }
}

pub fn read_inventory(
    host: &dyn Host,
    data: &Compound,
    player: u128,
) -> Result<Vec<Option<ItemStack>>, ()> {
    saved_slots(data, player)
        .map_err(|_| ())?
        .into_iter()
        .map(|stack| match stack {
            Some(stack) => ItemStack::from_nbt(host, stack).map(Some).ok_or(()),
            None => Ok(None),
        })
        .collect()
}

/// Debit just the selected saved slot. The inventory is already decoded for
/// the menu, but revalidate the target and keep its original NBT representation
/// and every other slot intact. A depleted claim remains present.
pub fn withdraw_slot(
    host: &dyn Host,
    data: &mut Compound,
    player: u128,
    slot: usize,
    expected: &ItemStack,
    taken: u32,
) -> Result<(), ()> {
    let remaining = expected.count().checked_sub(taken).ok_or(())?;
    if taken == 0 {
        return Err(());
    }
    let saved = saved_slots(data, player)
        .map_err(|_| ())?
        .get(slot)
        .copied()
        .flatten()
        .ok_or(())?;
    if ItemStack::from_nbt(host, saved).as_ref() != Some(expected) {
        return Err(());
    }
    let count = match saved.get(&"count".into()) {
        Some(Tag::Byte(_)) => Tag::Byte(i8::try_from(remaining).map_err(|_| ())?),
        Some(Tag::Short(_)) => Tag::Short(i16::try_from(remaining).map_err(|_| ())?),
        Some(Tag::Int(_)) => Tag::Int(i32::try_from(remaining).map_err(|_| ())?),
        Some(Tag::Long(_)) => Tag::Long(i64::from(remaining)),
        _ => return Err(()),
    };
    let Some(Tag::Compound(inventory)) = data.get_mut(&player_key(player).as_str().into()) else {
        return Err(());
    };
    let key = slot.to_string();
    if remaining == 0 {
        inventory.remove(&key.as_str().into());
    } else {
        let Some(Tag::Compound(stack)) = inventory.get_mut(&key.as_str().into()) else {
            return Err(());
        };
        stack.insert("count".into(), count);
    }
    Ok(())
}

fn encode(host: &dyn Host, slots: &[Option<ItemStack>]) -> Result<Compound, ()> {
    if slots.len() > SLOTS {
        return Err(());
    }
    let mut inventory = Compound::new();
    for (slot, stack) in slots.iter().enumerate() {
        if let Some(stack) = stack {
            inventory.insert(
                slot.to_string().as_str().into(),
                Tag::Compound(stack.to_nbt(host).ok_or(())?),
            );
        }
    }
    Ok(inventory)
}

pub fn set_inventory(
    host: &dyn Host,
    data: &mut Compound,
    player: u128,
    slots: &[Option<ItemStack>],
) -> Result<(), ()> {
    data.insert(
        player_key(player).as_str().into(),
        Tag::Compound(encode(host, slots)?),
    );
    Ok(())
}

pub fn replace(
    host: &mut dyn ServerHost,
    entity: BlockEntityRef,
    data: Compound,
) -> Result<(), ()> {
    // A merge would retain the keys of items that the player took.
    entity
        .replace_data(host, data)
        .map_err(|_| ())?
        .then_some(())
        .ok_or(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::{prelude::ItemsHost, testing::FakeHost};

    #[test]
    fn refused_menu_keeps_the_saved_roll_and_retries_credit_only_once() {
        let mut data = Compound::new();
        let host = FakeHost::new();
        set_inventory(&host, &mut data, 1, &[]).unwrap();
        assert!(prepare_open_history(&mut data, 1, false));
        assert!(pending_first_open(&data, 1));
        assert!(!pending_first_open(&data, 2));
        let roll = data.get(&player_key(1).as_str().into()).cloned();

        // The refused open never calls complete_first_open. The next open
        // reads the existing inventory and pending marker from the save.
        let mut reloaded = data.clone();
        assert!(pending_first_open(&reloaded, 1));
        assert!(!prepare_open_history(&mut reloaded, 1, true));
        assert!(complete_first_open(&mut reloaded, 1));
        assert_eq!(reloaded.get(&player_key(1).as_str().into()).cloned(), roll);
        assert!(!complete_first_open(&mut reloaded, 1));
        assert!(!complete_first_open(&mut reloaded, 2));
        clear_inventories(&mut reloaded);
        assert!(!prepare_open_history(&mut reloaded, 1, false));
        assert!(!complete_first_open(&mut reloaded, 1));
    }

    #[test]
    fn legacy_claims_cannot_be_backfilled_by_open_reset_or_refresh() {
        let mut data = Compound::new();
        let host = FakeHost::new();
        for player in [1, 2, 3, 4] {
            set_inventory(&host, &mut data, player, &[]).unwrap();
        }
        assert!(has_inventory(&data, 1));
        assert!(prepare_open_history(&mut data, 1, true)); // reopens an old claim
        assert_eq!(remove_inventory(&mut data, 2), ResetClaim::Removed); // reset before first open on this build
        data.insert(opened_key(4).as_str().into(), Tag::Int(77)); // unknown marker
        clear_inventories(&mut data); // refresh or reset-all before any reopen for 3
        for player in [1, 2, 3, 4] {
            assert!(!has_inventory(&data, player));
            assert!(!prepare_open_history(&mut data, player, false));
            assert!(!complete_first_open(&mut data, player));
        }
        assert_eq!(
            data.get(&opened_key(4).as_str().into()),
            Some(&Tag::Int(77))
        );
        assert!(prepare_open_history(&mut data, 5, false));
        assert!(complete_first_open(&mut data, 5));
        assert!(!complete_first_open(&mut data, 5));
    }

    #[test]
    fn refresh_does_not_consume_pending_credit_from_an_unopened_menu() {
        let mut data = Compound::new();
        let host = FakeHost::new();
        set_inventory(&host, &mut data, 1, &[]).unwrap();
        assert!(prepare_open_history(&mut data, 1, false));
        assert_eq!(remove_inventory(&mut data, 1), ResetClaim::Removed);
        assert!(pending_first_open(&data, 1));
        set_inventory(&host, &mut data, 1, &[]).unwrap();
        clear_inventories(&mut data);
        assert!(pending_first_open(&data, 1));
        assert!(!has_inventory(&data, 1));
    }

    #[test]
    fn claim_pages_are_bounded_sorted_read_only_and_skip_malformed_keys() {
        let mut data = Compound::new();
        for owner in (0..19).rev().chain([u128::MAX]) {
            let mut slots = Compound::new();
            if owner % 2 != 0 {
                // Listing must not attempt to resolve or expose this payload.
                slots.insert("0".into(), Tag::String("opaque fixture".into()));
            }
            data.insert(player_key(owner).as_str().into(), Tag::Compound(slots));
        }
        data.insert(player_key(20).as_str().into(), Tag::Int(1));
        data.insert("lootr_player_bad".into(), Tag::Compound(Compound::new()));
        data.insert(
            "lootr_player_0000000000000000000000000000000A".into(),
            Tag::Compound(Compound::new()),
        );
        data.insert(
            "lootr_opened_00000000000000000000000000000015".into(),
            Tag::Byte(1),
        );
        let saved = data.clone();

        let first = claim_page(&data, None);
        assert_eq!(first.total, 20);
        assert_eq!(first.owners, (0..8).collect::<Vec<_>>());
        assert!(first.has_more);
        let next = claim_page(&data, first.owners.last().copied());
        assert_eq!(next.total, 20);
        assert_eq!(next.owners, (8..16).collect::<Vec<_>>());
        assert!(next.has_more);
        let last = claim_page(&data, next.owners.last().copied());
        assert_eq!(last.owners, [16, 17, 18, u128::MAX]);
        assert!(!last.has_more);
        assert!(claim_page(&data, Some(u128::MAX)).owners.is_empty());
        assert_eq!(data, saved);
    }

    #[test]
    fn opener_history_pages_skip_pending_and_malformed_markers_without_inspecting_claims() {
        let mut data = Compound::new();
        for owner in (1..=19).rev().chain([u128::MAX]) {
            data.insert(opened_key(owner).as_str().into(), OPEN_ACCOUNTED);
        }
        data.insert(opened_key(101).as_str().into(), OPEN_PENDING);
        data.insert(opened_key(102).as_str().into(), Tag::Int(1));
        data.insert(opened_key(103).as_str().into(), Tag::Byte(2));
        data.insert(
            "lootr_opened_0000000000000000000000000000006A".into(),
            OPEN_ACCOUNTED,
        );
        data.insert("lootr_opened_bad".into(), OPEN_ACCOUNTED);
        data.insert(
            player_key(104).as_str().into(),
            Tag::Compound(Compound::new()),
        );
        let mut opaque = Compound::new();
        opaque.insert("0".into(), Tag::String("not an item stack".into()));
        data.insert(player_key(1).as_str().into(), Tag::Compound(opaque));
        let saved = data.clone();

        let first = history_page(&data, None);
        assert_eq!(first.total, 20);
        assert_eq!(first.owners, (1..=8).collect::<Vec<_>>());
        assert!(first.has_more);
        let next = history_page(&data, first.owners.last().copied());
        assert_eq!(next.total, 20);
        assert_eq!(next.owners, (9..=16).collect::<Vec<_>>());
        assert!(next.has_more);
        let last = history_page(&data, next.owners.last().copied());
        assert_eq!(last.owners, [17, 18, 19, u128::MAX]);
        assert!(!last.has_more);
        assert!(history_page(&data, Some(u128::MAX)).owners.is_empty());
        assert_eq!(data, saved);

        assert_eq!(remove_inventory(&mut data, 1), ResetClaim::Removed);
        assert!(history_page(&data, None).owners.contains(&1));
        assert!(!claim_page(&data, None).owners.contains(&1));
        assert!(complete_first_open(&mut data, 101));
        assert_eq!(history_page(&data, Some(100)).owners, [101, u128::MAX]);
    }

    #[test]
    fn detaching_pending_loot_keeps_unrelated_fields_and_backup_for_restore() {
        let mut original = Compound::new();
        original.insert(
            "LootTable".into(),
            Tag::String("fixture:chests/test".into()),
        );
        original.insert("LootTableSeed".into(), Tag::Long(i64::MIN));
        original.insert("CustomName".into(), Tag::String("Named fixture".into()));
        original.insert("Unrelated".into(), Tag::Int(23));

        let detached = without_pending_loot(&original);
        assert!(!detached.contains_key(&"LootTable".into()));
        assert!(!detached.contains_key(&"LootTableSeed".into()));
        for key in ["CustomName", "Unrelated"] {
            assert_eq!(detached.get(&key.into()), original.get(&key.into()));
        }
        let new = initial_data("fixture:chests/test", Some("Named fixture"), &original);
        assert_eq!(new.get(&TABLE_SEED.into()), Some(&Tag::Long(i64::MIN)));
        assert_eq!(
            original.get(&"LootTableSeed".into()),
            Some(&Tag::Long(i64::MIN))
        );
        assert_eq!(
            table(&original, "LootTable").as_deref(),
            Some("fixture:chests/test")
        );
    }

    #[test]
    fn detaching_vanilla_loot_does_not_create_first_open_credit() {
        let table = "fixture:chests/test";
        let mut old = Compound::new();
        old.insert("LootTable".into(), Tag::String(table.into()));
        old.insert("LootTableSeed".into(), Tag::Long(-1234567890123));
        let detached = without_pending_loot(&old);
        assert!(detached.is_empty());

        let host = FakeHost::new();
        let mut private = initial_data(table, None, &old);
        assert_eq!(claimed_players(&private), 0);
        assert!(!pending_first_open(&private, 1));
        assert!(!pending_first_open(&private, 2));

        set_inventory(&host, &mut private, 1, &[]).unwrap();
        assert!(prepare_open_history(&mut private, 1, false));
        assert!(complete_first_open(&mut private, 1));
        assert!(!complete_first_open(&mut private, 2));
        assert!(!has_inventory(&private, 2));
        assert_eq!(remove_inventory(&mut private, 1), ResetClaim::Removed);
        assert!(!prepare_open_history(&mut private, 1, false));
        assert_eq!(
            private.get(&TABLE_SEED.into()),
            Some(&Tag::Long(-1234567890123))
        );
    }

    #[test]
    fn conversion_only_copies_a_typed_seed_and_resets_keep_it() {
        let table = "fixture:chests/test";
        let mut original = Compound::new();
        original.insert("Items".into(), Tag::Int(99));
        assert!(!initial_data(table, None, &original).contains_key(&TABLE_SEED.into()));
        original.insert("LootTableSeed".into(), Tag::Int(123));
        assert!(!initial_data(table, None, &original).contains_key(&TABLE_SEED.into()));
        for seed in [0, i64::MIN, i64::MAX] {
            original.insert("LootTableSeed".into(), Tag::Long(seed));
            let mut data = initial_data(table, Some("Fixture"), &original);
            assert!(!data.contains_key(&"Items".into()));
            assert!(!data.contains_key(&"LootTableSeed".into()));
            set_inventory(&FakeHost::new(), &mut data, 1, &[]).unwrap();
            clear_inventories(&mut data);
            assert!(!has_inventory(&data, 1));
            assert_eq!(data.get(&TABLE_SEED.into()), Some(&Tag::Long(seed)));
            assert_eq!(super::table(&data, TABLE).as_deref(), Some(table));
        }
    }

    #[test]
    fn personal_slots_preserve_components_and_an_empty_inventory_remains_claimed() {
        let mut host = FakeHost::new();
        let item = Identifier::parse("minecraft:iron_sword").unwrap();
        host.registries.resolve_items([item.clone()]).unwrap();
        let mut sword = ItemStack::of(host.item_key(&item).unwrap());
        sword.set_damage(24);
        let mut slots = vec![None; SLOTS];
        slots[7] = Some(sword);
        let mut data = Compound::new();
        data.insert(
            player_key(1).as_str().into(),
            Tag::Compound(encode(&host, &slots).unwrap()),
        );
        data.insert(
            player_key(2).as_str().into(),
            Tag::Compound(Compound::new()),
        );

        let load = |player| read_inventory(&host, &data, player).unwrap();
        let first = load(1);
        assert_eq!(first[7].as_ref().unwrap().damage(), 24);
        assert_eq!(first.iter().flatten().count(), 1);
        assert!(load(2).iter().all(Option::is_none));
        assert!(has_inventory(&data, 2));
        assert!(!has_inventory(&data, 3));
    }

    #[test]
    fn saved_claims_accept_only_canonical_slot_keys_and_compound_stacks() {
        let mut host = FakeHost::new();
        let diamond = Identifier::parse("minecraft:diamond").unwrap();
        host.registries.resolve_items([diamond.clone()]).unwrap();
        let stack = ItemStack::of(host.item_key(&diamond).unwrap());
        let full = vec![Some(stack.clone()); SLOTS];
        let mut data = Compound::new();
        set_inventory(&host, &mut data, 1, &full).unwrap();
        set_inventory(&host, &mut data, 2, &[Some(stack)]).unwrap();
        assert_eq!(read_inventory(&host, &data, 1).unwrap(), full);
        let original = data.clone();
        assert!(set_inventory(&host, &mut data, 1, &vec![None; SLOTS + 1]).is_err());
        assert_eq!(data, original);

        for (bad_key, bad_value) in [
            ("27", Tag::Compound(Compound::new())),
            ("00", Tag::Compound(Compound::new())),
            ("+0", Tag::Compound(Compound::new())),
            ("-1", Tag::Compound(Compound::new())),
            ("９", Tag::Compound(Compound::new())),
            ("extra", Tag::Compound(Compound::new())),
            ("0", Tag::Int(42)),
        ] {
            let mut saved = original.clone();
            let Some(Tag::Compound(owner)) = saved.get_mut(&player_key(1).as_str().into()) else {
                unreachable!();
            };
            // Keep the entry count in range so this tests the key or value.
            owner.remove(&"26".into());
            owner.insert(bad_key.into(), bad_value);
            let before = saved.clone();
            assert!(has_inventory(&saved, 1));
            assert!(validate_inventory_layout(&saved, 1).is_err(), "{bad_key}");
            assert!(read_inventory(&host, &saved, 1).is_err(), "{bad_key}");
            assert!(validate_inventory_layout(&saved, 2).is_ok(), "{bad_key}");
            assert_eq!(read_inventory(&host, &saved, 2).unwrap()[0], full[0]);
            assert_eq!(saved, before);
        }
    }

    #[test]
    fn an_owner_key_alias_is_not_a_missing_claim_or_a_second_inventory() {
        const A: u128 = 0xabcd;
        const B: u128 = 0xabce;
        let mut host = FakeHost::new();
        let diamond = Identifier::parse("minecraft:diamond").unwrap();
        host.registries.resolve_items([diamond.clone()]).unwrap();
        let stack = ItemStack::of(host.item_key(&diamond).unwrap());
        let key = player_key(A);
        let alias = "lootr_player_0000000000000000000000000000AbCd";
        let mut data = Compound::new();
        set_inventory(&host, &mut data, A, &[Some(stack.clone())]).unwrap();
        set_inventory(&host, &mut data, B, &[Some(stack.clone())]).unwrap();
        let original = data.remove(&key.as_str().into()).unwrap();
        data.insert(alias.into(), original.clone());
        let before = data.clone();
        assert!(
            has_inventory(&data, A),
            "alias-only owners must not roll again"
        );
        assert!(validate_inventory_layout(&data, A).is_err());
        assert!(read_inventory(&host, &data, A).is_err());
        assert_eq!(
            read_inventory(&host, &data, B).unwrap()[0],
            Some(stack.clone())
        );
        assert_eq!(data, before);

        data.insert(key.as_str().into(), original);
        let before = data.clone();
        assert!(has_inventory(&data, A));
        assert!(validate_inventory_layout(&data, A).is_err());
        assert!(read_inventory(&host, &data, A).is_err());
        assert_eq!(
            read_inventory(&host, &data, B).unwrap()[0],
            Some(stack.clone())
        );
        assert_eq!(data, before);
        data.remove(&alias.into());
        assert_eq!(read_inventory(&host, &data, A).unwrap()[0], Some(stack));
    }

    #[test]
    fn targeted_reset_never_removes_one_spelling_of_an_ambiguous_owner() {
        const OWNER: u128 = 0xabcd;
        const OTHER: u128 = 0xabce;
        let key = player_key(OWNER);
        let alias = "lootr_player_0000000000000000000000000000AbCd";
        let mut data = Compound::from([
            (TABLE.into(), Tag::String("lootr_qa:chests/sample".into())),
            (TABLE_SEED.into(), Tag::Long(-555)),
            ("lootr_refresh_at".into(), Tag::Long(800)),
            (
                player_key(OTHER).as_str().into(),
                Tag::Compound(Compound::new()),
            ),
            (alias.into(), Tag::Compound(Compound::new())),
        ]);
        let alias_only = data.clone();
        assert_eq!(
            remove_inventory(&mut data, OWNER),
            ResetClaim::AmbiguousOwner
        );
        assert_eq!(data, alias_only);

        data.insert(key.as_str().into(), Tag::Compound(Compound::new()));
        let duplicate = data.clone();
        assert_eq!(
            remove_inventory(&mut data, OWNER),
            ResetClaim::AmbiguousOwner
        );
        assert_eq!(data, duplicate);

        data.remove(&alias.into());
        assert_eq!(remove_inventory(&mut data, OWNER), ResetClaim::Removed);
        let mut expected = alias_only;
        expected.remove(&alias.into());
        expected.insert(opened_key(OWNER).as_str().into(), OPEN_ACCOUNTED);
        assert_eq!(data, expected);
    }

    #[test]
    fn withdrawal_refuses_an_alias_added_after_the_owner_opened() {
        const OWNER: u128 = 0xabcd;
        const OTHER: u128 = 0xabce;
        let key = player_key(OWNER);
        let alias = "lootr_player_0000000000000000000000000000AbCd";
        let mut host = FakeHost::new();
        let emerald = Identifier::parse("minecraft:emerald").unwrap();
        host.registries.resolve_items([emerald.clone()]).unwrap();
        let stack = ItemStack::new(host.item_key(&emerald).unwrap(), 4).unwrap();
        let mut data = Compound::from([(TABLE_SEED.into(), Tag::Long(-555))]);
        set_inventory(&host, &mut data, OWNER, &[Some(stack.clone())]).unwrap();
        set_inventory(&host, &mut data, OTHER, &[Some(stack.clone())]).unwrap();
        let offered = read_inventory(&host, &data, OWNER).unwrap()[0]
            .clone()
            .unwrap();
        let canonical = data.get(&key.as_str().into()).unwrap().clone();
        data.insert(alias.into(), canonical);

        for alias_only in [false, true] {
            if alias_only {
                data.remove(&key.as_str().into());
            }
            let before = data.clone();
            assert!(withdraw_slot(&host, &mut data, OWNER, 0, &offered, 1).is_err());
            assert_eq!(data, before);
        }

        assert_eq!(withdraw_slot(&host, &mut data, OTHER, 0, &stack, 1), Ok(()));
        assert_eq!(
            read_inventory(&host, &data, OTHER).unwrap()[0]
                .as_ref()
                .unwrap()
                .count(),
            3
        );
        assert_eq!(data.get(&TABLE_SEED.into()), Some(&Tag::Long(-555)));
        assert!(!data.contains_key(&key.as_str().into()));

        let original = data.remove(&alias.into()).unwrap();
        data.insert(key.as_str().into(), original);
        assert_eq!(
            withdraw_slot(&host, &mut data, OWNER, 0, &offered, 1),
            Ok(())
        );
        assert_eq!(
            read_inventory(&host, &data, OWNER).unwrap()[0]
                .as_ref()
                .unwrap()
                .count(),
            3
        );
    }

    #[test]
    fn saved_stacks_never_default_a_missing_count_or_drop_an_unknown_field() {
        let mut host = FakeHost::new();
        let diamond = Identifier::parse("minecraft:diamond").unwrap();
        host.registries.resolve_items([diamond.clone()]).unwrap();
        let stack = ItemStack::of(host.item_key(&diamond).unwrap());
        let good = stack.to_nbt(&host).unwrap();
        let mut data = Compound::new();
        set_inventory(&host, &mut data, 2, &[Some(stack.clone())]).unwrap();
        for (field, value) in [
            ("count", None),
            ("count", Some(Tag::Int(0))),
            ("count", Some(Tag::Long(i64::from(u32::MAX) + 1))),
            ("count", Some(Tag::String("1".into()))),
            ("components", Some(Tag::Int(1))),
            ("extension", Some(Tag::Int(1))),
        ] {
            let mut bad = good.clone();
            if let Some(value) = value {
                bad.insert(field.into(), value);
            } else {
                bad.remove(&field.into());
            }
            if (field == "count" && !bad.contains_key(&"count".into())) || field == "extension" {
                // The pinned SDK accepts both, but a persisting withdrawal
                // would invent a count or erase the extra stack field.
                assert_eq!(ItemStack::from_nbt(&host, &bad), Some(stack.clone()));
            }
            data.insert(
                player_key(1).as_str().into(),
                Tag::Compound(Compound::from([("0".into(), Tag::Compound(bad))])),
            );
            let before = data.clone();
            assert!(has_inventory(&data, 1));
            assert!(validate_inventory_layout(&data, 1).is_err(), "{field}");
            assert!(read_inventory(&host, &data, 1).is_err(), "{field}");
            assert_eq!(
                read_inventory(&host, &data, 2).unwrap()[0],
                Some(stack.clone())
            );
            assert_eq!(data, before);
        }
        // Existing positive integral encodings and opaque component patches
        // still work. This guard validates the envelope, not item semantics.
        let mut named = good;
        named.insert(
            "components".into(),
            Tag::Compound(Compound::from([(
                "minecraft:custom_name".into(),
                Tag::String("Test cache".into()),
            )])),
        );
        for count in [Tag::Byte(2), Tag::Short(2), Tag::Int(2), Tag::Long(2)] {
            let mut saved = named.clone();
            saved.insert("count".into(), count);
            assert!(portable_saved_stack(&saved));
            assert_eq!(ItemStack::from_nbt(&host, &saved).unwrap().count(), 2);
        }
    }

    #[test]
    fn withdrawal_preserves_the_untouched_slots_and_raw_remainder() {
        let mut host = FakeHost::new();
        let emerald = Identifier::parse("minecraft:emerald").unwrap();
        let diamond = Identifier::parse("minecraft:diamond").unwrap();
        host.registries
            .resolve_items([emerald.clone(), diamond.clone()])
            .unwrap();
        let saved_stack = |id: &Identifier, count: Tag| {
            Compound::from([
                ("id".into(), Tag::String(id.to_string().as_str().into())),
                ("count".into(), count),
                (
                    "components".into(),
                    Tag::compound([
                        ("minecraft:custom_name", Tag::String("Stocked".into())),
                        (
                            "minecraft:custom_data",
                            Tag::compound([("fixture", Tag::Short(25))]),
                        ),
                    ]),
                ),
            ])
        };
        for (before, remaining) in [
            (Tag::Byte(4), Tag::Byte(3)),
            (Tag::Short(4), Tag::Short(3)),
            (Tag::Int(4), Tag::Int(3)),
            (Tag::Long(4), Tag::Long(3)),
        ] {
            let selected = saved_stack(&emerald, before);
            let expected = ItemStack::from_nbt(&host, &selected).unwrap();
            let sibling = Tag::Compound(saved_stack(&diamond, Tag::Short(2)));
            let other = Tag::compound([("13", sibling.clone())]);
            let mut data = Compound::from([
                (
                    player_key(1).as_str().into(),
                    Tag::compound([
                        ("3", Tag::Compound(selected.clone())),
                        ("5", sibling.clone()),
                    ]),
                ),
                (player_key(2).as_str().into(), other.clone()),
                (TABLE_SEED.into(), Tag::Long(-4000000000)),
                ("lootr_refresh_at".into(), Tag::Long(200)),
            ]);
            let pristine = data.clone();

            for (slot, source, taken) in [
                (3, expected.clone(), 0),
                (3, expected.clone(), 5),
                (5, expected.clone(), 1),
                (8, expected.clone(), 1),
                (SLOTS, expected.clone(), 1),
            ] {
                assert!(withdraw_slot(&host, &mut data, 1, slot, &source, taken).is_err());
                assert_eq!(data, pristine);
            }
            assert_eq!(withdraw_slot(&host, &mut data, 1, 3, &expected, 1), Ok(()));
            let mut exact_remainder = selected;
            exact_remainder.insert("count".into(), remaining);
            let claim =
                |root: &Compound, player| root.get(&player_key(player).as_str().into()).cloned();
            assert_eq!(
                claim(&data, 1),
                Some(Tag::compound([
                    ("3", Tag::Compound(exact_remainder)),
                    ("5", sibling.clone()),
                ]))
            );
            assert_eq!(claim(&data, 2), Some(other));
            assert_eq!(
                data.get(&TABLE_SEED.into()),
                pristine.get(&TABLE_SEED.into())
            );
            assert_eq!(
                data.get(&"lootr_refresh_at".into()),
                pristine.get(&"lootr_refresh_at".into())
            );

            let after = read_inventory(&host, &data, 1).unwrap();
            assert_eq!(after[3].as_ref().unwrap().count(), 3);
            assert!(withdraw_slot(&host, &mut data, 1, 3, &expected, 1).is_err());
            let remaining = after[3].as_ref().unwrap();
            assert_eq!(withdraw_slot(&host, &mut data, 1, 3, remaining, 3), Ok(()));
            assert_eq!(claim(&data, 1), Some(Tag::compound([("5", sibling)])));
            assert_eq!(
                withdraw_slot(&host, &mut data, 1, 5, after[5].as_ref().unwrap(), 2),
                Ok(())
            );
            assert_eq!(claim(&data, 1), Some(Tag::Compound(Compound::new())));
            assert!(has_inventory(&data, 1));
        }
    }

    #[test]
    fn resetting_one_claim_does_not_change_another() {
        let mut data = Compound::new();
        data.insert(
            player_key(1).as_str().into(),
            Tag::Compound(Compound::new()),
        );
        data.insert(
            player_key(2).as_str().into(),
            Tag::Compound(Compound::new()),
        );
        data.insert(
            "lootr_table".into(),
            Tag::String("minecraft:chests/simple_dungeon".into()),
        );
        assert_eq!(claimed_players(&data), 2);
        assert_eq!(remove_inventory(&mut data, 1), ResetClaim::Removed);
        assert_eq!(remove_inventory(&mut data, 1), ResetClaim::Missing);
        assert!(!has_inventory(&data, 1));
        assert!(has_inventory(&data, 2));
        assert_eq!(claimed_players(&data), 1);
        clear_inventories(&mut data);
        assert_eq!(claimed_players(&data), 0);
        assert!(table(&data, TABLE).is_some());
    }

    #[test]
    fn targeted_reset_cannot_discard_an_unreadable_claim() {
        let host = crate::api::testing::FakeHost::new();
        let owner = 0xab;
        let key = player_key(owner);
        let mut data = Compound::from([
            (
                key.as_str().into(),
                Tag::compound([("27", Tag::String("opaque".into()))]),
            ),
            (
                player_key(2).as_str().into(),
                Tag::Compound(Compound::new()),
            ),
            ("lootr_table_seed".into(), Tag::Long(-771)),
            ("lootr_refresh_at".into(), Tag::Long(100_000)),
            ("lootr_generation".into(), Tag::Long(42)),
        ]);
        let original = data.clone();
        assert!(matches!(
            reset_owned_claim(&host, &mut data, owner),
            Err(SavedClaimError::Slots)
        ));
        assert_eq!(data, original);

        // Also preserve valid-shaped records the current registry cannot load.
        data.insert(
            key.as_str().into(),
            Tag::compound([(
                "0",
                Tag::compound([
                    ("id", Tag::String("fixture:unavailable_item".into())),
                    ("count", Tag::Int(1)),
                ]),
            )]),
        );
        let original = data.clone();
        assert!(matches!(
            reset_owned_claim(&host, &mut data, owner),
            Err(SavedClaimError::ItemRegistry)
        ));
        assert_eq!(data, original);

        // Someone else's unreadable claim does not block a deliberate reset
        // of a known depleted claim and the wrong owner is still absent.
        assert_eq!(
            reset_owned_claim(&host, &mut data, 3),
            Ok(ResetClaim::Missing)
        );
        assert_eq!(
            reset_owned_claim(&host, &mut data, 2),
            Ok(ResetClaim::Removed)
        );
        assert_eq!(
            data.get(&key.as_str().into()),
            original.get(&key.as_str().into())
        );
        for field in ["lootr_table_seed", "lootr_refresh_at", "lootr_generation"] {
            assert_eq!(data.get(&field.into()), original.get(&field.into()));
        }
    }
}
