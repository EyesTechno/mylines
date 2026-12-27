# mylines

Runs any code formatter, but **only on the lines that you changed**.

You change one line of a file that nobody has ever formatted:

```diff
   for line in order['lines']:
-    sum+=line['price']*line['units']
+    if line['units']>0: sum+=round( line['price']*line['units'],2 )
   return sum+taxes
```

`black orders.py` would now change 8 of its 10 lines. `mylines "black -q -"` changes yours:

```diff
   for line in order['lines']:
-    sum+=line['price']*line['units']
+    if line["units"] > 0:
+        sum += round(line["price"] * line["units"], 2)
   return sum+taxes
```

The old code stays as it was, the review shows only your work, and `git blame` still says who wrote each line.

## Install

[Download the program](https://github.com/EyesTechno/mylines/releases/latest) for Linux, macOS or Windows and put it in a folder of your `PATH`. On Linux and macOS, this gets the right one:

```bash
case $(uname -sm) in
  'Darwin arm64') target=aarch64-apple-darwin ;;
  'Darwin x86_64') target=x86_64-apple-darwin ;;
  'Linux aarch64') target=aarch64-unknown-linux-musl ;;
  *) target=x86_64-unknown-linux-musl ;;
esac
curl -fsSL "https://github.com/EyesTechno/mylines/releases/latest/download/mylines-$target.tar.gz" | tar -xz
sudo mkdir -p /usr/local/bin && sudo install "mylines-$target/mylines" /usr/local/bin/
```

Or build it with [Rust](https://rustup.rs) 1.83 or later:

```bash
cargo install --git https://github.com/EyesTechno/mylines
```

It needs git.

## Use

Give it the command of your formatter, in quotes, and which files:

```bash
mylines "black -q -" "*.py"
mylines "ruff format --stdin-filename {} -" "*.py"
mylines "npx prettier --stdin-filepath {}" src/
mylines "clang-format --assume-filename={}" "*.c" "*.h"
mylines "rustfmt --edition 2021" "*.rs"
mylines "shfmt -i 2" "*.sh"
```

The command has to read the code and write the result, as all of these do. `{}` is the path of the file. If it writes something else, such as the messages of a linter, `mylines` says so and changes nothing. But do not give it a command that rewrites the whole project, such as `cargo fmt`: it would do that.

If yours only rewrites files, add `--in-place`:

```bash
mylines --in-place "dprint fmt" "*.ts"
mylines --in-place "./scripts/format.sh" src/
```

It gets the path of a copy, at the end of the command or where you put `{}`. The copy is a hidden file in the folder of yours, so that the formatter finds the same configuration. Your file only changes when the result is ready. If you stop the program, a copy such as `.mylines-4021-0-code.ts` can stay there: delete it.

Your lines are the ones that `git diff` shows as added: by default, the ones that are not in the last commit. In a branch or in CI, `--since` adds the ones in its commits:

```bash
mylines --since origin/main "black -q -" "*.py"           # all the lines of this branch
mylines --check --since origin/main "black -q -" "*.py"   # change nothing, and fail if one needs format
```

In GitHub Actions, `actions/checkout` needs `fetch-depth: 0` for that.

In the middle of a merge it does nothing, because the lines of the other branch would look like yours. A file with a conflict stays as it is.

## In an editor

With `--stdin-filepath`, `mylines` reads the code of a file, also if it is not saved, and writes all of it with your lines formatted. It does not touch the file:

```bash
mylines --stdin-filepath src/orders.py "black -q -" < src/orders.py
```

Any editor that can run a formatter in this way can use it. In Neovim, with [conform.nvim](https://github.com/stevearc/conform.nvim):

```lua
require("conform").setup({
  formatters = {
    mylines_black = { command = "mylines", args = { "--stdin-filepath", "$FILENAME", "black -q -" } },
  },
  formatters_by_ft = { python = { "mylines_black" } },
})
```

If the code has an error, it writes nothing and exits with 2, and the editor keeps your text.

## In a commit hook

`--staged` looks only at the lines that are staged. The format goes to what is staged and to the file in the folder. Nothing else is staged, and what you have not staged stays as it was, also in the same file.

With [husky](https://typicode.github.io/husky/), in `.husky/pre-commit`:

```bash
mylines --staged "npx prettier --stdin-filepath {}" "*.js" "*.ts"
```

With [lefthook](https://lefthook.dev), in `lefthook.yml`:

```yaml
pre-commit:
  jobs:
    - run: mylines --staged "npx prettier --stdin-filepath {}" "*.js" "*.ts"
```

With [pre-commit](https://pre-commit.com), which installs `mylines` but not your formatter. It already hides what is not staged, so here without `--staged`:

```yaml
repos:
  - repo: https://github.com/EyesTechno/mylines
    rev: v1.0.0
    hooks:
      - id: mylines
        args: ["black -q -"]
        files: \.py$
```

As with other formatters there, the first commit fails and you stage the result. In CI, `pre-commit run --from-ref origin/main --to-ref HEAD` looks at the lines of the branch.

When it is not surely safe, `--staged` leaves the file alone and says why: for example, if you changed a staged line again, or with Git LFS. It does nothing for `git commit PATH`, and when lefthook has hidden a part of a file.

## Why not just keep the parts of the diff that touch my lines?

Because half of a change can break the code: the formatter may open a bracket on your line and close it on another one, or move a whole block. `mylines` checks its result with the formatter itself. If the formatter turns the result and your original file into the same text, and no name is there more or fewer times than it should, they are the same code. If not, it adds the fewest other lines that make it true. If that needs more than 20 lines, it leaves yours alone and says so.

Your lines also have to fit where they are. In a file with two spaces of indentation, a line inside an old block keeps two spaces even if the formatter wants four. A new function gets the four.

## How well it works

Measured once, on the last 120 changed files of fifteen projects that were not used to write it. Of these 1,800 files, 50 are not in the table, most of them shell scripts, because the formatter cannot read them. Other projects had shown what to fix before.

| Formatter | Projects | Lines to format | Formatted | Other lines changed | With the whole file |
| --- | --- | ---: | ---: | ---: | ---: |
| Ruff | eventlet, pexpect, cherrypy | 317 | 317 | 20 | 14,544 |
| Prettier | backbone, video.js, knockout, theia, foundation-sites, kubespray | 1,891 | 1,891 | 62 | 88,136 |
| clang-format | haproxy, tcpdump, libevent | 1,002 | 1,002 | 192 | 197,013 |
| shfmt | dehydrated, Bash-Snippets, yet-another-bench-script | 388 | 388 | 22 | 61,010 |

- The code stayed the same in all of them. That was checked with parsers: the ones of Python, TypeScript, YAML and bash, and acorn. For C and SCSS, by comparing the characters that are not white space, and in SCSS also without what Prettier writes in another way, such as quotes. The check pointed at four files. In one, shfmt had written `[[ -h` as `[[ -L`, which is the same test. In three, it had taken a `/*` in a text for a comment.
- Keeping only the parts of the diff that touch your lines changed the code in 29 of them.
- A second run changed one file again. Prettier alone does the same with that file.
- The table does not count 983 lines where the formatter would only move an old block to another indentation.
- `--staged` was tried on the same files, with random changes that were not staged. In 524 files your lines got their format in both places. It left 198 alone. No change that was not staged was lost.
- A line of yours can stay without format, if it needs more than 20 others. Here that never happened, but it did with 2 of 4,714 lines in the projects that had shown what to fix.

## What it does not do yet

- Reordering imports: a new import gets its format, but it may stay where you wrote it.

If you can format the whole project in one commit, do that, and add the commit to [`.git-blame-ignore-revs`](https://git-scm.com/docs/git-blame#Documentation/git-blame.txt---ignore-revs-fileltfilegt). `mylines` is for when you cannot: old code with many open branches, or a project that is not yours.

## Development

[CONTRIBUTING.md](CONTRIBUTING.md) says how to run the tests, where each thing is and what to send when a result is wrong.

## Licence

[MIT](LICENSE)
