//! Turns the input into the result, also while the other command is still running.
//!
//! A command that ends is read at once. For one that does not end, the rows are written each time
//! that it stops for a while. A few rows do not show well where the columns are, so new lines are
//! read again together with the first ones.

use std::mem;

use crate::headless::{read_headless, ENOUGH_ROWS};
use crate::input::Batch;
use crate::options::Options;
use crate::output::{Format, Writer};
use crate::pick::{pick, Picked, Uncompared};
use crate::table::{find_measure, read_tables, Row, Table, Tables};
use crate::text::{read_lines, remove_escapes};

/// Lines from the start, and from the start of the last section, that are read again with new ones.
const MAX_CONTEXT_LINES: usize = 1000;
/// More doubtful lines than this are counted, not listed.
const MAX_LISTED_LINES: usize = 5;

#[derive(Default)]
pub struct Shown {
    pub output: String,
    pub warnings: Vec<String>,
    /// Nothing else is going to be written.
    pub is_complete: bool,
}

pub struct Stream<'o> {
    options: &'o Options,
    wanted: Vec<&'o str>,
    context: Context,
    /// Lines that did not make the columns clear yet.
    waiting: String,
    /// `None` until something is written.
    writer: Option<Writer>,
    lines_read: usize,
    unread_lines: usize,
    warned_columns: Vec<String>,
    has_warned_of_change: bool,
    has_told_problem: bool,
}

impl<'o> Stream<'o> {
    pub fn new(options: &'o Options) -> Stream<'o> {
        Stream {
            options,
            wanted: wanted_names(options),
            context: Context::default(),
            waiting: String::new(),
            writer: None,
            lines_read: 0,
            unread_lines: 0,
            warned_columns: Vec::new(),
            has_warned_of_change: false,
            has_told_problem: false,
        }
    }

    /// Reads more lines, and gives what can be written.
    pub fn read(&mut self, batch: &Batch) -> Result<Shown, String> {
        self.waiting.push_str(&remove_escapes(&batch.text));
        let new_lines = mem::take(&mut self.waiting);
        let text = if self.context.is_empty() { new_lines } else { self.context.text() + &new_lines };
        let lines = read_lines(&text, find_measure(&text, &self.wanted));
        let tables = if self.options.headless { read_headless(&lines) } else { read_tables(&lines, &self.wanted) };
        let old_lines = self.context.len();

        let can_wait = self.writer.is_none() && !batch.is_last;
        if can_wait && !tables.are_clear() {
            self.waiting = text;
            return Ok(Shown::default());
        }
        let new_unread_lines = tables.unread_lines.iter().filter(|line| **line > old_lines).count();
        if self.options.list {
            self.unread_lines += new_unread_lines;
            return Ok(self.list(&tables, old_lines));
        }
        let picked = match pick(&tables.tables, self.options, old_lines) {
            Err(problem) if can_wait => {
                self.waiting = text;
                return Ok(self.tell_problem(&problem));
            }
            picked => picked?,
        };
        self.unread_lines += new_unread_lines;
        let mut warnings = self.warn_of_rows(&tables, &picked, old_lines);
        let mut output = self.write(&picked, old_lines)?;
        if batch.is_last {
            output.push_str(&self.writer.as_ref().map(Writer::finish).unwrap_or_default());
            warnings.extend(self.warn_of_unread_lines());
        } else {
            self.remember(&text, &picked, old_lines);
        }
        Ok(Shown { output, warnings, is_complete: batch.is_last })
    }

    /// What `--list` writes.
    fn list(&self, tables: &Tables, old_lines: usize) -> Shown {
        let output = tables.tables.iter().map(list_columns).collect();
        let doubtful = self.warn_of_lines(tables, old_lines);
        let warnings = doubtful.into_iter().chain(self.warn_of_unread_lines()).collect();
        Shown { output, warnings, is_complete: true }
    }

    fn warn_of_rows(&mut self, tables: &Tables, picked: &Picked, old_lines: usize) -> Vec<String> {
        let mut warnings = Vec::from_iter(self.warn_of_lines(tables, old_lines));
        warnings.extend(self.warn_of_columns(&picked.uncompared));
        warnings.extend(self.warn_of_change(picked, old_lines));
        if self.options.headless && !tables.are_clear() {
            warnings.push(format!("with fewer than {ENOUGH_ROWS} rows the columns can be wrong. See them with --list"));
        }
        warnings
    }

    fn write(&mut self, picked: &Picked, old_lines: usize) -> Result<String, String> {
        let options = self.options;
        let writer = self.writer.get_or_insert_with(|| {
            let with_header = options.header.unwrap_or(picked.names.len() > 1 && !options.headless);
            Writer::new(options.format, &picked.names, with_header)
        });
        if !writer.has_names(&picked.names) {
            let names = picked.names.join(", ");
            return Err(format!("the columns changed after line {}. Now they are: {names}", self.lines_read));
        }
        Ok(writer.write(picked.rows_after(old_lines)))
    }

    fn remember(&mut self, text: &str, picked: &Picked, old_lines: usize) {
        let mut rows = picked.rows_after(old_lines).iter().peekable();
        for (index, line) in text.lines().enumerate().skip(old_lines) {
            self.lines_read += 1;
            let row = rows.next_if(|row| row.line == index + 1);
            let written = row.map(|row| row.cells.iter().map(|cell| cell.to_string()).collect());
            self.context.add(ContextLine { number: self.lines_read, text: line.to_string(), written });
        }
    }

    /// Without this, `vmstat 1 | bycol nothing` would wait for ever.
    fn tell_problem(&mut self, problem: &str) -> Shown {
        let is_first = !mem::replace(&mut self.has_told_problem, true);
        let warnings = if is_first { vec![format!("waiting for more lines: {problem}")] } else { Vec::new() };
        Shown { warnings, ..Shown::default() }
    }

    fn warn_of_lines(&self, tables: &Tables, old_lines: usize) -> Option<String> {
        let doubtful = tables.tables.iter().flat_map(|table| &table.doubtful_lines);
        let mut lines: Vec<usize> = doubtful.copied().filter(|line| *line > old_lines).collect();
        lines.sort_unstable();
        let numbers: Vec<String> =
            lines.iter().take(MAX_LISTED_LINES).map(|line| (line - old_lines + self.lines_read).to_string()).collect();
        let more = match lines.len() - numbers.len() {
            0 => String::new(),
            count => format!(" and {count} more"),
        };
        let listed = numbers.join(", ");
        let warning = format!("check line {listed}{more} of the input: it does not line up with the header");
        (!lines.is_empty()).then_some(warning)
    }

    /// One warning for each column, also when the output does not end.
    fn warn_of_columns(&mut self, uncompared: &[Uncompared]) -> Vec<String> {
        let mut warnings = Vec::new();
        for column in uncompared.iter().filter(|column| column.count > 0) {
            if !self.warned_columns.contains(&column.name) {
                self.warned_columns.push(column.name.clone());
                warnings.push(column.to_string());
            }
        }
        warnings
    }

    /// New lines can show that the columns are not where the first ones said.
    fn warn_of_change(&mut self, picked: &Picked, old_lines: usize) -> Option<String> {
        let line = self.context.find_change(picked.rows_until(old_lines)).filter(|_| !self.has_warned_of_change)?;
        self.has_warned_of_change = true;
        Some(format!("line {line} is wrong: the columns were not clear when it was written"))
    }

    fn warn_of_unread_lines(&self) -> Option<String> {
        match self.unread_lines {
            0 => None,
            1 => Some("a line that is not a row of the table was not read".to_string()),
            count => Some(format!("{count} lines that are not rows of the table were not read")),
        }
    }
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
    let rows: Vec<Row> = (0..table.names.len())
        .map(|index| {
            let first_value = table.rows.iter().map(|row| row.cells[index]).find(|value| !value.is_empty());
            let cells = vec![numbers[index].as_str(), table.names[index].as_str(), first_value.unwrap_or_default()];
            Row { line: 0, cells }
        })
        .collect();
    Writer::new(Format::Aligned, &headings, true).write(&rows)
}

/// Lines that were already read, to read the new ones with them.
#[derive(Default)]
struct Context {
    first: Vec<ContextLine>,
    /// When there are enough first lines: the ones after the last blank line.
    section: Vec<ContextLine>,
    has_new_section: bool,
}

struct ContextLine {
    number: usize,
    text: String,
    /// The cells that were written, if it was a row that met the conditions.
    written: Option<Vec<String>>,
}

impl Context {
    fn lines(&self) -> impl Iterator<Item = &ContextLine> {
        self.first.iter().chain(&self.section)
    }

    fn len(&self) -> usize {
        self.first.len() + self.section.len()
    }

    fn is_empty(&self) -> bool {
        self.first.is_empty()
    }

    fn text(&self) -> String {
        self.lines().map(|line| line.text.clone() + "\n").collect()
    }

    fn add(&mut self, line: ContextLine) {
        if self.first.len() < MAX_CONTEXT_LINES {
            self.first.push(line);
            return;
        }
        if line.text.trim().is_empty() {
            self.section.clear();
            self.has_new_section = true;
        }
        if self.has_new_section && self.section.len() < MAX_CONTEXT_LINES {
            self.section.push(line);
        }
    }

    /// The number of the first line that is not read now as it was written.
    fn find_change(&self, rows_now: &[Row]) -> Option<usize> {
        let mut rows_now = rows_now.iter().peekable();
        for (index, line) in self.lines().enumerate() {
            let now = rows_now.next_if(|row| row.line == index + 1);
            let is_same = match (&line.written, now) {
                (Some(written), Some(row)) => written == &row.cells,
                (None, None) => true,
                _ => false,
            };
            if !is_same {
                return Some(line.number);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::options::{parse, Action};

    /// What is written, and the warnings, after each batch. The last one is the end of the input.
    fn read_batches(arguments: &[&str], batches: &[&str]) -> Vec<(String, Vec<String>)> {
        let Ok(Action::Read(options)) = parse(arguments.iter().map(|argument| argument.to_string())) else {
            panic!("wrong arguments");
        };
        let mut stream = Stream::new(&options);
        let mut results = Vec::new();
        for (index, text) in batches.iter().enumerate() {
            let batch = Batch { text: text.to_string(), is_last: index + 1 == batches.len() };
            let shown = stream.read(&batch).unwrap();
            results.push((shown.output, shown.warnings));
        }
        results
    }

    fn outputs(arguments: &[&str], batches: &[&str]) -> Vec<String> {
        read_batches(arguments, batches).into_iter().map(|(output, _)| output).collect()
    }

    const VMSTAT: &str = "\
procs -----------memory---------- ---swap-- -----io---- -system-- ------cpu-----
 r  b   swpd   free   buff  cache   si   so    bi    bo   in   cs us sy id wa st
 1  0  43560 2142916 312404 4626844   29   58   326   433 1246 2379 31  4 65  0  0
";

    #[test]
    fn rows_are_written_when_they_arrive() {
        let next = " 2  0  43560  142916 312404 4626844    0    0     0     0  246  379  1  4 95  0  0\n";
        assert_eq!(outputs(&["free", "us"], &[VMSTAT, next, ""]), ["free     us\n2142916  31\n", "142916   1\n", ""]);
    }

    #[test]
    fn json_is_complete_at_the_end() {
        let written = outputs(&["pid", "--json"], &["PID  TTY\n1    ?\n", "22   ?\n", ""]);
        assert_eq!(written, ["[\n  {\"PID\": \"1\"}", ",\n  {\"PID\": \"22\"}", "\n]\n"]);
    }

    #[test]
    fn nothing_is_written_before_the_columns_are_clear() {
        // One row with an empty cell does not tell if `LABEL UUID` is one name or two.
        let written = outputs(&["uuid", "size"], &["LABEL UUID   SIZE\n             8G\n", "root  ab-12  9G\n"]);
        assert_eq!(written, ["", "UUID   SIZE\n       8G\nab-12  9G\n"]);
    }

    #[test]
    fn a_row_that_was_written_wrongly_is_reported() {
        let first = "NAME   SIZE\nweb    1,024\n";
        let results = read_batches(&["name", "-w", "size>5"], &[first, "db     1,5\n", ""]);
        assert_eq!(results[0].0, "web\n");
        assert_eq!(results[1].1, ["line 2 is wrong: the columns were not clear when it was written"]);
    }

    #[test]
    fn a_new_header_with_other_widths_starts_a_table() {
        let first = "NAME      CPU %     PIDS\nweb       0.10%     3\n";
        let next =
            "NAME                CPU %     PIDS\nlong-name-of-a-job  12.50%    3\nweb                 0.10%     3\n";
        assert_eq!(
            outputs(&["name", "cpu"], &[first, next, ""])[1],
            "long-name-of-a-job  12.50%\nweb                 0.10%\n"
        );
    }

    #[test]
    fn a_missing_column_is_told_while_waiting() {
        let results = read_batches(&["nothing"], &["PID  TTY\n1    ?\n", "2    ?\n", "nothing\n1\n"]);
        assert_eq!(results[0].1, ["waiting for more lines: there is no column 'nothing'. The columns are: PID, TTY"]);
        assert!(results[1].1.is_empty());
        assert_eq!(results[2].0, "1\n");
    }

    #[test]
    fn line_numbers_and_columns_hold_after_many_lines() {
        let mut stream_lines = String::from("NAME   STATE   PORT\n");
        for number in 0..MAX_CONTEXT_LINES * 2 {
            stream_lines.push_str(&format!("job    up      {number}\n"));
        }
        let results = read_batches(&["port"], &[&stream_lines, "web    up      80\n", "2 of 14 services shown\n"]);
        assert_eq!(results[1], ("80\n".to_string(), Vec::new()));
        assert_eq!(results[2].1, ["check line 2003 of the input: it does not line up with the header"]);
    }
}
