use crate::ChunkError;

/// Values stored as a palette and one palette index per position, as the
/// game stores the blocks (16 x 16 x 16) and biomes (4 x 4 x 4) of a section.
///
/// The palette keeps the order and the entries it was read with, including
/// entries no position uses, so an unchanged container writes back exactly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PalettedContainer<T> {
    palette: Vec<T>,
    indices: Vec<u16>,
    modified: bool,
}

impl<T: Clone + PartialEq> PalettedContainer<T> {
    /// A container with every position set to `value`.
    pub fn filled(value: T, len: usize) -> Self {
        Self { palette: vec![value], indices: vec![0; len], modified: true }
    }

    /// A container from a stored palette and indices.
    pub fn from_parts(palette: Vec<T>, indices: Vec<u16>) -> Result<Self, ChunkError> {
        if palette.is_empty() {
            return Err(ChunkError::malformed("the palette is empty"));
        }
        if let Some(&bad) = indices.iter().find(|&&i| usize::from(i) >= palette.len()) {
            return Err(ChunkError::malformed(format!(
                "index {bad} is past the palette of {}",
                palette.len()
            )));
        }
        Ok(Self { palette, indices, modified: false })
    }

    /// The number of positions.
    pub fn len(&self) -> usize {
        self.indices.len()
    }

    /// True when the container has no positions.
    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    /// The value at a position.
    ///
    /// # Panics
    /// When `index` is not below [`len`](Self::len).
    pub fn get(&self, index: usize) -> &T {
        &self.palette[usize::from(self.indices[index])]
    }

    /// Sets the value at a position, adding it to the palette when needed.
    ///
    /// # Panics
    /// When `index` is not below [`len`](Self::len).
    pub fn set(&mut self, index: usize, value: T) {
        let slot = match self.palette.iter().position(|v| *v == value) {
            Some(slot) => slot,
            None => self.add(value),
        };
        self.set_slot(index, slot);
    }

    /// Sets the value at a position like [`set`](Self::set), cloning the
    /// value only when the palette does not have it yet.
    ///
    /// # Panics
    /// When `index` is not below [`len`](Self::len).
    pub fn set_ref(&mut self, index: usize, value: &T) {
        let slot = match self.palette.iter().position(|v| v == value) {
            Some(slot) => slot,
            None => self.add(value.clone()),
        };
        self.set_slot(index, slot);
    }

    fn add(&mut self, value: T) -> usize {
        if self.palette.len() >= self.indices.len() {
            self.compact();
        }
        self.palette.push(value);
        self.palette.len() - 1
    }

    fn set_slot(&mut self, index: usize, slot: usize) {
        // The palette never holds more entries than positions, which fit in u16.
        self.indices[index] = u16::try_from(slot).unwrap_or(u16::MAX);
        self.modified = true;
    }

    /// Removes palette entries no position uses, keeping the others in order.
    pub fn compact(&mut self) {
        let mut used = vec![false; self.palette.len()];
        for &i in &self.indices {
            used[usize::from(i)] = true;
        }
        if used.iter().all(|&u| u) {
            return;
        }
        let mut remap = vec![0u16; self.palette.len()];
        let mut kept = Vec::with_capacity(self.palette.len());
        for (old, value) in self.palette.drain(..).enumerate() {
            if used[old] {
                remap[old] = u16::try_from(kept.len()).unwrap_or(u16::MAX);
                kept.push(value);
            }
        }
        self.palette = kept;
        for i in &mut self.indices {
            *i = remap[usize::from(*i)];
        }
        self.modified = true;
    }

    /// The palette, in stored order.
    pub fn palette(&self) -> &[T] {
        &self.palette
    }

    /// One palette index per position.
    pub fn indices(&self) -> &[u16] {
        &self.indices
    }

    /// True after [`set`](Self::set) or [`compact`](Self::compact) changed the container.
    pub fn is_modified(&self) -> bool {
        self.modified
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_reuses_and_grows_the_palette() {
        let mut c = PalettedContainer::from_parts(vec!["air", "stone"], vec![0, 1, 0, 0]).unwrap();
        assert!(!c.is_modified());
        c.set(0, "stone");
        assert_eq!(c.palette(), ["air", "stone"]);
        c.set(2, "dirt");
        assert_eq!((c.palette(), c.indices()), (&["air", "stone", "dirt"][..], &[1, 1, 2, 0][..]));
        assert!(c.is_modified());
    }

    #[test]
    fn a_full_palette_is_compacted_before_it_grows() {
        let mut c = PalettedContainer::from_parts(vec!["a", "b", "c", "d"], vec![0, 1, 2, 3]).unwrap();
        c.set(0, "b");
        c.set(1, "e");
        assert_eq!(c.palette(), ["b", "c", "d", "e"], "the unused \"a\" was dropped");
        assert_eq!([0, 1, 2, 3].map(|i| *c.get(i)), ["b", "e", "c", "d"]);
    }

    #[test]
    fn rejects_indices_past_the_palette() {
        assert!(PalettedContainer::from_parts(vec!["air"], vec![0, 1]).is_err());
        assert!(PalettedContainer::<&str>::from_parts(Vec::new(), vec![]).is_err());
    }
}
