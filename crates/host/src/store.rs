//! Paired consoles, kept in a file only the user can read.

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::net::IpAddr;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use nctrl_protocol::{HostId, PairKey};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Console {
    pub ip: IpAddr,
    host_id: HostId,
    key: [u8; 32],
}

impl Console {
    pub fn new(ip: IpAddr, host_id: HostId, key: PairKey) -> Self {
        Self {
            ip,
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

pub struct Store {
    path: PathBuf,
}

impl Store {
    /// Uses `$XDG_CONFIG_HOME/nctrl`, or `~/.config/nctrl`.
    pub fn open_default() -> Result<Self> {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
            .context("neither XDG_CONFIG_HOME nor HOME is set")?;
        Ok(Self::at(base.join("nctrl/consoles.json")))
    }

    pub fn at(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn consoles(&self) -> Result<Vec<Console>> {
        match fs::read_to_string(&self.path) {
            Ok(json) => serde_json::from_str(&json)
                .with_context(|| format!("{} is damaged", self.path.display())),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(e).with_context(|| format!("could not read {}", self.path.display())),
        }
    }

    /// Adds a console, replacing an older pairing with the same address.
    pub fn add(&self, console: Console) -> Result<()> {
        let mut consoles = self.consoles()?;
        consoles.retain(|c| c.ip != console.ip);
        consoles.push(console);
        self.write(&consoles)
    }

    pub fn forget(&self, ip: IpAddr) -> Result<()> {
        let mut consoles = self.consoles()?;
        let before = consoles.len();
        consoles.retain(|c| c.ip != ip);
        if consoles.len() == before {
            bail!("no paired 3DS at {ip}");
        }
        self.write(&consoles)
    }

    fn write(&self, consoles: &[Console]) -> Result<()> {
        let folder = self
            .path
            .parent()
            .context("the settings path has no folder")?;
        fs::create_dir_all(folder)?;
        let temporary = self.path.with_extension("tmp");
        // Start fresh, so the permissions below always apply.
        let _ = fs::remove_file(&temporary);
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temporary)?;
        file.write_all(serde_json::to_string_pretty(consoles)?.as_bytes())?;
        file.sync_all()?;
        fs::rename(&temporary, &self.path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[test]
    fn consoles_are_stored_privately() {
        let folder = std::env::temp_dir().join(format!("nctrl-store-{}", std::process::id()));
        let path = folder.join("consoles.json");
        let store = Store::at(path.clone());
        assert_eq!(store.consoles().unwrap(), []);

        let ip = "192.168.1.5".parse().unwrap();
        let old = Console::new(ip, [1; 8], PairKey([1; 32]));
        let new = Console::new(ip, [2; 8], PairKey([2; 32]));
        store.add(old).unwrap();
        store.add(new.clone()).unwrap();
        assert_eq!(store.consoles().unwrap(), [new]);
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );

        store.forget(ip).unwrap();
        assert!(store.forget(ip).is_err());
        fs::remove_dir_all(folder).unwrap();
    }
}
