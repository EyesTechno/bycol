//! Turns the output of a command into tables.

use crate::cells::{count_aligned_words, split_rows};
use crate::even::{has_aligning_spaces, has_only_numeric_rows, is_collapsed, split_evenly, EvenTable};
use crate::layout::{find_layout, Layout};
use crate::names::has_all_names;
use crate::ruled::{
    find_ruled_header, find_underline, is_border_rule, is_rule, split_bordered, split_tabbed, underlined_columns,
    RuledTable,
};
use crate::text::{read_lines, Line, Measure, Word};

/// Some commands print a title before the header, such as `route`, `w` and `vmstat`.
const MAX_TITLE_LINES: usize = 3;
/// `Active routing sockets`: a title between two tables is a sentence.
const MIN_TITLE_WORDS: usize = 3;
/// The share of the words of a header that must be over values to prefer it to the first line.
const MIN_SHARE_OVER_VALUES: f64 = 0.75;
/// `iostat` on macOS prints its header again after 20 rows.
const SAMPLE_NUMBER_ROWS: usize = 10;
/// Lines that are enough to choose how to count positions.
const MEASURED_LINES: usize = 2000;
/// Rows that are enough to tell a title from a header.
const SAMPLE_ROWS: usize = 50;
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
    let first_table = sections.iter().position(|section| section.len() > 1 && !is_summary(section));
    // A single line followed by a blank one is a title, unless there is nothing else.
    let first = first_table.or_else(|| sections.iter().position(|section| section.len() > 1)).unwrap_or(0);
    let Some(section) = sections.get(first) else {
        return found;
    };
    let (title, table) = section.split_at(find_header(section));
    // `vmstat 1` prints its title again from time to time. A table with borders repeats its lines, too.
    let is_title = |line: &Line| !is_border_rule(line) && title.iter().any(|other| other.text() == line.text());
    let header = &table[0];
    let mut parts = split_at_headers(table, header).into_iter();
    let mut lines: Vec<&Line> = parts.next().into_iter().flatten().filter(|line| !is_title(line)).collect();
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

/// True for lines such as `Tasks: 5 total` or `Disk /dev/sda: 100 GiB`, which `top` and `fdisk -l` print
/// before the table. `iostat` has a name like that too, `avg-cpu:`, but its values are under their names.
fn is_summary(section: &[Line]) -> bool {
    let header = find_header(section);
    section[header].text().contains(": ") && share_over_values(section, header) < MIN_SHARE_OVER_VALUES
}

/// The first line, unless one of the next ones looks more like a header: it has no digits, its
/// words are over the values below it, and the first line is short or has digits, as titles do.
fn find_header(lines: &[Line]) -> usize {
    if let Some(header) = find_ruled_header(lines) {
        return header;
    }
    let is_title = names_groups(&lines[0]) || lines[0].text().ends_with(':');
    if is_title && lines.len() > 1 {
        return 1;
    }
    if let Some(header) = find_header_of_numbers(lines) {
        return header;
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

/// `iostat` on macOS has a header of two lines, `disk0  cpu  load average` and `KB/t  tps  MB/s  us`:
/// the names are in the one with as many words as numbers in each row.
fn find_header_of_numbers(lines: &[Line]) -> Option<usize> {
    let last = (MAX_TITLE_LINES + 1).min(lines.len());
    let has_numbers_below = |index: &usize| {
        let sample: Vec<&Line> = lines[*index..].iter().take(SAMPLE_NUMBER_ROWS).collect();
        has_only_numeric_rows(&sample)
    };
    let header = (1..last).find(has_numbers_below)?;
    let has_names = !lines[header].text().trim_start().starts_with(|c: char| c.is_ascii_digit());
    (has_names && !has_numbers_below(&0)).then_some(header)
}

/// `procs -----memory---- ---swap--`: the header of `vmstat` is in the next line.
fn names_groups(line: &Line) -> bool {
    line.text()
        .split_whitespace()
        .any(|word| word.starts_with('-') && word.ends_with('-') && !word.trim_matches('-').is_empty())
}

fn has_digits(line: &Line) -> bool {
    line.text().bytes().any(|byte| byte.is_ascii_digit())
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
    let first_row = underline.as_ref().map_or(1, |(header_lines, _)| header_lines + 1);
    // Some commands print the header again from time to time.
    let is_header = |line: &Line| lines[..first_row].iter().any(|top| top.text() == line.text());
    let is_row = |line: &&Line| !is_header(line) && !is_rule(line);
    // `ss -i` writes the details of each socket under it.
    let is_continuing = |line: &&Line| line.starts_with_tab() && !header.has_tabs();
    let (continuing, rows): (Vec<&Line>, Vec<&Line>) =
        lines[first_row..].iter().copied().filter(is_row).partition(is_continuing);
    // Over dashes, names as long as their columns have one space between them also when nothing is lost.
    let is_aligned = underline.is_some() && rows.iter().any(|row| has_aligning_spaces(row));
    let Layout { columns, is_clear } = match underline {
        Some((header_lines, marks)) => {
            Layout { columns: underlined_columns(&lines[..header_lines], &marks, &rows), is_clear: true }
        }
        None => find_layout(header, &rows),
    };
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

fn remove_unit_mark(value: &str) -> &str {
    let name = value.strip_prefix(UNIT_MARKS).and_then(|rest| rest.strip_prefix(' '));
    name.map_or(value, str::trim_start)
}
