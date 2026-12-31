use std::{
    fs::{DirBuilder, OpenOptions},
    io,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::Path,
    thread,
    time::{Duration, Instant},
};

use pulse_core::{Problem, ProblemKind, Workspace};
use rusqlite::{Connection, ErrorCode, TransactionBehavior};

use crate::{
    error::{folder, problem},
    read::Held,
    write,
};

const VERSION: i64 = 3;
const WAIT: Duration = Duration::from_secs(2);

const TABLES: &str = "
CREATE TABLE ids (next_id INTEGER NOT NULL);
INSERT INTO ids VALUES (1);
CREATE TABLE projects (
    id INTEGER PRIMARY KEY,
    rank REAL NOT NULL,
    name TEXT NOT NULL,
    pattern TEXT NOT NULL,
    levels TEXT NOT NULL
);
CREATE TABLE roles (
    project INTEGER NOT NULL,
    format TEXT NOT NULL,
    field TEXT NOT NULL,
    role TEXT NOT NULL,
    PRIMARY KEY (project, format, field)
);
CREATE TABLE sources (
    id INTEGER PRIMARY KEY,
    rank REAL NOT NULL,
    project INTEGER NOT NULL,
    server TEXT,
    folder TEXT NOT NULL,
    name TEXT NOT NULL,
    format TEXT,
    filters TEXT NOT NULL,
    load_kind TEXT NOT NULL,
    load_value INTEGER NOT NULL,
    follow INTEGER NOT NULL
);
CREATE TABLE searches (
    saved INTEGER NOT NULL,
    text TEXT NOT NULL,
    match_case INTEGER NOT NULL,
    regex INTEGER NOT NULL,
    rank REAL NOT NULL,
    PRIMARY KEY (saved, text, match_case, regex)
);
CREATE TABLE servers (
    name TEXT PRIMARY KEY,
    rank REAL NOT NULL,
    host TEXT NOT NULL,
    port INTEGER NOT NULL,
    user TEXT NOT NULL,
    sign_in TEXT NOT NULL,
    key BLOB
);
";

const ACTIVITY: &str = "
ALTER TABLE projects ADD COLUMN created INTEGER;
ALTER TABLE projects ADD COLUMN opened INTEGER;
ALTER TABLE sources ADD COLUMN read_as TEXT;
ALTER TABLE sources ADD COLUMN connected INTEGER;
";

const LAYOUT: &str = "
CREATE TABLE layout (
    key TEXT PRIMARY KEY,
    value REAL NOT NULL
);
";

const CLOUD: &str = "
CREATE TABLE buckets (
    name TEXT PRIMARY KEY,
    rank REAL NOT NULL,
    provider TEXT NOT NULL,
    account TEXT NOT NULL,
    container TEXT NOT NULL,
    region TEXT NOT NULL,
    endpoint TEXT NOT NULL,
    access TEXT NOT NULL,
    detail BLOB
);
ALTER TABLE sources ADD COLUMN bucket TEXT;
";

pub(crate) fn open(path: &Path) -> Result<Connection, Problem> {
    create(path).map_err(|error| folder(error, path))?;
    let started = Instant::now();
    loop {
        match prepare(path) {
            Ok((db, version)) if version <= VERSION => return Ok(db),
            Ok(_) => {
                return Err(Problem::new(
                    ProblemKind::NotAllowed,
                    "A newer PulseReader saved your projects.",
                    "Update PulseReader to use them.",
                ));
            }
            Err(error)
                if error.sqlite_error_code() == Some(ErrorCode::DatabaseBusy)
                    && started.elapsed() < WAIT =>
            {
                thread::sleep(Duration::from_millis(10));
            }
            Err(error) => return Err(problem(error, path)),
        }
    }
}

fn create(path: &Path) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(parent)?;
    }
    OpenOptions::new()
        .append(true)
        .create(true)
        .mode(0o600)
        .open(path)
        .map(drop)
}

fn prepare(path: &Path) -> rusqlite::Result<(Connection, i64)> {
    let mut db = Connection::open(path)?;
    db.busy_timeout(WAIT)?;
    let version = version(&db)?;
    if version > VERSION {
        return Ok((db, version));
    }
    db.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
    if version < VERSION {
        upgrade(&mut db)?;
    }
    add_cloud(&mut db)?;
    Ok((db, VERSION))
}

fn add_cloud(db: &mut Connection) -> rusqlite::Result<()> {
    if has_cloud(db)? {
        return Ok(());
    }
    let change = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    cloud_tables(&change)?;
    change.commit()
}

fn cloud_tables(db: &Connection) -> rusqlite::Result<()> {
    if !has_cloud(db)? {
        db.execute_batch(CLOUD)?;
    }
    Ok(())
}

fn has_cloud(db: &Connection) -> rusqlite::Result<bool> {
    db.prepare("SELECT 1 FROM pragma_table_info('sources') WHERE name = 'bucket'")?
        .exists([])
}

fn upgrade(db: &mut Connection) -> rusqlite::Result<()> {
    let change = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let from = version(&change)?;
    if from >= VERSION {
        return Ok(());
    }
    if from == 0 {
        change.execute_batch(TABLES)?;
    }
    if from < 2 {
        change.execute_batch(ACTIVITY)?;
    }
    change.execute_batch(LAYOUT)?;
    cloud_tables(&change)?;
    if from == 0 {
        let mut first = Workspace::default();
        first.settle();
        write::changes(&change, &Held::default(), &first)?;
    }
    change.pragma_update(None, "user_version", VERSION)?;
    change.commit()
}

fn version(db: &Connection) -> rusqlite::Result<i64> {
    db.query_row("PRAGMA user_version", [], |row| row.get(0))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use pulse_core::{Bucket, Keeper, Load, Location, ProjectId, SourceId};

    use super::*;
    use crate::Database;

    #[test]
    fn a_first_version_file_is_upgraded_and_keeps_its_projects() {
        let folder = std::env::temp_dir().join(format!("pulse_settings-v1-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("pulsereader.db");
        let _ = fs::remove_file(&path);
        let old = Connection::open(&path).unwrap();
        old.execute_batch(TABLES).unwrap();
        old.execute_batch(
            "INSERT INTO projects VALUES (7, 0.0, 'Launch', '^x$', '[]');
             INSERT INTO sources VALUES
                 (8, 0.0, 7, NULL, '/logs', 'app.log', 'Logfmt', '[]', 'everything', 0, 1);
             PRAGMA user_version = 1;",
        )
        .unwrap();
        drop(old);

        let mut database = Database::open(&path).unwrap();
        let mut workspace = database.load().unwrap();
        let project = workspace.project(ProjectId(7)).unwrap();
        assert_eq!((project.name.as_str(), project.opened), ("Launch", None));
        let source = workspace.source(SourceId(8)).unwrap();
        assert_eq!(
            (source.format.as_deref(), source.connected),
            (Some("Logfmt"), None)
        );

        workspace.sources[0].connected = Some(5);
        database.save(&workspace).unwrap();
        drop(database);
        let loaded = Database::open(&path).unwrap().load().unwrap();
        assert_eq!(loaded.last_connected(ProjectId(7)), Some(5));
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_file_from_before_cloud_storage_gains_it_and_keeps_its_sources() {
        let folder = std::env::temp_dir().join(format!("pulse_settings-v3-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("pulsereader.db");
        let _ = fs::remove_file(&path);
        let old = Connection::open(&path).unwrap();
        old.execute_batch(TABLES).unwrap();
        old.execute_batch(ACTIVITY).unwrap();
        old.execute_batch(LAYOUT).unwrap();
        old.execute_batch(
            "INSERT INTO projects VALUES (7, 0.0, 'Launch', '^x$', '[]', 1, 2);
             INSERT INTO sources VALUES
                 (8, 0.0, 7, NULL, '/logs', 'app.log', NULL, '[]', 'everything', 0, 1, NULL, NULL);
             PRAGMA user_version = 3;",
        )
        .unwrap();
        drop(old);

        let mut database = Database::open(&path).unwrap();
        let mut workspace = database.load().unwrap();
        assert_eq!(
            workspace.source(SourceId(8)).unwrap().location,
            Location::ThisComputer
        );
        assert!(workspace.buckets.is_empty());
        workspace.buckets.push(Bucket {
            name: "s3://prod".into(),
            container: "prod".into(),
            ..Bucket::default()
        });
        workspace
            .add_source(
                ProjectId(7),
                Location::Cloud("s3://prod".into()),
                "",
                "api.log",
                Load::Everything,
            )
            .unwrap();
        database.save(&workspace).unwrap();
        drop(database);
        let mut loaded = Database::open(&path).unwrap().load().unwrap();
        loaded.ids = workspace.ids;
        assert_eq!(loaded, workspace);
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_second_version_file_gains_a_place_for_the_layout() {
        let folder = std::env::temp_dir().join(format!("pulse_settings-v2-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("pulsereader.db");
        let _ = fs::remove_file(&path);
        let old = Connection::open(&path).unwrap();
        old.execute_batch(TABLES).unwrap();
        old.execute_batch(ACTIVITY).unwrap();
        old.execute_batch(
            "INSERT INTO projects VALUES (7, 0.0, 'Launch', '^x$', '[]', 1, 2);
             PRAGMA user_version = 2;",
        )
        .unwrap();
        drop(old);

        let mut database = Database::open(&path).unwrap();
        let workspace = database.load().unwrap();
        assert!(workspace.project(ProjectId(7)).is_some());
        assert_eq!(database.layout().unwrap(), Default::default());
        let _ = fs::remove_dir_all(&folder);
    }
}
