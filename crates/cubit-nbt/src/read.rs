use crate::{Compound, Error, Flavor, List, MAX_DEPTH, NamedTag, NbtString, Result, Tag, TagKind};

/// Reads one document that fills `bytes` exactly.
pub fn from_slice(bytes: &[u8], flavor: Flavor) -> Result<NamedTag> {
    let (doc, used) = from_slice_prefix(bytes, flavor)?;
    if used != bytes.len() {
        return Err(Error::TrailingBytes { offset: used, remaining: bytes.len() - used });
    }
    Ok(doc)
}

/// Reads one document from the start of `bytes` and returns it with the
/// number of bytes it occupied.
pub fn from_slice_prefix(bytes: &[u8], flavor: Flavor) -> Result<(NamedTag, usize)> {
    let mut reader = Reader { buf: bytes, pos: 0, flavor };
    let id = reader.u8()?;
    let kind = reader.kind(id)?;
    if kind == TagKind::End {
        return Err(Error::RootIsEnd);
    }
    let name = reader.string()?;
    let tag = reader.payload(kind, 0)?;
    Ok((NamedTag { name, tag }, reader.pos))
}

struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
    flavor: Flavor,
}

macro_rules! read_number {
    ($name:ident, $ty:ty) => {
        fn $name(&mut self) -> Result<$ty> {
            let bytes = self.array()?;
            Ok(match self.flavor {
                Flavor::Java => <$ty>::from_be_bytes(bytes),
                Flavor::Bedrock => <$ty>::from_le_bytes(bytes),
            })
        }
    };
}

impl<'a> Reader<'a> {
    fn remaining(&self) -> usize {
        self.buf.len() - self.pos
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        if self.remaining() < n {
            return Err(Error::UnexpectedEof { offset: self.buf.len(), needed: n - self.remaining() });
        }
        let slice = &self.buf[self.pos..self.pos + n];
        self.pos += n;
        Ok(slice)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        let mut out = [0u8; N];
        out.copy_from_slice(self.take(N)?);
        Ok(out)
    }

    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    read_number!(u16, u16);
    read_number!(i16, i16);
    read_number!(i32, i32);
    read_number!(i64, i64);

    fn kind(&self, id: u8) -> Result<TagKind> {
        TagKind::from_id(id).ok_or(Error::UnknownTag { offset: self.pos - 1, id })
    }

    /// Reads an i32 length and checks that `n * elem_size` bytes remain.
    #[allow(clippy::cast_sign_loss)] // Checked non-negative first.
    fn length(&mut self, elem_size: usize) -> Result<usize> {
        let offset = self.pos;
        let length = self.i32()?;
        if length < 0 {
            return Err(Error::NegativeLength { offset, length });
        }
        let n = length as usize;
        let remaining = self.remaining();
        if n.checked_mul(elem_size).is_none_or(|bytes| bytes > remaining) {
            return Err(Error::LengthExceedsInput { offset, length: n, remaining });
        }
        Ok(n)
    }

    fn string(&mut self) -> Result<NbtString> {
        let len = usize::from(self.u16()?);
        let bytes = self.take(len)?;
        Ok(NbtString::decode(bytes, self.flavor))
    }

    fn numbers<T, const N: usize>(&mut self, convert: fn([u8; N], Flavor) -> T) -> Result<Vec<T>> {
        let n = self.length(N)?;
        let flavor = self.flavor;
        let bytes = self.take(n * N)?;
        Ok(bytes
            .chunks_exact(N)
            .map(|chunk| {
                let mut a = [0u8; N];
                a.copy_from_slice(chunk);
                convert(a, flavor)
            })
            .collect())
    }

    fn payload(&mut self, kind: TagKind, depth: usize) -> Result<Tag> {
        Ok(match kind {
            TagKind::End => unreachable!("End has no payload and is handled by callers"),
            TagKind::Byte => Tag::Byte(self.u8()?.cast_signed()),
            TagKind::Short => Tag::Short(self.i16()?),
            TagKind::Int => Tag::Int(self.i32()?),
            TagKind::Long => Tag::Long(self.i64()?),
            TagKind::Float => Tag::Float(f32::from_bits(self.i32()?.cast_unsigned())),
            TagKind::Double => Tag::Double(f64::from_bits(self.i64()?.cast_unsigned())),
            TagKind::ByteArray => {
                let n = self.length(1)?;
                Tag::ByteArray(self.take(n)?.iter().map(|&b| b.cast_signed()).collect())
            }
            TagKind::String => Tag::String(self.string()?),
            TagKind::IntArray => Tag::IntArray(self.numbers::<i32, 4>(|b, f| match f {
                Flavor::Java => i32::from_be_bytes(b),
                Flavor::Bedrock => i32::from_le_bytes(b),
            })?),
            TagKind::LongArray => Tag::LongArray(self.numbers::<i64, 8>(|b, f| match f {
                Flavor::Java => i64::from_be_bytes(b),
                Flavor::Bedrock => i64::from_le_bytes(b),
            })?),
            TagKind::List => Tag::List(self.list(depth + 1)?),
            TagKind::Compound => Tag::Compound(self.compound(depth + 1)?),
        })
    }

    fn enter(&self, depth: usize) -> Result<()> {
        if depth > MAX_DEPTH {
            return Err(Error::DepthLimit { offset: self.pos });
        }
        Ok(())
    }

    fn list(&mut self, depth: usize) -> Result<List> {
        self.enter(depth)?;
        let id = self.u8()?;
        let kind = self.kind(id)?;
        if kind == TagKind::End {
            let offset = self.pos;
            let length = self.i32()?;
            if length < 0 {
                return Err(Error::NegativeLength { offset, length });
            }
            if length > 0 {
                return Err(Error::EndListWithItems { offset, length });
            }
            return Ok(List::empty(TagKind::End));
        }
        let n = self.length(kind.min_payload_size())?;
        let mut items = Vec::with_capacity(n);
        for _ in 0..n {
            items.push(self.payload(kind, depth)?);
        }
        Ok(List::from_parts(kind, items))
    }

    fn compound(&mut self, depth: usize) -> Result<Compound> {
        self.enter(depth)?;
        let mut compound = Compound::new();
        loop {
            let id = self.u8()?;
            let kind = self.kind(id)?;
            if kind == TagKind::End {
                return Ok(compound);
            }
            let name = self.string()?;
            let value = self.payload(kind, depth)?;
            compound.push_raw(name, value);
        }
    }
}
