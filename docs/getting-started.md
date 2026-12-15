# Getting started with Doll

This guide takes you from nothing to a working Doll program in a few minutes.
You need nothing else installed: no Rust, no C compiler, no other language.

## 1. Install

**macOS and Linux**, in a terminal:

```
curl -fsSL https://raw.githubusercontent.com/eniac-caine/Doll/main/install.sh | sh
```

**Windows**, in PowerShell:

```
irm https://raw.githubusercontent.com/eniac-caine/Doll/main/install.ps1 | iex
```

The installer downloads the `doll` command for your computer, checks it against its
published SHA-256 checksum, puts it in `~/.doll/bin` (on Windows,
`%USERPROFILE%\.doll\bin`), and adds that folder to your PATH. It needs no
administrator rights and changes nothing else. When it finishes, it shows the welcome.

Open a new terminal and check it worked:

```
doll --version
```

Run `doll` on its own at any time to see the welcome again.

### Your editor

If VS Code is installed, the installer adds the **Doll extension** too. It gives:

- colours for Doll code, money and dates;
- problems underlined as you type, in the same plain English as `doll check`;
- what a name is when you hover over it (`price: an amount in USD`), and F12 to go to
  where it was defined;
- completion of your names, keywords and every library formula;
- `doll fmt` on save, and a run button at the top right of any `.doll` file.

If VS Code came later, run the install command again: it always adds the newest
extension, which has its own versions and releases (`vscode-v…`), separate from the
language's (`v…`). Other editors can use the same features through `doll lsp`, a
standard language server.

## 2. Your first program

In any folder:

```
doll hello
```

That makes `hello.doll` there and runs it:

```
1 + 1 = 2
3 lattes: 13.50 USD
0.1 + 0.2 = 0.3
```

Open `hello.doll` in any editor, change something, and run it again with
`doll run hello.doll` (or just `doll run hello`). If `hello.doll` is already there,
`doll hello` leaves it alone and runs it.

### A project

For anything bigger, make a project:

```
doll new my_app
cd my_app
doll run
```

It prints `1 + 1 = 2`. `doll new` made a folder with these files:

| File | What it is |
|---|---|
| `main.doll` | your program, which `doll run` runs |
| `lib.doll` | what other projects can use from this one (see step 6) |
| `doll.toml` | the project's name, version and the packages it uses |

Open `main.doll` in any editor:

```doll
// main.doll: your program. Run it with `doll run`.

show "1 + 1 =", 1 + 1;

// `doll test` runs the tests.
test "adding works" {
    expect 1 + 1 == 2;
}
```

`show` writes its values on one line, separated by spaces. Every statement ends with `;`.

## 3. Money, exactly

Add these lines to `hello.doll` (or `main.doll`) and run it again:

```doll
price is 19.99 USD;
quantity is 3;
show "Three cost", price * quantity;      // Three cost 59.97 USD

show 0.1 + 0.2;                           // 0.3, exactly, not 0.30000000000000004

rate is 5%;
show "Interest on 1000 USD:", 1000 USD * rate;   // 50.00 USD
```

Doll keeps money exact and checks it before running. Try adding dollars to euros:

```doll
oops is 10 USD + 5 EUR;
```

`doll run` refuses, and says why:

```
Problem on line 1 of main.doll:

    oops is 10 USD + 5 EUR;
            ^^^^^^^^^^^^^^
    You can't add USD and EUR.

    Try: convert one of them first, such as `convert 5 EUR to USD at rate`
```

## 4. Formulas and tests

A formula is a calculation you name once and use anywhere:

```doll
formula monthly_payment(amount as money, yearly_rate as percent, months as whole) {
    r is yearly_rate / 12;
    answer round amount * r / (1 - (1 + r) ^ -months) to 2 decimals;
}

show monthly_payment(200_000 USD, 6%, 360);          // 1199.10 USD

test "the bank's figure" {
    expect monthly_payment(200_000 USD, 6%, 360) == 1199.10 USD;
}
```

```
doll test
```

```
✓ adding works
✓ the bank's figure
2 tests passed
```

## 5. The commands you will use every day

| Command | Does |
|---|---|
| `doll hello` | makes `hello.doll` here and runs it |
| `doll run` | runs a project's `main.doll` (or `doll run file.doll` for any file) |
| `doll test` | runs the tests |
| `doll check` | finds problems without running |
| `doll fmt` | lays out every `.doll` file here the standard way (`--check` only reports) |
| `doll build` | makes a program that runs on its own, without Doll installed |
| `doll new name` | makes a new project |
| `doll repl` | type Doll and see each result at once |
| `doll help` | lists every command |

A single file works too, without a project: write `hello.doll` and run
`doll run hello.doll`.

## 6. Packages

The standard library comes with Doll; you only say which part you use, at the top of
the file. `use maths;` brings in a whole module; `use … from` brings in only what you name:

```doll
use maths;
use npv from finance;

show sin(pi / 6);                             // 0.5

flows are -1000 USD, 300 USD, 400 USD, 500 USD;
show round npv(5%, flows) to 2 decimals;      // 80.44 USD
```

Other people's packages are added to your project with `doll add`, from a folder or a
Git repository:

```
doll add loan_tools --path ../loan_tools
doll add rates --git https://github.com/someone/rates --tag v1.2.0
```

Then `use loan_tools;` brings in what that package shares. `doll.lock` records the exact
version of each one, so the project builds the same everywhere; keep it with your code.
Packages are plain Doll: using one never runs anything on your computer. More in
[packages.md](packages.md).

## 7. Reading data

```doll
record Sale {
    month as date;
    region as text;
    amount as money with 2 decimals;
}

sales are read from "sales.csv" as Sale in EUR or stop;
show "Sales:", count of sales;
```

CSV, Excel and SQLite files work the same way. See [packages.md](packages.md) §2.

Then work with the whole table at once, and write the result to a new file:

```doll
north are sales where region == "North" sorted by amount descending;
show "North total:", total of amount in north;

write north to "north.xlsx" sheet "North";
```

`where`, `sorted by`, `grouped by` and `each … in` are explained in the
[README](../README.md#working-with-tables).

## 8. From Python and Excel

Every formula whose inputs declare their kinds can be called from Python:

```
pip install https://github.com/eniac-caine/Doll/releases/latest/download/doll_lang-0.12.0-py3-none-any.whl
```

```python
from doll import Doll, Money, Percent

with Doll("loans.doll") as loans:
    print(loans.monthly_payment(Money("200000", "USD"), Percent("6"), 360))   # 1199.10 USD
```

For Excel, `python -m doll.excel loans.doll --currency USD > loans_excel.py` makes an
[xlwings](https://www.xlwings.org) module, and the formulas become Excel functions. See
[python/README.md](../python/README.md).

For notebooks, add the Jupyter kernel and choose "Doll" as a notebook's kernel:

```
pip install "doll_lang[jupyter] @ https://github.com/eniac-caine/Doll/releases/latest/download/doll_lang-0.12.0-py3-none-any.whl"
python -m doll.kernel install
```

Each cell builds on the ones before, a last line without `;` shows its value, and
`chart line of prices to "prices.svg";` draws a chart under the cell.

## 9. Sharing your program

```
doll build
```

in a project called `my_app` makes `my_app` (on Windows, `my_app.exe`). Copy it to any computer of the same kind and it
runs there, with no Doll installed.

## 10. Updating and removing

To move to the newest Doll, run the install command again (`doll upgrade` shows it).
Your projects stay as they are.

To remove Doll, delete the `.doll` folder in your home folder, and the line marked
`# Doll` from your shell's start-up file (`~/.zshrc`, `~/.bashrc` or `~/.profile`). On
Windows, also remove `%USERPROFILE%\.doll\bin` from your user PATH in *Edit environment
variables for your account*.

## Where to go next

- [README](../README.md): the language at a glance
- [DESIGN.md](DESIGN.md): every feature, explained
- [types.md](types.md) and [library.md](library.md): the exact rules and every function
- [examples/](../examples): finished programs, each with its expected output
