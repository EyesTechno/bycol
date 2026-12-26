//! Takes the columns and the rows that the options ask for.

use std::fmt;

use crate::filter::Condition;
use crate::names::find_column;
use crate::options::Options;
use crate::table::{Row, Table};

/// Commands write them where there is no value, so their rows are left out without a warning.
const NO_VALUE: [&str; 2] = ["", "-"];

pub struct Picked<'a> {
    pub names: Vec<String>,
    /// In the order of the input.
    rows: Vec<Row<'a>>,
    /// The columns that the conditions compare as quantities.
    pub uncompared: Vec<Uncompared>,
}

impl<'a> Picked<'a> {
    pub fn rows_until(&self, line: usize) -> &[Row<'a>] {
        &self.rows[..self.count_until(line)]
    }

    pub fn rows_after(&self, line: usize) -> &[Row<'a>] {
        &self.rows[self.count_until(line)..]
    }

    fn count_until(&self, line: usize) -> usize {
        self.rows.partition_point(|row| row.line <= line)
    }
}

/// The values of a column that a condition could not compare.
pub struct Uncompared {
    pub name: String,
    example: String,
    pub count: usize,
    /// If no value could be compared, the condition makes no sense.
    has_compared: bool,
}

impl fmt::Display for Uncompared {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        let Uncompared { name, example, count, .. } = self;
        if *count == 1 {
            return write!(formatter, "a row is left out, because its {name} cannot be compared: '{example}'");
        }
        write!(formatter, "{count} rows are left out, because their {name} cannot be compared, such as '{example}'")
    }
}

/// The chosen columns of the rows that meet the conditions, of all the tables together. The lines
/// until `old_lines` were reported before.
pub fn pick<'a>(tables: &[Table<'a>], options: &Options, old_lines: usize) -> Result<Picked<'a>, String> {
    let mut picked = Picked { names: Vec::new(), rows: Vec::new(), uncompared: Vec::new() };
    for table in tables {
        let chosen = choose_columns(table, &options.columns)?;
        for row in matching_rows(table, &options.conditions, old_lines, &mut picked.uncompared)? {
            picked.rows.push(Row { line: row.line, cells: chosen.iter().map(|index| row.cells[*index]).collect() });
        }
        if picked.names.is_empty() {
            picked.names = chosen.iter().map(|index| table.names[*index].clone()).collect();
        }
    }
    if let Some(Uncompared { name, example, .. }) = picked.uncompared.iter().find(|column| !column.has_compared) {
        return Err(format!("no value of {name} can be compared, such as '{example}'"));
    }
    picked.rows.sort_by_key(|row| row.line);
    Ok(picked)
}

fn choose_columns(table: &Table, wanted: &[String]) -> Result<Vec<usize>, String> {
    if wanted.is_empty() {
        return Ok((0..table.names.len()).collect());
    }
    wanted.iter().map(|name| find_column(&table.names, name)).collect()
}

fn matching_rows<'a, 'b>(
    table: &'a Table<'b>,
    conditions: &[Condition],
    old_lines: usize,
    uncompared: &mut Vec<Uncompared>,
) -> Result<Vec<&'a Row<'b>>, String> {
    let mut rows: Vec<&Row> = table.rows.iter().collect();
    for condition in conditions {
        let index = find_column(&table.names, &condition.column)?;
        let cells: Vec<&str> = rows.iter().map(|row| row.cells[index]).collect();
        let answers = condition.check(&cells, table.rows.iter().flat_map(|row| &row.cells).copied());
        for (row, answer) in rows.iter().zip(&answers) {
            let is_new = row.line > old_lines;
            note_answer(uncompared, &table.names[index], row.cells[index], answer.is_some(), is_new);
        }
        rows = rows.into_iter().zip(answers).filter(|(_, answer)| *answer == Some(true)).map(|(row, _)| row).collect();
    }
    Ok(rows)
}

fn note_answer(uncompared: &mut Vec<Uncompared>, name: &str, cell: &str, is_compared: bool, is_new: bool) {
    let position = uncompared.iter().position(|column| column.name == name).unwrap_or_else(|| {
        let example = cell.to_string();
        uncompared.push(Uncompared { name: name.to_string(), example, count: 0, has_compared: false });
        uncompared.len() - 1
    });
    let column = &mut uncompared[position];
    column.has_compared |= is_compared;
    if is_compared || !is_new || NO_VALUE.contains(&cell) {
        return;
    }
    if column.count == 0 {
        column.example = cell.to_string();
    }
    column.count += 1;
}
