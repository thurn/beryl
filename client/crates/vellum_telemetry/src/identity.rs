//! The install id: 128 random bits from the operating system's generator, written as 32
//! lowercase hexadecimal digits in `<data>/telemetry/install-id`. It is not derived from
//! anything about the machine or the player. It is the `distinct_id` of analytics events and a
//! tag on crash events, so that a crash can be tied to the same install's earlier events.
//!
//! It exists only while "Collect crash reports" or "Collect gameplay logs" is on:
//! [`crate::Telemetry`] makes it the first time either is on and deletes it when both are off,
//! so turning one on again makes a new id.

use std::fmt::{self, Write as _};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::spool::write_atomically;

/// How many hexadecimal digits an id has.
const DIGITS: usize = 32;

/// One install's random id.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct InstallId(String);

impl InstallId {
    /// The id kept in the data folder `data`, or a new one, written there, when there is none
    /// or the file does not hold an id.
    ///
    /// # Errors
    ///
    /// When the operating system's generator fails, or the new id cannot be written.
    pub fn load_or_create(data: &Path) -> io::Result<Self> {
        let file = path(data);
        if let Ok(text) = fs::read_to_string(&file)
            && let Some(id) = Self::parse(text.trim())
        {
            return Ok(id);
        }
        let mut bits = [0_u8; DIGITS / 2];
        getrandom::fill(&mut bits).map_err(io::Error::other)?;
        let id = Self(bits.iter().fold(String::new(), |mut text, b| {
            let _ = write!(text, "{b:02x}");
            text
        }));
        write_atomically(&file, id.0.as_bytes())?;
        Ok(id)
    }

    /// Deletes the id kept in the data folder `data`, if there is one.
    ///
    /// # Errors
    ///
    /// When the file exists but cannot be deleted.
    pub fn forget(data: &Path) -> io::Result<()> {
        match fs::remove_file(path(data)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    /// `text` as an id, when it is 32 lowercase hexadecimal digits.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let valid = text.len() == DIGITS
            && text
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        valid.then(|| Self(text.to_owned()))
    }

    /// The id's 32 digits.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for InstallId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The id's file in the data folder `data`.
#[must_use]
pub fn path(data: &Path) -> PathBuf {
    data.join("telemetry").join("install-id")
}
