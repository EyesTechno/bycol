//! Tables with two spaces or more between their columns, as `docker` and `kubectl` write them. There, one
//! space is always inside a name or a value.

use crate::text::Word;

/// From this many spaces, two words never belong to the same name.
const SEPARATING_GAP: usize = 2;
/// With two columns, there is only one gap to see how wide they are.
const MIN_COLUMNS: usize = 3;
/// `Used Avail Use% Mounted on` is not one name.
const MAX_NAME_WORDS: usize = 4;
/// A few rows can be out of place because of a long value.
const MIN_SHARE_UNDER_NAMES: f64 = 0.9;

pub fn is_wide_gap(left: Word, right: Word) -> bool {
    right.start - left.end >= SEPARATING_GAP
}

/// The names of the header, if some have several words and the rows show that the columns have two spaces
/// between them. In `CURRENT STATE` over `Running 3 days`, the second word of both can start in the same
/// place, so comparing the words is not enough.
pub fn spaced_names(header: &[Word], rows: &[Vec<Word>]) -> Option<Vec<Word>> {
    let names = join_words(header);
    let has_long_name = names.iter().any(|name| count_words(header, *name) > MAX_NAME_WORDS);
    if names.len() < MIN_COLUMNS || names.len() == header.len() || has_long_name {
        return None;
    }
    if rows.is_empty() || rows.iter().any(|row| has_narrow_gap(row, &names)) {
        return None;
    }
    let rows_under_names = rows.iter().filter(|row| starts_under_names(row, &names)).count();
    (rows_under_names as f64 >= rows.len() as f64 * MIN_SHARE_UNDER_NAMES).then_some(names)
}

/// Joins the words that have one space between them.
pub fn join_words(words: &[Word]) -> Vec<Word> {
    let mut joined: Vec<Word> = Vec::new();
    for word in words {
        match joined.last_mut() {
            Some(last) if !is_wide_gap(*last, *word) => last.end = word.end,
            _ => joined.push(*word),
        }
    }
    joined
}

fn count_words(header: &[Word], name: Word) -> usize {
    header.iter().filter(|word| word.overlaps(name)).count()
}

/// True if a value starts under its name and has only one space before it. The longest value of a column
/// shows this when the columns have one space between them.
fn has_narrow_gap(row: &[Word], names: &[Word]) -> bool {
    row.windows(2)
        .filter(|pair| !is_wide_gap(pair[0], pair[1]))
        .any(|pair| names.iter().any(|name| name.start == pair[1].start))
}

/// False for `loaded active running` under `LOAD   ACTIVE SUB`: with one space between columns, the values
/// are joined and are under several names.
fn starts_under_names(row: &[Word], names: &[Word]) -> bool {
    let values = join_words(row);
    names.iter().all(|name| values.iter().filter(|value| value.overlaps(*name)).all(|value| value.start == name.start))
}
