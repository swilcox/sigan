use crate::datetime::adjust_stop_time;
use crate::editor::ShellEditor;
use crate::models::{EntryFilter, TimeEntry};
use crate::storage::TimeEntryRepository;
use anyhow::{Result, anyhow};
use chrono::{DateTime, Local};
use std::collections::BTreeSet;

pub struct TimeTrackingService<R> {
    repository: R,
}

/// Field changes for a non-interactive edit. `None` leaves a field unchanged.
#[derive(Debug, Clone, Default)]
pub struct EntryUpdate {
    pub project: Option<String>,
    pub comment: Option<String>,
    pub start_time: Option<DateTime<Local>>,
    /// `Some(None)` clears the end time, making the entry active again.
    pub end_time: Option<Option<DateTime<Local>>>,
    /// Replaces all tags before `add_tags` and `remove_tags` are applied.
    pub tags: Option<BTreeSet<String>>,
    pub add_tags: BTreeSet<String>,
    pub remove_tags: BTreeSet<String>,
}

impl EntryUpdate {
    fn apply(self, entry: &mut TimeEntry) {
        if let Some(project) = self.project {
            entry.project = project;
        }
        if let Some(comment) = self.comment {
            entry.comment = comment;
        }
        if let Some(start_time) = self.start_time {
            entry.start_time = start_time;
        }
        if let Some(end_time) = self.end_time {
            entry.end_time = end_time;
        }
        if let Some(tags) = self.tags {
            entry.tags = tags;
        }
        entry.tags.extend(self.add_tags);
        entry.tags.retain(|tag| !self.remove_tags.contains(tag));
    }
}

impl<R: TimeEntryRepository> TimeTrackingService<R> {
    pub fn new(repository: R) -> Self {
        Self { repository }
    }

    pub fn start_tracking(
        &mut self,
        project: String,
        start_time: Option<DateTime<Local>>,
        comment: String,
        tags: BTreeSet<String>,
    ) -> Result<TimeEntry> {
        let start_time = start_time.unwrap_or_else(Local::now);
        if let Some(mut active_entry) = self.repository.get_active_entry()? {
            active_entry.stop(start_time)?;
            self.repository.save(active_entry)?;
        }

        let entry = TimeEntry::new(project, start_time, comment, tags);
        self.repository.save(entry.clone())?;
        Ok(entry)
    }

    pub fn stop_tracking(
        &mut self,
        stop_time: Option<DateTime<Local>>,
        comment: Option<String>,
    ) -> Result<Option<TimeEntry>> {
        let Some(mut active_entry) = self.repository.get_active_entry()? else {
            return Ok(None);
        };
        if let Some(comment) = comment {
            if !comment.is_empty() {
                active_entry.comment = comment;
            }
        }
        let stop_time = stop_time
            .map(|time| adjust_stop_time(active_entry.start_time, time))
            .unwrap_or_else(Local::now);
        active_entry.stop(stop_time)?;
        self.repository.save(active_entry.clone())?;
        Ok(Some(active_entry))
    }

    pub fn status(&mut self) -> Result<Option<TimeEntry>> {
        self.repository.get_active_entry()
    }

    pub fn list(&mut self, mut filter: EntryFilter) -> Result<Vec<TimeEntry>> {
        filter.apply_time_period(Local::now().date_naive());
        if filter.time_period.is_none() && filter.start_date.is_none() && filter.end_date.is_none()
        {
            let today = Local::now().date_naive();
            let active_start_date = self
                .repository
                .get_active_entry()?
                .map(|entry| entry.start_time.date_naive());
            filter.start_date = active_start_date
                .filter(|date| *date < today)
                .or(Some(today));
            filter.end_date = Some(today);
        }
        self.repository.filter(&filter)
    }

    pub fn delete(&mut self, id_prefix: &str) -> Result<TimeEntry> {
        let entry = self.get_entry_by_partial_id(id_prefix)?;
        self.repository
            .delete_entry(&entry.id)?
            .ok_or_else(|| anyhow!("No entry found with id {id_prefix}"))
    }

    pub fn edit(&mut self, id_prefix: &str, editor: &ShellEditor) -> Result<TimeEntry> {
        let entry = self.get_entry_by_partial_id(id_prefix)?;
        let updated = editor.edit_entry(&entry)?;
        self.repository.save(updated.clone())?;
        Ok(updated)
    }

    /// Records a new entry without affecting the currently active one.
    /// An entry with no end time becomes active, so no other may be active.
    pub fn add_entry(
        &mut self,
        project: String,
        start_time: DateTime<Local>,
        end_time: Option<DateTime<Local>>,
        comment: String,
        tags: BTreeSet<String>,
    ) -> Result<TimeEntry> {
        let mut entry = TimeEntry::new(project, start_time, comment, tags);
        entry.end_time = end_time;
        self.validate(&entry)?;
        self.repository.save(entry.clone())?;
        Ok(entry)
    }

    pub fn update_entry(&mut self, id_prefix: &str, update: EntryUpdate) -> Result<TimeEntry> {
        let mut entry = self.find(id_prefix)?;
        update.apply(&mut entry);
        self.validate(&entry)?;
        self.repository.save(entry.clone())?;
        Ok(entry)
    }

    pub fn find(&mut self, id_prefix: &str) -> Result<TimeEntry> {
        self.get_entry_by_partial_id(id_prefix)
    }

    fn validate(&mut self, entry: &TimeEntry) -> Result<()> {
        if entry.project.trim().is_empty() {
            return Err(anyhow!("project cannot be empty"));
        }
        match entry.end_time {
            Some(end_time) if end_time < entry.start_time => Err(anyhow!(
                "end time {} is before start time {}; include a date (YYYY-MM-DD HH:MM) for entries that span midnight",
                end_time.format("%Y-%m-%d %H:%M:%S"),
                entry.start_time.format("%Y-%m-%d %H:%M:%S"),
            )),
            Some(_) => Ok(()),
            None => match self.repository.get_active_entry()? {
                Some(active) if active.id != entry.id => Err(anyhow!(
                    "entry {} is already active; give an end time or stop it first",
                    active.id
                )),
                _ => Ok(()),
            },
        }
    }

    fn get_entry_by_partial_id(&mut self, id_prefix: &str) -> Result<TimeEntry> {
        let matches = self.repository.filter(&EntryFilter {
            id_prefix: Some(id_prefix.to_string()),
            ..EntryFilter::default()
        })?;
        match matches.as_slice() {
            [entry] => Ok(entry.clone()),
            [] => Err(anyhow!("No entry found with id {id_prefix}")),
            matches => Err(anyhow!(
                "Multiple records found starting with id {id_prefix}:\n{}",
                matches
                    .iter()
                    .map(|entry| format!(
                        "  {}  {}  {}",
                        entry.id,
                        entry.start_time.format("%Y-%m-%d %H:%M"),
                        entry.project
                    ))
                    .collect::<Vec<_>>()
                    .join("\n")
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{EntryUpdate, TimeTrackingService};
    use crate::editor::{EditFormat, ShellEditor};
    use crate::models::{EntryFilter, TimePeriod};
    use crate::storage::TimeEntryRepository;
    use crate::storage::file::FileRepository;
    use chrono::{Local, TimeZone};
    use std::collections::BTreeSet;
    use tempfile::tempdir;

    #[test]
    fn starting_new_entry_stops_existing_active_entry() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("entries.toml");
        let repo = FileRepository::new(&path).unwrap();
        let mut service = TimeTrackingService::new(repo);

        let first_start = Local.with_ymd_and_hms(2026, 6, 1, 9, 0, 0).unwrap();
        let second_start = Local.with_ymd_and_hms(2026, 6, 1, 10, 0, 0).unwrap();

        let first = service
            .start_tracking(
                "first".to_string(),
                Some(first_start),
                String::new(),
                BTreeSet::new(),
            )
            .unwrap();
        let second = service
            .start_tracking(
                "second".to_string(),
                Some(second_start),
                String::new(),
                BTreeSet::new(),
            )
            .unwrap();

        let mut repo = FileRepository::new(&path).unwrap();
        let entries = repo.get_all().unwrap();
        assert_eq!(entries.len(), 2);
        let first = entries.iter().find(|entry| entry.id == first.id).unwrap();
        let second = entries.iter().find(|entry| entry.id == second.id).unwrap();
        assert_eq!(first.end_time, Some(second_start));
        assert!(second.end_time.is_none());
    }

    #[test]
    fn list_all_does_not_apply_default_today_filter() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("entries.toml");
        let repo = FileRepository::new(&path).unwrap();
        let mut service = TimeTrackingService::new(repo);
        let old_start = Local.with_ymd_and_hms(2020, 1, 1, 9, 0, 0).unwrap();

        service
            .start_tracking(
                "old".to_string(),
                Some(old_start),
                String::new(),
                BTreeSet::new(),
            )
            .unwrap();

        let entries = service
            .list(EntryFilter {
                time_period: Some(TimePeriod::All),
                ..EntryFilter::default()
            })
            .unwrap();
        assert_eq!(entries.len(), 1);
    }

    #[test]
    fn default_list_includes_older_active_entry_date_range() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("entries.toml");
        let repo = FileRepository::new(&path).unwrap();
        let mut service = TimeTrackingService::new(repo);
        let active_start = Local.with_ymd_and_hms(2020, 1, 1, 9, 0, 0).unwrap();

        service
            .start_tracking(
                "older-active".to_string(),
                Some(active_start),
                String::new(),
                BTreeSet::new(),
            )
            .unwrap();

        let entries = service.list(EntryFilter::default()).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].project, "older-active");
    }

    #[test]
    fn edit_updates_entry_from_shell_editor() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("entries.toml");
        let script_path = dir.path().join("editor.sh");
        let repo = FileRepository::new(&path).unwrap();
        let mut service = TimeTrackingService::new(repo);
        let start = Local.with_ymd_and_hms(2026, 6, 1, 9, 0, 0).unwrap();
        let entry = service
            .start_tracking(
                "old-project".to_string(),
                Some(start),
                "old comment".to_string(),
                BTreeSet::new(),
            )
            .unwrap();

        std::fs::write(
            &script_path,
            r#"#!/bin/sh
python3 - "$1" <<'PY'
import sys
from pathlib import Path
path = Path(sys.argv[1])
content = path.read_text()
content = content.replace("old-project", "new-project")
content = content.replace("old comment", "new comment")
path.write_text(content)
PY
"#,
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut permissions = std::fs::metadata(&script_path).unwrap().permissions();
            permissions.set_mode(0o755);
            std::fs::set_permissions(&script_path, permissions).unwrap();
        }

        let editor = ShellEditor::new(script_path.display().to_string(), EditFormat::Yaml);
        let updated = service.edit(&entry.id[..4], &editor).unwrap();

        assert_eq!(updated.project, "new-project");
        assert_eq!(updated.comment, "new comment");
    }

    fn service_in(dir: &tempfile::TempDir) -> TimeTrackingService<FileRepository> {
        TimeTrackingService::new(FileRepository::new(dir.path().join("entries.toml")).unwrap())
    }

    #[test]
    fn add_entry_records_finished_entry_without_stopping_active() {
        let dir = tempdir().unwrap();
        let mut service = service_in(&dir);
        let active_start = Local.with_ymd_and_hms(2026, 6, 1, 13, 0, 0).unwrap();
        let active = service
            .start_tracking(
                "active".into(),
                Some(active_start),
                String::new(),
                BTreeSet::new(),
            )
            .unwrap();

        let start = Local.with_ymd_and_hms(2026, 6, 1, 9, 0, 0).unwrap();
        let end = Local.with_ymd_and_hms(2026, 6, 1, 10, 30, 0).unwrap();
        let added = service
            .add_entry(
                "past".into(),
                start,
                Some(end),
                "note".into(),
                BTreeSet::new(),
            )
            .unwrap();

        assert_eq!(added.end_time, Some(end));
        assert_eq!(service.status().unwrap().unwrap().id, active.id);
        let all = service
            .list(EntryFilter {
                time_period: Some(TimePeriod::All),
                ..EntryFilter::default()
            })
            .unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].id, added.id, "entries stay sorted by start time");
    }

    #[test]
    fn add_entry_rejects_end_before_start_and_second_active() {
        let dir = tempdir().unwrap();
        let mut service = service_in(&dir);
        let start = Local.with_ymd_and_hms(2026, 6, 1, 9, 0, 0).unwrap();
        let before = Local.with_ymd_and_hms(2026, 6, 1, 8, 0, 0).unwrap();

        assert!(
            service
                .add_entry(
                    "x".into(),
                    start,
                    Some(before),
                    String::new(),
                    BTreeSet::new()
                )
                .is_err()
        );
        service
            .add_entry("first".into(), start, None, String::new(), BTreeSet::new())
            .unwrap();
        let err = service
            .add_entry("second".into(), start, None, String::new(), BTreeSet::new())
            .unwrap_err();
        assert!(err.to_string().contains("already active"));
    }

    #[test]
    fn update_entry_changes_fields_and_tags() {
        let dir = tempdir().unwrap();
        let mut service = service_in(&dir);
        let start = Local.with_ymd_and_hms(2026, 6, 1, 9, 0, 0).unwrap();
        let entry = service
            .add_entry(
                "old".into(),
                start,
                None,
                "old comment".into(),
                BTreeSet::from(["keep".to_string(), "drop".to_string()]),
            )
            .unwrap();
        let new_start = Local.with_ymd_and_hms(2026, 6, 1, 8, 30, 0).unwrap();
        let new_end = Local.with_ymd_and_hms(2026, 6, 1, 11, 0, 0).unwrap();

        let updated = service
            .update_entry(
                &entry.id[..6],
                EntryUpdate {
                    project: Some("new".into()),
                    comment: Some(String::new()),
                    start_time: Some(new_start),
                    end_time: Some(Some(new_end)),
                    add_tags: BTreeSet::from(["added".to_string()]),
                    remove_tags: BTreeSet::from(["drop".to_string()]),
                    ..EntryUpdate::default()
                },
            )
            .unwrap();

        assert_eq!(updated.id, entry.id);
        assert_eq!(updated.project, "new");
        assert_eq!(updated.comment, "");
        assert_eq!(updated.start_time, new_start);
        assert_eq!(updated.end_time, Some(new_end));
        assert_eq!(
            updated.tags,
            BTreeSet::from(["added".to_string(), "keep".to_string()])
        );
        assert_eq!(service.find(&entry.id).unwrap(), updated);

        let cleared = service
            .update_entry(
                &entry.id,
                EntryUpdate {
                    end_time: Some(None),
                    tags: Some(BTreeSet::new()),
                    ..EntryUpdate::default()
                },
            )
            .unwrap();
        assert!(cleared.end_time.is_none());
        assert!(cleared.tags.is_empty());
    }

    #[test]
    fn update_entry_rejects_invalid_result_without_saving() {
        let dir = tempdir().unwrap();
        let mut service = service_in(&dir);
        let start = Local.with_ymd_and_hms(2026, 6, 1, 9, 0, 0).unwrap();
        let end = Local.with_ymd_and_hms(2026, 6, 1, 10, 0, 0).unwrap();
        let entry = service
            .add_entry("p".into(), start, Some(end), String::new(), BTreeSet::new())
            .unwrap();

        let result = service.update_entry(
            &entry.id,
            EntryUpdate {
                start_time: Some(Local.with_ymd_and_hms(2026, 6, 1, 11, 0, 0).unwrap()),
                ..EntryUpdate::default()
            },
        );
        assert!(result.is_err());
        assert_eq!(service.find(&entry.id).unwrap(), entry);
    }

    #[test]
    fn start_tracking_preserves_merged_manual_and_auto_tags() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("entries.toml");
        let repo = FileRepository::new(&path).unwrap();
        let mut service = TimeTrackingService::new(repo);
        let start = Local.with_ymd_and_hms(2026, 6, 1, 9, 0, 0).unwrap();

        let entry = service
            .start_tracking(
                "PROJ-123".to_string(),
                Some(start),
                String::new(),
                BTreeSet::from(["manual".to_string(), "billable".to_string()]),
            )
            .unwrap();

        assert!(entry.tags.contains("manual"));
        assert!(entry.tags.contains("billable"));
    }
}
