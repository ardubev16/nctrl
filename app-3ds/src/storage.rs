//! Settings on the SD card.

use std::fs;
use std::io::{Error, ErrorKind, Result};

use nctrl_console::Settings;

const FOLDER: &str = "sdmc:/3ds/nctrl";
const FILE: &str = "sdmc:/3ds/nctrl/settings.json";
const NEW_FILE: &str = "sdmc:/3ds/nctrl/settings.new";

pub fn load() -> Result<Settings> {
    // Only the new file exists if the power went out between the last two steps of `save`.
    let json = match fs::read_to_string(FILE) {
        Err(e) if e.kind() == ErrorKind::NotFound => match fs::read_to_string(NEW_FILE) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Settings::default()),
            other => other?,
        },
        other => other?,
    };
    Settings::from_json(&json).map_err(|e| Error::new(ErrorKind::InvalidData, e))
}

/// Keeps a complete copy on the card at every moment. The 3DS cannot rename over a file.
pub fn save(json: &str) -> Result<()> {
    fs::create_dir_all(FOLDER)?;
    fs::write(NEW_FILE, json)?;
    match fs::remove_file(FILE) {
        Err(e) if e.kind() != ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    fs::rename(NEW_FILE, FILE)
}
