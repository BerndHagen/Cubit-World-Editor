//! Blocks by the numbers they had before 1.13, which WorldEdit's
//! expressions still speak of: 1 is stone, 35 with 14 red wool.

use std::cell::RefCell;
use std::collections::HashMap;

use cubit_chunk::BlockState;
use cubit_datafix::numeric::Era;

use crate::clipboard::state_between;

/// 1.13.2, whose names the numbers' tables speak in.
const NAMED: i32 = 1631;
/// The most blocks a thread remembers the numbers of.
const KNOWN_MAX: usize = 4096;

fn last_numbers() -> Option<Era> {
    Era::named("1.12")
}

/// The number of a block of game version `version`, `id << 4 | metadata`;
/// `None` for one that came with 1.13 or later. What the numbers do not say,
/// such as a fence's arms, is not asked: WorldEdit knows only fences without.
pub(crate) fn of(block: &BlockState, version: i32) -> Option<u16> {
    thread_local! {
        static KNOWN: RefCell<(i32, HashMap<BlockState, Option<u16>>)> = RefCell::default();
    }
    KNOWN.with_borrow_mut(|(of, known)| {
        if *of != version || known.len() > KNOWN_MAX {
            *of = version;
            known.clear();
        }
        if let Some(n) = known.get(block) {
            return *n;
        }
        let n = state_between(block, version, NAMED).and_then(|b| last_numbers()?.number(&b));
        known.insert(block.clone(), n);
        n
    })
}

/// The block of a number and metadata as game version `version` has it.
pub(crate) fn block(numbers: [f64; 2], version: i32) -> Option<BlockState> {
    #[allow(clippy::cast_possible_truncation)] // Java's (int), as WorldEdit reads them.
    let [id, meta] = numbers.map(|n| n as i32);
    if !(0..256).contains(&id) || !(0..16).contains(&meta) {
        return None;
    }
    let state = last_numbers()?.block(u16::try_from(id << 4 | meta).ok()?)?;
    let state = state_between(&state, NAMED, version)?;
    Some(cubit_registry::complete(&state, version).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_number_comes_back_as_itself_or_a_block_like_it() {
        let mut kept = 0;
        for version in [1631, 3700, 5141] {
            for id in 0..256 {
                for meta in 0..16 {
                    let Some(b) = block([f64::from(id), f64::from(meta)], version) else { continue };
                    let again =
                        of(&b, version).unwrap_or_else(|| panic!("{id}:{meta} is {b}, which has no number"));
                    let same = block([f64::from(again >> 4), f64::from(again & 15)], version);
                    assert_eq!(same.as_ref(), Some(&b), "{id}:{meta} in {version}");
                    kept += 1;
                }
            }
        }
        assert!(kept > 4000, "{kept}");
        let wool = block([35.0, 14.0], 5141).unwrap();
        assert_eq!(wool.name, "minecraft:red_wool");
        assert_eq!(block([1.0, 0.0], 5141).unwrap().name, "minecraft:stone");
        assert!(block([-1.0, 0.0], 5141).is_none() && block([1.0, 15.0], 5141).is_none());
    }
}
