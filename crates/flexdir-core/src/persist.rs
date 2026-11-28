//! Byte codecs for the files in %APPDATA%\flex-dir. Pure: bytes in, domain out, and back.
//! File IO (atomic .tmp replace, .bak move, append) is the executor's; rules are here.
//! Spec 02 §19, 06 §11.5/§12.1, 01 §13.
//!
//! Goal for writing: the C# app (rollback) can read what we write. Byte-identical output is
//! kept where cheap (golden tests), not pursued for its own sake.
pub(crate) mod fields;
pub mod json;

mod favorites;
mod settings;

pub use favorites::{decode_favorites, encode_favorites};
pub use settings::{decode_settings, encode_settings};

#[derive(Clone, Debug, PartialEq)]
pub enum Decoded<T> {
    Ok(T),
    /// Not JSON, or the wrong JSON type somewhere: the store moves the file to `.bak`.
    Corrupt,
}
