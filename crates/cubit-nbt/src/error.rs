use std::fmt;

use crate::TagKind;

/// Result type used throughout the crate.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Why a document could not be read or written.
///
/// Read errors carry the byte offset at which the problem was found.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// The input ended while `needed` more bytes were expected.
    UnexpectedEof { offset: usize, needed: usize },
    /// A tag type id outside 0..=12.
    UnknownTag { offset: usize, id: u8 },
    /// An array, list or string declared a negative length.
    NegativeLength { offset: usize, length: i32 },
    /// A declared length needs more bytes than remain in the input.
    LengthExceedsInput { offset: usize, length: usize, remaining: usize },
    /// A list of element type End declared a non-zero length.
    EndListWithItems { offset: usize, length: i32 },
    /// Lists and compounds are nested deeper than [`crate::MAX_DEPTH`].
    DepthLimit { offset: usize },
    /// The document's root tag is End.
    RootIsEnd,
    /// Bytes remain after the root tag.
    TrailingBytes { offset: usize, remaining: usize },
    /// A string encodes to more than 65,535 bytes.
    StringTooLong { length: usize },
    /// An array or list has more than `i32::MAX` elements.
    ArrayTooLong { length: usize },
    /// A list item does not match the list's element type.
    ListKindMismatch { expected: TagKind, found: TagKind },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnexpectedEof { offset, needed } => {
                write!(f, "input ended at byte {offset}; {needed} more bytes were expected")
            }
            Self::UnknownTag { offset, id } => write!(f, "unknown tag type {id} at byte {offset}"),
            Self::NegativeLength { offset, length } => {
                write!(f, "negative length {length} at byte {offset}")
            }
            Self::LengthExceedsInput { offset, length, remaining } => {
                write!(f, "length {length} at byte {offset} needs more than the {remaining} bytes left")
            }
            Self::EndListWithItems { offset, length } => {
                write!(f, "list of type End declares {length} items at byte {offset}")
            }
            Self::DepthLimit { offset } => {
                write!(f, "nesting deeper than {} levels at byte {offset}", crate::MAX_DEPTH)
            }
            Self::RootIsEnd => f.write_str("the root tag is End"),
            Self::TrailingBytes { offset, remaining } => {
                write!(f, "{remaining} unexpected bytes after the root tag at byte {offset}")
            }
            Self::StringTooLong { length } => {
                write!(f, "string of {length} bytes exceeds the 65535-byte limit")
            }
            Self::ArrayTooLong { length } => {
                write!(f, "{length} elements exceed the 2147483647-element limit")
            }
            Self::ListKindMismatch { expected, found } => {
                write!(f, "list of {} cannot hold {}", expected.name(), found.name())
            }
        }
    }
}

impl std::error::Error for Error {}
