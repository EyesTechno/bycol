//! Takes the columns and the rows that the options ask for.

use std::fmt;

use crate::filter::Condition;
use crate::names::find_column;
use crate::options::Options;
use crate::table::Table;

/// Commands write them where there is no value, so their rows are left out without a warning.
const NO_VALUE: [&str; 2] = ["", "-"];

pub struct Picked {
    pub names: Vec<String>,
    pub rows: Vec<Vec<String>>,
    /// One for each column with values that a condition could not compare.
    pub uncompared: Vec<Uncompared>,
}

pub struct Uncompared {
    column: String,
    example: String,
    count: usize,
}

impl fmt::Display for Uncompared {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        let Uncompared { column, example, count } = self;
        if *count == 1 {
            return write!(formatter, "a row is left out, because its {column} cannot be compared: '{example}'");
        }
        write!(formatter, "{count} rows are left out, because their {column} cannot be compared, such as '{example}'")
    }
}

/// The chosen columns of the rows that meet the conditions, of all the tables together.
pub fn pick(tables: &[Table], options: &Options) -> Result<Picked, String> {
    let mut picked = Picked { names: Vec::new(), rows: Vec::new(), uncompared: Vec::new() };
    for table in tables {
        let chosen = choose_columns(table, &options.columns)?;
        for row in matching_rows(table, &options.conditions, &mut picked.uncompared)? {
            picked.rows.push(chosen.iter().map(|index| row[*index].clone()).collect());
        }
        if picked.names.is_empty() {
            picked.names = chosen.iter().map(|index| table.names[*index].clone()).collect();
        }
    }
    Ok(picked)
}

fn choose_columns(table: &Table, wanted: &[String]) -> Result<Vec<usize>, String> {
    if wanted.is_empty() {
        return Ok((0..table.names.len()).collect());
    }
    wanted.iter().map(|name| find_column(&table.names, name)).collect()
}

fn matching_rows<'a>(
    table: &'a Table,
    conditions: &[Condition],
    uncompared: &mut Vec<Uncompared>,
) -> Result<Vec<&'a Vec<String>>, String> {
    let mut rows: Vec<&Vec<String>> = table.rows.iter().collect();
    for condition in conditions {
        let index = find_column(&table.names, &condition.column)?;
        let cells: Vec<&str> = rows.iter().map(|row| row[index].as_str()).collect();
        let answers = condition.check(&cells, table.rows.iter().flatten().map(String::as_str));
        if !rows.is_empty() && answers.iter().all(Option::is_none) {
            return Err(format!("no value of {} can be compared, such as '{}'", table.names[index], cells[0]));
        }
        let without_answer = cells.iter().zip(&answers).filter(|(_, answer)| answer.is_none()).map(|(cell, _)| *cell);
        note_uncompared(uncompared, &table.names[index], without_answer);
        rows = rows.into_iter().zip(answers).filter(|(_, answer)| *answer == Some(true)).map(|(row, _)| row).collect();
    }
    Ok(rows)
}

fn note_uncompared<'a>(uncompared: &mut Vec<Uncompared>, column: &str, cells: impl Iterator<Item = &'a str>) {
    for cell in cells.filter(|cell| !NO_VALUE.contains(cell)) {
        match uncompared.iter_mut().find(|known| known.column == column) {
            Some(known) => known.count += 1,
            None => uncompared.push(Uncompared { column: column.to_string(), example: cell.to_string(), count: 1 }),
        }
    }
}
