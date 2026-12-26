//! Reads numbers as each language writes them: `1.8` and `1,8`, `1,024` and `1.024` and `1 024`.

const POINT: char = '.';
const COMMA: char = ',';
const DIGITS_IN_GROUP: usize = 3;
/// French and Russian write them between groups of digits. They do not separate two values.
pub const NO_BREAK_SPACES: [char; 2] = ['\u{a0}', '\u{202f}'];

/// What some numbers say about the mark before their decimals.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecimalMark {
    Point,
    Comma,
    /// No number tells: `15`, `1,024`.
    Unknown,
    /// Some numbers use one mark and some the other.
    Mixed,
}

/// `1,024` alone can be two numbers, but not next to `1,8`: all the values are written the same way.
pub fn find_decimal_mark<'a>(values: impl Iterator<Item = &'a str>) -> DecimalMark {
    let mut found = DecimalMark::Unknown;
    for value in values {
        let mark = own_mark(split_number(value).0);
        if found == DecimalMark::Unknown {
            found = mark;
        } else if mark != DecimalMark::Unknown && mark != found {
            return DecimalMark::Mixed;
        }
    }
    found
}

pub fn is_in_number(c: char) -> bool {
    c.is_ascii_digit() || "+-.,".contains(c) || NO_BREAK_SPACES.contains(&c)
}

/// Separates `1,8` from `T` in `1,8T`.
pub fn split_number(text: &str) -> (&str, &str) {
    let end = text.find(|c| !is_in_number(c)).unwrap_or(text.len());
    text.split_at(end)
}

/// Reads a number whose neighbours have this decimal mark. `None` if it can be two numbers.
pub fn read_number(text: &str, neighbours: DecimalMark) -> Option<f64> {
    let text = text.replace(NO_BREAK_SPACES, "");
    let mark = match (own_mark(&text), neighbours) {
        (DecimalMark::Unknown, DecimalMark::Mixed) if text.contains([POINT, COMMA]) => return None,
        (DecimalMark::Unknown, neighbours) => neighbours,
        (own, _) => own,
    };
    let (decimal, separator) = if mark == DecimalMark::Comma { (COMMA, POINT) } else { (POINT, COMMA) };
    let (whole, decimals) = text.split_once(decimal).unwrap_or((&text, ""));
    if whole.contains(separator) && !is_grouped(whole, separator) {
        return None;
    }
    format!("{}.{decimals}", whole.replace(separator, "")).parse().ok()
}

/// True for `1,024`: a thousand, or one and a bit. Only its neighbours can tell.
pub fn is_ambiguous(text: &str) -> bool {
    text.contains(COMMA) && own_mark(text) == DecimalMark::Unknown
}

/// The decimal mark that a number shows on its own.
fn own_mark(number: &str) -> DecimalMark {
    match (number.rfind(POINT), number.rfind(COMMA)) {
        (Some(point), Some(comma)) if point > comma => DecimalMark::Point,
        (Some(_), Some(_)) => DecimalMark::Comma,
        (Some(_), None) => mark_from(number, POINT, DecimalMark::Point, DecimalMark::Comma),
        (None, Some(_)) => mark_from(number, COMMA, DecimalMark::Comma, DecimalMark::Point),
        (None, None) => DecimalMark::Unknown,
    }
}

/// `itself` is the answer if the only mark in the number is before its decimals, and `other` if it
/// separates groups of digits, as in `1,234,567`.
fn mark_from(number: &str, mark: char, itself: DecimalMark, other: DecimalMark) -> DecimalMark {
    let is_repeated = number.matches(mark).count() > 1;
    match (is_repeated, is_grouped(number, mark)) {
        (true, true) if !is_ip_address(number) => other,
        (false, false) if !number.ends_with(mark) => itself,
        _ => DecimalMark::Unknown,
    }
}

/// True for `1,024` and `12,345,678`, and not for `0,123` or `1234,567`.
fn is_grouped(number: &str, separator: char) -> bool {
    let mut groups = number.trim_start_matches(['+', '-']).split(separator);
    let first = groups.next().unwrap_or_default();
    let is_first_group = (1..=DIGITS_IN_GROUP).contains(&first.len()) && !first.starts_with('0');
    is_first_group && groups.all(|group| group.len() == DIGITS_IN_GROUP)
}

fn is_ip_address(number: &str) -> bool {
    number.parse::<std::net::Ipv4Addr>().is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_next_to(neighbours: &[&str], text: &str) -> Option<f64> {
        read_number(text, find_decimal_mark(neighbours.iter().copied()))
    }

    #[test]
    fn a_number_that_can_only_be_read_one_way_needs_no_neighbours() {
        assert_eq!(read_next_to(&[], "1,8"), Some(1.8));
        assert_eq!(read_next_to(&[], "0,123"), Some(0.123));
        assert_eq!(read_next_to(&[], "1.234,5"), Some(1234.5));
        assert_eq!(read_next_to(&[], "1,234.5"), Some(1234.5));
        assert_eq!(read_next_to(&[], "1.234.567"), Some(1_234_567.0));
        assert_eq!(read_next_to(&[], "-1\u{202f}234,5"), Some(-1234.5));
    }

    #[test]
    fn one_group_of_three_digits_is_read_as_its_neighbours() {
        assert_eq!(read_next_to(&["512", "12,345"], "1,024"), Some(1024.0));
        assert_eq!(read_next_to(&["1,8T"], "1,024"), Some(1.024));
        assert_eq!(read_next_to(&["1.8T"], "1,024"), Some(1024.0));
        assert_eq!(read_next_to(&["1,8T"], "1.024"), Some(1024.0));
        assert_eq!(read_next_to(&["364MB"], "1.024"), Some(1.024));
    }

    #[test]
    fn neighbours_that_do_not_agree_leave_it_unread() {
        assert_eq!(read_next_to(&["1,8", "1.8"], "1,024"), None);
        assert_eq!(read_next_to(&["1,8", "1.8"], "1,5"), Some(1.5));
        assert_eq!(read_next_to(&["1,8", "1.8"], "1024"), Some(1024.0));
    }

    #[test]
    fn lists_versions_and_addresses_are_not_numbers() {
        for text in ["1,2,3", "80,", "1.2.3", "192.168.100.200", "10.0.0.1", "-", ""] {
            assert_eq!(read_next_to(&[], text), None, "{text}");
        }
    }
}
