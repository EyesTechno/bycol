//! Finds where each column starts and ends, from the header and from the rows under it.

use crate::spaced::{is_wide_gap, spaced_names};
use crate::text::{Line, Word};

/// The first rows are enough to find the columns of a long table.
pub const SAMPLE_ROWS: usize = 5000;
/// With fewer rows than this, values that are not under their header can be a coincidence.
const MIN_ROWS_TO_MOVE: usize = 10;
/// Some headers are written as a comment: `# Time  UID  PID`.
const COMMENT_MARK: &str = "#";
/// Names whose words are often over separate values, or over none.
const KNOWN_NAMES: [&str; 9] = [
    "Last sample",
    "Freq Skew",
    "Local Address",
    "Foreign Address",
    "Local Address:Port",
    "Peer Address:Port",
    "MEM USAGE",
    "NET I/O",
    "BLOCK I/O",
];

/// `Mounted on`, `Monté sur`, `Sys. de fichiers`: these are always between or after the other words of a name.
const JOINING_WORDS: [&str; 8] = ["on", "de", "sur", "auf", "en", "su", "di", "em"];
/// These are never the second word of a name. The dates of some languages move the values of
/// `ps` on macOS, and one long number is enough when there is a single row. `Send-Q Local Address:Port` of `ss`
/// is over `0            0.0.0.0:5076`.
const OWN_COLUMN_NAMES: [&str; 6] = ["COMMAND", "CMD", "TTY", "START", "Local", "Peer"];
/// The last columns of `lsof`, where `NODE NAME` is not one name.
const LSOF_NAMES: [&str; 3] = ["SIZE/OFF", "NODE", "NAME"];
/// `ceph osd tree` writes `    host node-1` in this column. In `lsblk -o TYPE,NAME` they are two.
const CEPH_NAME: &str = "TYPE NAME";
const ONLY_IN_CEPH: &str = "REWEIGHT";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Right,
    /// The values follow neither side of the header.
    Loose,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column {
    pub name: String,
    pub header: Word,
    pub align: Align,
    /// The values of the column are between these two positions, unless a long value pushed them.
    pub start: usize,
    pub end: usize,
}

pub struct Layout {
    pub columns: Vec<Column>,
    /// False if the rows do not tell where a name ends and the next one starts.
    pub is_clear: bool,
}

pub fn find_layout(header: &Line, rows: &[&Line]) -> Layout {
    let rows = &rows[..rows.len().min(SAMPLE_ROWS)];
    let row_words: Vec<Vec<Word>> = rows.iter().map(|row| row.words()).collect();
    let (mut names, is_clear) = header_names(header, rows, &row_words);
    if let Some(unnamed) = unnamed_first_column(&names, &row_words) {
        names.insert(0, unnamed);
    }
    let aligns: Vec<Align> = names.iter().map(|name| alignment(name, &row_words)).collect();
    let cuts: Vec<usize> = (1..names.len())
        .map(|next| find_cut((names[next - 1], aligns[next - 1]), (names[next], aligns[next]), rows))
        .collect();
    let columns = (0..names.len())
        .map(|index| Column {
            name: header.slice(names[index].start, names[index].end).to_string(),
            header: names[index],
            align: aligns[index],
            start: if index == 0 { 0 } else { cuts[index - 1] },
            end: cuts.get(index).copied().unwrap_or(usize::MAX),
        })
        .collect();
    Layout { columns, is_clear }
}

/// What the rows say about two words of the header with one space between them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Evidence {
    SameName,
    Separate,
    Unknown,
}

/// Joins the words of the header that form one name, such as `CONTAINER ID`. The answer is false if
/// the rows do not tell for some of them.
fn header_names(header: &Line, rows: &[&Line], row_words: &[Vec<Word>]) -> (Vec<Word>, bool) {
    let mut words = header.words();
    if words.len() > 1 && header.slice(words[0].start, words[0].end) == COMMENT_MARK {
        words.remove(0);
    }
    if let Some(names) = spaced_names(header, &words, rows, row_words) {
        return (names, true);
    }
    let evidence: Vec<Evidence> =
        words.windows(2).map(|pair| compare_words(header, pair[0], pair[1], rows, row_words)).collect();
    // In `CHART VERSION APP VERSION` over `1.3.2         v0.20.0`, the second name tells about the first one.
    let text_of = |word: Word| header.slice(word.start, word.end);
    let has_same_second_word = |index: usize| {
        let mut others = (0..evidence.len()).filter(|other| evidence[*other] == Evidence::SameName);
        others.any(|other| text_of(words[other + 1]) == text_of(words[index]))
    };
    let has_tight_columns = words
        .windows(2)
        .zip(&evidence)
        .any(|(pair, evidence)| *evidence == Evidence::Separate && !is_wide_gap(pair[0], pair[1]));
    let mut names: Vec<Word> = Vec::new();
    for (index, word) in words.iter().enumerate() {
        let is_same_name = index > 0
            && match evidence[index - 1] {
                Evidence::SameName => true,
                Evidence::Separate => false,
                Evidence::Unknown => {
                    let is_lowercase = header.char_at(word.start).is_some_and(char::is_lowercase);
                    !has_tight_columns || is_lowercase || has_same_second_word(index)
                }
            };
        match names.last_mut() {
            Some(last) if is_same_name => last.end = word.end,
            _ => names.push(*word),
        }
    }
    (names, !evidence.contains(&Evidence::Unknown))
}

/// `CONTAINER ID` is one column and `%CPU %MEM` are two. Only the values below can tell.
fn compare_words(header: &Line, left: Word, right: Word, rows: &[&Line], row_words: &[Vec<Word>]) -> Evidence {
    let name = header.slice(right.start, right.end);
    let has_own_column =
        OWN_COLUMN_NAMES.contains(&name) || (LSOF_NAMES.contains(&name) && header.text().contains(LSOF_NAMES[0]));
    if is_wide_gap(left, right) || has_own_column {
        return Evidence::Separate;
    }
    if is_known_name(header, left, right) || is_percentage_name(header, left, row_words) {
        return Evidence::SameName;
    }
    let mut joined = 0;
    let mut separate = 0;
    for (row, words) in rows.iter().zip(row_words) {
        // `w` writes the values of its last columns one position after the header.
        let has_value_on_the_right = words.iter().any(|word| word.start.abs_diff(right.start) <= 1);
        if has_value_on_the_right || (!row.is_filled(left.end) && words.iter().any(|word| word.overlaps(right))) {
            separate += 1;
        } else if row.is_filled(left.end) {
            joined += 1;
        }
    }
    match (joined, separate) {
        (0, 0) => Evidence::Unknown,
        _ if joined > separate => Evidence::SameName,
        _ => Evidence::Separate,
    }
}

/// True for two words that are one name in any table.
fn is_known_name(header: &Line, left: Word, right: Word) -> bool {
    // `CPU %` and `MEM USAGE / LIMIT`: a symbol alone is not a name.
    let is_symbol = |word: Word| header.slice(word.start, word.end).chars().all(|c| c.is_ascii_punctuation());
    let is_joining = |word: Word| JOINING_WORDS.contains(&header.slice(word.start, word.end));
    let name = header.slice(left.start, right.end);
    let is_known = KNOWN_NAMES.contains(&name) || (name == CEPH_NAME && header.text().contains(ONLY_IN_CEPH));
    is_known || [left, right].into_iter().any(|word| is_symbol(word) || is_joining(word))
}

/// The names of a header where each word is a name, except in the names that are known.
pub fn fixed_names(header: &Line) -> Vec<Word> {
    let mut names: Vec<Word> = Vec::new();
    let mut previous: Option<Word> = None;
    for word in header.words() {
        let is_same_name =
            previous.is_some_and(|previous| !is_wide_gap(previous, word) && is_known_name(header, previous, word));
        match names.last_mut() {
            Some(last) if is_same_name => last.end = word.end,
            _ => names.push(word),
        }
        previous = Some(word);
    }
    names
}

/// `%RAW USED` over `28.40`: the values are only under the second word, but the name starts in the first.
fn is_percentage_name(header: &Line, left: Word, row_words: &[Vec<Word>]) -> bool {
    let has_value = |words: &Vec<Word>| words.iter().any(|word| word.overlaps(left));
    header.char_at(left.start) == Some('%') && !row_words.iter().any(has_value)
}

/// `free` and others leave the first column without a name.
fn unnamed_first_column(names: &[Word], row_words: &[Vec<Word>]) -> Option<Word> {
    let first = names.first()?;
    let rows_with_label = row_words
        .iter()
        .filter(|words| words.len() > 1 && words[0].end < first.start && words.iter().any(|w| w.end == first.end))
        .count();
    let is_unnamed = first.start > 0 && rows_with_label * 2 > row_words.len();
    is_unnamed.then_some(Word { start: 0, end: 0 })
}

fn alignment(name: &Word, row_words: &[Vec<Word>]) -> Align {
    if name.start == name.end {
        return Align::Left;
    }
    let mut filled = 0;
    let mut left = 0;
    let mut right = 0;
    for words in row_words {
        filled += usize::from(words.iter().any(|word| word.overlaps(*name)));
        left += usize::from(words.iter().any(|word| word.start == name.start));
        right += usize::from(words.iter().any(|word| word.end == name.end));
    }
    if left.max(right) * 2 < filled {
        return Align::Loose;
    }
    if left >= right {
        Align::Left
    } else {
        Align::Right
    }
}

/// The position where one column ends and the next one starts.
fn find_cut(previous: (Word, Align), next: (Word, Align), rows: &[&Line]) -> usize {
    if next.1 == Align::Left {
        return next.0.start;
    }
    let has_free_position = (previous.0.end..next.0.start)
        .any(|position| rows.iter().filter(|row| row.is_filled(position)).count() * 2 <= rows.len());
    if !has_free_position {
        if let Some(cut) = find_cut_under(previous.0, rows) {
            return cut;
        }
    }
    // When most rows cross the space between the headers, all of them are moved to the right.
    let are_moved = !has_free_position && rows.len() >= MIN_ROWS_TO_MOVE;
    let to = if !are_moved { next.0.start } else { next.0.end };
    let gaps = least_used_runs(previous.0.end, to, rows);
    // The values of a right-aligned column end at once, and the next ones can have several words.
    let gap = match previous.1 {
        Align::Right => gaps.first(),
        _ => gaps.iter().max_by_key(|gap| gap.end - gap.start),
    };
    gap.map_or(next.0.start, |gap| gap.end)
}

/// The end of the last two spaces that all the rows have under a name, after some value. In `chronyc sources`,
/// `LastRx Last sample` is over `135  -1048us`, and the second value starts before its name.
fn find_cut_under(name: Word, rows: &[&Line]) -> Option<usize> {
    let is_free = |position: usize| !rows.iter().any(|row| row.is_filled(position));
    let cut = (name.start + 2..=name.end).rev().find(|end| is_free(end - 1) && is_free(end - 2))?;
    let is_after_a_value = !(name.start..cut).all(is_free);
    is_after_a_value.then_some(cut)
}

/// The runs of positions between two headers that fewest rows use.
fn least_used_runs(from: usize, to: usize, rows: &[&Line]) -> Vec<Word> {
    let used: Vec<usize> =
        (from..to).map(|position| rows.iter().filter(|row| row.is_filled(position)).count()).collect();
    let least = used.iter().min().copied().unwrap_or(0);
    let mut runs: Vec<Word> = Vec::new();
    for (position, _) in (from..to).zip(&used).filter(|(_, count)| **count == least) {
        match runs.last_mut() {
            Some(run) if run.end == position => run.end += 1,
            _ => runs.push(Word { start: position, end: position + 1 }),
        }
    }
    runs
}
