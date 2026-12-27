//! Lines as the terminal shows them, and the words in them.

use std::borrow::Cow;
use std::iter::Peekable;
use std::str::Chars;

use crate::number::NO_BREAK_SPACES;

const TAB_WIDTH: usize = 8;
const ESCAPE: char = '\u{1b}';
const BELL: char = '\u{7}';
/// Ceph and Podman write these after a space: `9.1 GiB`. A lone `B` is not here: it can be a value.
const SPACED_UNITS: [&str; 12] = ["kB", "KB", "MB", "GB", "TB", "PB", "KiB", "kiB", "MiB", "GiB", "TiB", "PiB"];
/// `ss` writes its last two names without a space between them.
const NAMES_TOGETHER: &str = "Address:PortProcess";
const LAST_OF_THEM: &str = "Process";
/// Fills the positions after the first one of a character that takes several.
const FILLER: char = '\0';
/// Characters that take two positions in a terminal: CJK, Hangul, full width forms and emoji.
const WIDE_RANGES: [(char, char); 6] = [
    ('\u{1100}', '\u{115f}'),
    ('\u{2e80}', '\u{a4cf}'),
    ('\u{ac00}', '\u{d7a3}'),
    ('\u{f900}', '\u{faff}'),
    ('\u{ff00}', '\u{ff60}'),
    ('\u{1f300}', '\u{3fffd}'),
];

/// Commands do not agree on this: `docker` counts the characters, `df` the positions of the terminal
/// and `lsof` the bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Measure {
    Characters,
    Positions,
    Bytes,
}

/// A run of characters without spaces. `end` is the position after the last one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Word {
    pub start: usize,
    pub end: usize,
}

impl Word {
    pub fn overlaps(self, other: Word) -> bool {
        self.start < other.end && other.start < self.end
    }
}

/// One line of input, as the terminal shows it: with tabs as spaces. Columns are found by position.
#[derive(Debug)]
pub struct Line<'a> {
    pub number: usize,
    source: &'a str,
    text: Cow<'a, str>,
    /// `None` if each byte of the text is one position, as in most lines.
    placed: Option<Placed>,
}

/// What is in each position of a line.
#[derive(Debug)]
struct Placed {
    chars: Vec<char>,
    /// The byte of the text where each position starts, and the length of the text at the end.
    offsets: Vec<usize>,
}

impl<'a> Line<'a> {
    fn new(number: usize, source: &'a str, measure: Measure) -> Line<'a> {
        // Windows programs can write a byte order mark, which nobody sees.
        let source = source.trim_start_matches('\u{feff}');
        let text = source.trim_end();
        if text.is_ascii() && !text.contains('\t') {
            return Line { number, source, text: Cow::Borrowed(text), placed: None };
        }
        let (text, placed) = place(text, measure);
        Line { number, source, text: Cow::Owned(text), placed: Some(placed) }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// How many positions the line takes.
    pub fn len(&self) -> usize {
        self.placed.as_ref().map_or(self.text.len(), |placed| placed.chars.len())
    }

    pub fn has_tabs(&self) -> bool {
        self.source.contains('\t')
    }

    pub fn starts_with_tab(&self) -> bool {
        self.source.starts_with('\t')
    }

    /// The text between tabs, if the line has any.
    pub fn tabbed_cells(&self) -> Option<Vec<&'a str>> {
        self.has_tabs().then(|| self.source.split('\t').map(str::trim).collect())
    }

    pub fn is_blank(&self) -> bool {
        self.text.trim_start().is_empty()
    }

    pub fn char_at(&self, position: usize) -> Option<char> {
        match &self.placed {
            None => self.text.as_bytes().get(position).map(|byte| char::from(*byte)),
            Some(placed) => placed.chars.get(position).copied(),
        }
    }

    pub fn is_filled(&self, position: usize) -> bool {
        self.char_at(position).is_some_and(|c| !c.is_whitespace() || self.is_inside_quantity(position))
    }

    /// True for the no-break space of `1 024` and the space of `9.1 GiB`.
    fn is_inside_quantity(&self, position: usize) -> bool {
        let is_digit = |position: usize| self.char_at(position).is_some_and(|c| c.is_ascii_digit());
        if position == 0 || !is_digit(position - 1) {
            return false;
        }
        match self.char_at(position) {
            Some(' ') => self.has_unit_at(position + 1),
            Some(space) => NO_BREAK_SPACES.contains(&space) && is_digit(position + 1),
            None => false,
        }
    }

    fn has_unit_at(&self, start: usize) -> bool {
        let is_end = |position: usize| self.char_at(position).map_or(true, char::is_whitespace);
        SPACED_UNITS.iter().any(|unit| {
            let mut letters = unit.chars().enumerate();
            letters.all(|(index, letter)| self.char_at(start + index) == Some(letter)) && is_end(start + unit.len())
        })
    }

    pub fn words(&self) -> Vec<Word> {
        let mut words = Vec::new();
        let mut start = None;
        for position in 0..=self.len() {
            match (start, self.is_filled(position)) {
                (None, true) => start = Some(position),
                (Some(first), false) => {
                    words.push(Word { start: first, end: position });
                    start = None;
                }
                _ => {}
            }
        }
        if self.text.ends_with(NAMES_TOGETHER) {
            let start = self.len() - LAST_OF_THEM.len();
            words.last_mut().expect("the line has text").end = start;
            words.push(Word { start, end: self.len() });
        }
        words
    }

    /// The text between two positions, without the spaces around it.
    pub fn slice(&self, start: usize, end: usize) -> &str {
        let end = end.min(self.len());
        let start = start.min(end);
        let bytes = match &self.placed {
            None => start..end,
            Some(placed) => placed.offsets[start]..placed.offsets[end],
        };
        self.text[bytes].trim()
    }
}

/// Splits the input into lines.
pub fn read_lines(input: &str, measure: Measure) -> Vec<Line<'_>> {
    input.split('\n').enumerate().map(|(index, text)| Line::new(index + 1, text, measure)).collect()
}

/// Removes colour and cursor codes, such as `ESC [ 3 1 m`, and the address of a link.
pub fn remove_escapes(input: &str) -> Cow<'_, str> {
    if !input.contains(ESCAPE) {
        return Cow::Borrowed(input);
    }
    let mut output = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c != ESCAPE {
            output.push(c);
            continue;
        }
        match chars.next_if(|c| matches!(c, '[' | ']' | '(')) {
            // The code ends at its first letter.
            Some('[') => {
                chars.by_ref().find(char::is_ascii_alphabetic);
            }
            Some(']') => skip_link(&mut chars),
            // `ESC ( B`, from `tput sgr0`.
            Some(_) => {
                chars.next();
            }
            None => {}
        }
    }
    Cow::Owned(output)
}

/// `ESC ] 8 ; ; address` ends with a bell or with `ESC \`. One that is not finished ends with its line.
fn skip_link(chars: &mut Peekable<Chars>) {
    while let Some(c) = chars.next_if(|c| *c != '\n') {
        if c == BELL {
            return;
        }
        if c == ESCAPE {
            chars.next_if_eq(&'\\');
            return;
        }
    }
}

fn positions(c: char, measure: Measure) -> usize {
    match measure {
        Measure::Characters => 1,
        Measure::Positions if is_wide(c) => 2,
        Measure::Positions => 1,
        Measure::Bytes => c.len_utf8(),
    }
}

/// The positions that a text takes in a terminal.
pub fn width(text: &str) -> usize {
    text.chars().map(|c| if is_wide(c) { 2 } else { 1 }).sum()
}

fn is_wide(c: char) -> bool {
    WIDE_RANGES.iter().any(|(first, last)| (*first..=*last).contains(&c))
}

/// Turns tabs into spaces, and puts each character in its position.
fn place(source: &str, measure: Measure) -> (String, Placed) {
    let mut text = String::with_capacity(source.len());
    let mut placed = Placed { chars: Vec::with_capacity(source.len()), offsets: Vec::with_capacity(source.len() + 1) };
    for c in source.chars() {
        if c == '\t' {
            let next_stop = (placed.chars.len() / TAB_WIDTH + 1) * TAB_WIDTH;
            for _ in placed.chars.len()..next_stop {
                placed.push(' ', text.len());
                text.push(' ');
            }
            continue;
        }
        placed.push(c, text.len());
        text.push(c);
        for _ in 1..positions(c, measure) {
            placed.push(FILLER, text.len());
        }
    }
    placed.offsets.push(text.len());
    (text, placed)
}

impl Placed {
    fn push(&mut self, c: char, offset: usize) {
        self.chars.push(c);
        self.offsets.push(offset);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_know_their_position() {
        let line = &read_lines("  PID TTY", Measure::Characters)[0];
        assert_eq!(line.words(), [Word { start: 2, end: 5 }, Word { start: 6, end: 9 }]);
    }

    #[test]
    fn colours_do_not_move_the_columns() {
        assert_eq!(remove_escapes("\u{1b}[1;32mUp\u{1b}[0m 3"), "Up 3");
    }

    #[test]
    fn a_link_without_an_end_only_loses_its_line() {
        assert_eq!(remove_escapes("web \u{1b}]8;;https://exam\ndb"), "web \ndb");
    }

    #[test]
    fn a_wide_character_can_take_two_positions() {
        let line = &read_lines("日本 x", Measure::Positions)[0];
        assert_eq!(line.words()[1].start, 5);
        assert_eq!(line.slice(0, 4), "日本");
    }

    #[test]
    fn a_no_break_space_only_joins_digits() {
        let line = &read_lines("1\u{202f}024\u{a0}kB", Measure::Characters)[0];
        assert_eq!(line.words(), [Word { start: 0, end: 5 }, Word { start: 6, end: 8 }]);
    }

    #[test]
    fn a_size_with_a_space_is_one_word() {
        let line = &read_lines("hdd 9.1 GiB 3 GBs", Measure::Characters)[0];
        let words: Vec<&str> = line.words().iter().map(|word| line.slice(word.start, word.end)).collect();
        assert_eq!(words, ["hdd", "9.1 GiB", "3", "GBs"]);
    }

    #[test]
    fn a_tab_reaches_the_next_stop() {
        assert_eq!(read_lines("ab\tc", Measure::Characters)[0].words()[1], Word { start: 8, end: 9 });
    }
}
