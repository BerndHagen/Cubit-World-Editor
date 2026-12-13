use std::borrow::Cow;
use std::fmt;

use crate::{Flavor, mutf8};

/// An NBT string that always writes back the bytes it was read from.
///
/// Strings that decode cleanly, and re-encode to the same bytes, are held as
/// text. Anything else, such as invalid UTF-8 written by a third-party tool,
/// is held as raw bytes and written back unchanged.
#[derive(Clone, Default, PartialEq, Eq, Hash)]
pub struct NbtString(Repr);

#[derive(Clone, PartialEq, Eq, Hash)]
enum Repr {
    Text(String),
    Raw(Vec<u8>),
}

impl Default for Repr {
    fn default() -> Self {
        Self::Text(String::new())
    }
}

impl NbtString {
    /// Creates a string from text.
    pub fn new(text: impl Into<String>) -> Self {
        Self(Repr::Text(text.into()))
    }

    /// Creates a string from exact bytes that are written back unchanged.
    pub fn from_raw(bytes: Vec<u8>) -> Self {
        Self(Repr::Raw(bytes))
    }

    /// The text, or `None` when the string holds raw bytes.
    pub fn as_str(&self) -> Option<&str> {
        match &self.0 {
            Repr::Text(text) => Some(text),
            Repr::Raw(_) => None,
        }
    }

    /// The string's bytes: the text as UTF-8, or the raw bytes as read. For a
    /// Bedrock string these are the bytes it is stored as, which some
    /// strings use as binary data (an entity's storage key).
    pub fn bytes(&self) -> &[u8] {
        match &self.0 {
            Repr::Text(text) => text.as_bytes(),
            Repr::Raw(bytes) => bytes,
        }
    }

    /// True when the string holds bytes that have no exact text form.
    pub fn is_raw(&self) -> bool {
        matches!(self.0, Repr::Raw(_))
    }

    /// The text, with undecodable bytes replaced by U+FFFD.
    pub fn to_string_lossy(&self) -> Cow<'_, str> {
        match &self.0 {
            Repr::Text(text) => Cow::Borrowed(text),
            Repr::Raw(bytes) => String::from_utf8_lossy(bytes),
        }
    }

    pub(crate) fn decode(bytes: &[u8], flavor: Flavor) -> Self {
        let text = match flavor {
            Flavor::Java => mutf8::decode(bytes).filter(|text| mutf8::encode(text) == bytes),
            Flavor::Bedrock => std::str::from_utf8(bytes).ok().map(str::to_owned),
        };
        match text {
            Some(text) => Self(Repr::Text(text)),
            None => Self(Repr::Raw(bytes.to_vec())),
        }
    }

    pub(crate) fn encode(&self, flavor: Flavor) -> Cow<'_, [u8]> {
        match (&self.0, flavor) {
            (Repr::Text(text), Flavor::Java) if text.is_ascii() && !text.contains('\0') => {
                Cow::Borrowed(text.as_bytes())
            }
            (Repr::Text(text), Flavor::Java) => Cow::Owned(mutf8::encode(text)),
            (Repr::Text(text), Flavor::Bedrock) => Cow::Borrowed(text.as_bytes()),
            (Repr::Raw(bytes), _) => Cow::Borrowed(bytes),
        }
    }

    /// True when this string equals `key`. Raw strings compare by their UTF-8 bytes.
    pub fn matches(&self, key: &str) -> bool {
        match &self.0 {
            Repr::Text(text) => text == key,
            Repr::Raw(bytes) => bytes == key.as_bytes(),
        }
    }
}

impl fmt::Debug for NbtString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            Repr::Text(text) => fmt::Debug::fmt(text, f),
            Repr::Raw(bytes) => write!(f, "Raw({bytes:02x?})"),
        }
    }
}

impl fmt::Display for NbtString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_string_lossy())
    }
}

impl From<&str> for NbtString {
    fn from(text: &str) -> Self {
        Self::new(text)
    }
}

impl From<String> for NbtString {
    fn from(text: String) -> Self {
        Self::new(text)
    }
}

impl PartialEq<str> for NbtString {
    fn eq(&self, other: &str) -> bool {
        self.matches(other)
    }
}

impl PartialEq<&str> for NbtString {
    fn eq(&self, other: &&str) -> bool {
        self.matches(other)
    }
}
