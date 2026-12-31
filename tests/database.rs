use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
};

use pulse_core::{
    Access, Bucket, Change, FieldKey, FieldRole, Keeper, Level, LevelSet, Load, Location,
    ProblemKind, ProjectId, Provider, SavedQuery, Server, SignIn, SourceId, UNMAPPED, Workspace,
};
use pulse_settings::{Database, HiddenColumns, Layout};

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let name = format!(
            "pulse_settings-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let path = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&path);
        Self(path)
    }

    fn file(&self) -> PathBuf {
        self.0.join("PulseReader/pulsereader.db")
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn open(path: &Path) -> (Database, Workspace) {
    let mut database = Database::open(path).unwrap();
    let workspace = database.load().unwrap();
    (database, workspace)
}

fn project(workspace: &mut Workspace, name: &str) -> ProjectId {
    workspace.apply(Change::CreateProject(name.into())).unwrap();
    workspace.projects[0].id
}

fn source(workspace: &mut Workspace, project: ProjectId, name: &str) -> SourceId {
    workspace
        .add_source(
            project,
            Location::ThisComputer,
            "/logs",
            name,
            Load::Everything,
        )
        .unwrap()
}

fn server(name: &str, sign_in: SignIn) -> Server {
    Server {
        name: name.into(),
        host: format!("{name}.example"),
        port: 2222,
        user: "reader".into(),
        sign_in,
    }
}

fn bucket(name: &str, provider: Provider, access: Access) -> Bucket {
    Bucket {
        name: name.into(),
        provider,
        account: "acct".into(),
        container: format!("{name}-logs"),
        region: "eu-west-1".into(),
        endpoint: "http://127.0.0.1:9000".into(),
        access,
    }
}

fn names(workspace: &Workspace) -> Vec<&str> {
    workspace.projects.iter().map(|p| p.name.as_str()).collect()
}

#[test]
fn everything_comes_back_as_it_was_saved() {
    let folder = Folder::new();
    let (mut database, mut saved) = open(&folder.file());
    assert_eq!(names(&saved), ["UnMapped"]);

    let launch = project(&mut saved, "Launch");
    let staging = project(&mut saved, "Staging");
    let levels = LevelSet::new(vec![
        Level::new(5, "Trace", 0x123456, false),
        Level::new(40, "Error", 0xA8201A, true),
    ])
    .unwrap();
    saved.apply(Change::SetLevels(launch, levels)).unwrap();
    saved
        .apply(Change::SetPattern(launch, "^(?<message>.*)$".into()))
        .unwrap();
    let field = FieldKey {
        format: "JSON lines".into(),
        field: "note".into(),
    };
    saved
        .apply(Change::SetRole(launch, field, FieldRole::Message))
        .unwrap();

    let local = source(&mut saved, launch, "app.log");
    saved
        .add_source(
            staging,
            Location::Server("db".into()),
            "/var/logs",
            "db.log",
            Load::Last(3_600_000),
        )
        .unwrap();
    saved
        .add_source(
            UNMAPPED,
            Location::ThisComputer,
            "/tmp/a b",
            "it’s.log",
            Load::LastLines(500),
        )
        .unwrap();
    saved
        .apply(Change::SetFormat(local, "Logfmt".into()))
        .unwrap();
    saved.sources[0].filters = vec!["level=Error".into(), "two\nlines \"quoted\"".into()];
    saved.sources[0].follow = false;

    saved.history.save(SavedQuery {
        text: "timeout".into(),
        match_case: true,
        regex: false,
    });
    saved.history.save(SavedQuery::new("refused"));
    saved.history.remember(SavedQuery::new("one"));
    saved.history.remember(SavedQuery::new("two"));
    saved.servers = vec![
        server("db", SignIn::Password),
        server("web", SignIn::KeyFile("/Users/me/.ssh/id_ed25519".into())),
        server("cache", SignIn::Agent),
    ];
    saved.buckets = vec![
        bucket("own", Provider::S3, Access::Computer),
        bucket("work", Provider::S3, Access::Profile("work".into())),
        bucket("typed", Provider::Azure, Access::Key(String::new())),
        bucket(
            "robot",
            Provider::Gcs,
            Access::KeyFile("/Users/me/sa.json".into()),
        ),
        bucket("open", Provider::Gcs, Access::Public),
    ];
    saved
        .add_source(
            launch,
            Location::Cloud("work".into()),
            "prod/api",
            "*",
            Load::Everything,
        )
        .unwrap();
    database.save(&saved).unwrap();
    drop(database);

    let (_database, mut loaded) = open(&folder.file());
    loaded.ids = saved.ids;
    assert_eq!(loaded, saved);
}

#[test]
fn a_bucket_is_kept_while_read_from_and_can_be_forgotten_after() {
    let folder = Folder::new();
    let (mut database, mut saved) = open(&folder.file());
    let launch = project(&mut saved, "Launch");
    saved.buckets = vec![bucket("prod", Provider::S3, Access::Computer)];
    let source = saved
        .add_source(
            launch,
            Location::Cloud("prod".into()),
            "",
            "app.log",
            Load::Everything,
        )
        .unwrap();
    database.save(&saved).unwrap();

    assert!(saved.apply(Change::ForgetBucket("prod".into())).is_err());
    saved.apply(Change::RemoveSource(source)).unwrap();
    saved.apply(Change::ForgetBucket("prod".into())).unwrap();
    database.save(&saved).unwrap();
    let (_database, loaded) = open(&folder.file());
    assert!(loaded.buckets.is_empty());
    assert!(loaded.sources.is_empty());
}

#[test]
fn two_programs_add_without_losing_or_repeating_ids() {
    let folder = Folder::new();
    let (mut first, mut mine) = open(&folder.file());
    let (mut second, mut theirs) = open(&folder.file());
    assert_ne!(mine.ids, theirs.ids);

    let launch = project(&mut mine, "Launch");
    let a = source(&mut mine, launch, "a.log");
    let staging = project(&mut theirs, "Staging");
    let b = source(&mut theirs, staging, "b.log");
    assert_ne!(launch, staging);
    assert_ne!(a, b);
    first.save(&mine).unwrap();
    second.save(&theirs).unwrap();

    let mine = first.reload().unwrap().unwrap();
    let theirs = second.reload().unwrap().unwrap();
    assert_eq!(mine.projects, theirs.projects);
    assert_eq!(mine.sources, theirs.sources);
    assert_eq!(mine.sources.len(), 2);
    assert_eq!(mine.projects.len(), 3);
    assert!(first.reload().unwrap().is_none());
}

#[test]
fn a_program_that_is_behind_writes_only_what_it_changed() {
    let folder = Folder::new();
    let (mut first, mut mine) = open(&folder.file());
    let launch = project(&mut mine, "Launch");
    let kept = source(&mut mine, launch, "kept.log");
    let dropped = source(&mut mine, launch, "dropped.log");
    mine.servers = vec![server("db", SignIn::Agent)];
    first.save(&mine).unwrap();
    let (mut second, mut theirs) = open(&folder.file());

    mine.apply(Change::RenameProject(launch, "Release".into()))
        .unwrap();
    mine.apply(Change::SetFormat(kept, "Logfmt".into()))
        .unwrap();
    mine.apply(Change::RemoveSource(dropped)).unwrap();
    mine.apply(Change::ForgetServer("db".into())).unwrap();
    first.save(&mine).unwrap();

    theirs
        .apply(Change::SetPattern(launch, "^x$".into()))
        .unwrap();
    theirs.sources.iter_mut().for_each(|s| s.follow = false);
    second.save(&theirs).unwrap();

    let now = second.reload().unwrap().unwrap();
    let release = now.project(launch).unwrap();
    assert_eq!(release.name, "Release");
    assert_eq!(release.pattern, "^x$");
    assert_eq!(now.sources.len(), 1);
    let kept = now.source(kept).unwrap();
    assert_eq!(kept.format.as_deref(), Some("Logfmt"));
    assert!(!kept.follow);
    assert!(now.servers.is_empty());
}

#[test]
fn a_source_left_in_a_deleted_project_moves_to_unmapped() {
    let folder = Folder::new();
    let (mut first, mut mine) = open(&folder.file());
    let launch = project(&mut mine, "Launch");
    first.save(&mine).unwrap();
    let (mut second, mut theirs) = open(&folder.file());

    mine.apply(Change::DeleteProject(launch)).unwrap();
    first.save(&mine).unwrap();
    let late = source(&mut theirs, launch, "late.log");
    second.save(&theirs).unwrap();

    let now = second.reload().unwrap().unwrap();
    assert_eq!(now.source(late).unwrap().project, UNMAPPED);
    assert_eq!(names(&now), ["UnMapped"]);
}

#[test]
fn order_is_kept_through_adding_deleting_and_undo() {
    let folder = Folder::new();
    let (mut database, mut workspace) = open(&folder.file());
    for name in ["one", "two", "three"] {
        project(&mut workspace, name);
        database.save(&workspace).unwrap();
    }
    let before = workspace.projects.clone();
    let middle = workspace.projects[1].id;
    workspace.apply(Change::DeleteProject(middle)).unwrap();
    database.save(&workspace).unwrap();
    workspace.projects = before;
    database.save(&workspace).unwrap();
    let (_database, loaded) = open(&folder.file());
    assert_eq!(names(&loaded), ["three", "two", "one", "UnMapped"]);
}

#[test]
fn recent_searches_stay_capped_and_in_order() {
    let folder = Folder::new();
    let (mut first, mut mine) = open(&folder.file());
    let (mut second, mut theirs) = open(&folder.file());
    for n in 0..8 {
        mine.history.remember(SavedQuery::new(format!("a{n}")));
        theirs.history.remember(SavedQuery::new(format!("b{n}")));
    }
    first.save(&mine).unwrap();
    second.save(&theirs).unwrap();
    let merged = first.reload().unwrap().unwrap();
    assert_eq!(merged.history.recent.len(), 8);

    let mut mine = merged;
    let oldest = mine.history.recent[7].clone();
    mine.history.remember(oldest.clone());
    first.save(&mine).unwrap();
    let (_database, loaded) = open(&folder.file());
    assert_eq!(loaded.history.recent, mine.history.recent);
    assert_eq!(loaded.history.recent[0], oldest);
}

#[test]
fn another_program_only_opening_is_not_a_change() {
    let folder = Folder::new();
    let (mut first, _) = open(&folder.file());
    let _second = open(&folder.file());
    assert!(first.reload().unwrap().is_none());
}

#[test]
fn many_programs_can_start_at_once() {
    let folder = Folder::new();
    let file = folder.file();
    let mut blocks: Vec<_> = thread::scope(|scope| {
        let started: Vec<_> = (0..12)
            .map(|_| scope.spawn(|| open(&file).1.ids.unwrap()))
            .collect();
        started.into_iter().map(|t| t.join().unwrap()).collect()
    });
    blocks.sort();
    blocks.dedup();
    assert_eq!(blocks.len(), 12);
}

#[test]
fn only_the_owner_can_read_the_files() {
    let folder = Folder::new();
    let (_database, _) = open(&folder.file());
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(folder.file().parent().unwrap()), 0o700);
    assert_eq!(mode(&folder.file()), 0o600);
    assert_eq!(mode(&folder.file().with_extension("db-wal")), 0o600);
}

#[test]
fn a_damaged_file_is_reported_and_left_alone() {
    let folder = Folder::new();
    fs::create_dir_all(folder.file().parent().unwrap()).unwrap();
    let junk = "this is not a database, and it must survive\n".repeat(100);
    fs::write(folder.file(), &junk).unwrap();
    let problem = Database::open(&folder.file()).err().unwrap();
    assert_eq!(problem.kind, ProblemKind::Unreadable, "{problem}");
    assert_eq!(fs::read_to_string(folder.file()).unwrap(), junk);
}

#[test]
fn a_newer_version_is_refused() {
    let folder = Folder::new();
    open(&folder.file());
    rusqlite::Connection::open(folder.file())
        .unwrap()
        .pragma_update(None, "user_version", 99)
        .unwrap();
    let problem = Database::open(&folder.file()).err().unwrap();
    assert_eq!(problem.kind, ProblemKind::NotAllowed, "{problem}");
}

#[test]
fn the_layout_is_kept_apart_from_projects() {
    let scratch =
        std::env::temp_dir().join(format!("pulse_settings-layout-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&scratch);
    let path = scratch.join("pulsereader.db");
    let mut engine = Database::open(&path).unwrap();
    engine.load().unwrap();
    let mut window = Database::open(&path).unwrap();
    assert_eq!(window.layout().unwrap(), Layout::default());

    let layout = Layout {
        dark: Some(true),
        utc: Some(false),
        side_open: Some(false),
        side_width: Some(300.),
        detail_width: Some(410.5),
        columns: Some([92., 80., 140., 520.]),
        timeline_open: Some(false),
        hidden_columns: Some(HiddenColumns {
            time: true,
            fields: true,
            ..HiddenColumns::default()
        }),
    };
    window.save_layout(&layout).unwrap();
    assert_eq!(Database::open(&path).unwrap().layout().unwrap(), layout);
    assert!(engine.reload().unwrap().is_none());

    let less = Layout {
        columns: None,
        hidden_columns: Some(HiddenColumns::default()),
        ..layout
    };
    window.save_layout(&less).unwrap();
    assert_eq!(window.layout().unwrap(), less);
    std::fs::remove_dir_all(&scratch).unwrap();
}
