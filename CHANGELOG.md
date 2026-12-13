# Changes

The extension has its own version numbers, separate from the language's: the extension
counts from 0.1.0 (tags `vscode-v0.1.0`, …), the language from its own (tags `v0.7.1`, …).
The extension works with Doll (the language) 0.6.2 or newer.

## 0.1.0

The first release on its own, from the `vscode` branch.

- Colours for Doll code, money, percentages and dates, including the table phrases
  (`where`, `sorted by`, `grouped by`, `each … in`, `first of`, `write … to`) and
  module `text`.
- Problems as you type, hover, go to definition, completion and formatting on save,
  through `doll lsp`.
- Run and test buttons, and snippets.

Before this, the same extension was packaged with the language's releases (Doll 0.6.2,
0.7.0) under the language's numbers, and briefly released as `vscode-v0.7.1`. Those
numbers are retired: 0.1.0 replaces them. The installers install it over any of them.
