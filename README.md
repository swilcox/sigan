# sigan

`sigan` is a Rust command-line time tracker.

It is a new project inspired by `sigye`, with a new name and config system, while preserving the important compatibility target: reading and writing existing `sigye` TOML/YAML/JSON time-entry files.

## Status

Usable and under active development. `sigan` supports the core daily time-tracking workflow:

- Start/stop/status/list/delete/export
- Edit entries in `$EDITOR`, or non-interactively with field options
- Add complete past entries with explicit start/end times
- TOML/YAML/JSON storage
- JSON/YAML/CSV/Markdown/plain text output
- ANSI Unicode table output with colors and wrapping
- Decimal/tenths-of-hour and human delta formats
- Configurable ANSI table style and Korean output labels
- Auto-tag rules from config
- Colored `--help` output
- Shell completion scripts for bash, zsh, fish, PowerShell, and elvish
- Legacy `sigye` file-shape compatibility

Still planned or intentionally deferred:

- SQLite storage is intentionally out of scope for now
- Full exact output parity with Python `sigye`

## Install

Install from crates.io:

```sh
cargo install sigan
```

Run from a local checkout:

```sh
cargo run -- list all
cargo run -- start my-project "working on something" --tag work
cargo run -- stop "done"
```

Global options go before the subcommand:

```sh
cargo run -- -o json list all
cargo run -- --delta-format human list all
```

Build a local release binary:

```sh
cargo build --release
./target/release/sigan list all
```

## Config

Preferred config file:

```text
~/.config/sigan/config.toml
```

If that file does not exist, `sigan` falls back to the OS-native config path, such as:

```text
~/Library/Application Support/sigan/config.toml
```

Default data file:

```text
~/.config/sigan/time_entries.toml
```

Example config:

```toml
data_filename = "/Users/steven/.sigye/time_entries.toml"
output = "ansi"
editor = "nano"
editor_format = "yaml"
delta_format = "decimal"
table_style = "utf8-condensed"
table_inner_borders = "solid"
locale = "en_US"
id_length = 4

[[auto_tag_rules]]
pattern = "^PROJ-\\d+"
match_type = "regex"
tags = ["work", "billable"]
```

## Output

Output formats:

- `ansi` or `rich`
- `text`
- `json`
- `yaml`
- `csv`
- `markdown` or `md`

Delta formats:

- `decimal`, `tenths`, `hours`: `0.1 hours`, `1.6 hours`
- `human`, `clock`, `hours-minutes`: `1h 10m`

Default delta format is `decimal`.

ANSI table style options:

- `utf8`, `utf8-condensed`, `utf8-borders-only`, `utf8-horizontal-only`, `utf8-no-borders`
- `ascii`, `ascii-condensed`, `ascii-borders-only`, `ascii-borders-only-condensed`, `ascii-horizontal-only`
- `none`

`table_inner_borders` can be `solid` or `dotted`. The default ANSI style is `utf8-condensed` with `solid` inner borders, which avoids horizontal separators between every row.

Locale options:

- `en`, `en_US`, `en_GB`
- `ko`, `ko_KR`

The Korean locale translates output labels for the ANSI and plain status message paths.

## Commands

```sh
sigan start <project> [comment] [--tag TAG] [--start-time HH:MM]
sigan add <project> [comment] --start-time TIME [--end-time TIME] [--date YYYY-MM-DD] [--tag TAG]
sigan stop [comment] [--stop-time HH:MM]
sigan status
sigan list [today|yesterday|week|month|all]
sigan delete <id-prefix>
sigan edit <id-prefix> [field options]
sigan export <filename>
```

### Times

`add` and `edit` accept `HH:MM`, `HH:MM:SS`, optional `am`/`pm`, and an
optional leading date: `9:00`, `2:30pm`, `2026-06-01 09:00`,
`2026-06-01T09:00:00`, or a full RFC 3339 timestamp. A bare end time uses the
start date, so give a date for entries that cross midnight.

### Adding entries

`add` records an entry with explicit times and does not stop the active entry:

```sh
sigan add PROJ-12 "code review" -s 9:00 -e 10:30
sigan add PROJ-12 "yesterday" -d 2026-06-01 -s 13:00 -e 2:15pm --tag billable
```

Bare start times use `--date`, or today. Omitting `--end-time` creates an
active entry, which is refused if another entry is already active. Auto-tag
rules apply as they do for `start`.

### Editing entries

With no options, `edit` opens the entry in the configured editor. Any field
option makes it non-interactive:

```sh
sigan edit 3fa9c -p PROJ-14 -m "new comment"
sigan edit 3fa9c -s 8:45 -e 11:00
sigan edit 3fa9c -d 2026-06-03          # move to another day, keeping times
sigan edit 3fa9c --add-tag billable --remove-tag draft
sigan edit 3fa9c --tag a --tag b        # replace all tags
sigan edit 3fa9c --clear-end-time       # make the entry active again
```

| Option | Effect |
| --- | --- |
| `-p`, `--project` | Set the project; auto-tag rules for the new project are added |
| `-m`, `--comment` | Set the comment (`""` clears it) |
| `-s`, `--start-time` | Set the start; a bare time keeps the entry's date |
| `-e`, `--end-time` | Set the end; a bare time uses the start date |
| `--clear-end-time` | Remove the end time |
| `-d`, `--date` | Move the entry to a date, keeping its duration; also the date for a bare `--start-time` |
| `--tag` | Replace all tags (repeatable) |
| `--add-tag`, `--remove-tag` | Add or remove one tag (repeatable) |
| `--clear-tags` | Remove all tags |

Edits that would put the end before the start, or leave two active entries, are
refused without changing the file.

### Entry IDs

`list` shows the first 4 characters of each ID by default. If prefixes start to
collide, show more with `id_length` in the config (1–32) or the
`--id-length N` global option. When a prefix given to `edit` or `delete` matches
more than one entry, the error lists the matching IDs.

`list` has the alias `ls`, and `delete` has the aliases `rm` and `del`. These are shown in `sigan --help`.

With no period, `list` shows today's entries. If an active entry started before today, `list` includes entries from that active entry's date through today.

Filters:

```sh
sigan list --project abc+
sigan list --tag billable
sigan list --start-date 2026-06-01 --end-date 2026-06-02
```

Project filters ending in `*`, `+`, or `.` are prefix matches.

## Shell Completions

Generate a completion script with `--completion <SHELL>`, where `<SHELL>` is one
of `bash`, `zsh`, `fish`, `powershell`, or `elvish`. The script is written to
stdout, so redirect it to the location your shell loads completions from:

```sh
# bash
sigan --completion bash > /usr/local/etc/bash_completion.d/sigan

# zsh (a directory on your $fpath)
sigan --completion zsh > ~/.zsh/completions/_sigan

# fish
sigan --completion fish > ~/.config/fish/completions/sigan.fish
```

Restart your shell, or re-source the file, to pick up the completions.

## Help Output

`sigan --help` (and `--help` on any subcommand) prints colored help. Color is
emitted only when writing to a terminal and honors the `NO_COLOR` and
`CLICOLOR_FORCE` environment variables.

## Storage Format

Legacy `sigye` TOML shape:

```toml
[[entries]]
id = "cc648e6e86f747b183f1554643a4543b"
start_time = "2024-11-06T19:40:44.137578-06:00"
end_time = "2024-11-06T20:01:05.040753-06:00"
project = "abc-1234"
tags = ["learning", "research"]
comment = "wow, what the?"
```

YAML and JSON use the same `entries` root and field names.

## Development

```sh
cargo fmt
cargo test
```

Current test coverage includes:

- Legacy TOML/YAML/JSON reads
- Storage round-trips
- Auto-tag config parsing
- Delta formatting
- Start/stop rollover behavior
- Edit command service path
- Filters and partial IDs

## Roadmap

- Add integration tests for CLI stdout/stderr and exit codes
- Consider a config inspection command, e.g. `sigan config path`
- Decide whether SQLite compatibility should be added later
- Improve packaging beyond Cargo, such as Homebrew
