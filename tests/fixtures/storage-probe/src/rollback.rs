//! Aborted transaction probes of the public storage interface. This fixture
//! never commits either a probe insert or a probe extraction.
use super::{Expected, SIDES, api};
use api::{
    HostTransaction, ITEMS, Identifier, ItemResource, ItemStack, LevelRef, STORAGE, ServerHost,
    Transaction,
};
use std::convert::Infallible;

pub(super) fn observe_aborted<T>(
    host: &mut dyn ServerHost,
    work: impl FnOnce(&mut dyn ServerHost, &Transaction) -> T,
) -> T {
    let result: Result<Infallible, T> = host.transaction(|host, tx| Err(work(host, tx)));
    match result {
        Err(observation) => observation,
        Ok(impossible) => match impossible {},
    }
}

#[derive(Clone, Copy)]
enum Move {
    Insert,
    Extract,
}

fn check_control(
    host: &mut dyn ServerHost,
    amount: impl Fn(&mut dyn ServerHost) -> Option<u64>,
    transfer: impl Fn(&mut dyn ServerHost, &Transaction, Move) -> u64,
) -> Result<(), &'static str> {
    for (operation, wanted) in [(Move::Extract, 0), (Move::Insert, 2)] {
        if amount(host) != Some(1) {
            return Err("the control did not contain exactly one probe item before the write");
        }
        let (moved, inside) = observe_aborted(host, |host, tx| {
            (transfer(host, tx, operation), amount(host))
        });
        if amount(host) != Some(1) {
            return Err("the control did not return to one item on abort");
        }
        if moved != 1 || inside != Some(wanted) {
            return Err("the control did not observe the expected write within the transaction");
        }
    }
    Ok(())
}

pub(super) fn resource(host: &dyn ServerHost, id: &str) -> Option<ItemResource> {
    let id = Identifier::parse(id).ok()?;
    Some(ItemResource::of(&ItemStack::of(host.item_key(&id)?)))
}

pub(super) fn try_public_moves(
    host: &mut dyn ServerHost,
    level: LevelRef,
    pos: [i32; 3],
    expected: Expected,
) -> Result<(), String> {
    let diamond = resource(host, "minecraft:diamond").ok_or("fixture item unavailable")?;
    let emerald = resource(host, "minecraft:emerald").ok_or("fixture item unavailable")?;
    for side in SIDES {
        let slots = level.capability(host, &ITEMS, pos, side);
        let bulk = level.capability(host, &STORAGE, pos, side);
        match expected {
            Expected::Private => {
                if let Some(cap) = slots {
                    // Only index zero is probed on the expected zero-slot
                    // export. No raw block-entity access or item reporting.
                    if cap.size(host) != 0
                        || cap.resource(host, 0).is_some()
                        || cap.amount(host, 0) != 0
                    {
                        return Err(format!(
                            "private ITEMS unexpectedly exposed a slot on {side:?}"
                        ));
                    }
                    let (out, inserted) = observe_aborted(host, |host, tx| {
                        (
                            cap.extract(host, tx, 0, &emerald, 1),
                            cap.insert(host, tx, 0, &diamond, 1),
                        )
                    });
                    if out != 0 || inserted != 0 {
                        return Err(format!("private ITEMS accepted a move on {side:?}"));
                    }
                }
                if let Some(cap) = bulk {
                    if cap.amount(host, &emerald) != Ok(0) || cap.space_for(host, &diamond) != Ok(0)
                    {
                        return Err(format!(
                            "private STORAGE exposed amount or capacity on {side:?}"
                        ));
                    }
                    let (out, inserted) = observe_aborted(host, |host, tx| {
                        (
                            cap.extract(host, tx, &emerald, 1),
                            cap.insert(host, tx, &diamond, 1),
                        )
                    });
                    if out != 0 || inserted != 0 {
                        return Err(format!("private STORAGE accepted a move on {side:?}"));
                    }
                }
            }
            Expected::VanillaControl => {
                let slots = slots.ok_or("missing ITEMS on the ordinary control")?;
                let bulk = bulk.ok_or("missing STORAGE on the ordinary control")?;
                let slot = (0..slots.size(host))
                    .find(|&i| {
                        slots
                            .resource(host, i)
                            .is_some_and(|item| diamond.matches(item.as_stack()))
                    })
                    .ok_or("expected a plain diamond on the ordinary control")?;
                check_control(
                    host,
                    |host| Some(u64::from(slots.amount(host, slot))),
                    |host, tx, op| {
                        u64::from(match op {
                            Move::Insert => slots.insert(host, tx, slot, &diamond, 1),
                            Move::Extract => slots.extract(host, tx, slot, &diamond, 1),
                        })
                    },
                )
                .map_err(|reason| format!("ITEMS control on {side:?}: {reason}"))?;
                check_control(
                    host,
                    |host| bulk.amount(host, &diamond).ok(),
                    |host, tx, op| match op {
                        Move::Insert => bulk.insert(host, tx, &diamond, 1),
                        Move::Extract => bulk.extract(host, tx, &diamond, 1),
                    },
                )
                .map_err(|reason| format!("STORAGE control on {side:?}: {reason}"))?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use api::testing::FakeHost;
    use std::cell::Cell;

    #[test]
    fn a_successful_count_without_a_transactionally_visible_write_does_not_pass() {
        let mut host = FakeHost::new();
        assert!(
            check_control(&mut host, |_| Some(1), |_, _, _| 1)
                .unwrap_err()
                .contains("within the transaction")
        );
    }

    #[test]
    fn a_handler_mutation_that_survives_the_abort_is_not_a_pass() {
        let mut host = FakeHost::new();
        let amount = Cell::new(1);
        assert!(
            check_control(
                &mut host,
                |_| Some(amount.get()),
                |_, _, _| {
                    amount.set(0);
                    1
                }
            )
            .unwrap_err()
            .contains("on abort")
        );
    }
}
