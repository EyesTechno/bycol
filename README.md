# bycol

Picks columns **by name** from the output of `docker`, `kubectl`, `ps`, `df` and any other command that prints a table.

```console
$ docker ps -a
CONTAINER ID   IMAGE          COMMAND                  CREATED        STATUS                     PORTS                    NAMES
5f2c1d0a9b8e   postgres:17    "docker-entrypoint.s…"   3 weeks ago    Up 3 days                  0.0.0.0:5432->5432/tcp   shop-db
c71e4b6d2a90   shop/api:2.1   "node server.js"         2 hours ago    Exited (1) 2 minutes ago                            shop-api

$ docker ps -a | awk '{print $11, $9}'
 
shop-db days
minutes (1)

$ docker ps -a | bycol names status
NAMES     STATUS
shop-db   Up 3 days
shop-api  Exited (1) 2 minutes ago
```

`awk` counts words, so a cell with spaces or an empty one moves everything after it. `bycol` looks at where the header and the values are.

## Install

[Download the program](https://github.com/EyesTechno/bycol/releases/latest) for Linux, macOS or Windows and put it in a folder of your `PATH`. On Linux and macOS, this gets the right one:

```bash
case $(uname -sm) in
  'Darwin arm64') target=aarch64-apple-darwin ;;
  'Darwin x86_64') target=x86_64-apple-darwin ;;
  'Linux aarch64') target=aarch64-unknown-linux-musl ;;
  *) target=x86_64-unknown-linux-musl ;;
esac
curl -fsSL "https://github.com/EyesTechno/bycol/releases/latest/download/bycol-$target.tar.gz" | tar -xz
sudo mkdir -p /usr/local/bin && sudo install "bycol-$target/bycol" /usr/local/bin/
```

Or build it with [Rust](https://rustup.rs) 1.80 or later:

```bash
cargo install --git https://github.com/EyesTechno/bycol
```

It is one program with no dependencies. It only reads its input: it opens no files and does not use the network.

## Use

```bash
docker ps | bycol names status                    # several columns: a table
docker ps -a | bycol names -w status~exited       # one column: only its values
kubectl get pods -A | bycol name restarts age -w 'restarts>0'
ps aux | bycol pid rss command -w 'rss>1000000'
df -h | bycol 'mounted on' -w 'use%>=80'
netstat -an | bycol 'foreign address' -w state=established
docker images | bycol --json                      # all the columns
vmstat 1 | bycol free us                          # the rows appear as they come
lsof -i | bycol --list                            # which columns are there?
docker images | bycol size repository | sort -h   # the smallest first, under the header
```

- **Names:** case, spaces and symbols do not matter, and the start of a name is enough: `container-id`, `cpu`, `mounted`. A number works too, for columns without a name.
- **Conditions:** `=` and `!=` compare the whole value, `~` and `!~` look for a part of it. `<`, `>`, `<=` and `>=` understand numbers, `80%`, `1.5G`, `1,5G`, `142 MB`, `3d2h` and `3 weeks ago`. With several `-w`, a row must meet all of them.
- **Output:** aligned, `--tsv`, `--csv` or `--json`.
- **Without a header:** with `--headless`, the columns are numbers: `ls -l | bycol --headless 5 9 -w '5>1000000'`. A name with spaces is one value, unless all the names have a space in the same place: `--list` shows it.

It also reads tables with borders (`psql`, `mysql`, Markdown), underlined headers (`pip list`, PowerShell), tabs, titles before the header (`netstat`, `nodetool status`), headers of two lines (`iostat` on macOS), rows cut in two lines (old versions of `df`), and several tables with the same columns (`kubectl get all`).

## When it is not sure, it says so

Some commands do not make room for a long value, and the rest of its row moves to the right. `bycol` puts each value back in the most likely column. If there is more than one way to read a row, it says which line to check, on the standard error:

```
bycol: check line 19, 117 of the input: it does not line up with the header
```

A row whose value cannot be compared is left out, and that is said too. So is `1,024` when other columns have decimal commas, because it can be two numbers:

```
bycol: 2 rows are left out, because their SIZE cannot be compared, such as 'N/A'
```

With a command that does not end, the rows appear each time that it stops for 0.3 seconds, once the columns are clear. If it never stops, as `while true; do ps aux; done`, they appear every 2 seconds or every 8 MB. If later rows show that an earlier one was read wrongly, it says which one.

The width of the columns that it writes is the one of the first rows, so a longer value that comes later moves the rest of its row. `--tsv`, `--csv` and `--json` do not have that problem.

A table that was pasted without the spaces that aligned it is read by words, if every row has as many as the header. It always gives a warning, because an empty cell cannot be seen there.

A wrong name is an error that lists the columns, with exit code 2.

## How well it works

Checked in December 2026 with outputs that were not used to write it:

| Outputs | Result |
| --- | --- |
| 65 outputs of Linux and macOS commands from the tests of [jc](https://github.com/kellyjonbrazil/jc), against the values that jc expects | 99.8 % of 54,366 values equal at the first attempt, and 49 outputs without any difference. More than half of the values are from one long `lsof` |
| 4,483 tables of `kubectl`, `docker` and `helm` pasted in 2,330 GitHub issues, against a cut at the header positions | 98.6 % of the tables equal at the first attempt. In most of the others, the simple cut was the wrong one. `awk '{print $N}'` gets 83 % of the 107,129 values |
| 1,395 tables of `ps aux`, `df` and `lsof` pasted in GitHub issues, against the shape of their values | 1,360 equal at the first attempt. 123 of the 11,500 rows are wrong, and 41 of them without a warning |

The mistakes that are left are mostly in tables that someone edited by hand, or in `lsof` when a column is empty in a row that a long value has moved.

## What it does not do

- Read what `ss -i` writes under each socket. It leaves those lines out, and says how many.
- Tables without a header whose values do not line up, such as `ping`.
- Compare a number without a unit with a size: `rss>1G` is an error in `ps`, because its numbers can be bytes or kilobytes.
- Read well the outputs whose names or rows do not show where a column ends: `nvidia-smi`, `/proc/partitions` and `rados bench` get wrong columns, the `+` of `who -aH` goes with the line, and in old versions of `ss` the process, which has no name, goes in `Peer Address`. There is no warning for these. `--list` shows the columns that it sees.
- Guess a value that the command has cut. If the command can give you exact data, with `docker --format`, `kubectl -o` or `--json`, that is safer in a script that deletes things.

## Development

```bash
cargo test
```

If it reads a table wrongly, open an issue with the output, after taking out private names. [CONTRIBUTING.md](CONTRIBUTING.md) says where each thing is and how to correct one.

To release, change the version in `Cargo.toml` and push a tag such as `v0.2.0`. GitHub builds the programs for Linux, macOS and Windows and leaves them, with their checksums, in a draft release.

## License

[MIT](LICENSE)
