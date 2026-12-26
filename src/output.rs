//! Writes the chosen columns.

use std::borrow::Cow;

use crate::table::Row;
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

/// Writes rows as they arrive.
pub struct Writer {
    format: Format,
    names: Vec<String>,
    with_header: bool,
    /// The widest value of each column until now.
    widths: Vec<usize>,
    has_started: bool,
    has_rows: bool,
}

impl Writer {
    pub fn new(format: Format, names: &[String], with_header: bool) -> Writer {
        Writer {
            format,
            names: names.to_vec(),
            with_header,
            widths: vec![0; names.len()],
            has_started: false,
            has_rows: false,
        }
    }

    pub fn has_names(&self, names: &[String]) -> bool {
        self.names == names
    }

    pub fn write(&mut self, rows: &[Row]) -> String {
        if self.format == Format::Json {
            return self.write_json(rows);
        }
        let names = self.names.clone();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let needs_header = self.with_header && !self.has_started;
        self.has_started = true;
        let header = needs_header.then_some(names.as_slice());
        let lines: Vec<&[&str]> = header.into_iter().chain(rows.iter().map(|row| row.cells.as_slice())).collect();
        match self.format {
            Format::Tsv => join_lines(&lines, "\t", Cow::Borrowed),
            Format::Csv => join_lines(&lines, ",", quote_csv),
            _ => self.write_aligned(&lines),
        }
    }

    /// What is missing after the last row.
    pub fn finish(&self) -> String {
        match (self.format, self.has_rows) {
            (Format::Json, true) => "\n]\n".to_string(),
            (Format::Json, false) => "[]\n".to_string(),
            _ => String::new(),
        }
    }

    fn write_aligned(&mut self, lines: &[&[&str]]) -> String {
        for cells in lines {
            for (width, cell) in self.widths.iter_mut().zip(*cells) {
                *width = text::width(cell).max(*width);
            }
        }
        let mut output = String::new();
        for cells in lines {
            let mut missing_spaces = 0;
            for (cell, width) in cells.iter().zip(&self.widths) {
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

    fn write_json(&mut self, rows: &[Row]) -> String {
        let names: Vec<String> = unique_names(&self.names).iter().map(|name| quote_json(name)).collect();
        let mut output = String::new();
        for row in rows {
            output.push_str(if self.has_rows { ",\n  {" } else { "[\n  {" });
            self.has_rows = true;
            for (index, (name, cell)) in names.iter().zip(&row.cells).enumerate() {
                if index > 0 {
                    output.push_str(", ");
                }
                output.push_str(name);
                output.push_str(": ");
                output.push_str(&quote_json(cell));
            }
            output.push('}');
        }
        output
    }
}

fn join_lines<'a>(lines: &[&[&'a str]], separator: &str, write_cell: impl Fn(&'a str) -> Cow<'a, str>) -> String {
    let mut output = String::new();
    for cells in lines {
        for (index, cell) in cells.iter().enumerate() {
            if index > 0 {
                output.push_str(separator);
            }
            output.push_str(&write_cell(cell));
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

    fn write(format: Format, names: &[String], cells: &[&str]) -> String {
        let mut writer = Writer::new(format, names, true);
        writer.write(&[Row { line: 1, cells: cells.to_vec() }]) + &writer.finish()
    }

    #[test]
    fn json_escapes_quotes_and_control_characters() {
        let json = write(Format::Json, &names(&["CMD"]), &["\"sh\" \u{7}"]);
        assert_eq!(json, "[\n  {\"CMD\": \"\\\"sh\\\" \\u0007\"}\n]\n");
    }

    #[test]
    fn csv_quotes_only_what_needs_it() {
        let csv = write(Format::Csv, &names(&["A", "B"]), &["x, y", "z"]);
        assert_eq!(csv, "A,B\n\"x, y\",z\n");
    }

    #[test]
    fn wide_characters_take_two_positions() {
        let table = write(Format::Aligned, &names(&["文件系统", "B"]), &["tmpfs", "0"]);
        assert_eq!(table, "文件系统  B\ntmpfs     0\n");
    }

    #[test]
    fn aligned_output_has_no_spaces_at_the_end() {
        let table = write(Format::Aligned, &names(&["A", "B"]), &["long", ""]);
        assert_eq!(table, "A     B\nlong\n");
    }
}
