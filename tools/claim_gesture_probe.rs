//! Native fixture client only. This module is not included in any release archive.
use mod_api::{ClientHost, DragKind, MenuClick, SwapWith};
use std::{fs, path::PathBuf};

pub(crate) fn tick(host: &mut dyn ClientHost) {
    let Some(request) = std::env::var_os("LOOTR_FIXTURE_GESTURE").map(PathBuf::from) else {
        return;
    };
    let Ok(input) = fs::read_to_string(&request) else {
        return;
    };
    if fs::remove_file(&request).is_err() {
        return;
    }
    let mut words = input.split_whitespace();
    let sent = (|| {
        let mode = words.next()?;
        let slot: usize = words.next()?.parse().ok()?;
        if slot >= 27 || words.next().is_some() {
            return None;
        }
        let gesture = match mode {
            "swap-hotbar" => MenuClick::Swap {
                slot,
                with: SwapWith::Hotbar(0),
            },
            "swap-offhand" => MenuClick::Swap {
                slot,
                with: SwapWith::Offhand,
            },
            "throw-one" => MenuClick::Throw {
                slot,
                whole_stack: false,
            },
            "throw-stack" => MenuClick::Throw {
                slot,
                whole_stack: true,
            },
            "drag" => MenuClick::Drag {
                kind: DragKind::Split,
                slots: vec![slot, (slot + 1) % 27],
            },
            "pickup-all" => MenuClick::PickupAll { slot },
            "clone" => MenuClick::Clone { slot },
            _ => return None,
        };
        Some(host.screen_menu()?.click(host, &[gesture]))
    })() == Some(true);
    let result = request.with_extension("result");
    let temp = request.with_extension("tmp");
    if fs::write(&temp, if sent { "sent" } else { "refused" }).is_ok() {
        let _ = fs::rename(temp, result);
    }
}
