<p align="center">
  <img src="docs/logo.svg" alt="PulseReader logo" width="96">
</p>

<h1 align="center">pulse_settings</h1>

<p align="center">Saves <a href="https://github.com/PulseReader/pulse_app">PulseReader</a>'s projects, sources, searches, servers and cloud buckets in SQLite.</p>

<p align="center">
  <img src="https://raw.githubusercontent.com/PulseReader/pulse_app/main/docs/sources.png" alt="PulseReader's Your sources screen: the projects, sources and servers this crate saves" width="80%">
</p>

Everything is in one database, saved and recent searches included. It implements `pulse_core::Keeper`, so the engine saves through it.

| For each | What is kept |
| --- | --- |
| Project | Name, levels and their colors, custom pattern, field roles, when it was made and last opened |
| Source | Where it is, chosen format, format it was last read as, filters, how much to load, whether to follow, when it was last connected |
| Server | Address, port, user and sign-in method |
| Cloud bucket | Provider, bucket or container, region, endpoint and sign-in method |
| Window layout | Theme, time zone, whether the sidebar is open, sidebar and detail panel widths, column widths, and the columns the terminal app hides |

```rust
let keeper = pulse_settings::Database::open_default()?;
```

Pass it to `pulse_engine::Parts::keeper`. SQLite is built into the crate, so nothing needs installing.

The window layout belongs to the app, not to the engine, so it is read and written directly:

```rust
let mut layout = keeper.layout()?;
layout.dark = Some(true);
keeper.save_layout(&layout)?;
```

A value that is `None` has never been chosen, and the app uses its default. With no chosen theme, the app follows the system.

## Where the file is

| System | Path |
| --- | --- |
| macOS | `~/Library/Application Support/PulseReader/pulsereader.db` |
| Linux | `$XDG_DATA_HOME/PulseReader/pulsereader.db`, or `~/.local/share/PulseReader/pulsereader.db` |

Only you can read it. Passwords, passphrases and access keys are never written to it; `pulse_ssh` and `pulse_cloud` keep those in the system keyring. The path to a key file is saved.

## More than one program

The app and a terminal version can run at the same time.

- A save writes only what that program changed, so it doesn't undo what another one saved.
- `reload` returns the new workspace when another program has written. The engine asks once a second.
- Each program takes its own block of 10,000 ids when it loads, so two can't give out the same one.

Loading writes one thing to the file, the next id block, even behind `pulse_engine::ReadOnly`. Behind `ReadOnly`, the engine also doesn’t pick up what other programs save while it runs.

A source that another program added to a project you deleted moves to UnMapped.

## Upgrades

The database records its version. A file from an older release is upgraded when opened, keeping what is in it. A file saved by a newer release is refused and left as it is, and so is a damaged one.
