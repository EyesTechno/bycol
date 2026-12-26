use std::io::{self, IsTerminal, Read, Write};
use std::process::ExitCode;

mod cells;
mod filter;
mod layout;
mod names;
mod number;
mod options;
mod output;
mod pick;
mod ruled;
mod table;
mod text;

use options::{Action, Options, HELP};
use output::Format;
use table::{Table, Tables};

const FAILURE: u8 = 2;
/// More doubtful lines than this are counted, not listed.
const MAX_LISTED_LINES: usize = 5;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("bycol: {message}");
            ExitCode::from(FAILURE)
        }
    }
}

fn run() -> Result<(), String> {
    let options = match options::parse(std::env::args().skip(1))? {
        Action::Help => return print(HELP),
        Action::Version => return print(concat!("bycol ", env!("CARGO_PKG_VERSION"), "\n")),
        Action::Read(options) => options,
    };
    if io::stdin().is_terminal() {
        return Err("it reads the output of another command: docker ps | bycol names status".to_string());
    }
    let mut input = Vec::new();
    io::stdin().read_to_end(&mut input).map_err(|error| error.to_string())?;
    let input = String::from_utf8_lossy(&input);

    let input = text::remove_escapes(&input);
    let wanted = wanted_names(&options);
    let lines = text::read_lines(&input, table::find_measure(&input, &wanted));
    let tables = table::read_tables(&lines, &wanted);
    warn(&tables);
    if options.list {
        return tables.tables.iter().try_for_each(|table| print(&list_columns(table)));
    }
    let picked = pick::pick(&tables.tables, &options)?;
    for column in &picked.uncompared {
        eprintln!("bycol: {column}");
    }
    let with_header = options.header.unwrap_or(picked.names.len() > 1);
    print(&output::write(options.format, &picked.names, &picked.rows, with_header))
}

/// The names that the header must have. Numbers do not help to find it.
fn wanted_names(options: &Options) -> Vec<&str> {
    let in_conditions = options.conditions.iter().map(|condition| &condition.column);
    let names = options.columns.iter().chain(in_conditions);
    names.map(String::as_str).filter(|name| name.parse::<usize>().is_err()).collect()
}

fn list_columns(table: &Table) -> String {
    let headings = ["#", "COLUMN", "FIRST VALUE"].map(String::from);
    let numbers: Vec<String> = (1..=table.names.len()).map(|number| number.to_string()).collect();
    let rows: Vec<Vec<&str>> = (0..table.names.len())
        .map(|index| {
            let first_value = table.rows.iter().map(|row| row[index]).find(|value| !value.is_empty());
            vec![numbers[index].as_str(), table.names[index].as_str(), first_value.unwrap_or_default()]
        })
        .collect();
    output::write(Format::Aligned, &headings, &rows, true)
}

/// The result goes to the standard output, and what may be wrong with it to the standard error.
fn warn(tables: &Tables) {
    let lines: Vec<String> =
        tables.tables.iter().flat_map(|table| &table.doubtful_lines).map(|number| number.to_string()).collect();
    if !lines.is_empty() {
        let listed = lines[..lines.len().min(MAX_LISTED_LINES)].join(", ");
        let more = if lines.len() > MAX_LISTED_LINES {
            format!(" and {} more", lines.len() - MAX_LISTED_LINES)
        } else {
            String::new()
        };
        eprintln!("bycol: check line {listed}{more} of the input: it does not line up with the header");
    }
    if tables.unread_lines > 0 {
        eprintln!("bycol: {} lines after the table were not read", tables.unread_lines);
    }
}

/// Writes the result. `bycol ... | head -1` closes the pipe early, and that is not a failure.
fn print(text: &str) -> Result<(), String> {
    match io::stdout().write_all(text.as_bytes()) {
        Err(error) if error.kind() != io::ErrorKind::BrokenPipe => Err(error.to_string()),
        _ => Ok(()),
    }
}
