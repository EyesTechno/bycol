//! Tables without a header, such as `ls -l`. Their columns have numbers instead of names.

use crate::table::{Row, Table, Tables};
use crate::text::{Line, Word};

/// With fewer rows, all of them can have a space in the same place by chance: `my file` and `an exam`.
pub const ENOUGH_ROWS: usize = 5;

pub fn read_headless<'a>(lines: &'a [Line]) -> Tables<'a> {
    let mut lines: Vec<&Line> = lines.iter().filter(|line| !line.is_blank()).collect();
    if has_title(&lines) {
        lines.remove(0);
    }
    let rows = split_equal_rows(&lines).unwrap_or_else(|| split_at_shared_spaces(&lines));
    let columns = rows.first().map_or(0, |row| row.cells.len());
    let names = (1..=columns).map(|number| number.to_string()).collect();
    let is_clear = rows.len() >= ENOUGH_ROWS;
    Tables { tables: vec![Table::new(names, rows, is_clear)], unread_lines: Vec::new() }
}

/// `ls -l` starts with `total 48`, in the language of the user.
fn has_title(lines: &[&Line]) -> bool {
    lines.len() > 1 && lines[0].words().len() * 2 < lines[1].words().len()
}

/// If every row has as many words as the others, each word is a cell.
fn split_equal_rows<'a>(lines: &[&'a Line]) -> Option<Vec<Row<'a>>> {
    let columns = lines.first()?.words().len();
    let to_row = |line: &&'a Line| {
        let words = line.words();
        let cells = words.iter().map(|word| line.slice(word.start, word.end)).collect();
        (words.len() == columns).then_some(Row { line: line.number, cells })
    };
    lines.iter().map(to_row).collect()
}

/// The columns are between the positions that are empty in all the rows. After the shorter values of
/// the last column, any space of a longer one is in such a position, so a column at the end only
/// counts if no row leaves it empty.
fn split_at_shared_spaces<'a>(lines: &[&'a Line]) -> Vec<Row<'a>> {
    let mut is_used: Vec<bool> = Vec::new();
    for line in lines {
        is_used.resize(is_used.len().max(line.len()), false);
        for (position, used) in is_used.iter_mut().enumerate() {
            *used |= line.is_filled(position);
        }
    }
    let mut columns: Vec<Word> = Vec::new();
    for position in (0..is_used.len()).filter(|position| is_used[*position]) {
        match columns.last_mut() {
            Some(column) if column.end == position => column.end += 1,
            _ => columns.push(Word { start: position, end: position + 1 }),
        }
    }
    let is_partly_empty = |column: &Word| lines.iter().any(|line| line.slice(column.start, column.end).is_empty());
    while columns.len() > 1 && columns.last().is_some_and(is_partly_empty) {
        columns.pop();
    }
    if let Some(last) = columns.last_mut() {
        last.end = usize::MAX;
    }
    let cut = |line: &&'a Line| columns.iter().map(|column| line.slice(column.start, column.end)).collect();
    lines.iter().map(|line| Row { line: line.number, cells: cut(line) }).collect()
}
