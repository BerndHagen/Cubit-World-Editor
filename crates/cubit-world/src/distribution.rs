//! How many of each block a region or a copy holds: WorldEdit's `//count`
//! and `//distr`.
//!
//! A region of the world counts each block as the stage has it, staged edits
//! included, by its whole state (a group by block is the caller's: the state
//! names its block). Where a chunk keeps no section (all air, before 1.18),
//! its blocks within the chunk's heights are air; blocks above or below what
//! the chunk can hold, and in chunks the game has not generated, are counted
//! apart, as no block at all. A copy counts its blocks, the positions it left
//! out (outside a region copied by its bounds) apart.

use std::collections::HashMap;

use cubit_chunk::BlockState;

/// The blocks of a region or a copy, the most first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Distribution {
    /// Each state and how many, the most first, then by name.
    pub counts: Vec<(BlockState, u64)>,
    /// Positions that hold no block: outside the world's heights, in chunks
    /// the game has not generated, or left out of a copy.
    pub empty: u64,
    /// Every position counted, the blocks and the empty ones.
    pub total: u64,
}

impl Distribution {
    /// The distribution of tallies, merged; equal states are one entry.
    pub(crate) fn from_tallies(tallies: impl IntoIterator<Item = (HashMap<BlockState, u64>, u64)>) -> Self {
        let mut all: HashMap<BlockState, u64> = HashMap::new();
        let mut empty = 0;
        for (counts, none) in tallies {
            empty += none;
            for (state, n) in counts {
                *all.entry(state).or_default() += n;
            }
        }
        let mut counts: Vec<(BlockState, u64)> = all.into_iter().collect();
        counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.to_string().cmp(&b.0.to_string())));
        let total = empty + counts.iter().map(|(_, n)| n).sum::<u64>();
        Self { counts, empty, total }
    }

    /// How many blocks, not counting the empty positions.
    pub fn blocks(&self) -> u64 {
        self.total - self.empty
    }

    /// The same, each block counted once whatever its state (`//distr`
    /// without `-d`): a state stands for its block with no properties.
    pub fn by_block(&self) -> Self {
        let tallies = self.counts.iter().map(|(s, n)| {
            let mut one = HashMap::new();
            one.insert(BlockState::new(s.name.as_str()), *n);
            (one, 0)
        });
        let mut d = Self::from_tallies(tallies);
        d.empty = self.empty;
        d.total = self.total;
        d
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `name` or `name[key=value]`, one property at most.
    fn state(s: &str) -> BlockState {
        match s.split_once('[') {
            Some((name, rest)) => {
                let (k, v) = rest.trim_end_matches(']').split_once('=').unwrap();
                BlockState { name: name.to_owned(), properties: vec![(k.to_owned(), v.to_owned())] }
            }
            None => BlockState::new(s),
        }
    }

    #[test]
    fn tallies_merge_the_most_first_and_by_block() {
        let mut a = HashMap::new();
        a.insert(state("minecraft:oak_log[axis=y]"), 3);
        a.insert(state("minecraft:stone"), 5);
        let mut b = HashMap::new();
        b.insert(state("minecraft:oak_log[axis=x]"), 4);
        b.insert(state("minecraft:stone"), 1);
        let d = Distribution::from_tallies([(a, 2), (b, 0)]);
        let names: Vec<String> = d.counts.iter().map(|(s, n)| format!("{s} {n}")).collect();
        assert_eq!(
            names,
            ["minecraft:stone 6", "minecraft:oak_log[axis=x] 4", "minecraft:oak_log[axis=y] 3"]
        );
        assert_eq!((d.empty, d.total, d.blocks()), (2, 15, 13));
        let by = d.by_block();
        assert_eq!(
            by.counts.iter().map(|(s, n)| format!("{s} {n}")).collect::<Vec<_>>(),
            ["minecraft:oak_log 7", "minecraft:stone 6"]
        );
        assert_eq!((by.empty, by.total), (2, 15));
    }
}
