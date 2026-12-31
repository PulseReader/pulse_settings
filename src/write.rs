use pulse_core::{
    Bucket, Location, Project, ProjectId, QueryHistory, SavedQuery, Server, Source, SourceId,
    Workspace,
};
use rusqlite::{Connection, ToSql, params};

use crate::{
    encode,
    order::{Ranks, arrange, rank_of},
    read::Held,
};

pub(crate) fn changes(db: &Connection, held: &Held, now: &Workspace) -> rusqlite::Result<Held> {
    let projects = arrange(now.projects.iter().map(|p| p.id), &held.projects);
    write_projects(db, held, now, &projects)?;
    let sources = arrange(now.sources.iter().map(|s| s.id), &held.sources);
    write_sources(db, held, now, &sources)?;
    let servers = arrange(now.servers.iter().map(|s| s.name.clone()), &held.servers);
    write_servers(db, held, now, &servers)?;
    let buckets = arrange(now.buckets.iter().map(|b| b.name.clone()), &held.buckets);
    write_buckets(db, held, now, &buckets)?;
    let saved = arrange(now.history.saved.iter().cloned(), &held.saved);
    write_searches(db, true, &held.saved, &saved)?;
    let recent = arrange(now.history.recent.iter().cloned(), &held.recent);
    write_searches(db, false, &held.recent, &recent)?;
    Ok(Held {
        workspace: now.clone(),
        projects,
        sources,
        servers,
        buckets,
        saved,
        recent,
    })
}

fn write_projects(
    db: &Connection,
    held: &Held,
    now: &Workspace,
    ranks: &Ranks<ProjectId>,
) -> rusqlite::Result<()> {
    for (id, _) in &held.projects {
        if now.project(*id).is_none() {
            db.execute("DELETE FROM projects WHERE id = ?1", [id.0])?;
            db.execute("DELETE FROM roles WHERE project = ?1", [id.0])?;
        }
    }
    for (project, (id, rank)) in now.projects.iter().zip(ranks) {
        let old = held.workspace.project(*id);
        let Some(old) = old else {
            db.execute(
                "INSERT OR REPLACE INTO projects (id, rank, name, pattern, levels, created, opened) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    id.0,
                    rank,
                    project.name,
                    project.pattern,
                    encode::levels(&project.levels),
                    project.created,
                    project.opened
                ],
            )?;
            write_roles(db, None, project)?;
            continue;
        };
        let set = |column: &str, value: &dyn ToSql| {
            db.execute(
                &format!("UPDATE projects SET {column} = ?1 WHERE id = ?2"),
                params![value, id.0],
            )
        };
        if rank_of(&held.projects, id) != Some(*rank) {
            set("rank", rank)?;
        }
        if old.name != project.name {
            set("name", &project.name)?;
        }
        if old.pattern != project.pattern {
            set("pattern", &project.pattern)?;
        }
        if old.levels != project.levels {
            set("levels", &encode::levels(&project.levels))?;
        }
        if old.created != project.created {
            set("created", &project.created)?;
        }
        if old.opened != project.opened {
            set("opened", &project.opened)?;
        }
        write_roles(db, Some(old), project)?;
    }
    Ok(())
}

fn write_roles(db: &Connection, old: Option<&Project>, now: &Project) -> rusqlite::Result<()> {
    for key in old.iter().flat_map(|old| old.roles.keys()) {
        if !now.roles.contains_key(key) {
            db.execute(
                "DELETE FROM roles WHERE project = ?1 AND format = ?2 AND field = ?3",
                params![now.id.0, key.format, key.field],
            )?;
        }
    }
    for (key, role) in &now.roles {
        if old.and_then(|old| old.roles.get(key)) != Some(role) {
            db.execute(
                "INSERT OR REPLACE INTO roles (project, format, field, role) \
                 SELECT ?1, ?2, ?3, ?4 WHERE EXISTS (SELECT 1 FROM projects WHERE id = ?1)",
                params![now.id.0, key.format, key.field, encode::role(*role)],
            )?;
        }
    }
    Ok(())
}

fn server_of(source: &Source) -> Option<&str> {
    match &source.location {
        Location::Server(name) => Some(name),
        Location::ThisComputer | Location::Cloud(_) => None,
    }
}

fn bucket_of(source: &Source) -> Option<&str> {
    match &source.location {
        Location::Cloud(name) => Some(name),
        Location::ThisComputer | Location::Server(_) => None,
    }
}

fn write_sources(
    db: &Connection,
    held: &Held,
    now: &Workspace,
    ranks: &Ranks<SourceId>,
) -> rusqlite::Result<()> {
    for (id, _) in &held.sources {
        if now.source(*id).is_none() {
            db.execute("DELETE FROM sources WHERE id = ?1", [id.0])?;
        }
    }
    for (source, (id, rank)) in now.sources.iter().zip(ranks) {
        let (load, value) = encode::load(source.load);
        let Some(old) = held.workspace.source(*id) else {
            db.execute(
                "INSERT OR REPLACE INTO sources (id, rank, project, server, folder, name, format, \
                 filters, load_kind, load_value, follow, read_as, connected, bucket) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
                params![
                    id.0,
                    rank,
                    source.project.0,
                    server_of(source),
                    source.folder,
                    source.name,
                    source.format,
                    encode::filters(&source.filters),
                    load,
                    value,
                    source.follow,
                    source.read_as,
                    source.connected,
                    bucket_of(source)
                ],
            )?;
            continue;
        };
        let set = |column: &str, value: &dyn ToSql| {
            db.execute(
                &format!("UPDATE sources SET {column} = ?1 WHERE id = ?2"),
                params![value, id.0],
            )
        };
        if rank_of(&held.sources, id) != Some(*rank) {
            set("rank", rank)?;
        }
        if old.project != source.project {
            set("project", &source.project.0)?;
        }
        if old.location != source.location {
            set("server", &server_of(source))?;
            set("bucket", &bucket_of(source))?;
        }
        if old.folder != source.folder {
            set("folder", &source.folder)?;
        }
        if old.name != source.name {
            set("name", &source.name)?;
        }
        if old.format != source.format {
            set("format", &source.format)?;
        }
        if old.filters != source.filters {
            set("filters", &encode::filters(&source.filters))?;
        }
        if old.load != source.load {
            set("load_kind", &load)?;
            set("load_value", &value)?;
        }
        if old.follow != source.follow {
            set("follow", &source.follow)?;
        }
        if old.read_as != source.read_as {
            set("read_as", &source.read_as)?;
        }
        if old.connected != source.connected {
            set("connected", &source.connected)?;
        }
    }
    Ok(())
}

fn write_servers(
    db: &Connection,
    held: &Held,
    now: &Workspace,
    ranks: &Ranks<String>,
) -> rusqlite::Result<()> {
    let find = |servers: &'_ [Server], name: &str| servers.iter().position(|s| s.name == name);
    for (name, _) in &held.servers {
        if find(&now.servers, name).is_none() {
            db.execute("DELETE FROM servers WHERE name = ?1", [name])?;
        }
    }
    for (server, (name, rank)) in now.servers.iter().zip(ranks) {
        let old = find(&held.workspace.servers, name).map(|at| &held.workspace.servers[at]);
        if old == Some(server) && rank_of(&held.servers, name) == Some(*rank) {
            continue;
        }
        let (sign_in, key) = encode::sign_in(&server.sign_in);
        db.execute(
            "INSERT OR REPLACE INTO servers (name, rank, host, port, user, sign_in, key) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                name,
                rank,
                server.host,
                server.port,
                server.user,
                sign_in,
                key
            ],
        )?;
    }
    Ok(())
}

fn write_buckets(
    db: &Connection,
    held: &Held,
    now: &Workspace,
    ranks: &Ranks<String>,
) -> rusqlite::Result<()> {
    let find = |buckets: &'_ [Bucket], name: &str| buckets.iter().position(|b| b.name == name);
    for (name, _) in &held.buckets {
        if find(&now.buckets, name).is_none() {
            db.execute("DELETE FROM buckets WHERE name = ?1", [name])?;
        }
    }
    for (bucket, (name, rank)) in now.buckets.iter().zip(ranks) {
        let old = find(&held.workspace.buckets, name).map(|at| &held.workspace.buckets[at]);
        if old == Some(bucket) && rank_of(&held.buckets, name) == Some(*rank) {
            continue;
        }
        let (access, detail) = encode::access(&bucket.access);
        db.execute(
            "INSERT OR REPLACE INTO buckets \
             (name, rank, provider, account, container, region, endpoint, access, detail) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                name,
                rank,
                bucket.provider.scheme(),
                bucket.account,
                bucket.container,
                bucket.region,
                bucket.endpoint,
                access,
                detail
            ],
        )?;
    }
    Ok(())
}

fn write_searches(
    db: &Connection,
    saved: bool,
    held: &Ranks<SavedQuery>,
    ranks: &Ranks<SavedQuery>,
) -> rusqlite::Result<()> {
    let mut changed = false;
    for (query, _) in held {
        if rank_of(ranks, query).is_none() {
            changed = true;
            db.execute(
                "DELETE FROM searches \
                 WHERE saved = ?1 AND text = ?2 AND match_case = ?3 AND regex = ?4",
                params![saved, query.text, query.match_case, query.regex],
            )?;
        }
    }
    for (query, rank) in ranks {
        if rank_of(held, query) != Some(*rank) {
            changed = true;
            db.execute(
                "INSERT OR REPLACE INTO searches (saved, text, match_case, regex, rank) \
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![saved, query.text, query.match_case, query.regex, rank],
            )?;
        }
    }
    if changed && !saved {
        db.execute(
            "DELETE FROM searches WHERE saved = 0 AND rowid NOT IN \
             (SELECT rowid FROM searches WHERE saved = 0 ORDER BY rank, text LIMIT ?1)",
            [QueryHistory::RECENT as i64],
        )?;
    }
    Ok(())
}
