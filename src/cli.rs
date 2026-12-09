use crate::config::Config;
use crate::datetime::{parse_date, parse_user_datetime, parse_user_time, with_date};
use crate::editor::{EditFormat, ShellEditor};
use crate::models::{EntryFilter, TimePeriod};
use crate::output::{
    DeltaFormat, Locale, OutputFormat, OutputOptions, TableInnerBorders, TableStyle, print_export,
    print_many, print_single,
};
use crate::service::{EntryUpdate, TimeTrackingService};
use crate::storage::TimeEntryRepository;
use crate::storage::file::FileRepository;
use anyhow::Result;
use chrono::{Local, NaiveDate};
use clap::builder::styling::{AnsiColor, Styles};
use clap::{CommandFactory, Parser, Subcommand, ValueEnum};
use clap_complete::{Shell, generate};
use std::collections::BTreeSet;
use std::path::PathBuf;

/// Colored styling for `--help` output.
const HELP_STYLES: Styles = Styles::styled()
    .header(AnsiColor::Green.on_default().bold())
    .usage(AnsiColor::Green.on_default().bold())
    .literal(AnsiColor::Cyan.on_default().bold())
    .placeholder(AnsiColor::Cyan.on_default());

#[derive(Debug, Parser)]
#[command(name = "sigan")]
#[command(about = "Track time from the command line.")]
#[command(styles = HELP_STYLES)]
struct Cli {
    #[arg(
        long = "completion",
        value_name = "SHELL",
        help = "Generate a shell completion script and exit"
    )]
    completion: Option<Shell>,
    #[arg(short = 'c', long = "config-file")]
    config_file: Option<PathBuf>,
    #[arg(short = 'f', long = "filename")]
    filename: Option<PathBuf>,
    #[arg(short = 'o', long = "output", alias = "output_format", value_enum)]
    output: Option<OutputFormat>,
    #[arg(long = "delta-format", alias = "delta_format")]
    delta_format: Option<String>,
    #[arg(long = "table-style", alias = "table_style")]
    table_style: Option<String>,
    #[arg(long = "table-inner-borders", alias = "table_inner_borders")]
    table_inner_borders: Option<String>,
    #[arg(long = "locale")]
    locale: Option<String>,
    #[arg(
        long = "id-length",
        alias = "id_length",
        value_name = "N",
        help = "Number of ID characters to show in tables"
    )]
    id_length: Option<usize>,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum Command {
    Start {
        project: String,
        #[arg(default_value = "")]
        comment: String,
        #[arg(long = "tag")]
        tags: Vec<String>,
        #[arg(short = 's', long = "start-time", alias = "start_time")]
        start_time: Option<String>,
    },
    /// Record a new entry with explicit times (does not stop the active entry)
    Add {
        project: String,
        #[arg(default_value = "")]
        comment: String,
        #[arg(long = "tag")]
        tags: Vec<String>,
        /// Start time: HH:MM[:SS][am|pm], optionally preceded by YYYY-MM-DD
        #[arg(short = 's', long = "start-time", alias = "start_time")]
        start_time: String,
        /// End time; omit to create an active entry. Bare times use the start date
        #[arg(
            short = 'e',
            long = "end-time",
            alias = "end_time",
            visible_alias = "stop-time"
        )]
        end_time: Option<String>,
        /// Date (YYYY-MM-DD) for times given without one; defaults to today
        #[arg(short = 'd', long = "date", value_parser = parse_date)]
        date: Option<NaiveDate>,
    },
    Stop {
        #[arg(default_value = "")]
        comment: String,
        #[arg(short = 's', long = "stop-time", alias = "stop_time")]
        stop_time: Option<String>,
    },
    Status,
    #[command(visible_alias = "ls")]
    List {
        #[arg(value_enum)]
        time_period: Option<PeriodArg>,
        #[arg(long = "start-date", alias = "start_date", value_parser = parse_date)]
        start_date: Option<NaiveDate>,
        #[arg(long = "end-date", alias = "end_date", value_parser = parse_date)]
        end_date: Option<NaiveDate>,
        #[arg(long = "tag")]
        tags: Vec<String>,
        #[arg(long = "project")]
        projects: Vec<String>,
    },
    #[command(visible_alias = "rm", visible_alias = "del")]
    Delete {
        id: String,
    },
    /// Edit an entry; opens $EDITOR unless field options are given
    Edit {
        id: String,
        #[command(flatten)]
        fields: EditFields,
    },
    Export {
        export_filename: PathBuf,
    },
}

#[derive(Debug, clap::Args)]
struct EditFields {
    #[arg(short = 'p', long = "project")]
    project: Option<String>,
    /// New comment; pass "" to clear it
    #[arg(short = 'm', long = "comment")]
    comment: Option<String>,
    /// HH:MM[:SS][am|pm], optionally preceded by YYYY-MM-DD; bare times keep the entry's date
    #[arg(short = 's', long = "start-time", alias = "start_time")]
    start_time: Option<String>,
    /// HH:MM[:SS][am|pm], optionally preceded by YYYY-MM-DD; bare times use the start date
    #[arg(
        short = 'e',
        long = "end-time",
        alias = "end_time",
        visible_alias = "stop-time"
    )]
    end_time: Option<String>,
    /// Remove the end time, making the entry active again
    #[arg(long = "clear-end-time", conflicts_with = "end_time")]
    clear_end_time: bool,
    /// Move the entry to this date (YYYY-MM-DD), keeping its times of day
    #[arg(short = 'd', long = "date", value_parser = parse_date)]
    date: Option<NaiveDate>,
    /// Replace all tags (repeatable)
    #[arg(long = "tag")]
    tags: Vec<String>,
    /// Add a tag (repeatable)
    #[arg(long = "add-tag")]
    add_tags: Vec<String>,
    /// Remove a tag (repeatable)
    #[arg(long = "remove-tag")]
    remove_tags: Vec<String>,
    /// Remove all tags
    #[arg(long = "clear-tags", conflicts_with = "tags")]
    clear_tags: bool,
}

impl EditFields {
    fn is_empty(&self) -> bool {
        self.project.is_none()
            && self.comment.is_none()
            && self.start_time.is_none()
            && self.end_time.is_none()
            && !self.clear_end_time
            && self.date.is_none()
            && self.tags.is_empty()
            && self.add_tags.is_empty()
            && self.remove_tags.is_empty()
            && !self.clear_tags
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum PeriodArg {
    Today,
    Yesterday,
    Week,
    Month,
    All,
}

pub fn run() -> Result<()> {
    run_from(std::env::args_os())
}

fn run_from<I, T>(args: I) -> Result<()>
where
    I: IntoIterator<Item = T>,
    T: Into<std::ffi::OsString> + Clone,
{
    let cli = Cli::parse_from(args);

    if let Some(shell) = cli.completion {
        let mut cmd = Cli::command();
        let name = cmd.get_name().to_string();
        generate(shell, &mut cmd, name, &mut std::io::stdout());
        return Ok(());
    }

    let command = match cli.command {
        Some(command) => command,
        None => {
            Cli::command().print_help()?;
            return Ok(());
        }
    };

    let mut config = Config::load(cli.config_file)?;
    if let Some(filename) = cli.filename {
        config.data_filename = filename;
    }
    if let Some(delta_format) = cli.delta_format {
        config.delta_format = delta_format;
    }
    if let Some(table_style) = cli.table_style {
        config.table_style = table_style;
    }
    if let Some(table_inner_borders) = cli.table_inner_borders {
        config.table_inner_borders = table_inner_borders;
    }
    if let Some(locale) = cli.locale {
        config.locale = locale;
    }
    if let Some(id_length) = cli.id_length {
        config.id_length = id_length;
    }
    let output = match cli.output {
        Some(output) => output,
        None => OutputFormat::parse(&config.output)?,
    };
    let options = OutputOptions {
        delta_format: DeltaFormat::parse(&config.delta_format)?,
        table_style: TableStyle::parse(&config.table_style)?,
        table_inner_borders: TableInnerBorders::parse(&config.table_inner_borders)?,
        locale: Locale::parse(&config.locale)?,
        id_length: config.validated_id_length()?,
    };
    let repository = FileRepository::new(&config.data_filename)?;
    let mut service = TimeTrackingService::new(repository);

    match command {
        Command::Start {
            project,
            comment,
            tags,
            start_time,
        } => {
            let start_time = start_time.as_deref().map(parse_user_time).transpose()?;
            let mut tags: BTreeSet<String> = tags.into_iter().collect();
            tags.extend(config.apply_auto_tags(&project)?);
            let entry = service.start_tracking(project, start_time, comment, tags)?;
            print_single(output, options, Some(&entry))
        }
        Command::Add {
            project,
            comment,
            tags,
            start_time,
            end_time,
            date,
        } => {
            let date = date.unwrap_or_else(|| Local::now().date_naive());
            let start_time = parse_user_datetime(&start_time, date)?;
            let end_time = end_time
                .as_deref()
                .map(|value| parse_user_datetime(value, start_time.date_naive()))
                .transpose()?;
            let mut tags: BTreeSet<String> = tags.into_iter().collect();
            tags.extend(config.apply_auto_tags(&project)?);
            let entry = service.add_entry(project, start_time, end_time, comment, tags)?;
            print_single(output, options, Some(&entry))
        }
        Command::Stop { comment, stop_time } => {
            let stop_time = stop_time.as_deref().map(parse_user_time).transpose()?;
            let entry = service.stop_tracking(stop_time, Some(comment))?;
            print_single(output, options, entry.as_ref())
        }
        Command::Status => {
            let entry = service.status()?;
            print_single(output, options, entry.as_ref())
        }
        Command::List {
            time_period,
            start_date,
            end_date,
            tags,
            projects,
        } => {
            let entries = service.list(EntryFilter {
                time_period: time_period.map(Into::into),
                start_date,
                end_date,
                tags: into_set(tags),
                projects: into_set(projects),
                ..EntryFilter::default()
            })?;
            print_many(output, options, &entries)
        }
        Command::Delete { id } => {
            let entry = service.delete(&id)?;
            print_single(output, options, Some(&entry))
        }
        Command::Edit { id, fields } if !fields.is_empty() => {
            let entry = service.find(&id)?;
            let update = build_entry_update(&config, &entry, fields)?;
            let entry = service.update_entry(&entry.id, update)?;
            print_single(output, options, Some(&entry))
        }
        Command::Edit { id, .. } => {
            let editor = ShellEditor::new(config.editor, EditFormat::parse(&config.editor_format)?);
            let entry = service.edit(&id, &editor)?;
            print_single(output, options, Some(&entry))
        }
        Command::Export { export_filename } => {
            let mut output_repo = FileRepository::new(&export_filename)?;
            let entries = service.list(EntryFilter {
                time_period: Some(TimePeriod::All),
                ..EntryFilter::default()
            })?;
            output_repo.save_all(&entries)?;
            print_export(output, options, entries.len(), &export_filename)
        }
    }
}

/// Resolves edit flags against the existing entry: bare start times keep the
/// entry's date (or `--date`), bare end times use the resulting start date, and
/// `--date` alone moves the whole entry while preserving its duration.
fn build_entry_update(
    config: &Config,
    entry: &crate::models::TimeEntry,
    fields: EditFields,
) -> Result<EntryUpdate> {
    let start_date = fields.date.unwrap_or_else(|| entry.start_time.date_naive());
    let start_time = match (&fields.start_time, fields.date) {
        (Some(value), _) => Some(parse_user_datetime(value, start_date)?),
        (None, Some(date)) => Some(with_date(entry.start_time, date)?),
        (None, None) => None,
    };
    let new_start = start_time.unwrap_or(entry.start_time);

    let end_time = if fields.clear_end_time {
        Some(None)
    } else if let Some(value) = &fields.end_time {
        Some(Some(parse_user_datetime(value, new_start.date_naive())?))
    } else if let (Some(date), Some(end)) = (fields.date, entry.end_time) {
        let shift = date - entry.start_time.date_naive();
        Some(Some(with_date(end, end.date_naive() + shift)?))
    } else {
        None
    };

    let mut add_tags = into_set(fields.add_tags);
    if let Some(project) = &fields.project {
        if *project != entry.project {
            add_tags.extend(config.apply_auto_tags(project)?);
        }
    }
    let tags = if fields.clear_tags {
        Some(BTreeSet::new())
    } else if fields.tags.is_empty() {
        None
    } else {
        Some(into_set(fields.tags))
    };

    Ok(EntryUpdate {
        project: fields.project,
        comment: fields.comment,
        start_time,
        end_time,
        tags,
        add_tags,
        remove_tags: into_set(fields.remove_tags),
    })
}

fn into_set(values: Vec<String>) -> BTreeSet<String> {
    values.into_iter().collect()
}

impl From<PeriodArg> for TimePeriod {
    fn from(value: PeriodArg) -> Self {
        match value {
            PeriodArg::Today => Self::Today,
            PeriodArg::Yesterday => Self::Yesterday,
            PeriodArg::Week => Self::Week,
            PeriodArg::Month => Self::Month,
            PeriodArg::All => Self::All,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{EditFields, build_entry_update};
    use crate::config::Config;
    use crate::models::TimeEntry;
    use chrono::{Local, NaiveDate, TimeZone};
    use std::collections::BTreeSet;

    fn entry() -> TimeEntry {
        TimeEntry {
            id: "abcdef".to_string(),
            start_time: Local.with_ymd_and_hms(2026, 6, 1, 23, 0, 0).unwrap(),
            end_time: Some(Local.with_ymd_and_hms(2026, 6, 2, 1, 0, 0).unwrap()),
            project: "demo".to_string(),
            tags: BTreeSet::new(),
            comment: String::new(),
        }
    }

    fn fields() -> EditFields {
        EditFields {
            project: None,
            comment: None,
            start_time: None,
            end_time: None,
            clear_end_time: false,
            date: None,
            tags: Vec::new(),
            add_tags: Vec::new(),
            remove_tags: Vec::new(),
            clear_tags: false,
        }
    }

    #[test]
    fn date_alone_moves_entry_and_preserves_duration() {
        let update = build_entry_update(
            &Config::default(),
            &entry(),
            EditFields {
                date: NaiveDate::from_ymd_opt(2026, 6, 10),
                ..fields()
            },
        )
        .unwrap();
        assert_eq!(
            update.start_time,
            Some(Local.with_ymd_and_hms(2026, 6, 10, 23, 0, 0).unwrap())
        );
        assert_eq!(
            update.end_time,
            Some(Some(Local.with_ymd_and_hms(2026, 6, 11, 1, 0, 0).unwrap()))
        );
    }

    #[test]
    fn bare_times_use_entry_start_date() {
        let update = build_entry_update(
            &Config::default(),
            &entry(),
            EditFields {
                start_time: Some("9:00".into()),
                end_time: Some("17:30".into()),
                ..fields()
            },
        )
        .unwrap();
        assert_eq!(
            update.start_time,
            Some(Local.with_ymd_and_hms(2026, 6, 1, 9, 0, 0).unwrap())
        );
        assert_eq!(
            update.end_time,
            Some(Some(Local.with_ymd_and_hms(2026, 6, 1, 17, 30, 0).unwrap()))
        );
        assert!(update.project.is_none());
    }

    #[test]
    fn project_change_adds_auto_tags() {
        let config: Config = toml::from_str(
            r#"
[[auto_tag_rules]]
pattern = "^PROJ-"
tags = ["billable"]
"#,
        )
        .unwrap();
        let update = build_entry_update(
            &config,
            &entry(),
            EditFields {
                project: Some("PROJ-1".into()),
                ..fields()
            },
        )
        .unwrap();
        assert!(update.add_tags.contains("billable"));
    }
}
