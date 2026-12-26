//! Conditions on the rows, such as `status~up` or `use%>80`.

use crate::number::{find_decimal_mark, is_ambiguous, read_number, split_number, DecimalMark};

const KIBI: f64 = 1024.0;
const KILO: f64 = 1000.0;
const SECOND: f64 = 1.0;
const MINUTE: f64 = 60.0;
const HOUR: f64 = 3600.0;
const DAY: f64 = 86_400.0;
/// The two-character operators go first, so that `>=` is not read as `>`.
const OPERATORS: [(&str, Operator); 8] = [
    ("!=", Operator::NotEqual),
    ("!~", Operator::NotContains),
    (">=", Operator::AtLeast),
    ("<=", Operator::AtMost),
    ("=", Operator::Equal),
    ("~", Operator::Contains),
    (">", Operator::More),
    ("<", Operator::Less),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Operator {
    Equal,
    NotEqual,
    Contains,
    NotContains,
    More,
    Less,
    AtLeast,
    AtMost,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Condition {
    pub column: String,
    operator: Operator,
    value: String,
    /// The value as a quantity, for the operators that compare quantities.
    quantity: Option<Quantity>,
}

/// What a value measures. Only values that measure the same can be compared.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Quantity {
    Number(f64),
    Bytes(f64),
    Seconds(f64),
}

impl Condition {
    pub fn parse(text: &str) -> Result<Condition, String> {
        let first = OPERATORS
            .iter()
            .filter_map(|(symbol, operator)| text.find(symbol).map(|position| (position, symbol, operator)))
            .min_by_key(|(position, symbol, _)| (*position, std::cmp::Reverse(symbol.len())));
        let Some((position, symbol, operator)) = first else {
            return Err(format!("'{text}' is not a condition. Example: 'status~up' or 'size>1G'"));
        };
        let column = text[..position].trim().to_string();
        if column.is_empty() {
            return Err(format!("'{text}' has no column name before '{symbol}'"));
        }
        let value = text[position + symbol.len()..].trim().to_string();
        let quantity = if operator.compares_quantities() { Some(parse_wanted_quantity(&value)?) } else { None };
        Ok(Condition { column, operator: *operator, value, quantity })
    }

    /// Tells which of the cells of a column meet the condition: `None` for a cell that cannot be
    /// compared with the value. `other_cells` are the rest of the table.
    pub fn check<'a>(&self, cells: &[&str], other_cells: impl Iterator<Item = &'a str>) -> Vec<Option<bool>> {
        let Some(wanted) = self.quantity else {
            return cells.iter().map(|cell| Some(self.accepts_text(cell))).collect();
        };
        let mark = decimal_mark(cells, other_cells);
        cells.iter().map(|cell| self.accepts_quantity(parse_quantity(cell, mark)?, wanted)).collect()
    }

    fn accepts_text(&self, cell: &str) -> bool {
        let cell = cell.to_lowercase();
        let value = self.value.to_lowercase();
        match self.operator {
            Operator::Equal => cell == value,
            Operator::NotEqual => cell != value,
            Operator::NotContains => !cell.contains(&value),
            _ => cell.contains(&value),
        }
    }

    fn accepts_quantity(&self, cell: Quantity, wanted: Quantity) -> Option<bool> {
        let (cell, wanted) = match (cell, wanted) {
            (Quantity::Number(a), Quantity::Number(b)) => (a, b),
            (Quantity::Bytes(a), Quantity::Bytes(b)) => (a, b),
            (Quantity::Seconds(a), Quantity::Seconds(b)) => (a, b),
            // `df -h` writes an empty disk as `0`, without a unit.
            (Quantity::Number(zero), Quantity::Bytes(b) | Quantity::Seconds(b)) if zero == 0.0 => (zero, b),
            _ => return None,
        };
        Some(match self.operator {
            Operator::More => cell > wanted,
            Operator::Less => cell < wanted,
            Operator::AtLeast => cell >= wanted,
            _ => cell <= wanted,
        })
    }
}

impl Operator {
    fn compares_quantities(self) -> bool {
        matches!(self, Operator::More | Operator::Less | Operator::AtLeast | Operator::AtMost)
    }
}

/// The decimal mark of a column. If its own values do not tell and there are decimal commas in
/// other columns, `1,024` stays in doubt.
fn decimal_mark<'a>(cells: &[&str], other_cells: impl Iterator<Item = &'a str>) -> DecimalMark {
    let own = find_decimal_mark(cells.iter().copied());
    let is_in_doubt = own == DecimalMark::Unknown && cells.iter().any(|cell| is_ambiguous(split_number(cell).0));
    if !is_in_doubt {
        return own;
    }
    match find_decimal_mark(other_cells) {
        DecimalMark::Comma | DecimalMark::Mixed => DecimalMark::Mixed,
        _ => DecimalMark::Unknown,
    }
}

fn parse_wanted_quantity(value: &str) -> Result<Quantity, String> {
    if is_ambiguous(split_number(value).0) {
        return Err(format!("'{value}' can be two numbers. Write it without the comma, or with a point"));
    }
    let quantity = parse_quantity(value, DecimalMark::Unknown);
    quantity.ok_or_else(|| format!("'{value}' is not a number, a size or a time"))
}

/// Reads the start of `85%`, `1.5G`, `1,5G`, `364MB`, `1.2 GB`, `5h26m`, `3 weeks ago` or `3 (2m ago)`.
fn parse_quantity(text: &str, mark: DecimalMark) -> Option<Quantity> {
    let mut words = text.split(' ');
    let word = words.next()?;
    let next_word = words.next().unwrap_or_default();
    let (number, unit) = split_number(word);
    let number = read_number(number, mark)?;
    if unit.is_empty() {
        if let Some(size) = byte_unit(next_word) {
            return Some(Quantity::Bytes(number * size));
        }
        if let Some(seconds) = time_unit(next_word) {
            return Some(Quantity::Seconds(number * seconds));
        }
    }
    if unit.is_empty() || unit == "%" {
        return Some(Quantity::Number(number));
    }
    if let Some(size) = byte_unit(unit) {
        return Some(Quantity::Bytes(number * size));
    }
    parse_seconds(word, mark).map(Quantity::Seconds)
}

/// `M` and `MiB` are 1024 × 1024, as in `df` and `ls`. `MB` is 1,000,000, as in Docker.
/// A small `m` is not here: it means minutes.
fn byte_unit(unit: &str) -> Option<f64> {
    if unit == "B" {
        return Some(1.0);
    }
    let power = match unit.chars().next()? {
        'k' | 'K' => 1,
        'M' => 2,
        'G' | 'g' => 3,
        'T' | 't' => 4,
        'P' => 5,
        _ => return None,
    };
    match &unit[1..] {
        "" | "i" | "iB" => Some(KIBI.powi(power)),
        "B" => Some(KILO.powi(power)),
        _ => None,
    }
}

/// Docker and Podman write `3 weeks ago`.
fn time_unit(word: &str) -> Option<f64> {
    let singular = word.strip_suffix('s').unwrap_or(word);
    match singular {
        "second" => Some(SECOND),
        "minute" => Some(MINUTE),
        "hour" => Some(HOUR),
        "day" => Some(DAY),
        "week" => Some(7.0 * DAY),
        "month" => Some(30.0 * DAY),
        "year" => Some(365.0 * DAY),
        _ => None,
    }
}

/// Reads times such as `90s`, `5h26m` or `2d11h`, as kubectl writes them.
fn parse_seconds(text: &str, mark: DecimalMark) -> Option<f64> {
    let mut rest = text;
    let mut total = 0.0;
    while !rest.is_empty() {
        let (number, unit) = split_number(rest);
        let seconds = match unit.chars().next()? {
            's' => SECOND,
            'm' => MINUTE,
            'h' => HOUR,
            'd' => DAY,
            'y' => 365.0 * DAY,
            _ => return None,
        };
        total += read_number(number, mark)? * seconds;
        rest = &unit[1..];
    }
    Some(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn accepts(condition: &str, cell: &str) -> Option<bool> {
        Condition::parse(condition).unwrap().check(&[cell], std::iter::empty())[0]
    }

    #[test]
    fn text_is_compared_without_case() {
        assert_eq!(accepts("status=running", "Running"), Some(true));
        assert_eq!(accepts("status!~up", "Up 3 days"), Some(false));
    }

    #[test]
    fn sizes_with_different_units_are_compared() {
        assert_eq!(accepts("size>1G", "900M"), Some(false));
        assert_eq!(accepts("size>=1G", "1024Mi"), Some(true));
        assert_eq!(accepts("size<1GB", "364MB"), Some(true));
    }

    #[test]
    fn times_are_compared() {
        assert_eq!(accepts("age>1d", "2d11h"), Some(true));
        assert_eq!(accepts("age<1h", "5h26m"), Some(false));
    }

    #[test]
    fn the_number_before_a_note_counts() {
        assert_eq!(accepts("restarts>3", "5 (32s ago)"), Some(true));
        assert_eq!(accepts("use%>=85", "85%"), Some(true));
    }

    #[test]
    fn decimal_commas_are_read() {
        assert_eq!(accepts("size>1.5G", "1,8T"), Some(true));
        assert_eq!(accepts("size>1,5G", "1.2G"), Some(false));
        assert_eq!(accepts("%cpu>=30,7", "30,74"), Some(true));
    }

    #[test]
    fn decimal_commas_in_other_columns_leave_a_doubt() {
        let condition = Condition::parse("blocks>5").unwrap();
        assert_eq!(condition.check(&["1,024", "7"], ["3,14"].into_iter()), [None, Some(true)]);
        assert_eq!(condition.check(&["1,024", "7"], ["3.14"].into_iter()), [Some(true), Some(true)]);
    }

    #[test]
    fn a_unit_can_be_after_a_space() {
        assert_eq!(accepts("size>1GB", "1.2 GB"), Some(true));
        assert_eq!(accepts("size<100", "1.2 GB"), None);
        assert_eq!(accepts("created>7d", "3 weeks ago"), Some(true));
        assert_eq!(accepts("created<4", "3 weeks ago"), None);
    }

    #[test]
    fn a_size_and_a_time_cannot_be_compared() {
        assert_eq!(accepts("age>1G", "5m"), None);
        assert_eq!(accepts("age>1d", "<none>"), None);
    }

    #[test]
    fn a_condition_needs_a_name_and_a_quantity() {
        assert!(Condition::parse("running").is_err());
        assert!(Condition::parse("=running").is_err());
        assert!(Condition::parse("size>big").is_err());
        assert!(Condition::parse("size>1,024").is_err());
    }
}
