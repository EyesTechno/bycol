//! Conditions on the rows, such as `status~up` or `use%>80`.

const KIBI: f64 = 1024.0;
const KILO: f64 = 1000.0;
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
        let condition = Condition {
            column: text[..position].trim().to_string(),
            operator: *operator,
            value: text[position + symbol.len()..].trim().to_string(),
        };
        if condition.column.is_empty() {
            return Err(format!("'{text}' has no column name before '{symbol}'"));
        }
        if condition.compares_quantities() && parse_quantity(&condition.value).is_none() {
            return Err(format!("'{}' is not a number, a size or a time", condition.value));
        }
        Ok(condition)
    }

    /// `None` if the cell cannot be compared with the value.
    pub fn accepts(&self, cell: &str) -> Option<bool> {
        let cell_text = cell.to_lowercase();
        let value_text = self.value.to_lowercase();
        match self.operator {
            Operator::Equal => Some(cell_text == value_text),
            Operator::NotEqual => Some(cell_text != value_text),
            Operator::Contains => Some(cell_text.contains(&value_text)),
            Operator::NotContains => Some(!cell_text.contains(&value_text)),
            _ => self.compare(cell),
        }
    }

    fn compares_quantities(&self) -> bool {
        matches!(self.operator, Operator::More | Operator::Less | Operator::AtLeast | Operator::AtMost)
    }

    fn compare(&self, cell: &str) -> Option<bool> {
        let (cell, value) = match (parse_quantity(cell)?, parse_quantity(&self.value)?) {
            (Quantity::Number(a), Quantity::Number(b)) => (a, b),
            (Quantity::Bytes(a), Quantity::Bytes(b)) => (a, b),
            (Quantity::Seconds(a), Quantity::Seconds(b)) => (a, b),
            // `df -h` writes an empty disk as `0`, without a unit.
            (Quantity::Number(zero), Quantity::Bytes(b) | Quantity::Seconds(b)) if zero == 0.0 => (zero, b),
            _ => return None,
        };
        Some(match self.operator {
            Operator::More => cell > value,
            Operator::Less => cell < value,
            Operator::AtLeast => cell >= value,
            _ => cell <= value,
        })
    }
}

/// Reads the first word of `85%`, `1.5G`, `364MB`, `5h26m` or `3 (2m ago)`.
fn parse_quantity(text: &str) -> Option<Quantity> {
    let word = text.split_whitespace().next()?;
    let (number, unit) = split_number(word)?;
    if unit.is_empty() || unit == "%" {
        return Some(Quantity::Number(number));
    }
    if let Some(size) = byte_unit(unit) {
        return Some(Quantity::Bytes(number * size));
    }
    parse_seconds(word).map(Quantity::Seconds)
}

fn split_number(text: &str) -> Option<(f64, &str)> {
    let digits_end = text.find(|c: char| !c.is_ascii_digit() && !matches!(c, '.' | '-' | '+')).unwrap_or(text.len());
    let number = text[..digits_end].parse().ok()?;
    Some((number, &text[digits_end..]))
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

/// Reads times such as `90s`, `5h26m` or `2d11h`, as kubectl writes them.
fn parse_seconds(text: &str) -> Option<f64> {
    let mut rest = text;
    let mut total = 0.0;
    while !rest.is_empty() {
        let (number, unit) = split_number(rest)?;
        let seconds = match unit.chars().next()? {
            's' => 1.0,
            'm' => 60.0,
            'h' => 3600.0,
            'd' => 86_400.0,
            'y' => 365.0 * 86_400.0,
            _ => return None,
        };
        total += number * seconds;
        rest = &unit[1..];
    }
    Some(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn accepts(condition: &str, cell: &str) -> Option<bool> {
        Condition::parse(condition).unwrap().accepts(cell)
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
    fn a_size_and_a_time_cannot_be_compared() {
        assert_eq!(accepts("age>1G", "5m"), None);
        assert_eq!(accepts("age>1d", "<none>"), None);
    }

    #[test]
    fn a_condition_needs_a_name_and_a_quantity() {
        assert!(Condition::parse("running").is_err());
        assert!(Condition::parse("=running").is_err());
        assert!(Condition::parse("size>big").is_err());
    }
}
