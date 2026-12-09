//! Independent receive-side assertion for a one-holder disposable chunk.
//! Retain only receipt flags and ordering, never payload bytes or holder tokens.
use std::io::{self, BufRead, Write};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Snapshot {
    Empty,
    Target,
}

fn scoped_frame(
    bytes: &[u8],
    dimension: &str,
    [x, y, z]: [i32; 3],
) -> Result<Option<(u64, Snapshot)>, ()> {
    let header = bytes.get(..24).ok_or(())?;
    let sequence = u64::from_be_bytes(header[..8].try_into().unwrap());
    let cx = i32::from_be_bytes(header[8..12].try_into().unwrap());
    let cz = i32::from_be_bytes(header[12..16].try_into().unwrap());
    let dim_len = usize::from(u16::from_be_bytes(header[16..18].try_into().unwrap()));
    if !(1..=128).contains(&dim_len) {
        return Err(());
    }
    let name = std::str::from_utf8(bytes.get(24..24 + dim_len).ok_or(())?).map_err(|_| ())?;
    let (namespace, path) = name.split_once(':').ok_or(())?;
    let basic = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_.-".contains(&b);
    if namespace.is_empty()
        || path.is_empty()
        || !namespace.bytes().all(basic)
        || !path.bytes().all(|b| basic(b) || b == b'/')
    {
        return Err(());
    }
    if name != dimension || (cx, cz) != (x.div_euclid(16), z.div_euclid(16)) {
        return Ok(None);
    }
    let count = u16::from_be_bytes(header[18..20].try_into().unwrap());
    // This fixture never has more than one claim in scope. Refuse pagination,
    // extra rows and bytes so an unexpected disclosure cannot look like a pass.
    if sequence == 0 || header[20..24] != [0, 0, 0, 1] {
        return Err(());
    }
    match (count, &bytes[24 + dim_len..]) {
        (0, []) => Ok(Some((sequence, Snapshot::Empty))),
        (1, row @ [packed, ..]) if row.len() == 14 => {
            let expected = ((x.rem_euclid(16) << 4) | z.rem_euclid(16)) as u8;
            if *packed != expected
                || i32::from_be_bytes(row[1..5].try_into().unwrap()) != y
                || i64::from_be_bytes(row[5..13].try_into().unwrap()) <= 0
                || row[13] >= 4
            {
                Err(())
            } else {
                Ok(Some((sequence, Snapshot::Target)))
            }
        }
        _ => Err(()),
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Receipts {
    latest: Option<(u64, Snapshot)>,
    saw_empty: bool,
    saw_target: bool,
    unexpected: bool,
}

impl Receipts {
    pub(crate) fn observe(&mut self, bytes: &[u8], dimension: &str, target: [i32; 3]) {
        match scoped_frame(bytes, dimension, target) {
            Err(()) => self.unexpected = true,
            Ok(None) => {}
            Ok(Some((sequence, snapshot))) => {
                // Record both observations even if a later snapshot supersedes
                // them, so a transient disclosure cannot be hidden by clearing it.
                self.saw_empty |= snapshot == Snapshot::Empty;
                self.saw_target |= snapshot == Snapshot::Target;
                match self.latest {
                    Some((old, state)) if old == sequence => {
                        self.unexpected |= state != snapshot;
                    }
                    Some((old, _)) if old > sequence => {}
                    _ => self.latest = Some((sequence, snapshot)),
                }
            }
        }
    }

    pub(crate) fn report(self) -> &'static str {
        if self.unexpected {
            return "FAIL: appearance receipt outside the one-holder fixture contract";
        }
        match self.latest.map(|(_, latest)| latest) {
            None => "INCONCLUSIVE: no scoped appearance snapshot observed",
            Some(Snapshot::Empty) if self.saw_target => "PASS: appearance empty; also saw target",
            Some(Snapshot::Empty) => "PASS: appearance empty only",
            Some(Snapshot::Target) if self.saw_empty => "PASS: appearance target; also saw empty",
            Some(Snapshot::Target) => "PASS: appearance target only",
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [dimension, x, y, z] = args.as_slice() else {
        return Err("expected dimension, x, y, z".into());
    };
    let target = [x.parse()?, y.parse()?, z.parse()?];
    let mut latest = Receipts::default();
    let mut out = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let line = line?;
        if line == "reset" {
            latest = Receipts::default();
        } else if line.len() <= 2 * 32_768 && line.is_ascii() && line.len() % 2 == 0 {
            let bytes = (0..line.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&line[i..i + 2], 16))
                .collect::<Result<Vec<_>, _>>()?;
            latest.observe(&bytes, dimension, target);
        } else {
            return Err("invalid appearance input".into());
        }
        writeln!(out, "{}", latest.report())?;
        out.flush()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIMENSION: &str = "minecraft:overworld";
    const POS: [i32; 3] = [-5, -42, -15];

    fn frame(sequence: u64, dimension: &str, pos: [i32; 3], claimed: bool) -> Vec<u8> {
        let [x, y, z] = pos;
        let mut bytes = Vec::from(sequence.to_be_bytes());
        bytes.extend(x.div_euclid(16).to_be_bytes());
        bytes.extend(z.div_euclid(16).to_be_bytes());
        bytes.extend((dimension.len() as u16).to_be_bytes());
        bytes.extend(u16::from(claimed).to_be_bytes());
        bytes.extend([0, 0, 0, 1]);
        bytes.extend(dimension.as_bytes());
        if claimed {
            bytes.push(((x.rem_euclid(16) << 4) | z.rem_euclid(16)) as u8);
            bytes.extend(y.to_be_bytes());
            bytes.extend(37_i64.to_be_bytes());
            bytes.push(0);
        }
        bytes
    }

    #[test]
    fn silence_and_other_chunks_or_dimensions_cannot_pass() {
        let mut seen = Receipts::default();
        for (dimension, at) in [("minecraft:the_end", POS), (DIMENSION, [0, -42, -15])] {
            seen.observe(&frame(1, dimension, at, true), DIMENSION, POS);
        }
        assert_eq!(
            seen.report(),
            "INCONCLUSIVE: no scoped appearance snapshot observed"
        );
        seen.observe(&frame(1, DIMENSION, POS, false), DIMENSION, POS);
        assert_eq!(seen.report(), "PASS: appearance empty only");
    }

    #[test]
    fn recipients_do_not_share_history_and_an_empty_frame_cannot_hide_a_target_receipt() {
        let mut a = Receipts::default();
        let mut b = Receipts::default();
        a.observe(&frame(2, DIMENSION, POS, true), DIMENSION, POS);
        b.observe(&frame(3, DIMENSION, POS, false), DIMENSION, POS);
        assert_eq!(a.report(), "PASS: appearance target only");
        assert_eq!(b.report(), "PASS: appearance empty only");
        b.observe(&frame(2, DIMENSION, POS, true), DIMENSION, POS);
        assert_eq!(b.report(), "PASS: appearance empty; also saw target");
        b.observe(&frame(4, DIMENSION, POS, true), DIMENSION, POS);
        assert_eq!(b.report(), "PASS: appearance target; also saw empty");
    }

    #[test]
    fn wrong_positions_and_malformed_frames_fail_even_after_a_clean_repeat() {
        let row = 24 + DIMENSION.len();
        let valid = frame(2, DIMENSION, POS, true);
        let mut failures = vec![
            frame(2, DIMENSION, [-4, -42, -15], true),
            frame(2, DIMENSION, [-5, -41, -15], true),
            frame(0, DIMENSION, POS, true),
            valid[..valid.len() - 1].to_vec(),
        ];
        for (offset, value) in [(19, 2), (23, 2), (row + 12, 0), (row + 13, 4)] {
            let mut bad = valid.clone();
            bad[offset] = value;
            failures.push(bad);
        }
        for bad in failures {
            let mut seen = Receipts::default();
            seen.observe(&bad, DIMENSION, POS);
            seen.observe(&valid, DIMENSION, POS);
            assert!(seen.report().starts_with("FAIL"));
        }
        let mut conflict = Receipts::default();
        conflict.observe(&valid, DIMENSION, POS);
        conflict.observe(&frame(2, DIMENSION, POS, false), DIMENSION, POS);
        assert!(conflict.report().starts_with("FAIL"));
    }
}
