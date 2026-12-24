use std::{io, path::Path};

use pulse_core::{Problem, ProblemKind};
use rusqlite::{Error, ErrorCode};

pub(crate) fn problem(error: Error, path: &Path) -> Problem {
    let at = path.display();
    match error.sqlite_error_code() {
        Some(ErrorCode::DiskFull) => Problem::new(
            ProblemKind::DiskFull,
            "The disk is full, so your changes weren’t saved.",
            "Free some space.",
        ),
        Some(ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt) => Problem::new(
            ProblemKind::Unreadable,
            format!("Your saved projects at {at} are damaged."),
            "Move that file aside to start again.",
        ),
        Some(ErrorCode::ReadOnly | ErrorCode::PermissionDenied | ErrorCode::CannotOpen) => {
            Problem::new(
                ProblemKind::NotAllowed,
                format!("{at} can’t be written."),
                "Check the permissions on it.",
            )
        }
        Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => Problem::new(
            ProblemKind::Internal,
            "Another program is busy with your saved projects.",
            "Try again.",
        ),
        _ => Problem::new(
            ProblemKind::Internal,
            format!("Your saved projects at {at} couldn’t be used: {error}"),
            "",
        ),
    }
}

pub(crate) fn folder(error: io::Error, path: &Path) -> Problem {
    let kind = match error.kind() {
        io::ErrorKind::PermissionDenied => ProblemKind::NotAllowed,
        io::ErrorKind::StorageFull => ProblemKind::DiskFull,
        _ => ProblemKind::Internal,
    };
    Problem::new(
        kind,
        format!("{} can’t be created: {error}", path.display()),
        "",
    )
}
