//! What the app remembers between runs, stored as JSON on the SD card.

use nctrl_protocol::{HostId, PairKey};
use serde::{Deserialize, Serialize};

use crate::preset::{Kind, Preset};

/// Most custom presets and PCs that are kept; both lists must fit on one screen.
pub const MAX_CUSTOM: usize = 6;
pub const MAX_PCS: usize = 5;

/// Number of presets that always exist and cannot be changed.
pub const BUILT_IN: usize = 2;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairedPc {
    pub name: String,
    #[serde(with = "hex")]
    host_id: [u8; 8],
    #[serde(with = "hex")]
    key: [u8; 32],
}

impl PairedPc {
    pub fn new(name: String, host_id: HostId, key: PairKey) -> Self {
        Self {
            name,
            host_id,
            key: key.0,
        }
    }

    pub fn host_id(&self) -> HostId {
        self.host_id
    }

    pub fn key(&self) -> PairKey {
        PairKey(self.key)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Index into the built-in presets followed by the custom ones.
    pub active_preset: usize,
    pub custom_presets: Vec<Preset>,
    pub pcs: Vec<PairedPc>,
}

impl Settings {
    pub fn from_json(json: &str) -> Result<Self, String> {
        let mut settings: Self = serde_json::from_str(json).map_err(|e| e.to_string())?;
        settings.custom_presets.truncate(MAX_CUSTOM);
        settings.pcs.truncate(MAX_PCS);
        if settings.active_preset >= settings.preset_count() {
            settings.active_preset = 0;
        }
        Ok(settings)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("settings always serialise")
    }

    pub fn preset_count(&self) -> usize {
        BUILT_IN + self.custom_presets.len()
    }

    pub fn preset(&self, index: usize) -> Preset {
        match index {
            0 => Preset::built_in(Kind::Xbox),
            1 => Preset::built_in(Kind::DualShock),
            _ => self
                .custom_presets
                .get(index - BUILT_IN)
                .cloned()
                .unwrap_or_default(),
        }
    }

    pub fn active(&self) -> Preset {
        self.preset(self.active_preset)
    }

    /// Adds a PC, dropping the oldest one if the list is full.
    pub fn add_pc(&mut self, pc: PairedPc) {
        if self.pcs.len() >= MAX_PCS {
            self.pcs.remove(0);
        }
        self.pcs.push(pc);
    }
}

mod hex {
    use serde::de::Error;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer, const N: usize>(
        bytes: &[u8; N],
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        let text: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        serializer.serialize_str(&text)
    }

    pub fn deserialize<'de, D: Deserializer<'de>, const N: usize>(
        deserializer: D,
    ) -> Result<[u8; N], D::Error> {
        let text = String::deserialize(deserializer)?;
        let bytes = text.as_bytes();
        if bytes.len() != 2 * N || !bytes.iter().all(u8::is_ascii_hexdigit) {
            return Err(D::Error::custom("invalid hex string"));
        }
        let mut out = [0; N];
        for (i, byte) in out.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&text[2 * i..2 * i + 2], 16).map_err(D::Error::custom)?;
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preset::{Source, Target};

    #[test]
    fn settings_survive_a_round_trip() {
        let mut preset = Preset::built_in(Kind::DualShock);
        preset.name = "Mine".into();
        preset.map.insert(Source::A, Target::South);
        let settings = Settings {
            active_preset: 2,
            custom_presets: vec![preset],
            pcs: vec![PairedPc::new("pc".into(), [1; 8], PairKey([0xAB; 32]))],
        };
        assert_eq!(Settings::from_json(&settings.to_json()).unwrap(), settings);
    }

    #[test]
    fn old_or_damaged_files_are_handled() {
        assert_eq!(Settings::from_json("{}").unwrap(), Settings::default());
        assert_eq!(
            Settings::from_json(r#"{"active_preset": 9}"#)
                .unwrap()
                .active_preset,
            0
        );
        assert!(Settings::from_json("").is_err());
        let bad_key = r#"{"pcs":[{"name":"x","host_id":"zz","key":"00"}]}"#;
        assert!(Settings::from_json(bad_key).is_err());
    }

    #[test]
    fn the_oldest_pc_makes_room() {
        let mut settings = Settings::default();
        for i in 0..=MAX_PCS as u8 {
            settings.add_pc(PairedPc::new(i.to_string(), [i; 8], PairKey([i; 32])));
        }
        assert_eq!(settings.pcs.len(), MAX_PCS);
        assert_eq!(settings.pcs[0].name, "1");
    }
}
