//! The few texts of the tray menu. The tray is native (not a web page), so it
//! cannot use `vue-i18n`: its strings live here, in the same two languages.

use cloudsave_core::config::Language;
use cloudsave_core::overview::IconKind;

use crate::snapshot::Snapshot;

pub struct MenuTexts {
    pub open: &'static str,
    pub backup_now: &'static str,
    pub pause: &'static str,
    pub resume: &'static str,
    pub journal: &'static str,
    pub quit: &'static str,
}

pub fn menu_texts(language: Language) -> MenuTexts {
    match language {
        Language::En => MenuTexts {
            open: "Open CloudSave",
            backup_now: "Back up now",
            pause: "Pause",
            resume: "Resume",
            journal: "View journal",
            quit: "Quit",
        },
        Language::Fr => MenuTexts {
            open: "Ouvrir CloudSave",
            backup_now: "Sauvegarder maintenant",
            pause: "Mettre en pause",
            resume: "Reprendre",
            journal: "Voir le journal",
            quit: "Quitter",
        },
    }
}

fn pick(language: Language, en: &str, fr: &str) -> String {
    match language {
        Language::En => en.to_string(),
        Language::Fr => fr.to_string(),
    }
}

/// The status line at the top of the menu. The menu does not widen for a long
/// text (docs/spikes.md, probe 1), so every line stays short.
pub fn status_line(snapshot: &Snapshot) -> String {
    let language = snapshot.language;
    if snapshot.config_error.is_some() {
        return pick(language, "Configuration error", "Erreur de configuration");
    }
    let overview = &snapshot.overview;
    match overview.icon {
        IconKind::Running => match running_percent(snapshot) {
            Some(percent) => pick(
                language,
                &format!("Backing up… {percent}%"),
                &format!("Sauvegarde… {percent} %"),
            ),
            None => pick(language, "Backing up…", "Sauvegarde en cours…"),
        },
        IconKind::Error => {
            let n = overview.errors.max(1);
            match language {
                Language::En => format!("{n} {} failed", if n == 1 { "backup" } else { "backups" }),
                Language::Fr => format!("{n} sauvegarde{} en échec", if n == 1 { "" } else { "s" }),
            }
        }
        IconKind::Warning => pick(language, "Needs attention", "À vérifier"),
        IconKind::Paused => pick(language, "Paused", "En pause"),
        IconKind::Ok if overview.jobs.is_empty() => {
            pick(language, "No backup configured", "Aucune sauvegarde")
        }
        IconKind::Ok => pick(language, "Up to date", "À jour"),
    }
}

/// Percentage of the one running job, when there is exactly one and rclone
/// already knows the total size.
fn running_percent(snapshot: &Snapshot) -> Option<u64> {
    let mut running = snapshot.overview.jobs.iter().filter(|job| {
        job.progress.is_some() && job.state == cloudsave_core::status::RunState::Running
    });
    let progress = running.next()?.progress.as_ref()?;
    if running.next().is_some() || progress.total_bytes == 0 {
        return None;
    }
    Some((progress.bytes * 100 / progress.total_bytes).min(100))
}

#[cfg(test)]
mod tests {
    use super::*;
    use cloudsave_core::overview::{JobOverview, Overview};
    use cloudsave_core::status::{Progress, RunState};

    fn job(state: RunState, progress: Option<Progress>) -> JobOverview {
        JobOverview {
            id: "a".into(),
            name: "A".into(),
            state,
            enabled: true,
            paused: false,
            started_at: None,
            finished_at: None,
            next_run: None,
            progress,
            last_result: None,
            last_error: None,
        }
    }

    fn snapshot(
        language: Language,
        icon: IconKind,
        jobs: Vec<JobOverview>,
        errors: usize,
    ) -> Snapshot {
        Snapshot {
            language,
            autostart: false,
            remotes: Vec::new(),
            overview: Overview {
                icon,
                jobs,
                running: 0,
                errors,
                warnings: 0,
            },
            config_error: None,
        }
    }

    #[test]
    fn lines_are_short_in_both_languages() {
        let progress = Progress {
            bytes: 50,
            total_bytes: 100,
            ..Progress::default()
        };
        for language in [Language::En, Language::Fr] {
            for (icon, errors) in [
                (IconKind::Ok, 0),
                (IconKind::Running, 0),
                (IconKind::Warning, 0),
                (IconKind::Error, 1),
                (IconKind::Error, 12),
                (IconKind::Paused, 0),
            ] {
                let jobs = vec![job(RunState::Running, Some(progress.clone()))];
                let line = status_line(&snapshot(language, icon, jobs, errors));
                assert!(line.chars().count() <= 28, "too long: {line:?}");
            }
            let mut broken = snapshot(language, IconKind::Error, vec![], 0);
            broken.config_error = Some("x".into());
            assert!(status_line(&broken).chars().count() <= 28);
        }
    }

    #[test]
    fn plural_and_language() {
        let one = snapshot(Language::En, IconKind::Error, vec![], 1);
        assert_eq!(status_line(&one), "1 backup failed");
        let two = snapshot(Language::En, IconKind::Error, vec![], 2);
        assert_eq!(status_line(&two), "2 backups failed");
        let fr = snapshot(Language::Fr, IconKind::Error, vec![], 2);
        assert_eq!(status_line(&fr), "2 sauvegardes en échec");
    }

    #[test]
    fn running_shows_a_percentage_only_when_it_is_known() {
        let known = Progress {
            bytes: 25,
            total_bytes: 100,
            ..Progress::default()
        };
        let line = status_line(&snapshot(
            Language::En,
            IconKind::Running,
            vec![job(RunState::Running, Some(known))],
            0,
        ));
        assert_eq!(line, "Backing up… 25%");

        let unknown = Progress::default();
        let line = status_line(&snapshot(
            Language::En,
            IconKind::Running,
            vec![job(RunState::Running, Some(unknown))],
            0,
        ));
        assert_eq!(line, "Backing up…");
    }

    #[test]
    fn no_jobs_is_said_plainly() {
        let none = snapshot(Language::En, IconKind::Ok, vec![], 0);
        assert_eq!(status_line(&none), "No backup configured");
        let some = snapshot(Language::En, IconKind::Ok, vec![job(RunState::Ok, None)], 0);
        assert_eq!(status_line(&some), "Up to date");
    }
}
