//! Tables that say where their columns are: with borders, as psql, MySQL and Markdown, with tabs,
//! or with dashes under the header.

use std::mem;

use crate::layout::{Align, Column};
use crate::table::Row;
use crate::text::{Line, Word};

/// A line this short, such as `--`, can be a value.
const MIN_RULE_LENGTH: usize = 10;
/// `aws` writes a line, a title and another line before the header.
const MAX_LINES_BEFORE_HEADER: usize = 4;
/// The lines that the names can take over their dashes.
const MAX_HEADER_LINES: usize = 3;
/// The first rows are enough to find the columns of a long table.
const SAMPLE_ROWS: usize = 5000;
const VERTICAL_BORDERS: [char; 6] = ['|', '│', '┃', '║', '┆', '┊'];
/// `psql` writes one of these next to the border when the value goes on in the next line.
const CONTINUING_MARKS: [char; 2] = ['+', '↵'];
/// The line under the header of `dpkg -l`: `+++-======-=======-=====`.
const DPKG_UNDERLINE: &str = "+++-=";

pub struct RuledTable<'a> {
    pub names: Vec<String>,
    pub rows: Vec<Row<'a>>,
    /// Lines with borders in other places.
    pub unread_lines: Vec<usize>,
}

/// A table with one tab between columns. Tabs used to align the columns leave empty names, and
/// those tables are read by position.
pub fn split_tabbed<'a>(lines: &[&'a Line]) -> Option<RuledTable<'a>> {
    let names = lines[0].tabbed_cells()?;
    let to_row = |line: &&'a Line| Some(Row { line: line.number, cells: line.tabbed_cells()? });
    let rows: Vec<Row> = lines[1..].iter().map(to_row).collect::<Option<_>>()?;
    let is_regular = names.iter().all(|name| !name.is_empty()) && rows.iter().all(|row| row.cells.len() == names.len());
    is_regular.then(|| RuledTable { names: to_strings(&names), rows, unread_lines: Vec::new() })
}

/// The header of a table with borders, or of `dpkg -l`: the first line with a rule under it that has the same columns.
pub fn find_ruled_header(lines: &[Line]) -> Option<usize> {
    let has_rule_below = |index: &usize| {
        let rule = &lines[index + 1];
        let next_lines: Vec<&Line> = lines[*index..].iter().take(MAX_HEADER_LINES + 1).collect();
        let has_long_header = find_underline(&next_lines).is_some_and(|(header_lines, _)| header_lines > 1);
        if is_dpkg_underline(rule) || has_long_header {
            return true;
        }
        let columns = split_at_borders(&lines[*index]).map_or(1, |cells| cells.len());
        !is_border_rule(&lines[*index]) && is_border_rule(rule) && columns == count_rule_columns(rule)
    };
    (0..lines.len().saturating_sub(1).min(MAX_LINES_BEFORE_HEADER)).find(has_rule_below)
}

/// A table with vertical borders.
pub fn split_bordered<'a>(lines: &[&'a Line]) -> Option<RuledTable<'a>> {
    let rule = lines.iter().take(3).find(|line| is_border_rule(line))?;
    // A line without borders is a note under the table, such as `(3 rows)`.
    let mut lines = lines.iter().filter(|line| !is_border_rule(line) && line.text().contains(VERTICAL_BORDERS));
    let names = split_at_borders(lines.next()?)?;
    let mut table = RuledTable { names: to_strings(&names), rows: Vec::new(), unread_lines: Vec::new() };
    let mut is_continuing = false;
    for line in lines {
        let is_rest_of_row = mem::replace(&mut is_continuing, continues_below(line, rule));
        if is_rest_of_row {
            table.unread_lines.push(line.number);
            continue;
        }
        let cells = split_at_borders(line).filter(|cells| cells.len() == names.len());
        match cells.or_else(|| split_under_rule(line, rule)).filter(|cells| cells.len() == names.len()) {
            Some(cells) if cells != names => {
                let cells = if is_continuing { remove_continuing_marks(&cells) } else { cells };
                table.rows.push(Row { line: line.number, cells });
            }
            Some(_) => {}
            None => table.unread_lines.push(line.number),
        }
    }
    Some(table)
}

/// True for ` 6 | two   +| Vigo`. There is always a space between the last letter of a value and the border.
fn continues_below(line: &Line, rule: &Line) -> bool {
    let mut cells = line.text().split(VERTICAL_BORDERS);
    let last = cells.next_back().unwrap_or_default();
    cells.any(|cell| cell.ends_with(CONTINUING_MARKS)) || (last.ends_with(CONTINUING_MARKS) && line.len() == rule.len())
}

fn remove_continuing_marks<'a>(cells: &[&'a str]) -> Vec<&'a str> {
    cells.iter().map(|cell| cell.strip_suffix(CONTINUING_MARKS).map_or(*cell, str::trim_end)).collect()
}

/// The cells of a row with a `|` inside a value: only the ones under the crossings of the rule are borders.
fn split_under_rule<'a>(line: &'a Line, rule: &Line) -> Option<Vec<&'a str>> {
    let is_crossing_at = |position: &usize| rule.char_at(*position).is_some_and(is_crossing);
    let borders: Vec<usize> = (0..rule.len()).filter(is_crossing_at).collect();
    let is_border = |position: &usize| line.char_at(*position).is_some_and(|c| VERTICAL_BORDERS.contains(&c));
    if !borders.iter().all(is_border) {
        return None;
    }
    let sides = [0, rule.len() - 1];
    let mut start = usize::from(borders.first() == Some(&0));
    let mut cells = Vec::new();
    for border in borders.iter().filter(|border| !sides.contains(border)) {
        cells.push(line.slice(start, *border));
        start = border + 1;
    }
    let end = if borders.last() == Some(&sides[1]) { sides[1] } else { usize::MAX };
    cells.push(line.slice(start, end));
    Some(cells)
}

fn to_strings(cells: &[&str]) -> Vec<String> {
    cells.iter().map(|cell| cell.to_string()).collect()
}

/// `+----+------+`, `|----|:----:|` or `────┼─────`: only lines, with at least one crossing.
pub fn is_border_rule(line: &Line) -> bool {
    let is_line = |c: char| matches!(c, '-' | '=' | ':' | ' ' | '+' | '|') || is_box_drawing(c);
    let has_dash = line.text().contains(['-', '=', '─', '━', '═']);
    has_dash && line.text().chars().all(is_line) && line.text().contains(is_crossing) && !is_dpkg_underline(line)
}

/// It has the names over it, as the ones of `pip list`, and no borders.
fn is_dpkg_underline(line: &Line) -> bool {
    line.text().starts_with(DPKG_UNDERLINE)
}

fn count_rule_columns(rule: &Line) -> usize {
    rule.text().trim().trim_matches(is_crossing).split(is_crossing).count()
}

fn is_crossing(c: char) -> bool {
    matches!(c, '+' | '|') || (is_box_drawing(c) && !matches!(c, '─' | '━' | '═'))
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

/// The dashes under each name of a header, as in `pip list` and `dpkg -l`.
fn find_marks(underline: &Line) -> Option<Vec<Word>> {
    if !is_dpkg_underline(underline) {
        let is_underline = underline.text().chars().all(|c| matches!(c, '-' | '=' | ' '));
        return Some(underline.words()).filter(|marks| is_underline && marks.len() > 1);
    }
    let to_mark = |start: &mut usize, mark: &str| {
        let end = *start + mark.len();
        let word = Word { start: *start, end };
        *start = end + 1;
        Some(word)
    };
    Some(underline.text().split('-').scan(0, to_mark).collect())
}

/// The lines over the dashes and the marks of these, if there are dashes. PowerShell writes a long name in
/// two lines: the first one has all the names, and the next ones only the rest of some.
pub fn find_underline(lines: &[&Line]) -> Option<(usize, Vec<Word>)> {
    let is_over = |mark: &Word, line: &Line| line.words().iter().any(|word| word.overlaps(*mark));
    for (index, line) in lines.iter().enumerate().take(MAX_HEADER_LINES + 1).skip(1) {
        let Some(marks) = find_marks(line) else { continue };
        let has_all_names = marks.iter().all(|mark| is_over(mark, lines[0]));
        let is_rest_of_names = |line: &&Line| {
            let has_only_names = line.words().iter().all(|word| marks.iter().any(|mark| mark.overlaps(*word)));
            has_only_names && !marks.iter().all(|mark| is_over(mark, line))
        };
        let is_header = index == 1 || (has_all_names && lines[1..index].iter().all(is_rest_of_names));
        return is_header.then_some((index, marks));
    }
    None
}

/// The name between two positions of the lines of the header.
fn join_name(header: &[&Line], mark: Word, start: usize, end: usize) -> String {
    let mut name = String::new();
    for line in header {
        let part = line.slice(start, end);
        // `DependentServi` and `ces`: a word that is longer than its column is cut.
        let is_cut = name.chars().count() == mark.end - mark.start && part.starts_with(char::is_lowercase);
        if !name.is_empty() && !part.is_empty() && !is_cut {
            name.push(' ');
        }
        name.push_str(part);
    }
    name
}

pub fn underlined_columns(header: &[&Line], marks: &[Word], rows: &[&Line]) -> Vec<Column> {
    let mut starts = vec![0];
    starts.extend(marks.windows(2).map(|pair| find_start(pair[0], pair[1], rows)));
    (0..marks.len())
        .map(|index| {
            let next_mark = marks.get(index + 1).map_or(usize::MAX, |next| next.start);
            let name_start = if index == 0 { 0 } else { marks[index].start };
            Column {
                name: join_name(header, marks[index], name_start, next_mark),
                header: marks[index],
                align: Align::Left,
                start: starts[index],
                end: starts.get(index + 1).copied().unwrap_or(usize::MAX),
            }
        })
        .collect()
}

/// PowerShell writes dashes only under the name, and a long number starts before them. So the column
/// starts where the fewest rows have text, as near as possible to its dashes.
fn find_start(previous: Word, mark: Word, rows: &[&Line]) -> usize {
    let rows = &rows[..rows.len().min(SAMPLE_ROWS)];
    let count_filled = |position: &usize| rows.iter().filter(|row| row.is_filled(*position)).count();
    let gap = (previous.end..mark.start).rev().min_by_key(count_filled);
    gap.map_or(mark.start, |position| position + 1)
}
