# Contributing

## A table that is read wrongly

This is the most useful thing that you can send. Open an issue with the output of the command as text, after taking out private names, and say which value is wrong. The spaces matter, so put it between lines with three backticks.

## Run the checks

You need [Rust](https://rustup.rs) 1.80 or later. There are no dependencies.

```bash
cargo test
cargo fmt --check
cargo clippy --all-targets -- --deny warnings
```

GitHub runs the same, on Linux, macOS and Windows.

## Where each thing is

| File | What it does |
| --- | --- |
| `src/options.rs`, `src/input.rs`, `src/stream.rs` | The command line, and reading the other command while it runs |
| `src/text.rs` | Lines as the terminal shows them |
| `src/table.rs` | Finds the tables in the output, and which lines are not part of one |
| `src/header.rs` | Finds which line has the names |
| `src/section.rs` | Reads one table: chooses between the three kinds below |
| `src/ruled.rs` | Tables with borders, tabs, or dashes under the names |
| `src/even.rs` | Tables where every row has as many words as the header |
| `src/layout.rs`, `src/spaced.rs` | The others: where each column starts and ends |
| `src/cells.rs` | Cuts the rows, and repairs the ones that a long value moved |
| `src/names.rs`, `src/filter.rs`, `src/number.rs`, `src/pick.rs`, `src/output.rs` | What the options ask for, and writing it |

## Correct a table

1. Add the output to `tests/commands.rs`, with what the program should say. The test has to fail before your change.
2. Look for what the table has in common with others, and not for the name of its command. A rule for one command alone is the last option.
3. If the rows do not say where a value belongs, the program has to warn. A wrong value without a warning is the worst fault that it can have.
