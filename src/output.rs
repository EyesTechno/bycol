//! Writes the chosen columns.

const GUTTER: &str = "  ";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Aligned,
    Tsv,
    Csv,
    Json,
}

pub fn write(format: Format, names: &[String], rows: &[Vec<String>], with_header: bool) -> String {
    if format == Format::Json {
        return write_json(names, rows);
    }
    let header = with_header.then_some(names);
    let lines: Vec<&[String]> = header.into_iter().chain(rows.iter().map(Vec::as_slice)).collect();
    match format {
        Format::Tsv => join_lines(&lines, |cells| cells.join("\t")),
        Format::Csv => {
            join_lines(&lines, |cells| cells.iter().map(|cell| quote_csv(cell)).collect::<Vec<_>>().join(","))
        }
        _ => write_aligned(&lines),
    }
}

fn join_lines(lines: &[&[String]], write_line: impl Fn(&[String]) -> String) -> String {
    lines.iter().map(|cells| write_line(cells) + "\n").collect()
}

fn write_aligned(lines: &[&[String]]) -> String {
    let columns = lines.first().map_or(0, |cells| cells.len());
    let widths: Vec<usize> =
        (0..columns).map(|index| lines.iter().map(|cells| cells[index].chars().count()).max().unwrap_or(0)).collect();
    join_lines(lines, |cells| {
        let padded: Vec<String> = cells.iter().zip(&widths).map(|(cell, width)| format!("{cell:<width$}")).collect();
        padded.join(GUTTER).trim_end().to_string()
    })
}

fn quote_csv(cell: &str) -> String {
    if !cell.contains([',', '"', '\r']) {
        return cell.to_string();
    }
    format!("\"{}\"", cell.replace('"', "\"\""))
}

fn write_json(names: &[String], rows: &[Vec<String>]) -> String {
    let names = unique_names(names);
    let objects: Vec<String> = rows
        .iter()
        .map(|cells| {
            let fields: Vec<String> = names
                .iter()
                .zip(cells)
                .map(|(name, cell)| format!("{}: {}", quote_json(name), quote_json(cell)))
                .collect();
            format!("  {{{}}}", fields.join(", "))
        })
        .collect();
    if objects.is_empty() {
        return "[]\n".to_string();
    }
    format!("[\n{}\n]\n", objects.join(",\n"))
}

/// A JSON object cannot have the same name twice: the second `Login` becomes `Login (2)`.
fn unique_names(names: &[String]) -> Vec<String> {
    let mut unique: Vec<String> = Vec::new();
    for (index, name) in names.iter().enumerate() {
        let earlier = names[..index].iter().filter(|other| *other == name).count();
        unique.push(if earlier == 0 { name.clone() } else { format!("{name} ({})", earlier + 1) });
    }
    unique
}

fn quote_json(text: &str) -> String {
    let mut quoted = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            c if c.is_control() => quoted.push_str(&format!("\\u{:04x}", c as u32)),
            c => quoted.push(c),
        }
    }
    quoted.push('"');
    quoted
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cells(list: &[&str]) -> Vec<String> {
        list.iter().map(|cell| cell.to_string()).collect()
    }

    #[test]
    fn json_escapes_quotes_and_control_characters() {
        let json = write(Format::Json, &cells(&["CMD"]), &[cells(&["\"sh\" \u{7}"])], true);
        assert_eq!(json, "[\n  {\"CMD\": \"\\\"sh\\\" \\u0007\"}\n]\n");
    }

    #[test]
    fn csv_quotes_only_what_needs_it() {
        let csv = write(Format::Csv, &cells(&["A", "B"]), &[cells(&["x, y", "z"])], true);
        assert_eq!(csv, "A,B\n\"x, y\",z\n");
    }

    #[test]
    fn aligned_output_has_no_spaces_at_the_end() {
        let table = write(Format::Aligned, &cells(&["A", "B"]), &[cells(&["long", ""])], true);
        assert_eq!(table, "A     B\nlong\n");
    }
}
