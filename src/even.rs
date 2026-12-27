//! Tables where every row has one word for each name of the header. Then the words tell the columns,
//! also when the values do not line up.

use crate::layout::{fixed_names, SAMPLE_ROWS};
use crate::number::is_in_number;
use crate::ruled::is_rule;
use crate::spaced::spaced_names;
use crate::table::Row;
use crate::text::{Line, Word};

/// The last column of `ps`: its values have any number of words.
const FREE_TEXT_NAMES: [&str; 2] = ["COMMAND", "CMD"];
/// `lsof` ends its rows with a name such as `*:8011 (LISTEN)`.
const LSOF_LAST_NAME: &str = "NAME";
const LSOF_SIZE: &str = "SIZE/OFF";
/// With two columns, `my file` can be one value.
const MIN_COLUMNS: usize = 3;
const ALIGNING_SPACES: &str = "  ";

pub struct EvenTable<'a> {
    pub names: Vec<String>,
    pub rows: Vec<Row<'a>>,
    /// The numbers of the lines where only the number of words says that each one is a value.
    pub doubtful_lines: Vec<usize>,
}

/// Reads the table if each word is a value: all are numbers, some rows have each one under its name, or the table
/// was pasted without the spaces that aligned it.
pub fn split_evenly<'a>(lines: &[&'a Line]) -> Option<EvenTable<'a>> {
    let header = lines[0];
    let rows: Vec<&Line> = lines[1..].iter().copied().filter(|line| line.text() != header.text()).collect();
    if rows.is_empty() || lines.iter().any(|line| is_rule(line)) {
        return None;
    }
    let words = header.words();
    if rows.iter().all(|line| has_only_numbers(line, words.len())) {
        return Some(EvenTable::new(header, &words, &rows, Vec::new()));
    }
    let names = fixed_names(header);
    if names.len() < MIN_COLUMNS || !has_a_word_for_each_name(header, &names, &rows) {
        return None;
    }
    // `2026-04-01 00:00` under `START TIME` has two words, and it is one value.
    let sample = &rows[..rows.len().min(SAMPLE_ROWS)];
    let row_words: Vec<Vec<Word>> = sample.iter().map(|row| row.words()).collect();
    if spaced_names(header, &words, sample, &row_words).is_some() {
        return None;
    }
    let moved: Vec<usize> = rows.iter().filter(|line| !is_under_names(line, &names)).map(|line| line.number).collect();
    if moved.is_empty() {
        return Some(EvenTable::new(header, &names, &rows, moved));
    }
    if is_collapsed(lines) {
        return Some(EvenTable::new(header, &names, &rows, rows.iter().map(|line| line.number).collect()));
    }
    // In a table with free text, the words that are left over can be of any column.
    let has_free_text = rows.iter().any(|line| line.words().len() > names.len());
    (!has_free_text && moved.len() < rows.len()).then(|| EvenTable::new(header, &names, &rows, moved))
}

impl<'a> EvenTable<'a> {
    fn new(header: &Line, columns: &[Word], rows: &[&'a Line], doubtful_lines: Vec<usize>) -> EvenTable<'a> {
        let to_row = |line: &&'a Line| Row { line: line.number, cells: cut_words(line, columns.len()) };
        EvenTable {
            names: columns.iter().map(|name| header.slice(name.start, name.end).to_string()).collect(),
            rows: rows.iter().map(to_row).collect(),
            doubtful_lines,
        }
    }
}

fn has_a_word_for_each_name(header: &Line, names: &[Word], rows: &[&Line]) -> bool {
    let has_free_text = names.last().is_some_and(|name| is_free_text(header, *name));
    rows.iter().all(|line| {
        let count = line.words().len();
        count == names.len() || (has_free_text && count > names.len())
    })
}

fn is_free_text(header: &Line, last_name: Word) -> bool {
    let name = header.slice(last_name.start, last_name.end);
    FREE_TEXT_NAMES.contains(&name) || (name == LSOF_LAST_NAME && header.text().contains(LSOF_SIZE))
}

pub fn has_only_numeric_rows(lines: &[&Line]) -> bool {
    let count = lines[0].words().len();
    lines.len() > 1 && lines[1..].iter().all(|line| has_only_numbers(line, count))
}

/// Some pages and chats turn every run of spaces into one, and nothing lines up any more.
pub fn is_collapsed(lines: &[&Line]) -> bool {
    let header = lines[0];
    !has_aligning_spaces(header) && header.words().len() >= MIN_COLUMNS && lines.len() > 1
}

pub fn has_aligning_spaces(line: &Line) -> bool {
    line.has_tabs() || line.text().trim().contains(ALIGNING_SPACES)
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
    let is_under = |word: &Word, names: &[Word]| names.iter().any(|name| word.overlaps(*name));
    let mut pairs = words.iter().zip(names);
    let has_own_places = pairs.all(|(word, name)| word.overlaps(*name) || !is_under(word, names));
    // In `Sun Dec 27 03:26:03 2026`, the first word has no name over it, and the last one shows that they
    // are one value.
    let mut free_text = words.iter().skip(names.len());
    has_own_places && !free_text.any(|word| is_under(word, &names[..names.len() - 1]))
}

/// One word for each column, and the rest of the line for the last one.
fn cut_words<'a>(line: &'a Line, columns: usize) -> Vec<&'a str> {
    let words = line.words();
    let mut cells: Vec<&str> = words[..columns].iter().map(|word| line.slice(word.start, word.end)).collect();
    cells[columns - 1] = line.slice(words[columns - 1].start, usize::MAX);
    cells
}
