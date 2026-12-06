use crate::{Compound, Error, Flavor, List, MAX_DEPTH, NamedTag, NbtString, Result, Tag};

/// Writes a document to a new buffer.
pub fn to_vec(doc: &NamedTag, flavor: Flavor) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    write_into(&mut out, doc, flavor)?;
    Ok(out)
}

/// Appends a document to `out`. On error, `out` may hold a partial document.
pub fn write_into(out: &mut Vec<u8>, doc: &NamedTag, flavor: Flavor) -> Result<()> {
    let mut writer = Writer { out, flavor };
    writer.out.push(doc.tag.kind().id());
    writer.string(&doc.name)?;
    writer.payload(&doc.tag, 0)
}

struct Writer<'a> {
    out: &'a mut Vec<u8>,
    flavor: Flavor,
}

macro_rules! write_number {
    ($name:ident, $ty:ty) => {
        fn $name(&mut self, value: $ty) {
            match self.flavor {
                Flavor::Java => self.out.extend_from_slice(&value.to_be_bytes()),
                Flavor::Bedrock => self.out.extend_from_slice(&value.to_le_bytes()),
            }
        }
    };
}

impl Writer<'_> {
    write_number!(u16, u16);
    write_number!(i16, i16);
    write_number!(i32, i32);
    write_number!(i64, i64);

    fn length(&mut self, n: usize) -> Result<()> {
        let n = i32::try_from(n).map_err(|_| Error::ArrayTooLong { length: n })?;
        self.i32(n);
        Ok(())
    }

    fn string(&mut self, value: &NbtString) -> Result<()> {
        let bytes = value.encode(self.flavor);
        let len = u16::try_from(bytes.len()).map_err(|_| Error::StringTooLong { length: bytes.len() })?;
        self.u16(len);
        self.out.extend_from_slice(&bytes);
        Ok(())
    }

    fn enter(&self, depth: usize) -> Result<()> {
        if depth > MAX_DEPTH {
            return Err(Error::DepthLimit { offset: self.out.len() });
        }
        Ok(())
    }

    fn payload(&mut self, tag: &Tag, depth: usize) -> Result<()> {
        match tag {
            Tag::Byte(v) => self.out.push(v.cast_unsigned()),
            Tag::Short(v) => self.i16(*v),
            Tag::Int(v) => self.i32(*v),
            Tag::Long(v) => self.i64(*v),
            Tag::Float(v) => self.i32(v.to_bits().cast_signed()),
            Tag::Double(v) => self.i64(v.to_bits().cast_signed()),
            Tag::ByteArray(values) => {
                self.length(values.len())?;
                self.out.extend(values.iter().map(|b| b.cast_unsigned()));
            }
            Tag::String(value) => self.string(value)?,
            Tag::List(list) => self.list(list, depth + 1)?,
            Tag::Compound(compound) => self.compound(compound, depth + 1)?,
            Tag::IntArray(values) => {
                self.length(values.len())?;
                for &v in values {
                    self.i32(v);
                }
            }
            Tag::LongArray(values) => {
                self.length(values.len())?;
                for &v in values {
                    self.i64(v);
                }
            }
        }
        Ok(())
    }

    fn list(&mut self, list: &List, depth: usize) -> Result<()> {
        self.enter(depth)?;
        self.out.push(list.kind().id());
        self.length(list.len())?;
        for item in list {
            if item.kind() != list.kind() {
                return Err(Error::ListKindMismatch { expected: list.kind(), found: item.kind() });
            }
            self.payload(item, depth)?;
        }
        Ok(())
    }

    fn compound(&mut self, compound: &Compound, depth: usize) -> Result<()> {
        self.enter(depth)?;
        for (name, value) in compound.iter() {
            self.out.push(value.kind().id());
            self.string(name)?;
            self.payload(value, depth)?;
        }
        self.out.push(0);
        Ok(())
    }
}
