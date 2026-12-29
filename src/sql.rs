//! Runs SQL in a database that lives only in memory, so that the model reports what a query
//! returns instead of guessing it.

use std::time::Duration;

use rusqlite::fallible_iterator::FallibleIterator;
use rusqlite::limits::Limit;
use rusqlite::types::ValueRef;
use rusqlite::{Batch, Connection, InterruptHandle, Rows, Statement};
use tokio::task::{JoinError, JoinHandle};

use crate::markdown::{self, Segment};

/// Longest time a script may run.
const TIME_LIMIT: Duration = Duration::from_secs(5);

/// Most rows of a result that are returned.
const MAX_ROWS: usize = 100;

/// Lines shown on each side of the one where a statement fails.
const CONTEXT_LINES: usize = 2;

/// Stops whatever the database is running once dropped, also when the reply is stopped.
struct InterruptGuard(InterruptHandle);

impl Drop for InterruptGuard {
    /// Interrupts the running statement, which does nothing if all have finished.
    fn drop(&mut self) {
        self.0.interrupt();
    }
}

/// Runs the statements of `script` in an empty database and returns a Markdown table for
/// each one that yields columns.
pub async fn run(script: &str) -> Result<String, String> {
    let connection: Connection = isolated_database()?;
    let _guard: InterruptGuard = InterruptGuard(connection.get_interrupt_handle());
    let script: String = script.to_string();
    let task: JoinHandle<Result<String, rusqlite::Error>> =
        tokio::task::spawn_blocking(move || report(&connection, &script));
    tokio::time::timeout(TIME_LIMIT, task)
        .await
        .map_err(|_: tokio::time::error::Elapsed| "the script ran for too long".to_string())?
        .map_err(|error: JoinError| error.to_string())?
        .map_err(describe)
}

/// What the SQL written in a reply really returns. A script that fails is only reported
/// when it creates its own tables, as otherwise the reply never meant it to run alone.
pub async fn real_result(reply: &str) -> Option<String> {
    let script: String = written_script(reply)?;
    match run(&script).await {
        Ok(tables) => tables.starts_with('|').then_some(tables),
        Err(error) => script
            .to_ascii_lowercase()
            .contains("create table")
            .then(|| format!("SQLite could not run it: {error}")),
    }
}

/// The SQL blocks of a reply, joined into one script.
fn written_script(reply: &str) -> Option<String> {
    let blocks: Vec<String> = markdown::split(reply)
        .into_iter()
        .filter_map(|segment: Segment| match segment {
            Segment::Code { language, code, .. }
                if language.eq_ignore_ascii_case("sql")
                    || language.eq_ignore_ascii_case("sqlite") =>
            {
                Some(code)
            }
            _ => None,
        })
        .collect();
    (!blocks.is_empty()).then(|| blocks.join("\n;\n"))
}

/// What went wrong and where, without repeating the whole script.
fn describe(error: rusqlite::Error) -> String {
    match error {
        rusqlite::Error::SqlInputError {
            msg, sql, offset, ..
        } => match excerpt(&sql, offset) {
            Some(lines) => format!("{msg}, at the line marked with >\n\n```sql\n{lines}\n```"),
            None => msg,
        },
        other => other.to_string(),
    }
}

/// The lines around the byte `offset` of the statement, marking the one that holds it. There
/// are none when SQLite does not know where the statement fails, which it reports as -1.
fn excerpt(statement: &str, offset: i32) -> Option<String> {
    let offset: usize = usize::try_from(offset).ok()?;
    let failing: usize = statement.get(..offset)?.matches('\n').count();
    let first: usize = failing.saturating_sub(CONTEXT_LINES);
    let lines: Vec<String> = statement
        .lines()
        .enumerate()
        .skip(first)
        .take(failing - first + CONTEXT_LINES + 1)
        .map(|(number, line): (usize, &str)| {
            let mark: char = if number == failing { '>' } else { ' ' };
            format!("{mark} {line}")
        })
        .collect();
    Some(lines.join("\n"))
}

/// An empty database in memory that cannot open or create any file.
fn isolated_database() -> Result<Connection, String> {
    let database = |error: rusqlite::Error| -> String { error.to_string() };
    let connection: Connection = Connection::open_in_memory().map_err(database)?;
    connection
        .set_limit(Limit::SQLITE_LIMIT_ATTACHED, 0)
        .map_err(database)?;
    Ok(connection)
}

/// Runs each statement in turn, stopping at the first that fails.
fn report(connection: &Connection, script: &str) -> Result<String, rusqlite::Error> {
    let mut statements: Batch<'_, '_> = Batch::new(connection, script);
    let mut tables: Vec<String> = Vec::new();
    while let Some(mut statement) = statements.next()? {
        if statement.column_count() == 0 {
            statement.raw_execute()?;
        } else {
            tables.push(table(&mut statement)?);
        }
    }
    if tables.is_empty() {
        return Ok("done, no statement returned rows".to_string());
    }
    Ok(tables.join("\n\n"))
}

/// The result of a query as a Markdown table.
fn table(statement: &mut Statement<'_>) -> Result<String, rusqlite::Error> {
    let names: Vec<String> = statement.column_names().map(cell).collect();
    let columns: usize = names.len();
    let mut lines: Vec<String> = vec![line(&names), line(&vec!["---".to_string(); columns])];
    let mut rows: Rows<'_> = statement.raw_query();
    let mut count: usize = 0;
    while let Some(row) = rows.next()? {
        if count == MAX_ROWS {
            lines.push(format!("\nOnly the first {MAX_ROWS} rows are shown."));
            break;
        }
        let mut cells: Vec<String> = Vec::with_capacity(columns);
        for column in 0..columns {
            cells.push(value(row.get_ref(column)?));
        }
        lines.push(line(&cells));
        count += 1;
    }
    Ok(lines.join("\n"))
}

/// A row of a Markdown table.
fn line(cells: &[String]) -> String {
    format!("| {} |", cells.join(" | "))
}

/// The value as text for a cell.
fn value(value: ValueRef<'_>) -> String {
    match value {
        ValueRef::Null => "NULL".to_string(),
        ValueRef::Integer(number) => number.to_string(),
        ValueRef::Real(number) => format!("{number:?}"),
        ValueRef::Text(text) => cell(&String::from_utf8_lossy(text)),
        ValueRef::Blob(bytes) => format!("{} bytes", bytes.len()),
    }
}

/// The text so that it stays inside its cell.
fn cell(text: &str) -> String {
    text.replace('|', "\\|").replace(['\r', '\n'], " ")
}
