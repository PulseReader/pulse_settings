use std::{ffi::OsString, os::unix::ffi::OsStringExt, path::PathBuf};

use pulse_core::{Access, FieldRole, Level, LevelSet, Load, Provider, SignIn};
use serde_json::json;

pub(crate) fn levels(set: &LevelSet) -> String {
    let levels: Vec<_> = set
        .iter()
        .map(|level| json!([level.severity, level.name, level.color, level.filled]))
        .collect();
    json!(levels).to_string()
}

pub(crate) fn read_levels(text: &str) -> LevelSet {
    let levels: Vec<(u16, String, u32, bool)> = serde_json::from_str(text).unwrap_or_default();
    let levels = levels
        .into_iter()
        .map(|(severity, name, color, filled)| Level::new(severity, name, color, filled))
        .collect();
    LevelSet::new(levels).unwrap_or_default()
}

pub(crate) fn filters(filters: &[String]) -> String {
    json!(filters).to_string()
}

pub(crate) fn read_filters(text: &str) -> Vec<String> {
    serde_json::from_str(text).unwrap_or_default()
}

pub(crate) fn role(role: FieldRole) -> &'static str {
    match role {
        FieldRole::Time => "time",
        FieldRole::Level => "level",
        FieldRole::Message => "message",
        FieldRole::Extra => "extra",
    }
}

pub(crate) fn read_role(text: &str) -> FieldRole {
    match text {
        "time" => FieldRole::Time,
        "level" => FieldRole::Level,
        "message" => FieldRole::Message,
        _ => FieldRole::Extra,
    }
}

pub(crate) fn load(load: Load) -> (&'static str, i64) {
    match load {
        Load::LastLines(lines) => ("lines", i64::try_from(lines).unwrap_or(i64::MAX)),
        Load::Last(span) => ("span", span),
        Load::Everything => ("everything", 0),
    }
}

pub(crate) fn read_load(kind: &str, value: i64) -> Load {
    match kind {
        "lines" => usize::try_from(value).map_or_else(|_| Load::default(), Load::LastLines),
        "span" => Load::Last(value),
        "everything" => Load::Everything,
        _ => Load::default(),
    }
}

pub(crate) fn sign_in(sign_in: &SignIn) -> (&'static str, Option<&[u8]>) {
    match sign_in {
        SignIn::Agent => ("agent", None),
        SignIn::KeyFile(path) => ("key", Some(path.as_os_str().as_encoded_bytes())),
        SignIn::Password => ("password", None),
    }
}

pub(crate) fn read_provider(scheme: &str) -> Provider {
    Provider::ALL
        .into_iter()
        .find(|provider| provider.scheme() == scheme)
        .unwrap_or_default()
}

pub(crate) fn access(access: &Access) -> (&'static str, Option<&[u8]>) {
    match access {
        Access::Computer => ("computer", None),
        Access::Profile(name) => ("profile", Some(name.as_bytes())),
        Access::Key(id) => ("key", Some(id.as_bytes())),
        Access::KeyFile(path) => ("file", Some(path.as_os_str().as_encoded_bytes())),
        Access::Public => ("public", None),
    }
}

pub(crate) fn read_access(kind: &str, detail: Option<Vec<u8>>) -> Access {
    let text = |bytes: Vec<u8>| String::from_utf8_lossy(&bytes).into_owned();
    match (kind, detail) {
        ("profile", Some(name)) => Access::Profile(text(name)),
        ("key", Some(id)) => Access::Key(text(id)),
        ("file", Some(path)) => Access::KeyFile(PathBuf::from(OsString::from_vec(path))),
        ("public", _) => Access::Public,
        _ => Access::Computer,
    }
}

pub(crate) fn read_sign_in(kind: &str, key: Option<Vec<u8>>) -> SignIn {
    match (kind, key) {
        ("key", Some(key)) => SignIn::KeyFile(PathBuf::from(OsString::from_vec(key))),
        ("password", _) => SignIn::Password,
        _ => SignIn::Agent,
    }
}
