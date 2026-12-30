use std::collections::HashMap;

use rusqlite::{Connection, TransactionBehavior, params};

const COLUMNS: [&str; 4] = [
    "column.time",
    "column.level",
    "column.source",
    "column.message",
];

const HIDDEN: [&str; 4] = [
    "hidden.time",
    "hidden.level",
    "hidden.file",
    "hidden.fields",
];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HiddenColumns {
    pub time: bool,
    pub level: bool,
    pub file: bool,
    pub fields: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Layout {
    pub dark: Option<bool>,
    pub utc: Option<bool>,
    pub side_open: Option<bool>,
    pub side_width: Option<f32>,
    pub detail_width: Option<f32>,
    pub columns: Option<[f32; 4]>,
    pub timeline_open: Option<bool>,
    pub hidden_columns: Option<HiddenColumns>,
}

pub(crate) fn load(db: &Connection) -> rusqlite::Result<Layout> {
    let mut query = db.prepare("SELECT key, value FROM layout")?;
    let held = query
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, f64>(1)?))
        })?
        .collect::<rusqlite::Result<HashMap<_, _>>>()?;
    let flag = |key: &str| held.get(key).map(|value| *value != 0.);
    let width = |key: &str| {
        held.get(key)
            .map(|value| *value as f32)
            .filter(|value| value.is_finite() && *value > 0.)
    };
    let [time, level, source, message] = COLUMNS.map(width);
    let hidden = HIDDEN.map(flag);
    let hidden_columns = hidden.iter().all(Option::is_some).then(|| {
        let [time, level, file, fields] = hidden.map(|on| on == Some(true));
        HiddenColumns {
            time,
            level,
            file,
            fields,
        }
    });
    Ok(Layout {
        dark: flag("dark"),
        utc: flag("utc"),
        side_open: flag("side.open"),
        timeline_open: flag("timeline.open"),
        side_width: width("side.width"),
        detail_width: width("detail.width"),
        columns: time
            .zip(level)
            .zip(source.zip(message))
            .map(|((time, level), (source, message))| [time, level, source, message]),
        hidden_columns,
    })
}

pub(crate) fn save(db: &mut Connection, layout: &Layout) -> rusqlite::Result<()> {
    let flag = |value: Option<bool>| value.map(|on| f64::from(u8::from(on)));
    let mut values = vec![
        ("dark", flag(layout.dark)),
        ("utc", flag(layout.utc)),
        ("side.open", flag(layout.side_open)),
        ("timeline.open", flag(layout.timeline_open)),
        ("side.width", layout.side_width.map(f64::from)),
        ("detail.width", layout.detail_width.map(f64::from)),
    ];
    if let Some(columns) = layout.columns {
        values.extend(
            COLUMNS
                .into_iter()
                .zip(columns.map(|width| Some(f64::from(width)))),
        );
    }
    if let Some(HiddenColumns {
        time,
        level,
        file,
        fields,
    }) = layout.hidden_columns
    {
        let hidden = [time, level, file, fields].map(|on| flag(Some(on)));
        values.extend(HIDDEN.into_iter().zip(hidden));
    }
    let change = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    change.execute("DELETE FROM layout", [])?;
    for (key, value) in values {
        if let Some(value) = value {
            change.execute("INSERT INTO layout VALUES (?1, ?2)", params![key, value])?;
        }
    }
    change.commit()
}
