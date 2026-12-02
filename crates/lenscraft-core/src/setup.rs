//! First-run setup answers (`setup.json` in the app data folder). The app shows its
//! onboarding wizard while this file is missing; skipping only hides it for the session.
use crate::board::data_dir;
use crate::error::LensError;
use crate::vision::{validate_model, DEFAULT_MODEL};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LensSetup {
    #[serde(default = "one")]
    pub version: u32,
    pub model: String,
    pub language: String,
    /// Museum slug from the world museum list, if the visitor picked a home museum.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home_museum: Option<String>,
    /// Speak guides aloud through speech-mcp.
    #[serde(default)]
    pub speech: bool,
    #[serde(default)]
    pub completed_epoch: i64,
}

fn one() -> u32 {
    1
}

impl Default for LensSetup {
    fn default() -> Self {
        Self {
            version: 1,
            model: DEFAULT_MODEL.to_string(),
            language: "en".to_string(),
            home_museum: None,
            speech: true,
            completed_epoch: 0,
        }
    }
}

pub fn setup_path() -> PathBuf {
    data_dir().join("setup.json")
}

impl LensSetup {
    /// `Ok(None)` when setup has not been completed yet.
    pub fn load(path: &Path) -> Result<Option<Self>, LensError> {
        match std::fs::read_to_string(path) {
            Ok(s) => serde_json::from_str(&s).map(Some).map_err(|e| {
                LensError::Protocol(format!("setup file {} is not valid: {e}", path.display()))
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(LensError::Io(format!("reading {}: {e}", path.display()))),
        }
    }

    /// Validate and write. Stamps `completed_epoch`.
    pub fn save(&mut self, path: &Path) -> Result<(), LensError> {
        self.model = validate_model(&self.model)?;
        let lang = self.language.trim();
        if lang.is_empty()
            || lang.len() > 12
            || !lang.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        {
            return Err(LensError::InvalidInput(format!(
                "language must be a short code like en, de or ja; got '{lang}'"
            )));
        }
        self.language = lang.to_string();
        if let Some(slug) = &self.home_museum {
            if crate::museums::find_museum(slug).is_none() {
                return Err(LensError::InvalidInput(format!("unknown museum '{slug}'")));
            }
        }
        self.completed_epoch = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
            .unwrap_or(0);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)
                .map_err(|e| LensError::Io(format!("creating {}: {e}", dir.display())))?;
        }
        let body = serde_json::to_string_pretty(self)
            .map_err(|e| LensError::Protocol(format!("setup serialize: {e}")))?;
        std::fs::write(path, body)
            .map_err(|e| LensError::Io(format!("writing {}: {e}", path.display())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_means_not_done_and_a_saved_setup_reads_back() -> Result<(), LensError> {
        let path = std::env::temp_dir().join(format!("lens-setup-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
        assert_eq!(LensSetup::load(&path)?, None);
        let mut s = LensSetup {
            home_museum: Some("khm".to_string()),
            language: " de ".to_string(),
            ..LensSetup::default()
        };
        s.save(&path)?;
        let back = LensSetup::load(&path)?.unwrap_or_default();
        assert_eq!(back.language, "de");
        assert_eq!(back.home_museum.as_deref(), Some("khm"));
        assert!(back.completed_epoch > 0);
        let _ = std::fs::remove_file(&path);
        Ok(())
    }

    #[test]
    fn bad_answers_are_refused() {
        let path = std::env::temp_dir().join("lens-setup-never-written.json");
        let mut bad_model = LensSetup {
            model: "x; rm".to_string(),
            ..LensSetup::default()
        };
        assert!(bad_model.save(&path).is_err());
        let mut bad_museum = LensSetup {
            home_museum: Some("atlantis".to_string()),
            ..LensSetup::default()
        };
        assert!(bad_museum.save(&path).is_err());
        let mut bad_lang = LensSetup {
            language: "english please".to_string(),
            ..LensSetup::default()
        };
        assert!(bad_lang.save(&path).is_err());
        assert!(!path.exists());
    }
}
