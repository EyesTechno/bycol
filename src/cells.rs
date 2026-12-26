//! Cuts each row into the cells of the columns.

use crate::layout::{Align, Column};
use crate::text::{Line, Word};

/// Leaving empty a column that every other row fills.
const EMPTY_COST: f64 = 3.0;
/// Several words in a column that has one word in every other row.
const SEVERAL_WORDS_COST: f64 = 2.0;
/// Each position between a value and the place where it should be, up to a limit.
const DISTANCE_COST: f64 = 0.2;
const MAX_DISTANCE: usize = 8;
/// More words than this in one cell are only looked for in the last column.
const MAX_WORDS: usize = 12;
/// Rows that are enough to compare two ways of counting positions.
const SAMPLE_ROWS: usize = 1000;
/// From this cost, the row is reported as doubtful.
const DOUBTFUL_COST: f64 = 2.0;

pub struct Cells {
    pub rows: Vec<Vec<String>>,
    /// Numbers of the lines that could be read in more than one way.
    pub doubtful_lines: Vec<usize>,
}

/// How the rows that line up with the header use a column.
struct Usage {
    filled: f64,
    several_words: f64,
}

pub fn split_rows(columns: &[Column], rows: &[Line]) -> Cells {
    let (straight, pushed): (Vec<&Line>, Vec<&Line>) = rows.iter().partition(|row| lines_up(columns, row));
    let usage = if pushed.is_empty() { Vec::new() } else { measure_usage(columns, &straight) };
    let mut cells = Cells { rows: Vec::with_capacity(rows.len()), doubtful_lines: Vec::new() };
    for row in rows {
        if lines_up(columns, row) {
            cells.rows.push(columns.iter().map(|column| row.slice(column.start, column.end)).collect());
            continue;
        }
        let (values, cost) = fit_words(columns, &usage, row);
        cells.rows.push(values);
        if cost >= DOUBTFUL_COST {
            cells.doubtful_lines.push(row.number);
        }
    }
    cells
}

/// How many words of the first rows start or end where a header does.
pub fn count_aligned_words(columns: &[Column], rows: &[Line]) -> usize {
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

fn measure_usage(columns: &[Column], rows: &[&Line]) -> Vec<Usage> {
    let total = rows.len() as f64;
    columns
        .iter()
        .map(|column| {
            if rows.is_empty() {
                return Usage { filled: 1.0, several_words: 0.0 };
            }
            let values: Vec<String> = rows.iter().map(|row| row.slice(column.start, column.end)).collect();
            let filled = values.iter().filter(|value| !value.is_empty()).count();
            let several_words = values.iter().filter(|value| value.contains(' ')).count();
            Usage { filled: filled as f64 / total, several_words: several_words as f64 / total }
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
fn fit_words(columns: &[Column], usage: &[Usage], row: &Line) -> (Vec<String>, f64) {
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
                let (cost, shift) = cell_cost(column, &usage[index], &words[used..used + count], before.shift);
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
fn read_steps(steps: &[Vec<Step>], row: &Line, words: &[Word]) -> Vec<String> {
    let mut used = words.len();
    let mut values = Vec::with_capacity(steps.len() - 1);
    for step in steps[1..].iter().rev() {
        let count = step[used].count;
        let value = if count == 0 { String::new() } else { row.slice(words[used - count].start, words[used - 1].end) };
        values.push(value);
        used -= count;
    }
    values.reverse();
    values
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
