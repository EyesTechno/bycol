//! Finds which line has the names of the columns.

use crate::even::{has_aligning_spaces, has_only_numeric_rows};
use crate::ruled::{find_ruled_header, is_rule};
use crate::spaced::join_words;
use crate::text::{Line, Word};

/// Some commands print a title before the header, such as `route`, `w` and `vmstat`. `nodetool status`
/// prints four lines.
pub const MAX_TITLE_LINES: usize = 4;
/// The share of the words of a header that must be over values to prefer it to the first line.
const MIN_SHARE_OVER_VALUES: f64 = 0.75;
/// A title is one text, so it does not have this many with two spaces between them.
const MIN_NAMES: usize = 3;
/// `iostat` on macOS prints its header again after 20 rows.
const SAMPLE_NUMBER_ROWS: usize = 10;
/// Rows that are enough to tell a title from a header.
pub const SAMPLE_ROWS: usize = 50;
const FILE_MODE_CHARS: &str = "-rwxsStT";
/// `Retrieving clusters...`: what a command says while it works.
const PROGRESS_ENDS: [&str; 2] = ["...", "…"];

/// The first line, unless one of the next ones looks more like a header: it has no digits, its
/// words are over the values below it, and the first line is short or has digits, as titles do.
pub fn find_header(lines: &[Line]) -> usize {
    if let Some(header) = find_ruled_header(lines) {
        return header;
    }
    if lines.len() > 1 && names_groups(&lines[0]) {
        return 1;
    }
    if lines.len() > 1 && is_title(&lines[0]) {
        return 1 + find_header(&lines[1..]);
    }
    if let Some(header) = find_header_over_rule(lines).or_else(|| find_header_of_numbers(lines)) {
        return header;
    }
    let mut header = 0;
    let mut best_share = share_over_values(lines, 0).max(share_of_spaced_names(lines));
    for index in 1..lines.len().min(MAX_TITLE_LINES + 1) {
        let share = share_over_values(lines, index);
        let follows_a_title = has_digits(&lines[header]) || lines[header].words().len() < lines[index].words().len();
        // `Status=Up/Down` starts where the values do only because all the lines start there.
        let has_several_words = lines[index].words().len() > 1;
        let is_header = has_several_words && !has_digits(&lines[index]) && share >= MIN_SHARE_OVER_VALUES;
        if is_header && follows_a_title && share > best_share {
            header = index;
            best_share = share;
        }
    }
    header
}

pub fn is_title(line: &Line) -> bool {
    let is_progress = PROGRESS_ENDS.iter().any(|end| line.text().trim_end().ends_with(end));
    line.text().ends_with(':') || (is_progress && !has_aligning_spaces(line))
}

/// True for lines such as `Tasks: 5 total` or `Disk /dev/sda: 100 GiB`, which `top` and `fdisk -l` print
/// before the table. `iostat` has a name like that too, `avg-cpu:`, but its values are under their names.
pub fn is_summary(section: &[Line]) -> bool {
    let header = find_header(section);
    section[header].text().contains(": ") && share_over_values(section, header) < MIN_SHARE_OVER_VALUES
}

/// True if the second line has the rest of some names, as `cilium endpoint list` prints `ENFORCEMENT` under
/// `POLICY (ingress)`: only words in capitals, each one where a name starts, and none under the first name.
pub fn has_rest_of_names(lines: &[&Line]) -> bool {
    let [header, second, third, ..] = lines else { return false };
    let names = join_words(&header.words());
    let words = second.words();
    let is_over_names = words.iter().all(|word| names.iter().skip(1).any(|name| name.start == word.start));
    let is_in_capitals = second.text().chars().all(|c| c.is_uppercase() || c == ' ');
    let has_first_value = third.words().first().is_some_and(|word| word.start == names[0].start);
    // The same word in another row is a value, such as `READY`.
    let is_value = |word: &Word| {
        let text = second.slice(word.start, word.end);
        lines[2..].iter().any(|row| row.slice(word.start, word.end) == text)
    };
    !words.is_empty() && is_over_names && is_in_capitals && has_first_value && !words.iter().any(is_value)
}

/// `chronyc sources` has a line from side to side under its names. One under a title is as long as the title.
fn find_header_over_rule(lines: &[Line]) -> Option<usize> {
    let has_names = |index: &usize| has_aligning_spaces(&lines[*index]) && is_rule(&lines[index + 1]);
    (0..lines.len().saturating_sub(1).min(MAX_TITLE_LINES + 1)).find(has_names)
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
pub fn names_groups(line: &Line) -> bool {
    // `-rw-r-----` is a value of `ls -l`.
    let is_file_mode = |word: &str| word.trim_matches('-').chars().all(|c| FILE_MODE_CHARS.contains(c));
    line.text().split_whitespace().any(|word| word.starts_with('-') && word.ends_with('-') && !is_file_mode(word))
}

pub fn has_digits(line: &Line) -> bool {
    line.text().bytes().any(|byte| byte.is_ascii_digit())
}

/// The share of the words of a line that start or end where the values of the next lines do.
pub fn share_over_values(lines: &[Line], index: usize) -> f64 {
    share_of_words(&lines[index].words(), &lines[index + 1..])
}

/// The same for the names of the first line, if there are two spaces between them: the second word of
/// `APPLIES TO` is not over a value.
fn share_of_spaced_names(lines: &[Line]) -> f64 {
    let names = join_words(&lines[0].words());
    if names.len() < MIN_NAMES {
        return 0.0;
    }
    share_of_words(&names, &lines[1..])
}

fn share_of_words(words: &[Word], next_lines: &[Line]) -> f64 {
    let sample: Vec<Vec<Word>> = next_lines.iter().take(SAMPLE_ROWS).map(Line::words).collect();
    if sample.is_empty() || words.is_empty() {
        return 0.0;
    }
    let is_over_value = |word: &&Word| {
        let matches = sample.iter().filter(|row| row.iter().any(|v| v.start == word.start || v.end == word.end));
        matches.count() * 2 >= sample.len()
    };
    words.iter().filter(is_over_value).count() as f64 / words.len() as f64
}
