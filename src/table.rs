//! Turns the output of a command into tables.

use crate::header::{
    find_header, has_digits, is_summary, is_title, names_groups, share_over_values, MAX_TITLE_LINES, SAMPLE_ROWS,
};
use crate::names::has_all_names;
use crate::ruled::is_border_rule;
use crate::section::read_section;
use crate::text::{read_lines, Line, Measure};

/// `Active routing sockets`: a title between two tables is a sentence.
const MIN_TITLE_WORDS: usize = 3;
/// Lines that are enough to choose how to count positions.
const MEASURED_LINES: usize = 2000;
/// `LOAD   = Reflects whether…`, or `Legend: LOAD   → Reflects whether…`.
const DEFINING_WORDS: [&str; 2] = ["=", "→"];
const MAX_WORDS_BEFORE_DEFINITION: usize = 2;

pub struct Row<'a> {
    pub line: usize,
    pub cells: Vec<&'a str>,
}

pub struct Table<'a> {
    pub names: Vec<String>,
    pub rows: Vec<Row<'a>>,
    pub doubtful_lines: Vec<usize>,
    pub has_clear_columns: bool,
    /// Lines that are not rows, such as the ones with more about the row before them.
    pub continuing_lines: Vec<usize>,
    /// Tells which way of counting positions the table was written with.
    pub aligned_words: usize,
}

pub struct Tables<'a> {
    pub tables: Vec<Table<'a>>,
    /// Lines with text that are not rows of the tables.
    pub unread_lines: Vec<usize>,
}

impl<'a> Table<'a> {
    /// A table whose rows say themselves where their cells are.
    pub fn new(names: Vec<String>, rows: Vec<Row<'a>>, has_clear_columns: bool) -> Table<'a> {
        let aligned_words = rows.iter().take(MEASURED_LINES).map(|row| row.cells.len()).sum();
        Table {
            names,
            rows,
            doubtful_lines: Vec::new(),
            has_clear_columns,
            aligned_words,
            continuing_lines: Vec::new(),
        }
    }
}

impl Tables<'_> {
    /// True if there are rows, and they tell where the columns are.
    pub fn are_clear(&self) -> bool {
        self.tables.iter().any(|table| !table.rows.is_empty())
            && self.tables.iter().all(|table| table.has_clear_columns)
    }

    fn aligned_words(&self) -> usize {
        self.tables.iter().map(|table| table.aligned_words).sum()
    }
}

/// The way of counting positions that puts more values under their headers.
pub fn find_measure(input: &str, wanted: &[&str]) -> Measure {
    if input.is_ascii() {
        return Measure::Characters;
    }
    let sample_end = input.match_indices('\n').nth(MEASURED_LINES).map_or(input.len(), |(position, _)| position);
    let sample = &input[..sample_end];
    let aligned_words = |measure| read_tables(&read_lines(sample, measure), wanted).aligned_words();
    let mut best = (Measure::Characters, aligned_words(Measure::Characters));
    // Few commands count bytes, and a single row can line up by chance.
    let has_several_lines = sample.lines().filter(|line| !line.is_ascii()).nth(1).is_some();
    let others = if has_several_lines { &[Measure::Positions, Measure::Bytes][..] } else { &[Measure::Positions] };
    for &measure in others {
        let words = aligned_words(measure);
        if words > best.1 {
            best = (measure, words);
        }
    }
    best.0
}

/// Reads the tables that have all the wanted names. The names also tell which line is the header.
/// Without names, or if no line has them, it reads the table that starts in the first line.
pub fn read_tables<'a>(lines: &'a [Line], wanted: &[&str]) -> Tables<'a> {
    let sections: Vec<&[Line]> =
        lines.split(|line| line.is_blank()).filter(|section| !section.is_empty()).flat_map(split_at_titles).collect();
    let mut found = read_sections_with(wanted, &sections);
    if found.tables.is_empty() {
        found = read_first_section(&sections);
    }
    found.unread_lines.extend(found.tables.iter().flat_map(|table| &table.continuing_lines));
    found
}

/// `netstat` prints a title and another table after the first one, without a blank line. As a row
/// must not be taken for a title, all the rows before must have digits, and those two lines none.
fn split_at_titles<'a, 'b>(section: &'a [Line<'b>]) -> Vec<&'a [Line<'b>]> {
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
fn read_sections_with<'a>(wanted: &[&str], sections: &[&'a [Line]]) -> Tables<'a> {
    let mut found = Tables { tables: Vec::new(), unread_lines: Vec::new() };
    if wanted.is_empty() {
        return found;
    }
    for section in sections {
        match section.iter().position(|line| has_all_names(line, wanted) && !is_definition(line)) {
            Some(header) => {
                let parts = split_at_headers(&section[header..], &section[header]);
                found.tables.extend(parts.into_iter().map(|part| read_section(&part.iter().collect::<Vec<_>>())));
            }
            None if !found.tables.is_empty() => found.unread_lines.extend(section.iter().map(|line| line.number)),
            None => {}
        }
    }
    found
}

/// True for a line that explains a name of the table, under it.
fn is_definition(line: &Line) -> bool {
    line.text().split_whitespace().take(MAX_WORDS_BEFORE_DEFINITION + 1).any(|word| DEFINING_WORDS.contains(&word))
}

/// Reads the first table, and the ones after it with the same header, as `free -s 1` prints them.
fn read_first_section<'a>(sections: &[&'a [Line]]) -> Tables<'a> {
    let mut found = Tables { tables: Vec::new(), unread_lines: Vec::new() };
    let is_table = |section: &&[Line]| section.len() > 1 && !section.iter().all(is_title) && !is_summary(section);
    let first_table = sections.iter().position(is_table);
    // A single line followed by a blank one is a title, unless there is nothing else.
    let first = first_table.or_else(|| sections.iter().position(|section| section.len() > 1)).unwrap_or(0);
    let Some(section) = sections.get(first) else {
        return found;
    };
    let (title, table) = section.split_at(find_header(section));
    // `vmstat 1` prints its title again from time to time. A table with borders repeats its lines, too.
    let is_repeated = |line: &Line| !is_border_rule(line) && title.iter().any(|other| other.text() == line.text());
    let header = &table[0];
    let mut parts = split_at_headers(table, header).into_iter();
    let mut lines: Vec<&Line> = parts.next().into_iter().flatten().filter(|line| !is_repeated(line)).collect();
    let mut other_tables = Vec::new();
    for part in parts.chain(sections[first + 1..].iter().flat_map(|section| split_at_headers(section, header))) {
        if part[0].text() == header.text() {
            // The columns are found once, from the rows of all of them.
            lines.extend(&part[1..]);
        } else if has_same_words(&part[0], header) {
            other_tables.push(read_section(&part.iter().collect::<Vec<_>>()));
        } else {
            found.unread_lines.extend(part.iter().map(|line| line.number));
        }
    }
    let first_table = read_section(&lines);
    let (same_columns, different): (Vec<Table>, Vec<Table>) =
        other_tables.into_iter().partition(|table| table.names == first_table.names);
    found.unread_lines.extend(different.iter().flat_map(|table| &table.rows).map(|row| row.line));
    found.tables.push(first_table);
    found.tables.extend(same_columns);
    found
}

/// `docker stats` prints its header again with other widths, for each group of rows.
fn split_at_headers<'a, 'b>(lines: &'a [Line<'b>], header: &Line) -> Vec<&'a [Line<'b>]> {
    let mut parts = Vec::new();
    let mut start = 0;
    for (index, line) in lines.iter().enumerate().skip(1) {
        if line.text() != lines[start].text() && has_same_words(line, header) {
            parts.push(&lines[start..index]);
            start = index;
        }
    }
    parts.push(&lines[start..]);
    parts
}

fn has_same_words(line: &Line, other: &Line) -> bool {
    line.text().split_whitespace().eq(other.text().split_whitespace())
}
