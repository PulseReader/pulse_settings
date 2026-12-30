mod encode;
mod error;
mod layout;
mod order;
mod read;
mod schema;
mod write;

use std::{
    env,
    path::{Path, PathBuf},
};

pub use layout::{HiddenColumns, Layout};
use pulse_core::{ID_BLOCK, Keeper, Problem, Workspace};
use rusqlite::{Connection, TransactionBehavior};

use crate::{error::problem, read::Held};

const FILE: &str = "pulsereader.db";

pub fn default_path() -> Option<PathBuf> {
    let home = || env::var_os("HOME").map(PathBuf::from);
    let data = if cfg!(target_os = "macos") {
        home()?.join("Library/Application Support")
    } else {
        env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| Some(home()?.join(".local/share")))?
    };
    Some(data.join("PulseReader").join(FILE))
}

pub struct Database {
    db: Connection,
    path: PathBuf,
    ids: Option<u32>,
    held: Held,
    seen: i64,
}

impl Database {
    pub fn open(path: &Path) -> Result<Self, Problem> {
        Ok(Self {
            db: schema::open(path)?,
            path: path.into(),
            ids: None,
            held: Held::default(),
            seen: 0,
        })
    }

    pub fn open_default() -> Result<Self, Problem> {
        let path = default_path().ok_or_else(|| {
            Problem::new(
                pulse_core::ProblemKind::NotFound,
                "Your home folder couldn’t be found, so nothing can be saved.",
                "",
            )
        })?;
        Self::open(&path)
    }

    pub fn layout(&self) -> Result<Layout, Problem> {
        layout::load(&self.db).map_err(|error| problem(error, &self.path))
    }

    pub fn save_layout(&mut self, layout: &Layout) -> Result<(), Problem> {
        layout::save(&mut self.db, layout).map_err(|error| problem(error, &self.path))
    }

    fn reserve_ids(&mut self) -> rusqlite::Result<()> {
        if self.ids.is_some() {
            return Ok(());
        }
        let change = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let from: u32 = change.query_row("SELECT next_id FROM ids", [], |row| row.get(0))?;
        change.execute(
            "UPDATE ids SET next_id = ?1",
            [from.saturating_add(ID_BLOCK)],
        )?;
        change.commit()?;
        self.ids = Some(from);
        Ok(())
    }

    fn version(&self) -> rusqlite::Result<i64> {
        self.db
            .query_row("PRAGMA data_version", [], |row| row.get(0))
    }

    fn read(&mut self) -> rusqlite::Result<Held> {
        let view = self.db.transaction()?;
        let mut held = read::all(&view)?;
        held.workspace.ids = self.ids;
        Ok(held)
    }

    fn try_load(&mut self) -> rusqlite::Result<Workspace> {
        self.reserve_ids()?;
        self.seen = self.version()?;
        self.held = self.read()?;
        Ok(self.held.workspace.clone())
    }

    fn try_reload(&mut self) -> rusqlite::Result<Option<Workspace>> {
        let version = self.version()?;
        if version == self.seen {
            return Ok(None);
        }
        let held = self.read()?;
        self.seen = version;
        let same = held.workspace == self.held.workspace;
        self.held = held;
        Ok((!same).then(|| self.held.workspace.clone()))
    }

    fn try_save(&mut self, workspace: &Workspace) -> rusqlite::Result<()> {
        let change = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let held = write::changes(&change, &self.held, workspace)?;
        change.commit()?;
        self.held = held;
        Ok(())
    }
}

impl Keeper for Database {
    fn load(&mut self) -> Result<Workspace, Problem> {
        self.try_load().map_err(|error| problem(error, &self.path))
    }

    fn save(&mut self, workspace: &Workspace) -> Result<(), Problem> {
        self.try_save(workspace)
            .map_err(|error| problem(error, &self.path))
    }

    fn reload(&mut self) -> Result<Option<Workspace>, Problem> {
        self.try_reload()
            .map_err(|error| problem(error, &self.path))
    }
}
