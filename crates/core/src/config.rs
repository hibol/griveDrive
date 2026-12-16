//! Reading and writing `config.toml` (SPEC.md §4.4).

use std::collections::HashSet;
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::fsutil::write_atomic;
use crate::jobs::Job;
use crate::paths::AppPaths;

/// Language of the desktop interface. English unless the user chooses
/// otherwise: the system language is deliberately not consulted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    En,
    Fr,
}

impl Language {
    /// The code used by the frontend (`en`, `fr`).
    pub fn code(&self) -> &'static str {
        match self {
            Language::En => "en",
            Language::Fr => "fr",
        }
    }
}

/// Application-wide settings (`[settings]` in `config.toml`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    /// Interface language (`"en"` or `"fr"`).
    #[serde(default)]
    pub language: Language,

    /// Where to find rclone when it is not in the `PATH`.
    /// (TOML has no "null": an absent value is simply left out of the file.)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rclone_path: Option<PathBuf>,
}

/// The whole content of `config.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub settings: Settings,
    /// In TOML each job is a `[[jobs]]` table.
    #[serde(default)]
    pub jobs: Vec<Job>,
}

impl Config {
    /// Load the configuration; an absent file is an error (the CLI needs jobs).
    pub fn load(paths: &AppPaths) -> Result<Self> {
        let path = paths.config_file();
        let text = fs::read_to_string(&path).map_err(|source| Error::Io {
            action: "cannot read",
            path: path.clone(),
            source,
        })?;
        let config: Config = toml::from_str(&text).map_err(|e| Error::ConfigParse {
            path: path.clone(),
            message: e.to_string(),
        })?;
        config.validate()?;
        Ok(config)
    }

    /// Like [`load`](Self::load) but a missing file gives an empty config.
    /// This is what the desktop app uses on first start.
    pub fn load_or_default(paths: &AppPaths) -> Result<Self> {
        match Self::load(paths) {
            Err(Error::Io { source, .. }) if source.kind() == ErrorKind::NotFound => {
                Ok(Self::default())
            }
            other => other,
        }
    }

    /// Validate, then write atomically. An invalid config is never saved.
    pub fn save(&self, paths: &AppPaths) -> Result<()> {
        self.validate()?;
        let text = toml::to_string_pretty(self)
            .map_err(|e| Error::ConfigInvalid(format!("cannot serialize: {e}")))?;
        write_atomic(&paths.config_file(), text.as_bytes(), 0o600)
    }

    pub fn validate(&self) -> Result<()> {
        let mut seen = HashSet::new();
        for job in &self.jobs {
            job.validate()?;
            if !seen.insert(job.id.as_str()) {
                return Err(Error::ConfigInvalid(format!(
                    "duplicate job id '{}'",
                    job.id
                )));
            }
        }
        Ok(())
    }

    /// Find a job by id.
    pub fn job(&self, id: &str) -> Option<&Job> {
        self.jobs.iter().find(|job| job.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jobs::{Frequency, Mode, Profile, Weekday};
    use std::path::Path;

    /// The example of SPEC.md §4.4, character for character.
    const SPEC_EXAMPLE: &str = r#"
[[jobs]]
id = "data"
name = "Données"
source = "/mnt/data"
remote = "gdrive"
destination = "MyLaptop/Data"
mode = "copy"
enabled = true
paused = false
profile = "normal"

[jobs.schedule]
frequency = "daily"
time = "12:30"
weekday = "mon"
ac_power_only = true
skip_on_metered = false

[jobs.exclude]
paths = ["/Videos/brut", "/Telechargements"]
global_patterns = ["node_modules", ".venv", "target", "__pycache__"]
marker_file = ".nobackup"
exclude_caches = true
"#;

    fn test_paths(dir: &Path) -> AppPaths {
        AppPaths::with_roots(&dir.join("config"), &dir.join("state"))
    }

    fn write_config(paths: &AppPaths, text: &str) {
        fs::create_dir_all(paths.config_dir()).unwrap();
        fs::write(paths.config_file(), text).unwrap();
    }

    #[test]
    fn parses_the_spec_example() {
        let dir = tempfile::tempdir().unwrap();
        let paths = test_paths(dir.path());
        write_config(&paths, SPEC_EXAMPLE);
        let config = Config::load(&paths).unwrap();
        let job = config.job("data").unwrap();
        assert_eq!(job.name, "Données");
        assert_eq!(job.mode, Mode::Copy);
        assert_eq!(job.profile, Profile::Normal);
        assert_eq!(job.schedule.frequency, Frequency::Daily);
        assert_eq!(job.schedule.weekday, Some(Weekday::Mon));
        assert_eq!(job.exclude.paths, vec!["/Videos/brut", "/Telechargements"]);
        assert_eq!(job.max_delete, 100);
    }

    #[test]
    fn a_minimal_job_gets_safe_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let paths = test_paths(dir.path());
        write_config(
            &paths,
            r#"
[[jobs]]
id = "min"
name = "Minimal"
source = "/mnt/data"
remote = "gdrive"
destination = "Backup"
"#,
        );
        let job = &Config::load(&paths).unwrap().jobs[0];
        assert_eq!(job.mode, Mode::Copy, "default mode must never delete");
        assert!(job.enabled);
        assert!(!job.paused);
        assert!(job.schedule.ac_power_only);
        assert_eq!(job.exclude.marker_file, ".nobackup");
        assert!(job
            .exclude
            .global_patterns
            .contains(&"node_modules".to_string()));
    }

    #[test]
    fn rclone_path_setting_round_trips_and_is_optional() {
        let dir = tempfile::tempdir().unwrap();
        let paths = test_paths(dir.path());
        write_config(&paths, SPEC_EXAMPLE);
        let mut config = Config::load(&paths).unwrap();
        assert_eq!(config.settings.rclone_path, None);
        config.settings.rclone_path = Some(PathBuf::from("/opt/rclone/rclone"));
        config.save(&paths).unwrap();
        let reloaded = Config::load(&paths).unwrap();
        assert_eq!(
            reloaded.settings.rclone_path,
            Some(PathBuf::from("/opt/rclone/rclone"))
        );
    }

    #[test]
    fn save_then_load_gives_the_same_config() {
        let dir = tempfile::tempdir().unwrap();
        let paths = test_paths(dir.path());
        write_config(&paths, SPEC_EXAMPLE);
        let original = Config::load(&paths).unwrap();
        fs::remove_file(paths.config_file()).unwrap();
        original.save(&paths).unwrap();
        assert_eq!(Config::load(&paths).unwrap(), original);
    }

    #[test]
    fn missing_file_is_an_error_for_load_and_empty_for_the_app() {
        let dir = tempfile::tempdir().unwrap();
        let paths = test_paths(dir.path());
        assert!(Config::load(&paths).is_err());
        assert!(Config::load_or_default(&paths).unwrap().jobs.is_empty());
    }

    #[test]
    fn broken_toml_is_reported_with_the_file_name() {
        let dir = tempfile::tempdir().unwrap();
        let paths = test_paths(dir.path());
        write_config(&paths, "this is [not toml");
        let message = Config::load(&paths).unwrap_err().to_string();
        assert!(message.contains("config.toml"), "{message}");
    }

    #[test]
    fn invalid_values_are_rejected_on_load() {
        let dir = tempfile::tempdir().unwrap();
        let paths = test_paths(dir.path());
        write_config(&paths, &SPEC_EXAMPLE.replace("12:30", "25:99"));
        assert!(Config::load(&paths).is_err());
    }

    #[test]
    fn duplicate_ids_are_rejected_and_not_saved() {
        let dir = tempfile::tempdir().unwrap();
        let paths = test_paths(dir.path());
        write_config(&paths, SPEC_EXAMPLE);
        let mut config = Config::load(&paths).unwrap();
        config.jobs.push(config.jobs[0].clone());
        assert!(config.validate().is_err());
        let before = fs::read_to_string(paths.config_file()).unwrap();
        assert!(config.save(&paths).is_err());
        assert_eq!(fs::read_to_string(paths.config_file()).unwrap(), before);
    }

    #[test]
    fn language_defaults_to_english_and_accepts_french() {
        let config: Config = toml::from_str("").unwrap();
        assert_eq!(config.settings.language, Language::En);
        let config: Config = toml::from_str("[settings]\nlanguage = \"fr\"\n").unwrap();
        assert_eq!(config.settings.language, Language::Fr);
        assert_eq!(config.settings.language.code(), "fr");
        assert!(toml::from_str::<Config>("[settings]\nlanguage = \"de\"\n").is_err());
    }
}
