// Checks the colouring rules: each piece of a line of Doll gets the scope it should.
// Run with `npm run test:grammar`.

const fs = require("fs");
const path = require("path");
const assert = require("assert");
const vsctm = require("vscode-textmate");
const oniguruma = require("vscode-oniguruma");

const wasm = fs.readFileSync(require.resolve("vscode-oniguruma/release/onig.wasm")).buffer;
const onigLib = oniguruma.loadWASM(wasm).then(() => ({
  createOnigScanner: (patterns) => new oniguruma.OnigScanner(patterns),
  createOnigString: (s) => new oniguruma.OnigString(s),
}));

const registry = new vsctm.Registry({
  onigLib,
  loadGrammar: async () =>
    vsctm.parseRawGrammar(
      fs.readFileSync(path.join(__dirname, "../syntaxes/doll.tmLanguage.json"), "utf8"),
      "doll.tmLanguage.json"
    ),
});

/** The scope of each piece of `line`, as [text, last scope] pairs. */
function scopes(grammar, line) {
  const { tokens } = grammar.tokenizeLine(line, vsctm.INITIAL);
  return tokens
    .map((t) => [line.slice(t.startIndex, t.endIndex), t.scopes[t.scopes.length - 1]])
    .filter(([text]) => text.trim() !== "");
}

function expect(grammar, line, wanted) {
  const got = new Map(scopes(grammar, line).map(([text, scope]) => [text.trim(), scope]));
  for (const [text, scope] of Object.entries(wanted)) {
    assert.strictEqual(got.get(text), scope, `"${text}" in: ${line}\n${JSON.stringify([...got])}`);
  }
}

registry.loadGrammar("source.doll").then((g) => {
  expect(g, 'price is 19.99 USD;   // a price', {
    price: "source.doll",
    is: "keyword.other.doll",
    "19.99": "constant.numeric.money.doll",
    USD: "support.constant.currency.doll",
    "// a price": "comment.line.double-slash.doll",
  });
  expect(g, "formula monthly_payment(amount as money, rate as percent) {", {
    formula: "keyword.other.formula.doll",
    monthly_payment: "entity.name.function.doll",
    money: "storage.type.doll",
    percent: "storage.type.doll",
  });
  expect(g, 'show "1 + 1 =", round npv(5%, flows) to 2 decimals;', {
    show: "keyword.other.doll",
    "1 + 1 =": "string.quoted.double.doll",
    npv: "support.function.doll",
    "5%": "constant.numeric.percent.doll",
    "2": "constant.numeric.doll",
  });
  expect(g, "if due < 2026-12-31 and not paid { fail \"late\"; }", {
    if: "keyword.control.doll",
    "2026-12-31": "constant.numeric.date.doll",
    and: "keyword.operator.word.doll",
    not: "keyword.operator.word.doll",
    fail: "keyword.control.doll",
  });
  expect(g, "record Loan { amount as money; }", {
    record: "keyword.other.type.doll",
    Loan: "entity.name.type.doll",
  });
  expect(g, "loan is Loan with amount 5 USD, paid yes;", {
    Loan: "entity.name.type.doll",
    yes: "constant.language.doll",
    with: "keyword.other.doll",
  });
  expect(g, "total is pay(price) + my_fee(1_000);", {
    pay: "entity.name.function.call.doll",
    my_fee: "entity.name.function.call.doll",
    "1_000": "constant.numeric.doll",
  });

  // Phrases for tables; `first` is a plain name unless `of` follows it.
  expect(g, "top is first of sales where it > 1 USD sorted by amount descending;", {
    first: "keyword.other.doll",
    where: "keyword.other.doll",
    it: "constant.language.doll",
    sorted: "keyword.other.doll",
    descending: "keyword.other.doll",
  });
  expect(g, 'first is 5; write sales grouped by region to "out.csv";', {
    first: "source.doll",
    write: "keyword.other.doll",
    grouped: "keyword.other.doll",
  });

  // Times and module `dates` (Doll 0.8).
  expect(g, 'open is 2026-12-14 09:30:05.25 in "America/New_York"; t is now;', {
    "2026-12-14": "constant.numeric.date.doll",
    "09:30:05.25": "constant.numeric.time.doll",
    now: "constant.language.doll",
  });
  expect(g, "d is adjust(day, euro_target, modified_following);", {
    adjust: "support.function.doll",
  });

  // Every Doll keyword is coloured: the list comes from the compiler's source, which is
  // on the `main` branch. CI downloads it and names it in DOLL_TOKEN_RS.
  const tokenPath = process.env.DOLL_TOKEN_RS;
  if (!tokenPath) {
    console.log("Grammar: all checks passed (set DOLL_TOKEN_RS to crates/doll-syntax/src/token.rs to check every keyword too).");
    return;
  }
  const token = fs.readFileSync(tokenPath, "utf8");
  const block = token.slice(token.indexOf("keywords! {"));
  const words = [...block.slice(0, block.indexOf("\n}")).matchAll(/=> "([a-z_]+)"/g)].map((m) => m[1]);
  assert.ok(words.length > 30, "found the keywords");
  for (const word of words) {
    const scope = scopes(g, `${word} `)[0][1];
    assert.notStrictEqual(scope, "source.doll", `keyword "${word}" isn't coloured`);
  }
  console.log(`Grammar: all checks passed (${words.length} keywords).`);
}).catch((e) => {
  console.error(e.message);
  process.exit(1);
});
