//! Tables where every row has one word for each name of the header. Then the words tell the columns,
//! also when the values do not line up.

use crate::layout::fixed_names;
use crate::number::is_in_number;
use crate::ruled::is_rule;
use crate::table::Row;
use crate::text::{Line, Word};

/// The last column of `ps`: its values have any number of words.
const FREE_TEXT_NAMES: [&str; 2] = ["COMMAND", "CMD"];
/// With two columns, `my file` can be one value.
const MIN_COLUMNS: usize = 3;
const ALIGNING_SPACES: &str = "  ";

pub struct EvenTable<'a> {
    pub names: Vec<String>,
    pub rows: Vec<Row<'a>>,
    /// False if only the number of words says that each one is a value.
    pub is_certain: bool,
}

/// Reads the table if each word is a value: all are numbers, each one is under its name, or the table
/// was pasted without the spaces that aligned it.
pub fn split_evenly<'a>(lines: &[&'a Line]) -> Option<EvenTable<'a>> {
    let header = lines[0];
    let rows: Vec<&Line> = lines[1..].iter().copied().filter(|line| line.text() != header.text()).collect();
    if rows.is_empty() || lines.iter().any(|line| is_rule(line)) {
        return None;
    }
    let words = header.words();
    if rows.iter().all(|line| has_only_numbers(line, words.len())) {
        return Some(EvenTable::new(header, &words, &rows, true));
    }
    let names = fixed_names(header);
    if names.len() < MIN_COLUMNS || !has_a_word_for_each_name(header, &names, &rows) {
        return None;
    }
    let is_certain = rows.iter().all(|line| is_under_names(line, &names));
    (is_certain || is_collapsed(lines)).then(|| EvenTable::new(header, &names, &rows, is_certain))
}

impl<'a> EvenTable<'a> {
    fn new(header: &Line, columns: &[Word], rows: &[&'a Line], is_certain: bool) -> EvenTable<'a> {
        let to_row = |line: &&'a Line| Row { line: line.number, cells: cut_words(line, columns.len()) };
        EvenTable {
            names: columns.iter().map(|name| header.slice(name.start, name.end).to_string()).collect(),
            rows: rows.iter().map(to_row).collect(),
            is_certain,
        }
    }
}

fn has_a_word_for_each_name(header: &Line, names: &[Word], rows: &[&Line]) -> bool {
    let last_name = names.last().map(|name| header.slice(name.start, name.end));
    let has_free_text = last_name.is_some_and(|name| FREE_TEXT_NAMES.contains(&name));
    rows.iter().all(|line| {
        let count = line.words().len();
        count == names.len() || (has_free_text && count > names.len())
    })
}

pub fn has_only_numeric_rows(lines: &[&Line]) -> bool {
    let count = lines[0].words().len();
    lines.len() > 1 && lines[1..].iter().all(|line| has_only_numbers(line, count))
}

/// Some pages and chats turn every run of spaces into one, and nothing lines up any more.
pub fn is_collapsed(lines: &[&Line]) -> bool {
    let header = lines[0];
    let is_aligned = header.has_tabs() || header.text().trim().contains(ALIGNING_SPACES);
    !is_aligned && header.words().len() >= MIN_COLUMNS && lines.len() > 1
}

fn has_only_numbers(line: &Line, count: usize) -> bool {
    let words = line.words();
    let is_number = |word: &Word| {
        let text = line.slice(word.start, word.end);
        text.starts_with(|c: char| c.is_ascii_digit()) && text.chars().all(is_in_number)
    };
    words.len() == count && words.iter().all(is_number)
}

/// False if a word is under the name of another column and not under its own.
fn is_under_names(line: &Line, names: &[Word]) -> bool {
    let words = line.words();
    let mut pairs = words.iter().zip(names);
    pairs.all(|(word, name)| word.overlaps(*name) || !names.iter().any(|other| word.overlaps(*other)))
}

/// One word for each column, and the rest of the line for the last one.
fn cut_words<'a>(line: &'a Line, columns: usize) -> Vec<&'a str> {
    let words = line.words();
    let mut cells: Vec<&str> = words[..columns].iter().map(|word| line.slice(word.start, word.end)).collect();
    cells[columns - 1] = line.slice(words[columns - 1].start, usize::MAX);
    cells
}
