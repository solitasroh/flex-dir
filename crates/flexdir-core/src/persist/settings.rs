//! `settings.json` (spec 02 §19.3), driven by `settings::SETTINGS`.
use super::fields::{named, object_of};
use super::json::{self, Malformed};
use super::Decoded;
use crate::settings::{Settings, SETTINGS};

/// Field by field: a value that does not parse keeps its default, but a file that is not
/// JSON or has a wrong JSON type is corrupt (the store moves it to `.bak`). `null` reads as
/// defaults, as `?? new Document()` does.
pub fn decode_settings(bytes: &[u8]) -> Decoded<Settings> {
    match read(bytes) {
        Ok(s) => Decoded::Ok(s),
        Err(Malformed) => Decoded::Corrupt,
    }
}

fn read(bytes: &[u8]) -> Result<Settings, Malformed> {
    let root = json::parse(bytes)?;
    let mut s = Settings::default();
    if let Some(members) = object_of(&root)? {
        for row in SETTINGS {
            for v in named(members, row.json_key) {
                (row.decode)(v, &mut s)?;
            }
        }
    }
    Ok(s)
}

pub fn encode_settings(s: &Settings) -> Vec<u8> {
    json::write(&json::object(
        SETTINGS
            .iter()
            .map(|row| (row.json_key, (row.encode)(s)))
            .collect(),
    ))
}
