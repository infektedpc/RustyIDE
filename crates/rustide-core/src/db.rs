//! DB manager core (backlog round 8): SQLite databases, browsed
//! and edited from inside the IDE — Gambas's DB manager, scoped
//! to the database a desktop app actually ships with.
//!
//! Backend: rusqlite with the bundled SQLite C library, so no
//! system `sqlite3` install is needed and values come back typed
//! (the CLI's text output would make a table grid fragile).
//! PostgreSQL/MySQL are not built; the types here (`Database`,
//! `TableInfo`, `DbValue`, `QueryOutcome`) are the seam a second
//! backend would sit behind, but nothing server-shaped is
//! half-built.
//!
//! Honesty rules, same as the rest of the IDE:
//! * opening a database does not modify it — no journal-mode
//!   changes, no schema touches; the only probe is a read of
//!   `sqlite_master` (which is also how a not-a-database file is
//!   refused with SQLite's own error). A file with no write
//!   permission bits is opened read-only and says so.
//! * grids are paged and say "showing X–Y of Z"; query results
//!   are capped and say so. Nothing is silently truncated.
//! * NULLs display as NULL, BLOBs as a size placeholder — raw
//!   bytes are never dumped into the UI, and BLOB cells are not
//!   editable (there is no honest text form for them here).
//! * writes are parameterised SQL, never string-interpolated
//!   values. Identifiers (table/column names) are quoted.
//! * one statement at a time in the query box: rusqlite refuses
//!   multiple statements, and that refusal is surfaced plainly
//!   instead of silently running only the first.
//! * a runaway query is interrupted by a progress-handler
//!   deadline instead of hanging the IDE.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rusqlite::types::{Value, ValueRef};
use rusqlite::{params_from_iter, Connection, ErrorCode, OpenFlags};

/// Rows per grid page. The grid always says which slice of the
/// table it is showing.
pub const PAGE_SIZE: usize = 50;
/// Cap on rows returned from the SQL query box.
pub const QUERY_ROW_CAP: usize = 500;
/// How long SQLite waits on a locked database before the error
/// is shown plainly (instead of hanging the UI).
const BUSY_TIMEOUT: Duration = Duration::from_millis(500);
/// Deadline for one query/grid read; the progress handler
/// interrupts SQLite past it.
const QUERY_DEADLINE: Duration = Duration::from_secs(5);

/// One cell value, typed the way SQLite stored it. BLOBs carry
/// only their size: the grid shows a placeholder, and a
/// size-only value can never be written back by accident.
#[derive(Debug, Clone, PartialEq)]
pub enum DbValue {
    Null,
    Integer(i64),
    Real(f64),
    Text(String),
    Blob(usize),
}

impl DbValue {
    /// What the grid shows. NULL is the word NULL (the UI
    /// colours it Pluto purple); a BLOB is a size placeholder.
    pub fn display(&self) -> String {
        match self {
            DbValue::Null => "NULL".to_string(),
            DbValue::Integer(i) => i.to_string(),
            DbValue::Real(r) => format!("{r}"),
            DbValue::Text(t) => t.clone(),
            DbValue::Blob(n) => format!("<blob {n} bytes>"),
        }
    }

    pub fn is_null(&self) -> bool {
        matches!(self, DbValue::Null)
    }

    /// The text form for the edit strip. `None` for BLOBs —
    /// they are not editable. NULL edits as empty text with the
    /// NULL toggle set (the UI tracks that separately).
    pub fn edit_text(&self) -> Option<String> {
        match self {
            DbValue::Null => Some(String::new()),
            DbValue::Integer(i) => Some(i.to_string()),
            DbValue::Real(r) => Some(format!("{r}")),
            DbValue::Text(t) => Some(t.clone()),
            DbValue::Blob(_) => None,
        }
    }

    fn from_ref(v: ValueRef<'_>) -> Self {
        match v {
            ValueRef::Null => DbValue::Null,
            ValueRef::Integer(i) => DbValue::Integer(i),
            ValueRef::Real(r) => DbValue::Real(r),
            ValueRef::Text(t) => DbValue::Text(String::from_utf8_lossy(t).into_owned()),
            ValueRef::Blob(b) => DbValue::Blob(b.len()),
        }
    }

    /// The bindable form, or `None` for a size-only BLOB.
    fn to_sql(&self) -> Option<Value> {
        match self {
            DbValue::Null => Some(Value::Null),
            DbValue::Integer(i) => Some(Value::Integer(*i)),
            DbValue::Real(r) => Some(Value::Real(*r)),
            DbValue::Text(t) => Some(Value::Text(t.clone())),
            DbValue::Blob(_) => None,
        }
    }
}

/// Column affinity, SQLite's rules, used to convert edit-strip
/// text back to a typed value. One deliberate deviation:
/// DATE/TIME columns edit as text (SQLite gives DATETIME
/// NUMERIC affinity, which would refuse "2026-12-12" as
/// not-a-number — the stored form is text in practice).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Affinity {
    Integer,
    Text,
    Blob,
    Real,
    Numeric,
}

pub fn affinity_of(decl_type: &str) -> Affinity {
    let t = decl_type.to_ascii_uppercase();
    if t.contains("INT") {
        Affinity::Integer
    } else if t.contains("CHAR")
        || t.contains("CLOB")
        || t.contains("TEXT")
        // Editing deviation (see above): dates edit as text.
        || t.contains("DATE")
        || t.contains("TIME")
    {
        Affinity::Text
    } else if t.contains("BLOB") || t.is_empty() {
        Affinity::Blob
    } else if t.contains("REAL") || t.contains("FLOA") || t.contains("DOUB") {
        Affinity::Real
    } else {
        Affinity::Numeric
    }
}

/// One column of a table/view/index, from `PRAGMA table_xinfo`
/// (xinfo, not info, so generated columns are seen and marked —
/// `SELECT *` includes them, and the grid must stay aligned).
#[derive(Debug, Clone, PartialEq)]
pub struct ColumnInfo {
    pub name: String,
    pub decl_type: String,
    pub not_null: bool,
    /// 0 = not in the primary key; otherwise the 1-based
    /// position within the key.
    pub pk_position: i64,
    pub default_value: Option<String>,
    /// Generated column (`GENERATED ALWAYS AS …`): shown in the
    /// grid, never written (SQLite refuses).
    pub generated: bool,
}

impl ColumnInfo {
    pub fn is_pk(&self) -> bool {
        self.pk_position > 0
    }

    pub fn affinity(&self) -> Affinity {
        affinity_of(&self.decl_type)
    }

    /// `name TYPE [PK] [NOT NULL] [GENERATED]` for the schema
    /// pane.
    pub fn describe(&self) -> String {
        let mut s = self.name.clone();
        if !self.decl_type.is_empty() {
            s.push(' ');
            s.push_str(&self.decl_type);
        }
        if self.is_pk() {
            s.push_str(" PK");
        }
        if self.not_null {
            s.push_str(" NOT NULL");
        }
        if self.generated {
            s.push_str(" GENERATED");
        }
        if let Some(d) = &self.default_value {
            s.push_str(&format!(" DEFAULT {d}"));
        }
        s
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectKind {
    Table,
    View,
    Index,
}

impl ObjectKind {
    pub fn label(&self) -> &'static str {
        match self {
            ObjectKind::Table => "table",
            ObjectKind::View => "view",
            ObjectKind::Index => "index",
        }
    }
}

/// One schema object: a table, view, or index, with its
/// columns. `row_count` is `None` for indexes and for objects
/// whose count query failed (a broken view) — shown as "?"
/// rather than invented.
#[derive(Debug, Clone, PartialEq)]
pub struct TableInfo {
    pub name: String,
    pub kind: ObjectKind,
    pub row_count: Option<i64>,
    pub columns: Vec<ColumnInfo>,
    /// The CREATE statement from `sqlite_master`, when present.
    pub sql: Option<String>,
    /// For indexes: the table they belong to.
    pub index_table: Option<String>,
}

impl TableInfo {
    /// Primary-key columns in key order.
    pub fn pk_columns(&self) -> Vec<&ColumnInfo> {
        let mut pk: Vec<&ColumnInfo> = self.columns.iter().filter(|c| c.is_pk()).collect();
        pk.sort_by_key(|c| c.pk_position);
        pk
    }
}

/// One page of a table/view grid.
#[derive(Debug, Clone, PartialEq)]
pub struct GridPage {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<DbValue>>,
    /// Rowid per row when the table has one (the edit/delete
    /// identity); `None` entries for views and WITHOUT ROWID
    /// tables, where the primary key is the identity instead.
    pub rowids: Vec<Option<i64>>,
    pub total: i64,
    pub offset: usize,
    /// Whether rows can be edited/deleted (false for views and
    /// for tables with neither rowid nor primary key).
    pub editable: bool,
    /// Plain explanation when not editable, or other honesty
    /// notes about the page.
    pub note: Option<String>,
}

impl GridPage {
    /// "showing 1–50 of 123 rows" — the anti-silent-truncation
    /// line.
    pub fn showing_line(&self) -> String {
        if self.total == 0 {
            return "0 rows".to_string();
        }
        let first = self.offset + 1;
        let last = self.offset + self.rows.len();
        format!("showing {first}–{last} of {} rows", self.total)
    }

    pub fn has_prev(&self) -> bool {
        self.offset > 0
    }

    pub fn has_next(&self) -> bool {
        (self.offset + self.rows.len()) < self.total as usize
    }
}

/// What one SQL-box statement did.
#[derive(Debug, Clone, PartialEq)]
pub enum QueryOutcome {
    Rows {
        columns: Vec<String>,
        rows: Vec<Vec<DbValue>>,
        /// True when more rows existed past [`QUERY_ROW_CAP`].
        capped: bool,
    },
    Changed {
        rows_affected: usize,
        last_insert_id: i64,
    },
}

impl QueryOutcome {
    pub fn summary(&self) -> String {
        match self {
            QueryOutcome::Rows { rows, capped, .. } => {
                if *capped {
                    format!(
                        "{} rows shown (capped at {QUERY_ROW_CAP} — add a LIMIT or WHERE to see the rest)",
                        rows.len()
                    )
                } else {
                    format!("{} rows", rows.len())
                }
            }
            QueryOutcome::Changed {
                rows_affected,
                last_insert_id,
            } => {
                if *rows_affected == 1 {
                    format!("1 row affected, last insert id {last_insert_id}")
                } else {
                    format!("{rows_affected} rows affected, last insert id {last_insert_id}")
                }
            }
        }
    }
}

/// Column types offered by the create-table form. A fixed list,
/// cycled by a button — free-typed types would be an injection
/// surface for no benefit; exotic types go through the SQL box.
pub const COLUMN_TYPES: &[&str] = &[
    "TEXT", "INTEGER", "REAL", "NUMERIC", "BLOB", "BOOLEAN", "DATE",
];

/// One column in the create-table form.
#[derive(Debug, Clone, PartialEq)]
pub struct NewColumn {
    pub name: String,
    pub decl_type: String,
    pub primary_key: bool,
    pub not_null: bool,
}

impl Default for NewColumn {
    fn default() -> Self {
        Self {
            name: String::new(),
            decl_type: "TEXT".to_string(),
            primary_key: false,
            not_null: false,
        }
    }
}

/// Quote an identifier for SQL: double quotes, embedded quotes
/// doubled. Table/column names are never interpolated raw.
pub fn quote_ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn quote_literal(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// Build the `CREATE TABLE` for the form, validating plainly:
/// a name, at least one named column, no duplicate column
/// names, types only from [`COLUMN_TYPES`]. A single INTEGER
/// primary key is inline (rowid alias, auto-assigns); multiple
/// PK columns become a table-level key.
pub fn create_table_sql(name: &str, columns: &[NewColumn]) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Give the table a name first.".to_string());
    }
    let named: Vec<&NewColumn> = columns
        .iter()
        .filter(|c| !c.name.trim().is_empty())
        .collect();
    if named.is_empty() {
        return Err("Add at least one named column.".to_string());
    }
    let mut seen: Vec<String> = Vec::new();
    for c in &named {
        let key = c.name.trim().to_ascii_lowercase();
        if seen.contains(&key) {
            return Err(format!("Duplicate column name: {}", c.name.trim()));
        }
        seen.push(key);
        if !COLUMN_TYPES.contains(&c.decl_type.as_str()) {
            return Err(format!(
                "Column {}: type {} is not one of {} — use the SQL box for exotic types.",
                c.name.trim(),
                c.decl_type,
                COLUMN_TYPES.join(", ")
            ));
        }
    }
    let pk: Vec<&&NewColumn> = named.iter().filter(|c| c.primary_key).collect();
    let single_int_pk = pk.len() == 1 && pk[0].decl_type == "INTEGER";
    let mut parts: Vec<String> = Vec::new();
    for c in &named {
        let mut part = format!("{} {}", quote_ident(c.name.trim()), c.decl_type);
        if single_int_pk && c.primary_key {
            part.push_str(" PRIMARY KEY");
        }
        if c.not_null && !(single_int_pk && c.primary_key) {
            part.push_str(" NOT NULL");
        }
        parts.push(part);
    }
    if pk.len() > 1 || (pk.len() == 1 && !single_int_pk) {
        let cols: Vec<String> = pk.iter().map(|c| quote_ident(c.name.trim())).collect();
        parts.push(format!("PRIMARY KEY ({})", cols.join(", ")));
    }
    Ok(format!(
        "CREATE TABLE {} ({})",
        quote_ident(name),
        parts.join(", ")
    ))
}

/// Convert edit-strip text to a typed value for `column`,
/// following its affinity loosely the way SQLite does — but a
/// value that cannot convert is refused plainly, never silently
/// stored as text in a numeric column or mangled. Empty text:
/// NULL for numeric affinities (so an empty INTEGER PRIMARY KEY
/// auto-assigns on insert), empty string for TEXT. The UI's
/// NULL toggle forces NULL regardless and never reaches here.
pub fn parse_cell_input(text: &str, column: &ColumnInfo) -> Result<DbValue, String> {
    let trimmed = text.trim();
    match column.affinity() {
        Affinity::Text => Ok(DbValue::Text(text.to_string())),
        Affinity::Blob => Err(format!(
            "Column {} is a BLOB — blob cells are shown as a size and are not editable here. Use the SQL box.",
            column.name
        )),
        Affinity::Integer => {
            if trimmed.is_empty() {
                return Ok(DbValue::Null);
            }
            if let Ok(i) = trimmed.parse::<i64>() {
                return Ok(DbValue::Integer(i));
            }
            // SQLite affinity would convert 3.0 to 3 losslessly.
            if let Ok(r) = trimmed.parse::<f64>() {
                if r.fract() == 0.0 && r >= i64::MIN as f64 && r <= i64::MAX as f64 {
                    return Ok(DbValue::Integer(r as i64));
                }
            }
            Err(format!(
                "Column {} is INTEGER — {trimmed:?} is not a whole number.",
                column.name
            ))
        }
        Affinity::Real => {
            if trimmed.is_empty() {
                return Ok(DbValue::Null);
            }
            trimmed
                .parse::<f64>()
                .map(DbValue::Real)
                .map_err(|_| format!("Column {} is REAL — {trimmed:?} is not a number.", column.name))
        }
        Affinity::Numeric => {
            if trimmed.is_empty() {
                return Ok(DbValue::Null);
            }
            match trimmed.to_ascii_lowercase().as_str() {
                "true" => return Ok(DbValue::Integer(1)),
                "false" => return Ok(DbValue::Integer(0)),
                _ => {}
            }
            if let Ok(i) = trimmed.parse::<i64>() {
                return Ok(DbValue::Integer(i));
            }
            trimmed.parse::<f64>().map(DbValue::Real).map_err(|_| {
                format!(
                    "Column {} is {} — {trimmed:?} is not a number.",
                    column.name,
                    if column.decl_type.is_empty() {
                        "NUMERIC"
                    } else {
                        &column.decl_type
                    }
                )
            })
        }
    }
}

/// Map a rusqlite error to a plain sentence, keeping SQLite's
/// own message. Locked / read-only / not-a-database get their
/// own wording because the UI shows these verbatim.
fn db_err(e: rusqlite::Error) -> String {
    match &e {
        rusqlite::Error::MultipleStatement => {
            "One statement at a time — split the script and run each statement separately."
                .to_string()
        }
        rusqlite::Error::SqliteFailure(ffi, msg) => {
            let detail = msg.clone().unwrap_or_else(|| e.to_string());
            match ffi.code {
                ErrorCode::NotADatabase => {
                    format!("That file is not a SQLite database (SQLite: {detail}).")
                }
                ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked => format!(
                    "The database is locked by another connection (SQLite: {detail}). \
                     Close the other program using it and try again."
                ),
                ErrorCode::ReadOnly => format!(
                    "The database is read-only (SQLite: {detail}). \
                     Check the file permissions."
                ),
                ErrorCode::OperationInterrupted => format!(
                    "Stopped after {}s — the query was taking too long. \
                     Add a LIMIT or WHERE and try again.",
                    QUERY_DEADLINE.as_secs()
                ),
                ErrorCode::CannotOpen => {
                    format!("SQLite could not open that file ({detail}).")
                }
                _ => format!("SQLite: {detail}"),
            }
        }
        _ => format!("SQLite: {e}"),
    }
}

/// An open SQLite database. One connection, owned by the app;
/// every operation is synchronous but bounded (paging, row
/// caps, busy timeout, query deadline) so the UI never hangs
/// on it for long.
pub struct Database {
    conn: Connection,
    path: PathBuf,
    read_only: bool,
    /// Per-operation deadline (tests shorten it).
    deadline: Duration,
}

impl Database {
    /// Open an existing database file. Refuses plainly when the
    /// file does not exist (Create is the other button), is a
    /// directory, or is not a SQLite database. A file with no
    /// write permission bits opens read-only (`read_only()`),
    /// so browsing works and writes refuse with SQLite's own
    /// read-only error instead of failing to open at all.
    /// Opening does not modify the file: no journal-mode
    /// change, no schema touch, only a read probe.
    pub fn open_existing(path: &Path) -> Result<Self, String> {
        if !path.exists() {
            return Err(format!(
                "{} does not exist — use Create for a new database.",
                path.display()
            ));
        }
        if path.is_dir() {
            return Err(format!(
                "{} is a folder, not a database file.",
                path.display()
            ));
        }
        let read_only = file_is_read_only(path);
        let flags = if read_only {
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_FULL_MUTEX
        } else {
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_FULL_MUTEX
        };
        let conn = Connection::open_with_flags(path, flags).map_err(db_err)?;
        let mut db = Self {
            conn,
            path: path.to_path_buf(),
            read_only,
            deadline: QUERY_DEADLINE,
        };
        db.finish_open()?;
        Ok(db)
    }

    /// Create a new database file. Refuses to create over a
    /// non-empty existing file (Open is the other button); an
    /// existing empty file is adopted, as SQLite itself does.
    /// Writes the header immediately (`PRAGMA user_version = 0`,
    /// a no-op value) so "created" means a real file on disk,
    /// not a 0-byte promise.
    pub fn create_new(path: &Path) -> Result<Self, String> {
        if let Ok(meta) = std::fs::metadata(path) {
            if meta.is_dir() {
                return Err(format!(
                    "{} is a folder, not a database file.",
                    path.display()
                ));
            }
            if meta.len() > 0 {
                return Err(format!(
                    "{} already exists — Open it instead of creating over it.",
                    path.display()
                ));
            }
        }
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() && !parent.is_dir() {
                return Err(format!(
                    "Folder {} does not exist — create it first or pick another path.",
                    parent.display()
                ));
            }
        }
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_CREATE
                | OpenFlags::SQLITE_OPEN_FULL_MUTEX,
        )
        .map_err(db_err)?;
        let mut db = Self {
            conn,
            path: path.to_path_buf(),
            read_only: false,
            deadline: QUERY_DEADLINE,
        };
        db.finish_open()?;
        db.conn
            .execute_batch("PRAGMA user_version = 0;")
            .map_err(db_err)?;
        Ok(db)
    }

    fn finish_open(&mut self) -> Result<(), String> {
        self.conn.busy_timeout(BUSY_TIMEOUT).map_err(db_err)?;
        // Read probe: touches the header, so a not-a-database
        // file fails here with SQLite's own error instead of on
        // first use. Reads only — opening never modifies.
        let _: i64 = self
            .conn
            .query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get(0))
            .map_err(db_err)?;
        Ok(())
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn read_only(&self) -> bool {
        self.read_only
    }

    /// Run `f` under the query deadline: the progress handler
    /// interrupts SQLite once it passes.
    fn with_deadline<T>(
        &mut self,
        f: impl FnOnce(&mut Connection) -> Result<T, String>,
    ) -> Result<T, String> {
        let deadline = Instant::now() + self.deadline;
        let _ = self
            .conn
            .progress_handler(1000, Some(move || Instant::now() >= deadline));
        let out = f(&mut self.conn);
        let _ = self.conn.progress_handler(1000, None::<fn() -> bool>);
        out
    }

    /// Every table, view, and index (SQLite-internal objects
    /// like `sqlite_sequence` hidden), with columns and row
    /// counts. Tables first, then views, then indexes, each
    /// alphabetical.
    pub fn schema(&mut self) -> Result<Vec<TableInfo>, String> {
        self.with_deadline(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT type, name, tbl_name, sql FROM sqlite_master \
                     WHERE name NOT LIKE 'sqlite\\_%' ESCAPE '\\' \
                     ORDER BY CASE type WHEN 'table' THEN 0 WHEN 'view' THEN 1 ELSE 2 END, name",
                )
                .map_err(db_err)?;
            let objects: Vec<(String, String, String, Option<String>)> = stmt
                .query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, Option<String>>(3)?,
                    ))
                })
                .map_err(db_err)?
                .collect::<Result<_, _>>()
                .map_err(db_err)?;
            drop(stmt);
            let mut out = Vec::new();
            for (ty, name, tbl_name, sql) in objects {
                let kind = match ty.as_str() {
                    "table" => ObjectKind::Table,
                    "view" => ObjectKind::View,
                    "index" => ObjectKind::Index,
                    _ => continue, // triggers: not listed this round
                };
                let columns = if kind == ObjectKind::Index {
                    index_columns(conn, &name)?
                } else {
                    table_columns(conn, &name)?
                };
                let row_count = if kind == ObjectKind::Index {
                    None
                } else {
                    conn.query_row(
                        &format!("SELECT count(*) FROM {}", quote_ident(&name)),
                        [],
                        |r| r.get::<_, i64>(0),
                    )
                    .ok()
                };
                out.push(TableInfo {
                    name,
                    kind,
                    row_count,
                    columns,
                    sql,
                    index_table: if kind == ObjectKind::Index {
                        Some(tbl_name)
                    } else {
                        None
                    },
                });
            }
            Ok(out)
        })
    }

    /// One page of a table/view, ordered by rowid when the
    /// table has one (stable paging). `offset` is clamped to
    /// the last page so deleting the final row of a page does
    /// not strand the grid past the end.
    pub fn table_page(&mut self, table: &TableInfo, offset: usize) -> Result<GridPage, String> {
        if table.kind == ObjectKind::Index {
            return Err(format!(
                "{} is an index — it has no rows of its own; open its table {}.",
                table.name,
                table.index_table.as_deref().unwrap_or("?")
            ));
        }
        let total = self.with_deadline(|conn| {
            conn.query_row(
                &format!("SELECT count(*) FROM {}", quote_ident(&table.name)),
                [],
                |r| r.get::<_, i64>(0),
            )
            .map_err(db_err)
        })?;
        let offset = clamp_offset(offset, total);
        let has_rowid = table.kind == ObjectKind::Table && self.has_rowid(&table.name);
        let editable =
            table.kind == ObjectKind::Table && (has_rowid || !table.pk_columns().is_empty());
        let note = if table.kind == ObjectKind::View {
            Some("Views are read-only here — edit the underlying table.".to_string())
        } else if !editable {
            Some(
                "Read-only: this table has no rowid and no primary key, \
                 so rows have no safe identity to edit by. Use the SQL box."
                    .to_string(),
            )
        } else {
            None
        };
        let col_list: Vec<String> = table.columns.iter().map(|c| quote_ident(&c.name)).collect();
        let select = if has_rowid {
            format!(
                "SELECT _rowid_, {} FROM {} ORDER BY _rowid_ LIMIT ?1 OFFSET ?2",
                col_list.join(", "),
                quote_ident(&table.name)
            )
        } else {
            format!(
                "SELECT {} FROM {} LIMIT ?1 OFFSET ?2",
                col_list.join(", "),
                quote_ident(&table.name)
            )
        };
        let (rows, rowids) = self.with_deadline(|conn| {
            let mut stmt = conn.prepare(&select).map_err(db_err)?;
            let mut q = stmt
                .query(rusqlite::params![PAGE_SIZE as i64, offset as i64])
                .map_err(db_err)?;
            let mut rows = Vec::new();
            let mut rowids = Vec::new();
            while let Some(row) = q.next().map_err(db_err)? {
                let first = if has_rowid {
                    rowids.push(row.get::<_, Option<i64>>(0).map_err(db_err)?);
                    1
                } else {
                    rowids.push(None);
                    0
                };
                let mut cells = Vec::new();
                for i in 0..table.columns.len() {
                    let v = row.get_ref(first + i).map_err(db_err)?;
                    cells.push(DbValue::from_ref(v));
                }
                rows.push(cells);
            }
            Ok((rows, rowids))
        })?;
        Ok(GridPage {
            columns: table.columns.iter().map(|c| c.name.clone()).collect(),
            rows,
            rowids,
            total,
            offset,
            editable,
            note,
        })
    }

    fn has_rowid(&mut self, table: &str) -> bool {
        self.conn
            .prepare(&format!(
                "SELECT _rowid_ FROM {} LIMIT 0",
                quote_ident(table)
            ))
            .is_ok()
    }

    /// WHERE clause + binds identifying one row: by rowid when
    /// present, else by primary-key values from the original
    /// row (`IS ?` so NULL keys — possible in SQLite — still
    /// match). Refuses when there is no safe identity.
    fn row_identity(
        table: &TableInfo,
        rowid: Option<i64>,
        original: &[DbValue],
    ) -> Result<(String, Vec<Value>), String> {
        if let Some(id) = rowid {
            return Ok(("_rowid_ = ?".to_string(), vec![Value::Integer(id)]));
        }
        let pk = table.pk_columns();
        if pk.is_empty() {
            return Err(format!(
                "Table {} has no rowid and no primary key — rows cannot be edited safely here. Use the SQL box.",
                table.name
            ));
        }
        let mut clauses = Vec::new();
        let mut binds = Vec::new();
        for col in pk {
            let idx = table
                .columns
                .iter()
                .position(|c| c.name == col.name)
                .ok_or_else(|| format!("Column {} vanished from {}.", col.name, table.name))?;
            let value = original.get(idx).ok_or_else(|| {
                "The row changed shape since it was read — refresh and try again.".to_string()
            })?;
            let bind = value.to_sql().ok_or_else(|| {
                format!(
                    "Primary key column {} holds a BLOB — cannot identify the row safely here. Use the SQL box.",
                    col.name
                )
            })?;
            clauses.push(format!("{} IS ?", quote_ident(&col.name)));
            binds.push(bind);
        }
        Ok((clauses.join(" AND "), binds))
    }

    /// Update one row. `values` are (column, new value) pairs
    /// for the writable columns; generated columns are refused.
    /// Returns rows affected (the UI warns when it is not 1).
    pub fn update_row(
        &mut self,
        table: &TableInfo,
        rowid: Option<i64>,
        original: &[DbValue],
        values: &[(String, DbValue)],
    ) -> Result<usize, String> {
        if table.kind != ObjectKind::Table {
            return Err(format!(
                "{} is a {} — read-only here.",
                table.name,
                table.kind.label()
            ));
        }
        let writable = writable_values(table, values)?;
        if writable.is_empty() {
            return Err("Nothing to update — every column is generated or a BLOB.".to_string());
        }
        let (where_sql, mut binds) = Self::row_identity(table, rowid, original)?;
        let sets: Vec<String> = writable
            .iter()
            .map(|(name, _)| format!("{} = ?", quote_ident(name)))
            .collect();
        let mut all_binds: Vec<Value> = Vec::new();
        for (_, v) in &writable {
            all_binds.push(v.to_sql().expect("writable values bind"));
        }
        all_binds.append(&mut binds);
        let sql = format!(
            "UPDATE {} SET {} WHERE {}",
            quote_ident(&table.name),
            sets.join(", "),
            where_sql
        );
        self.with_deadline(|conn| {
            conn.execute(&sql, params_from_iter(all_binds.iter()))
                .map_err(db_err)
        })
    }

    /// Insert one row from (column, value) pairs. Returns the
    /// new rowid (0 for WITHOUT ROWID tables).
    pub fn insert_row(
        &mut self,
        table: &TableInfo,
        values: &[(String, DbValue)],
    ) -> Result<i64, String> {
        if table.kind != ObjectKind::Table {
            return Err(format!(
                "{} is a {} — read-only here.",
                table.name,
                table.kind.label()
            ));
        }
        let writable = writable_values(table, values)?;
        let sql = if writable.is_empty() {
            format!("INSERT INTO {} DEFAULT VALUES", quote_ident(&table.name))
        } else {
            let cols: Vec<String> = writable.iter().map(|(n, _)| quote_ident(n)).collect();
            let marks: Vec<&str> = writable.iter().map(|_| "?").collect();
            format!(
                "INSERT INTO {} ({}) VALUES ({})",
                quote_ident(&table.name),
                cols.join(", "),
                marks.join(", ")
            )
        };
        let binds: Vec<Value> = writable
            .iter()
            .map(|(_, v)| v.to_sql().expect("writable values bind"))
            .collect();
        self.with_deadline(|conn| {
            conn.execute(&sql, params_from_iter(binds.iter()))
                .map_err(db_err)?;
            Ok(conn.last_insert_rowid())
        })
    }

    /// Delete one row by identity. Returns rows affected.
    pub fn delete_row(
        &mut self,
        table: &TableInfo,
        rowid: Option<i64>,
        original: &[DbValue],
    ) -> Result<usize, String> {
        if table.kind != ObjectKind::Table {
            return Err(format!(
                "{} is a {} — read-only here.",
                table.name,
                table.kind.label()
            ));
        }
        let (where_sql, binds) = Self::row_identity(table, rowid, original)?;
        let sql = format!(
            "DELETE FROM {} WHERE {}",
            quote_ident(&table.name),
            where_sql
        );
        self.with_deadline(|conn| {
            conn.execute(&sql, params_from_iter(binds.iter()))
                .map_err(db_err)
        })
    }

    /// Run one statement from the SQL box. SELECT-like
    /// statements (anything with result columns, including
    /// `INSERT … RETURNING` and PRAGMA) return capped rows;
    /// writes return rows-affected + last insert id. Multiple
    /// statements are refused plainly. Errors are SQLite's own
    /// message.
    pub fn run_query(&mut self, sql: &str) -> Result<QueryOutcome, String> {
        let sql = sql.trim();
        if sql.is_empty() {
            return Err("Type a SQL statement first.".to_string());
        }
        let sql = sql.to_string();
        self.with_deadline(|conn| {
            let mut stmt = conn.prepare(&sql).map_err(db_err)?;
            let col_count = stmt.column_count();
            if col_count > 0 {
                let columns: Vec<String> = (0..col_count)
                    .map(|i| {
                        stmt.column_name(i)
                            .map(|s| s.to_string())
                            .unwrap_or_else(|_| format!("col{}", i + 1))
                    })
                    .collect();
                let mut q = stmt.query([]).map_err(db_err)?;
                let mut rows = Vec::new();
                let mut capped = false;
                while let Some(row) = q.next().map_err(db_err)? {
                    if rows.len() >= QUERY_ROW_CAP {
                        capped = true;
                        break;
                    }
                    let mut cells = Vec::new();
                    for i in 0..col_count {
                        cells.push(DbValue::from_ref(row.get_ref(i).map_err(db_err)?));
                    }
                    rows.push(cells);
                }
                Ok(QueryOutcome::Rows {
                    columns,
                    rows,
                    capped,
                })
            } else {
                let affected = stmt.execute([]).map_err(db_err)?;
                Ok(QueryOutcome::Changed {
                    rows_affected: affected,
                    last_insert_id: conn.last_insert_rowid(),
                })
            }
        })
    }

    /// Create a table from the form (see [`create_table_sql`]
    /// for validation).
    pub fn create_table(&mut self, name: &str, columns: &[NewColumn]) -> Result<(), String> {
        let sql = create_table_sql(name, columns)?;
        self.with_deadline(|conn| {
            conn.execute_batch(&sql).map_err(db_err)?;
            Ok(())
        })
    }

    /// Drop a table, view, or index. The UI confirms first,
    /// naming the object and its row count.
    pub fn drop_object(&mut self, name: &str, kind: ObjectKind) -> Result<(), String> {
        let sql = format!(
            "DROP {} {}",
            match kind {
                ObjectKind::Table => "TABLE",
                ObjectKind::View => "VIEW",
                ObjectKind::Index => "INDEX",
            },
            quote_ident(name)
        );
        self.with_deadline(|conn| {
            conn.execute_batch(&sql).map_err(db_err)?;
            Ok(())
        })
    }
}

/// Filter (column, value) pairs to the writable ones: known,
/// non-generated columns with bindable values. Unknown or
/// generated columns are refused plainly rather than dropped
/// silently; size-only BLOBs are skipped by the caller having
/// already excluded them — if one slips through it is refused.
fn writable_values(
    table: &TableInfo,
    values: &[(String, DbValue)],
) -> Result<Vec<(String, DbValue)>, String> {
    let mut out = Vec::new();
    for (name, value) in values {
        let col = table
            .columns
            .iter()
            .find(|c| &c.name == name)
            .ok_or_else(|| format!("Table {} has no column {name}.", table.name))?;
        if col.generated {
            return Err(format!(
                "Column {name} is generated — SQLite computes it; it cannot be written."
            ));
        }
        if value.to_sql().is_none() {
            return Err(format!(
                "Column {name} holds a BLOB — blob cells are not editable here. Use the SQL box."
            ));
        }
        out.push((name.clone(), value.clone()));
    }
    Ok(out)
}

fn clamp_offset(offset: usize, total: i64) -> usize {
    if total <= 0 {
        return 0;
    }
    let total = total as usize;
    if offset >= total {
        ((total - 1) / PAGE_SIZE) * PAGE_SIZE
    } else {
        offset
    }
}

fn file_is_read_only(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = std::fs::metadata(path) {
            return meta.permissions().mode() & 0o222 == 0;
        }
        false
    }
    #[cfg(not(unix))]
    {
        std::fs::metadata(path)
            .map(|m| m.permissions().readonly())
            .unwrap_or(false)
    }
}

fn table_columns(conn: &Connection, name: &str) -> Result<Vec<ColumnInfo>, String> {
    let mut stmt = conn
        .prepare(&format!("PRAGMA table_xinfo({})", quote_literal(name)))
        .map_err(db_err)?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, Option<DbValueRaw>>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
            ))
        })
        .map_err(db_err)?;
    let mut out = Vec::new();
    for row in rows {
        let (name, decl, not_null, default, pk, hidden) = row.map_err(db_err)?;
        out.push(ColumnInfo {
            name,
            decl_type: decl.unwrap_or_default(),
            not_null: not_null != 0,
            pk_position: pk,
            default_value: default.map(|d| d.0),
            generated: hidden >= 2,
        });
    }
    Ok(out)
}

fn index_columns(conn: &Connection, name: &str) -> Result<Vec<ColumnInfo>, String> {
    let mut stmt = conn
        .prepare(&format!("PRAGMA index_xinfo({})", quote_literal(name)))
        .map_err(db_err)?;
    let rows = stmt
        .query_map([], |r| {
            Ok((r.get::<_, i64>(1)?, r.get::<_, Option<String>>(2)?))
        })
        .map_err(db_err)?;
    let mut out = Vec::new();
    for row in rows {
        let (cid, col_name) = row.map_err(db_err)?;
        if cid == -1 {
            continue; // the rowid pseudo-column
        }
        out.push(ColumnInfo {
            name: col_name.unwrap_or_else(|| "(expression)".to_string()),
            decl_type: String::new(),
            not_null: false,
            pk_position: 0,
            default_value: None,
            generated: false,
        });
    }
    Ok(out)
}

/// Wrapper so a PRAGMA default value of any storage class
/// reads as its display text.
struct DbValueRaw(String);

impl rusqlite::types::FromSql for DbValueRaw {
    fn column_result(value: ValueRef<'_>) -> rusqlite::types::FromSqlResult<Self> {
        Ok(DbValueRaw(DbValue::from_ref(value).display()))
    }
}

/// Database files found directly in a project folder (and one
/// level of subfolders like `data/`), for the "in this project"
/// list. Extensions `.db`, `.sqlite`, `.sqlite3`. Sorted,
/// capped — a project is not a database archive.
pub fn find_project_databases(project: &Path) -> Vec<PathBuf> {
    const CAP: usize = 50;
    let mut out: Vec<PathBuf> = Vec::new();
    let mut scan = |dir: &Path| {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file() && is_database_path(&path) {
                    out.push(path);
                }
            }
        }
    };
    scan(project);
    if let Ok(entries) = std::fs::read_dir(project) {
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if path.is_dir() && name != "target" && !name.starts_with('.') {
                scan(&path);
            }
        }
    }
    out.sort();
    out.dedup();
    out.truncate(CAP);
    out
}

pub fn is_database_path(path: &Path) -> bool {
    path.extension()
        .map(|e| {
            let e = e.to_string_lossy().to_ascii_lowercase();
            e == "db" || e == "sqlite" || e == "sqlite3"
        })
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rustide-db-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    fn col(name: &str, decl_type: &str) -> ColumnInfo {
        ColumnInfo {
            name: name.to_string(),
            decl_type: decl_type.to_string(),
            not_null: false,
            pk_position: 0,
            default_value: None,
            generated: false,
        }
    }

    fn new_col(name: &str, decl_type: &str, pk: bool, nn: bool) -> NewColumn {
        NewColumn {
            name: name.to_string(),
            decl_type: decl_type.to_string(),
            primary_key: pk,
            not_null: nn,
        }
    }

    /// A database with a `people` table: id/name/age/score/photo
    /// plus a generated column, three rows (one NULL age, one
    /// BLOB photo).
    fn people_db(tag: &str) -> (PathBuf, Database) {
        let dir = temp_dir(tag);
        let path = dir.join("app.db");
        let mut db = Database::create_new(&path).expect("create");
        db.run_query(
            "CREATE TABLE people (\
                id INTEGER PRIMARY KEY, \
                name TEXT NOT NULL, \
                age INTEGER, \
                score REAL, \
                photo BLOB, \
                shout TEXT GENERATED ALWAYS AS (upper(name)) STORED)",
        )
        .expect("create people");
        db.run_query("INSERT INTO people (name, age, score) VALUES ('Alex', 40, 9.5)")
            .expect("insert 1");
        db.run_query(
            "INSERT INTO people (name, age, score, photo) VALUES ('Blair', NULL, 10.0, x'01020304')",
        )
        .expect("insert 2");
        db.run_query("INSERT INTO people (name, age) VALUES ('Sam', 7)")
            .expect("insert 3");
        (dir, db)
    }

    fn people_table(db: &mut Database) -> TableInfo {
        db.schema()
            .expect("schema")
            .into_iter()
            .find(|t| t.name == "people")
            .expect("people table")
    }

    #[test]
    fn affinity_follows_sqlite_rules() {
        assert_eq!(affinity_of("INTEGER"), Affinity::Integer);
        assert_eq!(affinity_of("BIGINT"), Affinity::Integer);
        assert_eq!(affinity_of("VARCHAR(10)"), Affinity::Text);
        assert_eq!(affinity_of("TEXT"), Affinity::Text);
        assert_eq!(affinity_of("BLOB"), Affinity::Blob);
        assert_eq!(affinity_of(""), Affinity::Blob);
        assert_eq!(affinity_of("DOUBLE PRECISION"), Affinity::Real);
        assert_eq!(affinity_of("NUMERIC(10,2)"), Affinity::Numeric);
        assert_eq!(affinity_of("BOOLEAN"), Affinity::Numeric);
        // Editing deviation: dates edit as text.
        assert_eq!(affinity_of("DATETIME"), Affinity::Text);
        assert_eq!(affinity_of("DATE"), Affinity::Text);
    }

    #[test]
    fn parse_cell_input_converts_or_refuses_plainly() {
        let int = col("age", "INTEGER");
        assert_eq!(parse_cell_input("42", &int).unwrap(), DbValue::Integer(42));
        assert_eq!(
            parse_cell_input(" 3.0 ", &int).unwrap(),
            DbValue::Integer(3)
        );
        assert_eq!(parse_cell_input("", &int).unwrap(), DbValue::Null);
        let err = parse_cell_input("abc", &int).unwrap_err();
        assert!(err.contains("not a whole number"), "{err}");
        assert!(parse_cell_input("3.5", &int).is_err());

        let real = col("score", "REAL");
        assert_eq!(parse_cell_input("2", &real).unwrap(), DbValue::Real(2.0));
        assert!(parse_cell_input("x", &real).is_err());

        let text = col("name", "TEXT");
        assert_eq!(
            parse_cell_input("  spaced  ", &text).unwrap(),
            DbValue::Text("  spaced  ".to_string())
        );
        assert_eq!(
            parse_cell_input("", &text).unwrap(),
            DbValue::Text(String::new())
        );

        let boolean = col("active", "BOOLEAN");
        assert_eq!(
            parse_cell_input("true", &boolean).unwrap(),
            DbValue::Integer(1)
        );
        assert_eq!(
            parse_cell_input("0", &boolean).unwrap(),
            DbValue::Integer(0)
        );
        assert!(parse_cell_input("maybe", &boolean).is_err());

        let blob = col("photo", "BLOB");
        assert!(parse_cell_input("anything", &blob).is_err());
    }

    #[test]
    fn create_table_sql_validates_and_shapes() {
        let sql = create_table_sql(
            "people",
            &[
                new_col("id", "INTEGER", true, false),
                new_col("name", "TEXT", false, true),
            ],
        )
        .unwrap();
        assert_eq!(
            sql,
            "CREATE TABLE \"people\" (\"id\" INTEGER PRIMARY KEY, \"name\" TEXT NOT NULL)"
        );
        let composite = create_table_sql(
            "pair",
            &[
                new_col("a", "TEXT", true, false),
                new_col("b", "TEXT", true, false),
            ],
        )
        .unwrap();
        assert!(
            composite.contains("PRIMARY KEY (\"a\", \"b\")"),
            "{composite}"
        );
        assert!(create_table_sql("", &[new_col("a", "TEXT", false, false)]).is_err());
        assert!(create_table_sql("t", &[]).is_err());
        assert!(create_table_sql(
            "t",
            &[
                new_col("a", "TEXT", false, false),
                new_col("A", "TEXT", false, false)
            ]
        )
        .is_err());
        assert!(create_table_sql(
            "t",
            &[new_col("a", "TEXT); DROP TABLE x; --", false, false)]
        )
        .is_err());
        // Quoting: a name with a quote in it stays one identifier.
        let quoted = create_table_sql("we\"ird", &[new_col("a", "TEXT", false, false)]).unwrap();
        assert!(quoted.contains("\"we\"\"ird\""), "{quoted}");
    }

    #[test]
    fn schema_and_grid_round_trip() {
        let (dir, mut db) = people_db("schema");
        let schema = db.schema().unwrap();
        assert_eq!(schema.len(), 1);
        let table = &schema[0];
        assert_eq!(table.kind, ObjectKind::Table);
        assert_eq!(table.row_count, Some(3));
        let names: Vec<&str> = table.columns.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["id", "name", "age", "score", "photo", "shout"]);
        assert!(table.columns[0].is_pk());
        assert!(table.columns[1].not_null);
        assert!(table.columns[5].generated);
        assert!(table.columns[1].describe().contains("NOT NULL"));

        let page = db.table_page(table, 0).unwrap();
        assert!(page.editable);
        assert_eq!(page.total, 3);
        assert_eq!(page.showing_line(), "showing 1–3 of 3 rows");
        assert_eq!(page.rows[0][1], DbValue::Text("Alex".to_string()));
        assert_eq!(page.rows[1][2], DbValue::Null);
        assert_eq!(page.rows[1][2].display(), "NULL");
        assert_eq!(page.rows[1][4], DbValue::Blob(4));
        assert_eq!(page.rows[1][4].display(), "<blob 4 bytes>");
        assert_eq!(page.rows[1][4].edit_text(), None);
        assert_eq!(page.rows[0][5], DbValue::Text("ALEX".to_string()));
        assert!(page.rowids.iter().all(|r| r.is_some()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn paging_is_honest_and_clamped() {
        let dir = temp_dir("paging");
        let mut db = Database::create_new(&dir.join("big.db")).unwrap();
        db.create_table("n", &[new_col("id", "INTEGER", true, false)])
            .unwrap();
        db.run_query(
            "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c WHERE x < 120) \
             INSERT INTO n (id) SELECT x FROM c",
        )
        .unwrap();
        let table = db.schema().unwrap().remove(0);
        let p1 = db.table_page(&table, 0).unwrap();
        assert_eq!(p1.rows.len(), PAGE_SIZE);
        assert_eq!(p1.showing_line(), "showing 1–50 of 120 rows");
        assert!(!p1.has_prev() && p1.has_next());
        let p3 = db.table_page(&table, 100).unwrap();
        assert_eq!(p3.rows.len(), 20);
        assert_eq!(p3.showing_line(), "showing 101–120 of 120 rows");
        assert!(p3.has_prev() && !p3.has_next());
        // Past the end clamps to the last page, never an empty lie.
        let clamped = db.table_page(&table, 10_000).unwrap();
        assert_eq!(clamped.offset, 100);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn edit_insert_delete_round_trip() {
        let (dir, mut db) = people_db("edit");
        let table = people_table(&mut db);
        let page = db.table_page(&table, 0).unwrap();
        // Update Alex's age by rowid.
        let affected = db
            .update_row(
                &table,
                page.rowids[0],
                &page.rows[0],
                &[
                    ("name".to_string(), DbValue::Text("Alex".to_string())),
                    ("age".to_string(), DbValue::Integer(41)),
                ],
            )
            .unwrap();
        assert_eq!(affected, 1);
        // Insert a new row; empty INTEGER PK auto-assigns.
        let id = db
            .insert_row(
                &table,
                &[
                    ("id".to_string(), DbValue::Null),
                    ("name".to_string(), DbValue::Text("Ada".to_string())),
                    ("age".to_string(), DbValue::Null),
                ],
            )
            .unwrap();
        assert_eq!(id, 4);
        // Delete Sam.
        let page = db.table_page(&table, 0).unwrap();
        assert_eq!(page.total, 4);
        assert_eq!(page.rows[0][2], DbValue::Integer(41));
        let sam = page
            .rows
            .iter()
            .position(|r| r[1] == DbValue::Text("Sam".to_string()))
            .unwrap();
        let affected = db
            .delete_row(&table, page.rowids[sam], &page.rows[sam])
            .unwrap();
        assert_eq!(affected, 1);
        assert_eq!(db.table_page(&table, 0).unwrap().total, 3);
        // Generated and unknown columns refuse plainly.
        assert!(db
            .update_row(
                &table,
                page.rowids[0],
                &page.rows[0],
                &[("shout".to_string(), DbValue::Text("X".to_string()))],
            )
            .is_err());
        assert!(db
            .insert_row(&table, &[("nope".to_string(), DbValue::Integer(1))])
            .is_err());
        // NOT NULL violation surfaces SQLite's own message.
        let err = db
            .insert_row(&table, &[("name".to_string(), DbValue::Null)])
            .unwrap_err();
        assert!(err.contains("NOT NULL"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn without_rowid_table_edits_by_primary_key() {
        let dir = temp_dir("worowid");
        let mut db = Database::create_new(&dir.join("kv.db")).unwrap();
        db.run_query("CREATE TABLE kv (k TEXT PRIMARY KEY, v INTEGER) WITHOUT ROWID")
            .unwrap();
        db.run_query("INSERT INTO kv VALUES ('a', 1), ('b', 2)")
            .unwrap();
        let table = db.schema().unwrap().remove(0);
        let page = db.table_page(&table, 0).unwrap();
        assert!(page.editable);
        assert!(page.rowids.iter().all(|r| r.is_none()));
        let affected = db
            .update_row(
                &table,
                None,
                &page.rows[0],
                &[("v".to_string(), DbValue::Integer(99))],
            )
            .unwrap();
        assert_eq!(affected, 1);
        let page = db.table_page(&table, 0).unwrap();
        assert_eq!(page.rows[0][1], DbValue::Integer(99));
        assert_eq!(db.delete_row(&table, None, &page.rows[1]).unwrap(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn views_and_indexes_are_listed_read_only() {
        let (dir, mut db) = people_db("views");
        db.run_query("CREATE VIEW adults AS SELECT name, age FROM people WHERE age >= 18")
            .unwrap();
        db.run_query("CREATE INDEX idx_people_name ON people (name)")
            .unwrap();
        let schema = db.schema().unwrap();
        let kinds: Vec<(&str, ObjectKind)> =
            schema.iter().map(|t| (t.name.as_str(), t.kind)).collect();
        assert_eq!(
            kinds,
            [
                ("people", ObjectKind::Table),
                ("adults", ObjectKind::View),
                ("idx_people_name", ObjectKind::Index),
            ]
        );
        let view = schema.iter().find(|t| t.name == "adults").unwrap();
        assert_eq!(view.row_count, Some(1));
        let page = db.table_page(view, 0).unwrap();
        assert!(!page.editable);
        assert!(page.note.as_deref().unwrap_or("").contains("read-only"));
        assert!(db
            .update_row(
                view,
                None,
                &page.rows[0],
                &[("age".into(), DbValue::Integer(1))]
            )
            .is_err());
        let index = schema.iter().find(|t| t.kind == ObjectKind::Index).unwrap();
        assert_eq!(index.index_table.as_deref(), Some("people"));
        assert_eq!(index.columns[0].name, "name");
        assert!(db.table_page(index, 0).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn query_outcomes_select_write_error_cap() {
        let (dir, mut db) = people_db("query");
        match db.run_query("SELECT name FROM people ORDER BY id").unwrap() {
            QueryOutcome::Rows {
                columns,
                rows,
                capped,
            } => {
                assert_eq!(columns, ["name"]);
                assert_eq!(rows.len(), 3);
                assert!(!capped);
            }
            other => panic!("expected rows, got {other:?}"),
        }
        match db
            .run_query("INSERT INTO people (name) VALUES ('Grace')")
            .unwrap()
        {
            QueryOutcome::Changed {
                rows_affected,
                last_insert_id,
            } => {
                assert_eq!(rows_affected, 1);
                assert_eq!(last_insert_id, 4);
            }
            other => panic!("expected changed, got {other:?}"),
        }
        // RETURNING has result columns: rows, not a change count.
        match db
            .run_query("UPDATE people SET age = 8 WHERE name = 'Sam' RETURNING id, age")
            .unwrap()
        {
            QueryOutcome::Rows { rows, .. } => assert_eq!(rows[0][1], DbValue::Integer(8)),
            other => panic!("expected rows, got {other:?}"),
        }
        // Cap: 600 generated rows, 500 shown, capped flagged.
        match db
            .run_query(
                "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c WHERE x < 600) \
                 SELECT x FROM c",
            )
            .unwrap()
        {
            QueryOutcome::Rows { rows, capped, .. } => {
                assert_eq!(rows.len(), QUERY_ROW_CAP);
                assert!(capped);
            }
            other => panic!("expected rows, got {other:?}"),
        }
        // Errors carry SQLite's own message.
        let err = db.run_query("SELECT nope FROM people").unwrap_err();
        assert!(err.contains("nope"), "{err}");
        // Multiple statements refuse plainly, run neither.
        let err = db
            .run_query("DELETE FROM people; DELETE FROM people")
            .unwrap_err();
        assert!(err.contains("One statement at a time"), "{err}");
        assert_eq!(people_table(&mut db).row_count, Some(4));
        assert!(db.run_query("   ").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn open_refusals_are_plain() {
        let dir = temp_dir("refuse");
        let missing = dir.join("nope.db");
        let err = Database::open_existing(&missing)
            .err()
            .expect("missing refuses");
        assert!(err.contains("does not exist"), "{err}");
        let text = dir.join("notes.db");
        std::fs::write(&text, b"this is not a database, just text\n").unwrap();
        let err = Database::open_existing(&text)
            .err()
            .expect("not a db refuses");
        assert!(err.contains("not a SQLite database"), "{err}");
        // Create refuses over a non-empty file and into a missing folder.
        assert!(Database::create_new(&text).is_err());
        assert!(Database::create_new(&dir.join("no/such/app.db")).is_err());
        // An empty file opens as an empty database (SQLite's rule).
        let empty = dir.join("empty.db");
        std::fs::write(&empty, b"").unwrap();
        let mut db = Database::open_existing(&empty).unwrap();
        assert!(db.schema().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn opening_does_not_modify_the_file() {
        let (dir, db) = people_db("nomodify");
        let path = db.path().to_path_buf();
        drop(db);
        let before = std::fs::read(&path).unwrap();
        let mut db = Database::open_existing(&path).unwrap();
        let schema = db.schema().unwrap();
        let _ = db.table_page(&schema[0], 0).unwrap();
        let _ = db.run_query("SELECT count(*) FROM people").unwrap();
        drop(db);
        let after = std::fs::read(&path).unwrap();
        assert_eq!(before, after, "open + read must not modify the file");
        for suffix in ["-journal", "-wal", "-shm"] {
            assert!(
                !PathBuf::from(format!("{}{suffix}", path.display())).exists(),
                "no {suffix} sidecar after a read-only session"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_only_file_opens_read_only() {
        let (dir, db) = people_db("readonly");
        let path = db.path().to_path_buf();
        drop(db);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o444)).unwrap();
        }
        let mut db = Database::open_existing(&path).unwrap();
        assert!(db.read_only());
        assert_eq!(db.schema().unwrap()[0].row_count, Some(3));
        let err = db
            .run_query("INSERT INTO people (name) VALUES ('Nope')")
            .unwrap_err();
        assert!(
            err.to_lowercase().contains("read-only") || err.contains("readonly"),
            "{err}"
        );
        drop(db);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn locked_database_refuses_plainly() {
        let (dir, mut db) = people_db("locked");
        let path = db.path().to_path_buf();
        let other = Connection::open(&path).unwrap();
        other
            .execute_batch("BEGIN EXCLUSIVE; UPDATE people SET age = age;")
            .unwrap();
        let err = db
            .run_query("INSERT INTO people (name) VALUES ('Blocked')")
            .unwrap_err();
        assert!(err.contains("locked"), "{err}");
        other.execute_batch("ROLLBACK;").unwrap();
        drop(other);
        // Unlocked again: the same insert works.
        assert!(db
            .run_query("INSERT INTO people (name) VALUES ('Free')")
            .is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn runaway_query_is_interrupted_by_deadline() {
        let (dir, mut db) = people_db("runaway");
        db.deadline = Duration::from_millis(200);
        let started = Instant::now();
        let err = db
            .run_query(
                "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c) \
                 SELECT count(*) FROM c",
            )
            .unwrap_err();
        assert!(err.contains("Stopped"), "{err}");
        assert!(started.elapsed() < Duration::from_secs(3), "deadline held");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn create_and_drop_table_and_view() {
        let dir = temp_dir("drop");
        let mut db = Database::create_new(&dir.join("app.sqlite")).unwrap();
        db.create_table(
            "notes",
            &[
                new_col("id", "INTEGER", true, false),
                new_col("body", "TEXT", false, true),
            ],
        )
        .unwrap();
        db.run_query("CREATE VIEW note_bodies AS SELECT body FROM notes")
            .unwrap();
        assert_eq!(db.schema().unwrap().len(), 2);
        db.drop_object("note_bodies", ObjectKind::View).unwrap();
        db.drop_object("notes", ObjectKind::Table).unwrap();
        assert!(db.schema().unwrap().is_empty());
        assert!(db.drop_object("notes", ObjectKind::Table).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn find_project_databases_scans_one_level() {
        let dir = temp_dir("find");
        std::fs::write(dir.join("app.db"), b"").unwrap();
        std::fs::write(dir.join("notes.txt"), b"").unwrap();
        std::fs::create_dir_all(dir.join("data")).unwrap();
        std::fs::write(dir.join("data").join("cache.sqlite3"), b"").unwrap();
        std::fs::create_dir_all(dir.join("target")).unwrap();
        std::fs::write(dir.join("target").join("junk.db"), b"").unwrap();
        let found = find_project_databases(&dir);
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(found.iter().all(|p| is_database_path(p)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Live end-to-end under the workspace `target/` (/tmp is a
    /// 512 MB tmpfs): create, build a schema, edit through the
    /// manager's core operations, close, reopen, and verify the
    /// data persisted.
    #[test]
    #[ignore]
    fn live_db_manager_round_trip() {
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target");
        let dir = base.join(format!("live-db-probe-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("probe.db");
        {
            let mut db = Database::create_new(&path).unwrap();
            db.create_table(
                "items",
                &[
                    new_col("id", "INTEGER", true, false),
                    new_col("label", "TEXT", false, true),
                    new_col("qty", "INTEGER", false, false),
                ],
            )
            .unwrap();
            let table = db.schema().unwrap().remove(0);
            let id = db
                .insert_row(
                    &table,
                    &[
                        ("id".into(), DbValue::Null),
                        ("label".into(), DbValue::Text("widget".into())),
                        ("qty".into(), DbValue::Integer(3)),
                    ],
                )
                .unwrap();
            assert_eq!(id, 1);
            let page = db.table_page(&table, 0).unwrap();
            db.update_row(
                &table,
                page.rowids[0],
                &page.rows[0],
                &[("qty".into(), DbValue::Integer(4))],
            )
            .unwrap();
            match db.run_query("SELECT label, qty FROM items").unwrap() {
                QueryOutcome::Rows { rows, .. } => {
                    assert_eq!(rows[0][0], DbValue::Text("widget".into()));
                    assert_eq!(rows[0][1], DbValue::Integer(4));
                }
                other => panic!("expected rows, got {other:?}"),
            }
        }
        // Reopen: the edit persisted.
        let mut db = Database::open_existing(&path).unwrap();
        let table = db.schema().unwrap().remove(0);
        assert_eq!(table.row_count, Some(1));
        let page = db.table_page(&table, 0).unwrap();
        assert_eq!(page.rows[0][2], DbValue::Integer(4));
        db.delete_row(&table, page.rowids[0], &page.rows[0])
            .unwrap();
        assert_eq!(db.table_page(&table, 0).unwrap().total, 0);
        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
