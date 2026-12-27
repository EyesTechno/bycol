//! Tables with two spaces or more between their columns, as `docker` and `kubectl` write them. There, one
//! space is always inside a name or a value.

use crate::text::{Line, Word};

/// From this many spaces, two words never belong to the same name.
const SEPARATING_GAP: usize = 2;
/// With two columns, there is only one gap to see how wide they are.
const MIN_COLUMNS: usize = 3;
/// `Used Avail Use% Mounted on` is not one name.
const MAX_NAME_WORDS: usize = 4;
/// The last columns of `ps` and `w`, with one space before them.
const OWN_COLUMN_NAMES: [&str; 4] = ["COMMAND", "CMD", "TTY", "WHAT"];
/// `docker service ps` writes ` \_ web.1` for the tasks that `web.1` had before.
const OLD_TASK_MARK: &str = "\\_ ";
/// A few rows can be out of place because of a long value.
const MIN_SHARE_UNDER_NAMES: f64 = 0.9;

/// Without any space, as in `Address:PortProcess`, they are two names too: a word is only cut there.
pub fn is_wide_gap(left: Word, right: Word) -> bool {
    let gap = right.start - left.end;
    gap == 0 || gap >= SEPARATING_GAP
}

/// The names of the header, if some have several words and the rows show that the columns have two spaces
/// between them. In `CURRENT STATE` over `Running 3 days`, the second word of both can start in the same
/// place, so comparing the words is not enough.
pub fn spaced_names(header: &Line, words: &[Word], rows: &[&Line], row_words: &[Vec<Word>]) -> Option<Vec<Word>> {
    let names = join_words(words);
    if names.len() < MIN_COLUMNS || names.len() == words.len() || rows.is_empty() {
        return None;
    }
    let has_other_columns = names.iter().any(|name| joins_columns(header.slice(name.start, name.end)));
    if has_other_columns || row_words.iter().any(|row| has_narrow_gap(row, &names)) {
        return None;
    }
    let is_under_names = |(row, words): &(&&Line, &Vec<Word>)| starts_under_names(row, words, &names);
    let rows_under_names = rows.iter().zip(row_words).filter(is_under_names).count();
    (rows_under_names as f64 >= rows.len() as f64 * MIN_SHARE_UNDER_NAMES).then_some(names)
}

/// True for `PCPU WHAT` in `w`, and for `Used Avail Use% Mounted on` in `df`.
fn joins_columns(name: &str) -> bool {
    let words: Vec<&str> = name.split(' ').collect();
    words.len() > MAX_NAME_WORDS || words[1..].iter().any(|word| OWN_COLUMN_NAMES.contains(word))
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

/// True if a value starts under its name and has only one space before it. The longest value of a column
/// shows this when the columns have one space between them.
fn has_narrow_gap(row: &[Word], names: &[Word]) -> bool {
    row.windows(2)
        .filter(|pair| !is_wide_gap(pair[0], pair[1]))
        .any(|pair| names.iter().any(|name| name.start == pair[1].start))
}

/// False for `loaded active running` under `LOAD   ACTIVE SUB`: with one space between columns, the values
/// are joined and are under several names.
fn starts_under_names(row: &Line, words: &[Word], names: &[Word]) -> bool {
    let values = join_words(words);
    let starts_under = |value: &Word, name: &Word| {
        let is_old_task = row.slice(value.start, value.end).starts_with(OLD_TASK_MARK);
        value.start == name.start || (is_old_task && value.start == name.start + 1)
    };
    let is_under =
        |name: &Word| values.iter().filter(|value| value.overlaps(*name)).all(|value| starts_under(value, name));
    names.iter().all(is_under)
}
