//! Lines as the terminal shows them, and the words in them.

use crate::number::NO_BREAK_SPACES;

const TAB_WIDTH: usize = 8;
const ESCAPE: char = '\u{1b}';
/// Fills the second position of a wide character.
const WIDE_FILLER: char = '\0';
/// Characters that take two positions in a terminal: CJK, Hangul, full width forms and emoji.
const WIDE_RANGES: [(char, char); 6] = [
    ('\u{1100}', '\u{115f}'),
    ('\u{2e80}', '\u{a4cf}'),
    ('\u{ac00}', '\u{d7a3}'),
    ('\u{f900}', '\u{faff}'),
    ('\u{ff00}', '\u{ff60}'),
    ('\u{1f300}', '\u{3fffd}'),
];

/// Commands do not agree on this: `df` counts the positions of the terminal and `docker` the characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Measure {
    Characters,
    Positions,
}

/// A run of characters without spaces. `end` is the position after the last one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Word {
    pub start: usize,
    pub end: usize,
}

/// One line of input. Columns are found by position, so it is kept as characters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub number: usize,
    pub chars: Vec<char>,
    /// The text between tabs, if the line has any.
    pub tabbed: Option<Vec<String>>,
}

impl Line {
    pub fn is_blank(&self) -> bool {
        self.chars.iter().all(|c| c.is_whitespace())
    }

    pub fn is_filled(&self, position: usize) -> bool {
        self.chars.get(position).is_some_and(|c| !c.is_whitespace() || self.is_inside_number(position))
    }

    /// True for the no-break space of `1 024`.
    fn is_inside_number(&self, position: usize) -> bool {
        let is_digit = |position: usize| self.chars.get(position).is_some_and(char::is_ascii_digit);
        NO_BREAK_SPACES.contains(&self.chars[position])
            && position > 0
            && is_digit(position - 1)
            && is_digit(position + 1)
    }

    pub fn words(&self) -> Vec<Word> {
        let mut words = Vec::new();
        let mut start = None;
        for position in 0..=self.chars.len() {
            match (start, self.is_filled(position)) {
                (None, true) => start = Some(position),
                (Some(first), false) => {
                    words.push(Word { start: first, end: position });
                    start = None;
                }
                _ => {}
            }
        }
        words
    }

    /// The text between two positions, without the spaces around it.
    pub fn slice(&self, start: usize, end: usize) -> String {
        let end = end.min(self.chars.len());
        let start = start.min(end);
        let text: String = self.chars[start..end].iter().filter(|c| **c != WIDE_FILLER).collect();
        text.trim().to_string()
    }
}

/// Splits the input into lines, with tabs as spaces.
pub fn read_lines(input: &str, measure: Measure) -> Vec<Line> {
    input
        .split('\n')
        .enumerate()
        .map(|(index, text)| Line {
            number: index + 1,
            chars: place(text.trim_end(), measure),
            tabbed: text.contains('\t').then(|| text.split('\t').map(|cell| cell.trim().to_string()).collect()),
        })
        .collect()
}

/// Removes colour and cursor codes, such as `ESC [ 3 1 m`.
pub fn remove_escapes(input: &str) -> String {
    if !input.contains(ESCAPE) {
        return input.to_string();
    }
    let mut output = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c != ESCAPE {
            output.push(c);
            continue;
        }
        if chars.next_if_eq(&'[').is_some() {
            // The code ends at its first letter.
            for code in chars.by_ref() {
                if code.is_ascii_alphabetic() {
                    break;
                }
            }
        }
    }
    output
}

pub fn has_wide_characters(input: &str) -> bool {
    input.chars().any(is_wide)
}

fn is_wide(c: char) -> bool {
    WIDE_RANGES.iter().any(|(first, last)| (*first..=*last).contains(&c))
}

/// Puts each character in its position.
fn place(text: &str, measure: Measure) -> Vec<char> {
    let mut chars = Vec::with_capacity(text.len());
    for c in text.chars() {
        if c == '\t' {
            let next_stop = (chars.len() / TAB_WIDTH + 1) * TAB_WIDTH;
            chars.resize(next_stop, ' ');
            continue;
        }
        chars.push(c);
        if measure == Measure::Positions && is_wide(c) {
            chars.push(WIDE_FILLER);
        }
    }
    chars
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
    fn a_tab_reaches_the_next_stop() {
        assert_eq!(read_lines("ab\tc", Measure::Characters)[0].words()[1], Word { start: 8, end: 9 });
    }
}
