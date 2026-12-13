# Doll for VS Code

[Doll](https://github.com/eniac-caine/Doll) is a programming language for money: exact
decimals, real currencies and plain English. This extension makes writing it nice.

- **Colours** for keywords, money such as `19.99 USD`, percentages, dates, formulas and records.
- **Problems as you type**, in Doll's plain English, underlined where they are. Adding
  `10 USD + 5 EUR`? You'll know before you run anything.
- **Hover** over a name to see what it is: `price: an amount in USD`.
- **Go to definition** (F12), even into other files and packages.
- **Completion** of your names, keywords and every standard library formula.
- **Formatting** with `doll fmt`, on save.
- **Run and test buttons** at the top right of any `.doll` file (or Ctrl+F5).
- **Snippets** for `formula`, `record`, `test`, `if`, `for each` and reading data.

## You need Doll

The editor features come from the `doll` command (Doll 0.6.2 or newer). If it isn't installed,
the extension offers to install it. Or install it yourself:

macOS and Linux:

```
curl -fsSL https://raw.githubusercontent.com/eniac-caine/Doll/main/install.sh | sh
```

Windows (PowerShell):

```
irm https://raw.githubusercontent.com/eniac-caine/Doll/main/install.ps1 | iex
```

The extension finds `doll` on your PATH or in `~/.doll/bin`. To use another one, set
**Doll: Path** (`doll.path`) in Settings.

## Commands

| Command | Does |
|---|---|
| Doll: Run this file | `doll run` on the open file, in a terminal |
| Doll: Run this file's tests | `doll test` on the open file |
| Doll: Restart the language server | after updating Doll |

New to Doll? Start with the [getting started guide](https://github.com/eniac-caine/Doll/blob/main/docs/getting-started.md).
