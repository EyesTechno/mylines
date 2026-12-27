# Contributing

## A result that is wrong

The most useful issue has three things: the file before, the file after your change, and the command of the formatter. Say which line should have stayed, or should have changed. If the code is private, a few lines that fail in the same way are enough.

## Run the checks

You need [Rust](https://rustup.rs) 1.83 or later, with `rustfmt` and `clippy`, and git. There are no dependencies.

```bash
cargo test
cargo fmt --check
cargo clippy --all-targets -- --deny warnings
```

GitHub runs the same, on Linux, macOS and Windows. The tests make small git repositories and format them with `rustfmt`, so they need no other formatter.

## How it works

1. `src/git.rs` and `src/touched.rs` find the lines of the person.
2. `src/formatter.rs` runs the formatter on the whole file, and `src/answer.rs` checks that what it wrote is the same code.
3. `src/edits.rs` cuts the work of the formatter into the smallest pieces that make sense alone.
4. `src/choice.rs` keeps the pieces on the lines of the person, and the few others that those need.
5. `src/indent.rs` fits the indentation when the lines around are not formatted.

`src/staged.rs` and `src/merge.rs` are for `--staged`, and `src/editor.rs` for `--stdin-filepath`.

## Correct a result

1. Add a test that fails: `tests/commands.rs` for files, `tests/staged.rs` for `--staged`, `tests/editor.rs` for editors.
2. The program knows no language and no formatter, and it should stay so. A rule for one of them alone is not the way.
3. If a piece cannot be separated from the rest, the program has to leave the lines as they are and say it. Code that no longer works is the worst result that it can give.
