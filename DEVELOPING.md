# Developing the Doll extension for VS Code

This branch, `vscode`, holds only the extension. The language lives on `main`. The two
have separate versions, workflows and tags:

| | Language | Extension |
|---|---|---|
| Branch | `main` | `vscode` |
| Version | `Cargo.toml` | `package.json` |
| Tag | `v0.7.1` | `vscode-v0.7.1` |
| Release | `doll` for every platform; marked latest | `doll-vscode.vsix`; never marked latest |

The installers on `main` download the extension from the release `vscode-latest`, which
every extension release updates. So releasing one never needs the other.

## Working on it

```
npm ci
npm run test:grammar                       # colours
DOLL_TOKEN_RS=../doll/crates/doll-syntax/src/token.rs npm run test:grammar   # also every keyword
DOLL_PATH=$(command -v doll) npm run test:editor   # a real VS Code, with the doll you name
npm run package                            # makes doll.vsix
```

The editor test needs a `doll` that has `doll lsp` (0.6.2 or newer). CI uses the latest
released `doll`.

## Releasing

1. Update `version` in `package.json` (and `npm install` to update the lock file) and add
   a section to `CHANGELOG.md`.
2. Commit on `vscode` and push. CI tests the extension.
3. Tag and push: `git tag -a vscode-v0.7.2 -m "…"` and `git push origin vscode-v0.7.2`.

The release workflow checks that the tag matches `package.json`, tests again, and
publishes the release, `vscode-latest`, and (once their tokens are secrets) the
Marketplace and Open VSX.

## When the language adds words

Colours for new keywords and phrases go in `syntaxes/doll.tmLanguage.json`, with a case
in `test/grammar.test.js`. The keyword check reads the list from `main`, so CI fails if a
new reserved word has no colour.
