//! Turns the output of a command into tables.

use crate::cells::{count_aligned_words, split_rows};
use crate::layout::find_columns;
use crate::names::has_all_names;
use crate::ruled::{is_rule, split_bordered, split_tabbed, underlined_columns};
use crate::text::{has_wide_characters, read_lines, remove_escapes, Line, Measure, Word};

/// Some commands print a title before the header, such as `route`, `w` and `vmstat`.
const MAX_TITLE_LINES: usize = 3;
/// `Active routing sockets`: a title between two tables is a sentence.
const MIN_TITLE_WORDS: usize = 3;
/// The share of the words of a header that must be over values to prefer it to the first line.
const MIN_SHARE_OVER_VALUES: f64 = 0.75;
/// Rows that are enough to tell a title from a header.
const SAMPLE_ROWS: usize = 50;

pub struct Table {
    pub names: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub doubtful_lines: Vec<usize>,
    /// Tells which way of counting positions the table was written with.
    aligned_words: usize,
}

pub struct Tables {
    pub tables: Vec<Table>,
    /// Lines with text that are in none of the tables, because they come after a blank line.
    pub unread_lines: usize,
}

impl Tables {
    fn aligned_words(&self) -> usize {
        self.tables.iter().map(|table| table.aligned_words).sum()
    }
}

/// Reads the tables that have all the wanted names. The names also tell which line is the header.
/// Without names, or if no line has them, it reads the table that starts in the first line.
pub fn read_tables(input: &str, wanted: &[&str]) -> Tables {
    let input = remove_escapes(input);
    let found = read_measured(&input, wanted, Measure::Characters);
    if !has_wide_characters(&input) {
        return found;
    }
    let by_position = read_measured(&input, wanted, Measure::Positions);
    if by_position.aligned_words() > found.aligned_words() {
        by_position
    } else {
        found
    }
}

fn read_measured(input: &str, wanted: &[&str], measure: Measure) -> Tables {
    let lines = read_lines(input, measure);
    let sections: Vec<&[Line]> =
        lines.split(|line| line.is_blank()).filter(|section| !section.is_empty()).flat_map(split_at_titles).collect();
    let found = read_sections_with(wanted, &sections);
    if found.tables.is_empty() {
        read_first_section(&sections)
    } else {
        found
    }
}

/// `netstat` prints a title and another table after the first one, without a blank line. As a row
/// must not be taken for a title, all the rows before must have digits, and those two lines none.
fn split_at_titles(section: &[Line]) -> Vec<&[Line]> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut rows_with_digits = 0;
    for index in 0..section.len() {
        if has_digits(&section[index]) {
            rows_with_digits += 1;
            continue;
        }
        let lines_before_rows = index - start - rows_with_digits;
        let is_after_rows = rows_with_digits > 0 && lines_before_rows <= MAX_TITLE_LINES + 1;
        if is_after_rows && has_digits(&section[index - 1]) && starts_a_table(&section[index..]) {
            parts.push(&section[start..index]);
            start = index;
            rows_with_digits = 0;
        }
    }
    parts.push(&section[start..]);
    parts
}

/// True for a title, which has one space between its words, a header, and rows under it.
fn starts_a_table(lines: &[Line]) -> bool {
    // `vmstat 1` prints the groups of its columns again, and that is the same table.
    if lines.len() < 3 || has_digits(&lines[1]) || names_groups(&lines[0]) {
        return false;
    }
    let title = lines[0].words();
    let is_sentence = title.len() >= MIN_TITLE_WORDS && title.windows(2).all(|pair| pair[1].start == pair[0].end + 1);
    is_sentence
        && title.len() < lines[1].words().len()
        && lines[2..].iter().take(SAMPLE_ROWS).any(has_digits)
        && share_over_values(lines, 1) > share_over_values(lines, 0)
}

/// `kubectl get all` prints several tables: those that have the wanted names are read together.
fn read_sections_with(wanted: &[&str], sections: &[&[Line]]) -> Tables {
    let mut found = Tables { tables: Vec::new(), unread_lines: 0 };
    if wanted.is_empty() {
        return found;
    }
    for section in sections {
        match section.iter().position(|line| has_all_names(line, wanted)) {
            Some(header) => found.tables.push(read_section(&section[header..])),
            None if !found.tables.is_empty() => found.unread_lines += section.len(),
            None => {}
        }
    }
    found
}

/// Reads the first table, and the ones after it with the same header, as `free -s 1` prints them.
fn read_first_section(sections: &[&[Line]]) -> Tables {
    let mut found = Tables { tables: Vec::new(), unread_lines: 0 };
    // A single line followed by a blank one is a title, unless there is nothing else.
    let first = sections.iter().position(|section| section.len() > 1).unwrap_or(0);
    let Some(section) = sections.get(first) else {
        return found;
    };
    let (title, table) = section.split_at(find_header(section));
    // `vmstat 1` prints its title again from time to time.
    let is_title = |line: &Line| title.iter().any(|other| other.chars == line.chars);
    let lines: Vec<Line> = table.iter().filter(|line| !is_title(line)).cloned().collect();
    found.tables.push(read_section(&lines));
    for other in &sections[first + 1..] {
        if other[0].chars == lines[0].chars {
            found.tables.push(read_section(other));
        } else {
            found.unread_lines += other.len();
        }
    }
    found
}

/// The first line, unless one of the next ones looks more like a header: it has no digits, its
/// words are over the values below it, and the first line is short or has digits, as titles do.
fn find_header(lines: &[Line]) -> usize {
    let is_title = names_groups(&lines[0]) || lines[0].chars.last() == Some(&':');
    if is_title && lines.len() > 1 {
        return 1;
    }
    let mut header = 0;
    let mut best_share = share_over_values(lines, 0);
    for index in 1..lines.len().min(MAX_TITLE_LINES + 1) {
        let share = share_over_values(lines, index);
        let follows_a_title = has_digits(&lines[header]) || lines[header].words().len() < lines[index].words().len();
        let is_header = !has_digits(&lines[index]) && share >= MIN_SHARE_OVER_VALUES;
        if is_header && follows_a_title && share > best_share {
            header = index;
            best_share = share;
        }
    }
    header
}

/// `procs -----memory---- ---swap--`: the header of `vmstat` is in the next line.
fn names_groups(line: &Line) -> bool {
    let text = line.slice(0, line.chars.len());
    text.split_whitespace()
        .any(|word| word.starts_with('-') && word.ends_with('-') && !word.trim_matches('-').is_empty())
}

fn has_digits(line: &Line) -> bool {
    line.chars.iter().any(char::is_ascii_digit)
}

/// The share of the words of a line that start or end where the values of the next lines do.
fn share_over_values(lines: &[Line], index: usize) -> f64 {
    let sample: Vec<Vec<Word>> = lines[index + 1..].iter().take(SAMPLE_ROWS).map(Line::words).collect();
    let words = lines[index].words();
    if sample.is_empty() || words.is_empty() {
        return 0.0;
    }
    let is_over_value = |word: &&Word| {
        let matches = sample.iter().filter(|row| row.iter().any(|v| v.start == word.start || v.end == word.end));
        matches.count() * 2 >= sample.len()
    };
    words.iter().filter(is_over_value).count() as f64 / words.len() as f64
}

/// Reads a table that starts in the first line.
fn read_section(lines: &[Line]) -> Table {
    if let Some((names, rows)) = split_bordered(lines).or_else(|| split_tabbed(lines)) {
        return Table { names, rows, doubtful_lines: Vec::new(), aligned_words: 0 };
    }
    let header = &lines[0];
    let underlined = lines.get(1).and_then(|line| underlined_columns(header, line));
    let first_row = if underlined.is_some() { 2 } else { 1 };
    // Some commands print the header again from time to time.
    let is_row = |line: &&Line| line.chars != header.chars && !is_rule(line);
    let rows: Vec<Line> = lines[first_row..].iter().filter(is_row).cloned().collect();
    let columns = underlined.unwrap_or_else(|| find_columns(header, &rows));
    let aligned_words = count_aligned_words(&columns, &rows);
    let cells = split_rows(&columns, &rows);
    Table {
        names: columns.into_iter().map(|column| column.name).collect(),
        rows: cells.rows,
        doubtful_lines: cells.doubtful_lines,
        aligned_words,
    }
}
