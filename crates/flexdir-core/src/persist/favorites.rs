//! `favorites.json` (spec 02 §19.4).
use super::fields::{array_of, named, object_of, text_of, trim};
use super::json::{self, Malformed, Value};
use super::Decoded;
use crate::location::Location;

/// An entry whose path does not parse is skipped; a blank label becomes the folder name.
/// A file that is not JSON, or has a wrong JSON type anywhere, is corrupt (`.bak`).
pub fn decode_favorites(bytes: &[u8]) -> Decoded<Vec<(Location, String)>> {
    match read(bytes) {
        Ok(list) => Decoded::Ok(list),
        Err(Malformed) => Decoded::Corrupt,
    }
}

fn read(bytes: &[u8]) -> Result<Vec<(Location, String)>, Malformed> {
    let root = json::parse(bytes)?;
    let Some(members) = object_of(&root)? else {
        return Ok(Vec::new());
    };
    let mut records = None;
    for v in named(members, "favorites") {
        records = array_of(v)?;
    }
    let mut list = Vec::new();
    for record in records.unwrap_or_default() {
        // A null entry throws in the C# store; it is skipped like an unreadable path.
        let Some(fields) = object_of(record)? else {
            continue;
        };
        let (mut path, mut label) = (None, None);
        for v in named(fields, "path") {
            path = text_of(v)?;
        }
        for v in named(fields, "label") {
            label = text_of(v)?;
        }
        let Some(at) = path.and_then(|p| Location::parse(p).ok()) else {
            continue;
        };
        let label = match label {
            Some(l) if !trim(l).is_empty() => String::from_utf16_lossy(l),
            _ => at.name().to_display(),
        };
        list.push((at, label));
    }
    Ok(list)
}

pub fn encode_favorites(f: &[(Location, String)]) -> Vec<u8> {
    let records = f
        .iter()
        .map(|(at, label)| {
            json::object(vec![
                ("path", Value::String(at.display().units().to_vec())),
                ("label", json::string(label)),
            ])
        })
        .collect();
    json::write(&json::object(vec![("favorites", Value::Array(records))]))
}
