use std::io::{self, IsTerminal, Write};
use std::process::ExitCode;

mod cells;
mod even;
mod filter;
mod header;
mod headless;
mod input;
mod layout;
mod names;
mod number;
mod options;
mod output;
mod pick;
mod ruled;
mod section;
mod spaced;
mod stream;
mod table;
mod text;

use input::Input;
use options::{Action, HELP};
use stream::Stream;

const FAILURE: u8 = 2;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("bycol: {message}");
            ExitCode::from(FAILURE)
        }
    }
}

fn run() -> Result<(), String> {
    let options = match options::parse(std::env::args().skip(1))? {
        Action::Help => return print(HELP),
        Action::Version => return print(concat!("bycol ", env!("CARGO_PKG_VERSION"), "\n")),
        Action::Read(options) => options,
    };
    if io::stdin().is_terminal() {
        return Err("it reads the output of another command: docker ps | bycol names status".to_string());
    }
    let mut input = Input::read_from(io::stdin());
    let mut stream = Stream::new(&options);
    loop {
        let batch = input.next_batch().map_err(|error| error.to_string())?;
        let shown = stream.read(&batch)?;
        for warning in &shown.warnings {
            eprintln!("bycol: {warning}");
        }
        print(&shown.output)?;
        if shown.is_complete {
            return Ok(());
        }
    }
}

/// Writes the result. `bycol ... | head -1` closes the pipe early, and that is not a failure.
fn print(text: &str) -> Result<(), String> {
    let mut output = io::stdout();
    match output.write_all(text.as_bytes()).and_then(|()| output.flush()) {
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => std::process::exit(0),
        written => written.map_err(|error| error.to_string()),
    }
}
