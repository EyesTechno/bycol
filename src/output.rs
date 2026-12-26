//! Writes the chosen columns.

use std::borrow::Cow;

use crate::text;

/// Spaces between two columns.
const GUTTER: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Aligned,
    Tsv,
    Csv,
    Json,
}

pub fn write(format: Format, names: &[String], rows: &[Vec<&str>], with_header: bool) -> String {
    if format == Format::Json {
        return write_json(names, rows);
    }
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let header = with_header.then_some(names.as_slice());
    let lines: Vec<&[&str]> = header.into_iter().chain(rows.iter().map(Vec::as_slice)).collect();
    match format {
        Format::Tsv => join_lines(&lines, "\t", |cell, _| Cow::Borrowed(cell)),
        Format::Csv => join_lines(&lines, ",", |cell, _| quote_csv(cell)),
        _ => write_aligned(&lines),
    }
}

/// Writes one line for each row. `write_cell` gets a cell and the position of its column.
fn join_lines<'a>(
    lines: &[&[&'a str]],
    separator: &str,
    write_cell: impl Fn(&'a str, usize) -> Cow<'a, str>,
) -> String {
    let mut output = String::new();
    for cells in lines {
        for (index, cell) in cells.iter().enumerate() {
            if index > 0 {
                output.push_str(separator);
            }
            output.push_str(&write_cell(cell, index));
        }
        output.push('\n');
    }
    output
}

fn write_aligned(lines: &[&[&str]]) -> String {
    let columns = lines.first().map_or(0, |cells| cells.len());
    let mut widths = vec![0; columns];
    for cells in lines {
        for (width, cell) in widths.iter_mut().zip(*cells) {
            *width = text::width(cell).max(*width);
        }
    }
    let mut output = String::new();
    for cells in lines {
        let mut missing_spaces = 0;
        for (cell, width) in cells.iter().zip(&widths) {
            // Spaces are only written before a value, so that no line ends with them.
            if !cell.is_empty() {
                output.extend(std::iter::repeat(' ').take(missing_spaces));
                output.push_str(cell);
                missing_spaces = 0;
            }
            missing_spaces += width + GUTTER - text::width(cell);
        }
        output.push('\n');
    }
    output
}

fn quote_csv(cell: &str) -> Cow<'_, str> {
    if !cell.contains([',', '"', '\r']) {
        return Cow::Borrowed(cell);
    }
    Cow::Owned(format!("\"{}\"", cell.replace('"', "\"\"")))
}

fn write_json(names: &[String], rows: &[Vec<&str>]) -> String {
    if rows.is_empty() {
        return "[]\n".to_string();
    }
    let names: Vec<String> = unique_names(names).iter().map(|name| quote_json(name)).collect();
    let mut output = String::from("[\n");
    for (row_index, cells) in rows.iter().enumerate() {
        output.push_str(if row_index == 0 { "  {" } else { ",\n  {" });
        for (index, (name, cell)) in names.iter().zip(cells).enumerate() {
            if index > 0 {
                output.push_str(", ");
            }
            output.push_str(name);
            output.push_str(": ");
            output.push_str(&quote_json(cell));
        }
        output.push('}');
    }
    output.push_str("\n]\n");
    output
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

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn json_escapes_quotes_and_control_characters() {
        let json = write(Format::Json, &names(&["CMD"]), &[vec!["\"sh\" \u{7}"]], true);
        assert_eq!(json, "[\n  {\"CMD\": \"\\\"sh\\\" \\u0007\"}\n]\n");
    }

    #[test]
    fn csv_quotes_only_what_needs_it() {
        let csv = write(Format::Csv, &names(&["A", "B"]), &[vec!["x, y", "z"]], true);
        assert_eq!(csv, "A,B\n\"x, y\",z\n");
    }

    #[test]
    fn wide_characters_take_two_positions() {
        let table = write(Format::Aligned, &names(&["文件系统", "B"]), &[vec!["tmpfs", "0"]], true);
        assert_eq!(table, "文件系统  B\ntmpfs     0\n");
    }

    #[test]
    fn aligned_output_has_no_spaces_at_the_end() {
        let table = write(Format::Aligned, &names(&["A", "B"]), &[vec!["long", ""]], true);
        assert_eq!(table, "A     B\nlong\n");
    }
}
