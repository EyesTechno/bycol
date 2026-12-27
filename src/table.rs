//! Turns the output of a command into tables.

use crate::cells::{count_aligned_words, split_rows};
use crate::even::{has_aligning_spaces, is_collapsed, split_evenly, EvenTable};
use crate::header::{
    find_header, has_digits, has_rest_of_names, is_summary, is_title, names_groups, share_over_values, MAX_TITLE_LINES,
    SAMPLE_ROWS,
};
use crate::layout::{find_layout, Column, Layout};
use crate::names::has_all_names;
use crate::ruled::{
    find_underline, is_border_rule, is_rule, split_bordered, split_tabbed, underlined_columns, RuledTable,
};
use crate::text::{read_lines, Line, Measure};

/// `Active routing sockets`: a title between two tables is a sentence.
const MIN_TITLE_WORDS: usize = 3;
/// Lines that are enough to choose how to count positions.
const MEASURED_LINES: usize = 2000;
/// `systemctl` writes one of these before some units, out of the columns.
const UNIT_MARKS: [char; 4] = ['●', '○', '×', '↻'];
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
    has_clear_columns: bool,
    /// Lines that are not rows, such as the ones with more about the row before them.
    continuing_lines: Vec<usize>,
    /// Tells which way of counting positions the table was written with.
    aligned_words: usize,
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
                found.tables.extend(parts.into_iter().map(|part| read_section(part.iter().collect())));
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
            other_tables.push(read_section(part.iter().collect()));
        } else {
            found.unread_lines.extend(part.iter().map(|line| line.number));
        }
    }
    let first_table = read_section(lines);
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

/// Reads a table that starts in the first line.
fn read_section<'a>(lines: Vec<&'a Line>) -> Table<'a> {
    let split = split_bordered(&lines).or_else(|| split_tabbed(&lines));
    if let Some(RuledTable { names, rows, unread_lines }) = split {
        return Table { continuing_lines: unread_lines, ..Table::new(names, rows, true) };
    }
    let underline = find_underline(&lines);
    if underline.is_none() {
        if let Some(EvenTable { names, rows, is_certain }) = split_evenly(&lines) {
            let doubtful_lines = if is_certain { Vec::new() } else { rows.iter().map(|row| row.line).collect() };
            return Table { doubtful_lines, ..Table::new(names, rows, true) };
        }
    }
    let header = lines[0];
    let has_two_lines = underline.is_none() && has_rest_of_names(&lines);
    let first_row = match &underline {
        Some((header_lines, _)) => header_lines + 1,
        None => 1 + usize::from(has_two_lines),
    };
    // Some commands print the header again from time to time.
    let is_header = |line: &Line| lines[..first_row].iter().any(|top| top.text() == line.text());
    let is_row = |line: &&Line| !is_header(line) && !is_rule(line);
    // `ss -i` writes the details of each socket under it.
    let is_continuing = |line: &&Line| line.starts_with_tab() && !header.has_tabs();
    let (continuing, rows): (Vec<&Line>, Vec<&Line>) =
        lines[first_row..].iter().copied().filter(is_row).partition(is_continuing);
    // Over dashes, names as long as their columns have one space between them also when nothing is lost.
    let is_aligned = underline.is_some() && rows.iter().any(|row| has_aligning_spaces(row));
    let Layout { mut columns, is_clear } = match underline {
        Some((header_lines, marks)) => {
            Layout { columns: underlined_columns(&lines[..header_lines], &marks, &rows), is_clear: true }
        }
        None => find_layout(header, &rows),
    };
    if has_two_lines {
        add_rest_of_names(&mut columns, lines[1]);
    }
    let aligned_words = count_aligned_words(&columns, &rows);
    let mut cells = split_rows(&columns, &rows);
    if is_collapsed(&lines) && !is_aligned {
        cells.doubtful_lines = rows.iter().map(|line| line.number).collect();
    }
    if columns[0].header.start > 0 {
        for row in &mut cells.rows {
            row.cells[0] = remove_unit_mark(row.cells[0]);
        }
    }
    Table {
        names: columns.into_iter().map(|column| column.name).collect(),
        rows: cells.rows,
        doubtful_lines: cells.doubtful_lines,
        has_clear_columns: is_clear,
        continuing_lines: continuing.iter().map(|line| line.number).collect(),
        aligned_words,
    }
}

fn add_rest_of_names(columns: &mut [Column], line: &Line) {
    for word in line.words() {
        if let Some(column) = columns.iter_mut().find(|column| column.header.start == word.start) {
            column.name = format!("{} {}", column.name, line.slice(word.start, word.end));
        }
    }
}

fn remove_unit_mark(value: &str) -> &str {
    let name = value.strip_prefix(UNIT_MARKS).and_then(|rest| rest.strip_prefix(' '));
    name.map_or(value, str::trim_start)
}
