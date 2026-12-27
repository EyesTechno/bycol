//! Cuts each row into the cells of the columns.

use crate::layout::{Align, Column};
use crate::table::Row;
use crate::text::{Line, Word};

/// Leaving empty a column that every other row fills.
const EMPTY_COST: f64 = 3.0;
/// Several words in a column that has one word in every other row.
const SEVERAL_WORDS_COST: f64 = 2.0;
/// Two spaces or more inside a value, when the other rows have none there: they are two values.
const WIDE_GAP_COST: f64 = 2.0;
const WIDE_GAP: &str = "  ";
/// `Dec`, as `ps` and `ls` write it.
const MONTH_LENGTH: usize = 3;
/// Each position between a value and the place where it should be, up to a limit.
const DISTANCE_COST: f64 = 0.2;
const MAX_DISTANCE: usize = 8;
/// With fewer rows, a gap that most of them have can still be between two values.
const MIN_ROWS_WITH_GAPS: usize = 5;
/// The share of the rows with a gap inside a value from which it is normal.
const USUAL_SHARE: f64 = 0.5;
/// More words than this in one cell are only looked for in the last column.
const MAX_WORDS: usize = 12;
/// Rows that are enough to compare two ways of counting positions.
const SAMPLE_ROWS: usize = 1000;
/// From this cost, the row is reported as doubtful.
const DOUBTFUL_COST: f64 = 2.0;

pub struct Cells<'a> {
    pub rows: Vec<Row<'a>>,
    /// Numbers of the lines that could be read in more than one way.
    pub doubtful_lines: Vec<usize>,
}

/// How the rows that line up with the header use a column.
struct Usage {
    filled: f64,
    several_words: f64,
    wide_gaps: f64,
}

pub fn split_rows<'a>(columns: &[Column], rows: &[&'a Line]) -> Cells<'a> {
    let straight: Vec<&Line> = rows.iter().copied().filter(|row| lines_up(columns, row)).collect();
    let usage = measure_usage(columns, &straight);
    let mut cells = Cells { rows: Vec::with_capacity(rows.len()), doubtful_lines: Vec::new() };
    let mut rows = rows.iter().copied().peekable();
    while let Some(mut row) = rows.next() {
        let first_value = rows.next_if(|next| is_wrapped(columns, row, next)).map(|next| {
            let first_value = row.text().trim();
            row = next;
            first_value
        });
        let (mut values, is_doubtful) = read_row(columns, &usage, row);
        values[0] = first_value.unwrap_or(values[0]);
        cells.rows.push(Row { line: row.number, cells: values });
        if is_doubtful {
            cells.doubtful_lines.push(row.number);
        }
    }
    cells
}

/// The values of a row, and true if they could be others.
fn read_row<'a>(columns: &[Column], usage: &[Usage], row: &'a Line) -> (Vec<&'a str>, bool) {
    let cut = cut_row(columns, row);
    if let Some(values) = cut.as_ref().filter(|values| !joins_values(usage, values)) {
        return (values.clone(), false);
    }
    let (values, cost) = fit_words(columns, usage, row);
    match cut {
        Some(cut) if joins_values(usage, &values) => (cut, true),
        _ => (values, cost >= DOUBTFUL_COST),
    }
}

/// True if two values seem to be together in one column: there is a gap between them that the other
/// rows do not have, or another column is empty. The last column can have any text.
fn joins_values(usage: &[Usage], values: &[&str]) -> bool {
    let last = values.len() - 1;
    let has_empty_value = values.iter().any(|value| value.is_empty());
    let follows_empty_values = last >= 2 && values[last - 2..last].iter().all(|value| value.is_empty());
    let has_strange_gap = |(index, value): (usize, &&str)| {
        let is_strange =
            if index == last { follows_empty_values } else { has_empty_value || usage[index].wide_gaps < USUAL_SHARE };
        is_strange && has_gap_between_values(value)
    };
    values.iter().enumerate().any(has_strange_gap)
}

/// False for `Sun Dec  6` and `3/12/2026   9:01`: a number of one digit takes the same positions as one of two.
fn has_gap_between_values(text: &str) -> bool {
    text.match_indices(WIDE_GAP).any(|(position, gap)| {
        let before = text[..position].split_whitespace().next_back().unwrap_or_default();
        let after = text[position + gap.len()..].split_whitespace().next().unwrap_or_default();
        let is_month = before.chars().count() == MONTH_LENGTH && before.starts_with(char::is_uppercase);
        let is_day = after.len() == 1 && has_digits_between(after, ' ', 1);
        let is_date = ['/', '-', '.'].iter().any(|mark| has_digits_between(before, *mark, 3));
        let is_time = has_digits_between(after, ':', 2) || has_digits_between(after, ':', 3);
        !(is_month && is_day || is_date && is_time)
    })
}

/// True for `9:01` with two parts and `:` between them.
fn has_digits_between(text: &str, mark: char, parts: usize) -> bool {
    let is_number = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    text.split(mark).count() == parts && text.split(mark).all(is_number)
}

/// Old versions of `df` write a long name alone, and the rest of its row in the next line.
fn is_wrapped(columns: &[Column], row: &Line, next: &Line) -> bool {
    let Some(second) = columns.get(1) else {
        return false;
    };
    let is_long_name = row.len() >= second.start && row.is_filled(0) && row.words().len() == 1;
    is_long_name
        && !(0..second.start).any(|position| next.is_filled(position))
        && next.words().len() + 1 >= columns.len()
}

/// How many words of the first rows start or end where a header does.
pub fn count_aligned_words(columns: &[Column], rows: &[&Line]) -> usize {
    let is_aligned = |word: &Word| columns.iter().any(|c| c.header.start == word.start || c.header.end == word.end);
    rows.iter().take(SAMPLE_ROWS).map(|row| row.words().iter().filter(|word| is_aligned(word)).count()).sum()
}

/// False when a word is on both sides of a cut, because a long value pushed the others.
fn lines_up(columns: &[Column], row: &Line) -> bool {
    columns
        .iter()
        .skip(1)
        .all(|column| column.start == 0 || !(row.is_filled(column.start - 1) && row.is_filled(column.start)))
}

/// Cuts a row at the starts of the columns, or a bit before when a number is longer than the ones
/// that were used to find the columns. `None` if a long value pushed the others.
fn cut_row<'a>(columns: &[Column], row: &'a Line) -> Option<Vec<&'a str>> {
    let mut values = vec![""; columns.len()];
    let mut end = usize::MAX;
    for (index, column) in columns.iter().enumerate().rev() {
        let start = value_start(column, row)?;
        values[index] = row.slice(start, end);
        end = start;
    }
    Some(values)
}

/// Where the value of a column starts in a row.
fn value_start(column: &Column, row: &Line) -> Option<usize> {
    let mut start = column.start;
    let is_crossed = start > 0 && row.is_filled(start - 1) && row.is_filled(start);
    if !is_crossed {
        return Some(start);
    }
    let header_end = column.header.end;
    let ends_under_header = (start..header_end).all(|position| row.is_filled(position)) && !row.is_filled(header_end);
    if column.align != Align::Right || !ends_under_header {
        return None;
    }
    while start > 0 && row.is_filled(start - 1) {
        start -= 1;
    }
    let is_number = row.char_at(start).is_some_and(|c| c.is_ascii_digit());
    is_number.then_some(start)
}

fn measure_usage(columns: &[Column], rows: &[&Line]) -> Vec<Usage> {
    let total = rows.len() as f64;
    columns
        .iter()
        .map(|column| {
            if rows.is_empty() {
                return Usage { filled: 1.0, several_words: 0.0, wide_gaps: 0.0 };
            }
            let values: Vec<&str> = rows.iter().map(|row| row.slice(column.start, column.end)).collect();
            let filled = values.iter().filter(|value| !value.is_empty()).count();
            let several_words = values.iter().filter(|value| value.contains(' ')).count();
            let wide_gaps = values.iter().filter(|value| value.contains(WIDE_GAP)).count();
            Usage {
                filled: filled as f64 / total,
                several_words: several_words as f64 / total,
                wide_gaps: if rows.len() < MIN_ROWS_WITH_GAPS { 0.0 } else { wide_gaps as f64 / total },
            }
        })
        .collect()
}

/// The cheapest way found to give the first words of a row to the first columns.
#[derive(Clone, Copy)]
struct Step {
    cost: f64,
    /// Words in the last of those columns.
    count: usize,
    /// How far to the right the last value is. A long value moves all that follow by the same amount.
    shift: usize,
}

const UNREACHED: Step = Step { cost: f64::INFINITY, count: 0, shift: 0 };

/// Gives the words of a row to the columns, in order, in the way that costs least.
fn fit_words<'a>(columns: &[Column], usage: &[Usage], row: &'a Line) -> (Vec<&'a str>, f64) {
    let words = row.words();
    // steps[c][w] gives the first `w` words to the first `c` columns.
    let mut steps = vec![vec![UNREACHED; words.len() + 1]; columns.len() + 1];
    steps[0][0].cost = 0.0;
    for (index, column) in columns.iter().enumerate() {
        let is_last = index + 1 == columns.len();
        for used in 0..=words.len() {
            let before = steps[index][used];
            if before.cost.is_infinite() {
                continue;
            }
            let left = words.len() - used;
            // The last column takes all the words that are left.
            let counts = if is_last { left..=left } else { 0..=left.min(MAX_WORDS) };
            for count in counts {
                let cell = &words[used..used + count];
                let (mut cost, shift) = cell_cost(column, &usage[index], cell, before.shift);
                if !is_last && has_wide_gap(cell) {
                    cost += WIDE_GAP_COST * (1.0 - usage[index].wide_gaps);
                }
                let step = Step { cost: before.cost + cost, count, shift };
                if step.cost < steps[index + 1][used + count].cost {
                    steps[index + 1][used + count] = step;
                }
            }
        }
    }
    let cost = steps[columns.len()][words.len()].cost;
    (read_steps(&steps, row, &words), cost)
}

/// Follows the steps back from the last column to the first one.
fn read_steps<'a>(steps: &[Vec<Step>], row: &'a Line, words: &[Word]) -> Vec<&'a str> {
    let mut used = words.len();
    let mut values = Vec::with_capacity(steps.len() - 1);
    for step in steps[1..].iter().rev() {
        let count = step[used].count;
        let value = if count == 0 { "" } else { row.slice(words[used - count].start, words[used - 1].end) };
        values.push(value);
        used -= count;
    }
    values.reverse();
    values
}

fn has_wide_gap(words: &[Word]) -> bool {
    words.windows(2).any(|pair| pair[1].start - pair[0].end >= WIDE_GAP.len())
}

/// The cost of a value in a column, and how far to the right of its place it is.
fn cell_cost(column: &Column, usage: &Usage, words: &[Word], shift: usize) -> (f64, usize) {
    let (Some(first), Some(last)) = (words.first(), words.last()) else {
        return (EMPTY_COST * usage.filled, shift);
    };
    let (position, expected) = match column.align {
        Align::Left => (first.start, column.start),
        Align::Right => (last.end, column.header.end),
        Align::Loose => (first.start, first.start.clamp(column.start, column.end)),
    };
    let distance = position.abs_diff(expected).min(position.abs_diff(expected + shift)).min(MAX_DISTANCE);
    let extra_cost = if words.len() > 1 { SEVERAL_WORDS_COST * (1.0 - usage.several_words) } else { 0.0 };
    let cost = DISTANCE_COST * distance as f64 + extra_cost;
    let excess = last.end.saturating_sub(column.end);
    // Without a long value before it, a value out of place has no excuse.
    let next_shift = if shift > 0 { excess.max(position.saturating_sub(expected)) } else { excess };
    (cost, next_shift)
}
