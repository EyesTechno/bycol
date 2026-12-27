//! Reads one table, whose header is in the first line.

use crate::cells::{count_aligned_words, split_rows, Cells};
use crate::even::{has_aligning_spaces, is_collapsed, split_evenly};
use crate::header::has_rest_of_names;
use crate::layout::{find_layout, Column, Layout};
use crate::ruled::{find_underline, is_rule, split_bordered, split_tabbed, underlined_columns};
use crate::table::Table;
use crate::text::{Line, Word};

/// `systemctl` writes one of these before some units, out of the columns.
const UNIT_MARKS: [char; 4] = ['●', '○', '×', '↻'];

enum Header {
    OneLine,
    /// Some names go on in the second line.
    TwoLines,
    /// A line of dashes under the names marks the columns.
    Underlined {
        name_lines: usize,
        marks: Vec<Word>,
    },
}

/// What is under the header.
struct Body<'a, 'b> {
    rows: Vec<&'a Line<'b>>,
    /// The lines with more about the row before them.
    continuing: Vec<&'a Line<'b>>,
}

pub fn read_section<'a>(lines: &[&'a Line]) -> Table<'a> {
    if let Some(table) = read_separated(lines) {
        return table;
    }
    let header = Header::find(lines);
    let even_table = if header.is_underlined() { None } else { read_even(lines) };
    even_table.unwrap_or_else(|| read_aligned(lines, &header))
}

/// A table with borders or tabs between its cells.
fn read_separated<'a>(lines: &[&'a Line]) -> Option<Table<'a>> {
    let table = split_bordered(lines).or_else(|| split_tabbed(lines))?;
    Some(Table { continuing_lines: table.unread_lines, ..Table::new(table.names, table.rows, true) })
}

/// A table whose rows have as many words as the header.
fn read_even<'a>(lines: &[&'a Line]) -> Option<Table<'a>> {
    let table = split_evenly(lines)?;
    let doubtful_lines = if table.is_certain { Vec::new() } else { table.rows.iter().map(|row| row.line).collect() };
    Some(Table { doubtful_lines, ..Table::new(table.names, table.rows, true) })
}

/// A table with its values under the names.
fn read_aligned<'a>(lines: &[&'a Line], header: &Header) -> Table<'a> {
    let Body { rows, continuing } = find_body(lines, header.line_count());
    let Layout { columns, is_clear } = header.layout(lines, &rows);
    let aligned_words = count_aligned_words(&columns, &rows);
    let mut cells = split_rows(&columns, &rows);
    // Over dashes, names as long as their columns have one space between them also when nothing is lost.
    let is_aligned = header.is_underlined() && rows.iter().any(|row| has_aligning_spaces(row));
    if is_collapsed(lines) && !is_aligned {
        cells.doubtful_lines = line_numbers(&rows);
    }
    if columns[0].header.start > 0 {
        remove_unit_marks(&mut cells);
    }
    Table {
        names: columns.into_iter().map(|column| column.name).collect(),
        rows: cells.rows,
        doubtful_lines: cells.doubtful_lines,
        has_clear_columns: is_clear,
        continuing_lines: line_numbers(&continuing),
        aligned_words,
    }
}

fn find_body<'a, 'b>(lines: &[&'a Line<'b>], header_lines: usize) -> Body<'a, 'b> {
    let (header, rest) = lines.split_at(header_lines);
    // Some commands print the header again from time to time.
    let is_header = |line: &Line| header.iter().any(|top| top.text() == line.text());
    // `ss -i` writes the details of each socket under it.
    let is_continuing = |line: &&Line| line.starts_with_tab() && !header[0].has_tabs();
    let is_in_table = |line: &&Line| !is_header(line) && !is_rule(line);
    let (continuing, rows) = rest.iter().copied().filter(is_in_table).partition(is_continuing);
    Body { rows, continuing }
}

fn line_numbers(lines: &[&Line]) -> Vec<usize> {
    lines.iter().map(|line| line.number).collect()
}

fn remove_unit_marks(cells: &mut Cells) {
    for row in &mut cells.rows {
        row.cells[0] = remove_unit_mark(row.cells[0]);
    }
}

fn remove_unit_mark(value: &str) -> &str {
    let name = value.strip_prefix(UNIT_MARKS).and_then(|rest| rest.strip_prefix(' '));
    name.map_or(value, str::trim_start)
}

impl Header {
    fn find(lines: &[&Line]) -> Header {
        match find_underline(lines) {
            Some((name_lines, marks)) => Header::Underlined { name_lines, marks },
            None if has_rest_of_names(lines) => Header::TwoLines,
            None => Header::OneLine,
        }
    }

    fn is_underlined(&self) -> bool {
        matches!(self, Header::Underlined { .. })
    }

    fn line_count(&self) -> usize {
        match self {
            Header::OneLine => 1,
            Header::TwoLines => 2,
            Header::Underlined { name_lines, .. } => name_lines + 1,
        }
    }

    fn layout(&self, lines: &[&Line], rows: &[&Line]) -> Layout {
        match self {
            Header::OneLine => find_layout(lines[0], rows),
            Header::TwoLines => {
                let mut layout = find_layout(lines[0], rows);
                add_rest_of_names(&mut layout.columns, lines[1]);
                layout
            }
            Header::Underlined { name_lines, marks } => {
                Layout { columns: underlined_columns(&lines[..*name_lines], marks, rows), is_clear: true }
            }
        }
    }
}

fn add_rest_of_names(columns: &mut [Column], line: &Line) {
    for word in line.words() {
        if let Some(column) = columns.iter_mut().find(|column| column.header.start == word.start) {
            column.name = format!("{} {}", column.name, line.slice(word.start, word.end));
        }
    }
}
