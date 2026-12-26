//! The command line.

use crate::filter::Condition;
use crate::output::Format;

pub const HELP: &str = "\
Pick columns by name from the output of any command.

  docker ps | bycol names status
  kubectl get pods -A | bycol name restarts --where 'restarts>0'
  docker rm $(docker ps -a | bycol names --where status~exited)

Usage: COMMAND | bycol [COLUMN...] [OPTIONS]

  COLUMN               a name, the start of a name, or a number. Case, spaces and symbols
                       do not matter: container-id is CONTAINER ID, and cpu is %CPU.
                       Without columns, all of them
  -w, --where COND     only the rows that meet the condition. If there are several, all of them.
                       Put it in quotes, because the shell has its own use for < and >
                         status=running  status!=running    the whole value
                         status~up       status!~up         a part of the value
                         size>1G  use%>=80  age<2h          numbers, sizes and times
  -l, --list           the names of the columns, with the first value of each
      --headless       the input has no header, as in ls -l: the columns are 1, 2, 3...
      --header         print the names also when there is only one column
      --no-header      do not print the names
      --tsv, --csv, --json
  -h, --help
  -V, --version

One column prints only its values, ready for another command. Several print a table.
";

#[derive(Debug, PartialEq)]
pub enum Action {
    Help,
    Version,
    Read(Options),
}

#[derive(Debug, PartialEq)]
pub struct Options {
    pub columns: Vec<String>,
    pub conditions: Vec<Condition>,
    pub format: Format,
    /// `None` if the number of columns decides.
    pub header: Option<bool>,
    pub list: bool,
    /// The input has no names, and the columns are numbers.
    pub headless: bool,
}

pub fn parse(arguments: impl Iterator<Item = String>) -> Result<Action, String> {
    let mut options = Options {
        columns: Vec::new(),
        conditions: Vec::new(),
        format: Format::Aligned,
        header: None,
        list: false,
        headless: false,
    };
    let mut arguments = arguments;
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "-h" | "--help" => return Ok(Action::Help),
            "-V" | "--version" => return Ok(Action::Version),
            "-l" | "--list" => options.list = true,
            "--headless" => options.headless = true,
            "--header" => options.header = Some(true),
            "--no-header" => options.header = Some(false),
            "--tsv" => options.format = Format::Tsv,
            "--csv" => options.format = Format::Csv,
            "--json" => options.format = Format::Json,
            "-w" | "--where" => {
                let condition = arguments.next().ok_or("--where needs a condition, such as 'status~up'")?;
                options.conditions.push(Condition::parse(&condition)?);
            }
            option if option.starts_with('-') && option.len() > 1 => {
                return Err(format!("unknown option '{option}'. See bycol --help"));
            }
            // `bycol names,status` works too.
            columns => options.columns.extend(columns.split(',').filter(|name| !name.is_empty()).map(String::from)),
        }
    }
    Ok(Action::Read(options))
}
