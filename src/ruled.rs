//! Tables that say where their columns are: with borders, as psql, MySQL and Markdown, with tabs,
//! or with dashes under the header.

use crate::layout::{Align, Column};
use crate::text::Line;

/// A line this short, such as `--`, can be a value.
const MIN_RULE_LENGTH: usize = 10;
const VERTICAL_BORDERS: [char; 3] = ['|', '│', '┃'];

type NamesAndRows = (Vec<String>, Vec<Vec<String>>);

/// A table with one tab between columns. Tabs used to align the columns leave empty names, and
/// those tables are read by position.
pub fn split_tabbed(lines: &[Line]) -> Option<NamesAndRows> {
    let names = lines[0].tabbed.clone()?;
    let rows: Vec<Vec<String>> = lines[1..].iter().map(|line| line.tabbed.clone()).collect::<Option<_>>()?;
    let is_regular = names.iter().all(|name| !name.is_empty()) && rows.iter().all(|row| row.len() == names.len());
    is_regular.then_some((names, rows))
}

/// A table with vertical borders.
pub fn split_bordered(lines: &[Line]) -> Option<NamesAndRows> {
    let has_rule = lines.iter().take(3).any(is_border_rule);
    if !has_rule {
        return None;
    }
    let mut rows = lines.iter().filter(|line| !is_border_rule(line)).filter_map(split_at_borders);
    let names = rows.next()?;
    // A line with other borders is a note under the table, such as `(3 rows)`.
    let rows = rows.filter(|row| row.len() == names.len()).collect();
    Some((names, rows))
}

/// `+----+------+`, `|----|:----:|` or `────┼─────`: only lines, with at least one crossing.
fn is_border_rule(line: &Line) -> bool {
    let is_line = |c: &char| matches!(c, '-' | '=' | ':' | ' ' | '+' | '|') || is_box_drawing(*c);
    let is_crossing = |c: &char| matches!(c, '+' | '|') || (is_box_drawing(*c) && !matches!(c, '─' | '━' | '═'));
    let has_dash = line.chars.iter().any(|c| matches!(c, '-' | '=' | '─' | '━' | '═'));
    has_dash && line.chars.iter().all(is_line) && line.chars.iter().any(is_crossing)
}

fn is_box_drawing(c: char) -> bool {
    ('\u{2500}'..='\u{257f}').contains(&c)
}

fn split_at_borders(line: &Line) -> Option<Vec<String>> {
    let text = line.slice(0, line.chars.len());
    if !text.contains(VERTICAL_BORDERS) {
        return None;
    }
    // psql has no borders at the sides, so a border at the end is there because of an empty cell.
    let inside = match text.strip_prefix(VERTICAL_BORDERS) {
        Some(rest) => rest.strip_suffix(VERTICAL_BORDERS).unwrap_or(rest),
        None => &text,
    };
    Some(inside.split(VERTICAL_BORDERS).map(|cell| cell.trim().to_string()).collect())
}

/// A line of dashes from side to side, as in `ntpq -p`.
pub fn is_rule(line: &Line) -> bool {
    line.chars.len() >= MIN_RULE_LENGTH && line.chars.iter().all(|c| matches!(c, '-' | '=' | '─'))
}

/// The columns of a header with a line of dashes under each name, as in `pip list`.
pub fn underlined_columns(header: &Line, underline: &Line) -> Option<Vec<Column>> {
    let marks = underline.words();
    let is_underline = underline.chars.iter().all(|c| matches!(c, '-' | '=' | ' '));
    if !is_underline || marks.len() < 2 {
        return None;
    }
    let columns = marks
        .iter()
        .enumerate()
        .map(|(index, mark)| {
            let start = if index == 0 { 0 } else { mark.start };
            let end = marks.get(index + 1).map_or(usize::MAX, |next| next.start);
            Column { name: header.slice(start, end), header: *mark, align: Align::Left, start, end }
        })
        .collect();
    Some(columns)
}
