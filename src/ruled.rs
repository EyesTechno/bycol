//! Tables that say where their columns are: with borders, as psql, MySQL and Markdown, with tabs,
//! with only numbers, or with dashes under the header.

use crate::layout::{Align, Column};
use crate::number::is_in_number;
use crate::table::Row;
use crate::text::Line;

/// A line this short, such as `--`, can be a value.
const MIN_RULE_LENGTH: usize = 10;
const VERTICAL_BORDERS: [char; 3] = ['|', '│', '┃'];

type NamesAndRows<'a> = (Vec<String>, Vec<Row<'a>>);

/// A table with one tab between columns. Tabs used to align the columns leave empty names, and
/// those tables are read by position.
pub fn split_tabbed<'a>(lines: &[&'a Line]) -> Option<NamesAndRows<'a>> {
    let names = lines[0].tabbed_cells()?;
    let to_row = |line: &&'a Line| Some(Row { line: line.number, cells: line.tabbed_cells()? });
    let rows: Vec<Row> = lines[1..].iter().map(to_row).collect::<Option<_>>()?;
    let is_regular = names.iter().all(|name| !name.is_empty()) && rows.iter().all(|row| row.cells.len() == names.len());
    is_regular.then(|| (to_strings(&names), rows))
}

/// A table of numbers with as many in each row as words in the header, as in `vmstat`. A number has
/// no spaces, so there is one column for each word, also where they do not line up.
pub fn split_numbers<'a>(lines: &[&'a Line]) -> Option<NamesAndRows<'a>> {
    let names = split_words(lines[0]);
    let is_row = |line: &&&Line| line.text() != lines[0].text();
    let to_row = |line: &&'a Line| Row { line: line.number, cells: split_words(line) };
    let rows: Vec<Row> = lines[1..].iter().filter(is_row).map(to_row).collect();
    let is_number = |word: &&str| word.starts_with(|c: char| c.is_ascii_digit()) && word.chars().all(is_in_number);
    let has_all_numbers = |row: &Row| row.cells.len() == names.len() && row.cells.iter().all(is_number);
    let is_regular = !rows.is_empty() && rows.iter().all(has_all_numbers);
    is_regular.then(|| (to_strings(&names), rows))
}

fn split_words<'a>(line: &'a Line) -> Vec<&'a str> {
    line.words().iter().map(|word| line.slice(word.start, word.end)).collect()
}

/// A table with vertical borders.
pub fn split_bordered<'a>(lines: &[&'a Line]) -> Option<NamesAndRows<'a>> {
    let has_rule = lines.iter().take(3).any(|line| is_border_rule(line));
    if !has_rule {
        return None;
    }
    let to_row = |line: &&'a Line| Some(Row { line: line.number, cells: split_at_borders(line)? });
    let mut rows = lines.iter().filter(|line| !is_border_rule(line)).filter_map(to_row);
    let names = rows.next()?.cells;
    // A line with other borders is a note under the table, such as `(3 rows)`.
    let rows = rows.filter(|row| row.cells.len() == names.len() && row.cells != names).collect();
    Some((to_strings(&names), rows))
}

fn to_strings(cells: &[&str]) -> Vec<String> {
    cells.iter().map(|cell| cell.to_string()).collect()
}

/// `+----+------+`, `|----|:----:|` or `────┼─────`: only lines, with at least one crossing.
fn is_border_rule(line: &Line) -> bool {
    let is_line = |c: char| matches!(c, '-' | '=' | ':' | ' ' | '+' | '|') || is_box_drawing(c);
    let is_crossing = |c: char| matches!(c, '+' | '|') || (is_box_drawing(c) && !matches!(c, '─' | '━' | '═'));
    let has_dash = line.text().contains(['-', '=', '─', '━', '═']);
    has_dash && line.text().chars().all(is_line) && line.text().contains(is_crossing)
}

fn is_box_drawing(c: char) -> bool {
    ('\u{2500}'..='\u{257f}').contains(&c)
}

fn split_at_borders<'a>(line: &'a Line) -> Option<Vec<&'a str>> {
    let text = line.text().trim();
    if !text.contains(VERTICAL_BORDERS) {
        return None;
    }
    // psql has no borders at the sides, so a border at the end is there because of an empty cell.
    let inside = match text.strip_prefix(VERTICAL_BORDERS) {
        Some(rest) => rest.strip_suffix(VERTICAL_BORDERS).unwrap_or(rest),
        None => text,
    };
    Some(inside.split(VERTICAL_BORDERS).map(str::trim).collect())
}

/// A line of dashes from side to side, as in `ntpq -p`.
pub fn is_rule(line: &Line) -> bool {
    line.len() >= MIN_RULE_LENGTH && line.text().chars().all(|c| matches!(c, '-' | '=' | '─'))
}

/// The columns of a header with a line of dashes under each name, as in `pip list`.
pub fn underlined_columns(header: &Line, underline: &Line) -> Option<Vec<Column>> {
    let marks = underline.words();
    let is_underline = underline.text().chars().all(|c| matches!(c, '-' | '=' | ' '));
    if !is_underline || marks.len() < 2 {
        return None;
    }
    let columns = marks
        .iter()
        .enumerate()
        .map(|(index, mark)| {
            let start = if index == 0 { 0 } else { mark.start };
            let end = marks.get(index + 1).map_or(usize::MAX, |next| next.start);
            Column { name: header.slice(start, end).to_string(), header: *mark, align: Align::Left, start, end }
        })
        .collect();
    Some(columns)
}
