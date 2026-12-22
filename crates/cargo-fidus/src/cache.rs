//! Remembers what was already proved on this machine, so it is not repeated while you work.
//!
//! The key covers everything that decides the result, so a hit says what Verus would say. It
//! cannot defend itself against someone who writes to the folder, which is why `generate` and
//! `gate` never read it.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::contract::{Assembled, fingerprint};
use crate::verus::{Verdict, Verus};

pub struct Cache {
    folder: PathBuf,
    base: String,
}

impl Cache {
    pub fn open(root: &Path, verus: &Verus) -> Result<Self> {
        let folder = root.join("target/fidus");
        std::fs::create_dir_all(&folder)
            .with_context(|| format!("could not create {}", folder.display()))?;
        Ok(Self {
            folder,
            base: verus.fingerprint()?,
        })
    }

    /// Only remembers successes: a rejection or a timeout is always tried again.
    pub fn verify(&self, verus: &Verus, assembled: &Assembled) -> Result<(Verdict, bool)> {
        let key = fingerprint(&format!("{}\0{}", self.base, assembled.text));
        let path = self.folder.join(&key);
        if let Some(functions) = std::fs::read_to_string(&path)
            .ok()
            .and_then(|t| t.trim().parse().ok())
        {
            return Ok((Verdict::Proved { functions }, true));
        }
        let verdict = verus.verify(assembled)?;
        if let Verdict::Proved { functions } = verdict {
            // Writing elsewhere and renaming never leaves a half-written entry.
            let temp = tempfile::NamedTempFile::new_in(&self.folder)?;
            std::fs::write(temp.path(), functions.to_string())?;
            temp.persist(&path)?;
        }
        Ok((verdict, false))
    }
}
