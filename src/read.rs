use std::collections::HashMap;

use pulse_core::{
    Bucket, FieldKey, Location, Project, ProjectId, QueryHistory, SavedQuery, Server, Source,
    SourceId, UNMAPPED, Workspace,
};
use rusqlite::{Connection, Row};

use crate::{encode, order::Ranks};

#[derive(Default)]
pub(crate) struct Held {
    pub workspace: Workspace,
    pub projects: Ranks<ProjectId>,
    pub sources: Ranks<SourceId>,
    pub servers: Ranks<String>,
    pub buckets: Ranks<String>,
    pub saved: Ranks<SavedQuery>,
    pub recent: Ranks<SavedQuery>,
}

pub(crate) fn all(db: &Connection) -> rusqlite::Result<Held> {
    let (mut projects, project_ranks) = rows(
        db,
        "SELECT id, rank, name, pattern, levels, created, opened FROM projects ORDER BY rank, id",
        project,
        |project| project.id,
    )?;
    let mut roles = db.prepare("SELECT project, format, field, role FROM roles")?;
    let mut roles = roles.query([])?;
    while let Some(row) = roles.next()? {
        let id = ProjectId(row.get(0)?);
        let Some(project) = projects.iter_mut().find(|project| project.id == id) else {
            continue;
        };
        let key = FieldKey {
            format: row.get(1)?,
            field: row.get(2)?,
        };
        let role: String = row.get(3)?;
        project.roles.insert(key, encode::read_role(&role));
    }
    let (mut sources, source_ranks) = rows(
        db,
        "SELECT id, rank, project, server, folder, name, format, filters, load_kind, load_value, follow, \
         read_as, connected, bucket FROM sources ORDER BY rank, id",
        source,
        |source| source.id,
    )?;
    for source in &mut sources {
        if projects.iter().all(|project| project.id != source.project) {
            source.project = UNMAPPED;
        }
    }
    let (servers, server_ranks) = rows(
        db,
        "SELECT name, rank, host, port, user, sign_in, key FROM servers ORDER BY rank, name",
        server,
        |server| server.name.clone(),
    )?;
    let (buckets, bucket_ranks) = rows(
        db,
        "SELECT name, rank, provider, account, container, region, endpoint, access, detail \
         FROM buckets ORDER BY rank, name",
        bucket,
        |bucket| bucket.name.clone(),
    )?;
    let (saved, saved_ranks) = rows(
        db,
        "SELECT text, rank, match_case, regex FROM searches WHERE saved = 1 ORDER BY rank, text",
        search,
        Clone::clone,
    )?;
    let (mut recent, mut recent_ranks) = rows(
        db,
        "SELECT text, rank, match_case, regex FROM searches WHERE saved = 0 ORDER BY rank, text",
        search,
        Clone::clone,
    )?;
    recent.truncate(QueryHistory::RECENT);
    recent_ranks.truncate(QueryHistory::RECENT);
    Ok(Held {
        workspace: Workspace {
            projects,
            sources,
            history: QueryHistory { saved, recent },
            servers,
            buckets,
            ids: None,
        },
        projects: project_ranks,
        sources: source_ranks,
        servers: server_ranks,
        buckets: bucket_ranks,
        saved: saved_ranks,
        recent: recent_ranks,
    })
}

fn rows<T, K>(
    db: &Connection,
    query: &str,
    read: fn(&Row<'_>) -> rusqlite::Result<T>,
    key: fn(&T) -> K,
) -> rusqlite::Result<(Vec<T>, Ranks<K>)> {
    let mut statement = db.prepare(query)?;
    let mut found = statement.query([])?;
    let (mut items, mut ranks) = (Vec::new(), Vec::new());
    while let Some(row) = found.next()? {
        let item = read(row)?;
        ranks.push((key(&item), row.get(1)?));
        items.push(item);
    }
    Ok((items, ranks))
}

fn project(row: &Row<'_>) -> rusqlite::Result<Project> {
    let levels: String = row.get(4)?;
    Ok(Project {
        id: ProjectId(row.get(0)?),
        name: row.get(2)?,
        pattern: row.get(3)?,
        levels: encode::read_levels(&levels),
        roles: HashMap::new(),
        created: row.get(5)?,
        opened: row.get(6)?,
    })
}

fn source(row: &Row<'_>) -> rusqlite::Result<Source> {
    let server: Option<String> = row.get(3)?;
    let bucket: Option<String> = row.get(13)?;
    let filters: String = row.get(7)?;
    let load: String = row.get(8)?;
    Ok(Source {
        id: SourceId(row.get(0)?),
        project: ProjectId(row.get(2)?),
        location: match (server, bucket) {
            (Some(server), _) => Location::Server(server),
            (None, Some(bucket)) => Location::Cloud(bucket),
            (None, None) => Location::ThisComputer,
        },
        folder: row.get(4)?,
        name: row.get(5)?,
        format: row.get(6)?,
        filters: encode::read_filters(&filters),
        load: encode::read_load(&load, row.get(9)?),
        follow: row.get(10)?,
        read_as: row.get(11)?,
        connected: row.get(12)?,
    })
}

fn server(row: &Row<'_>) -> rusqlite::Result<Server> {
    let sign_in: String = row.get(5)?;
    Ok(Server {
        name: row.get(0)?,
        host: row.get(2)?,
        port: row.get(3)?,
        user: row.get(4)?,
        sign_in: encode::read_sign_in(&sign_in, row.get(6)?),
    })
}

fn bucket(row: &Row<'_>) -> rusqlite::Result<Bucket> {
    let provider: String = row.get(2)?;
    let access: String = row.get(7)?;
    Ok(Bucket {
        name: row.get(0)?,
        provider: encode::read_provider(&provider),
        account: row.get(3)?,
        container: row.get(4)?,
        region: row.get(5)?,
        endpoint: row.get(6)?,
        access: encode::read_access(&access, row.get(8)?),
    })
}

fn search(row: &Row<'_>) -> rusqlite::Result<SavedQuery> {
    Ok(SavedQuery {
        text: row.get(0)?,
        match_case: row.get(2)?,
        regex: row.get(3)?,
    })
}
