// Runs inside VS Code: opens Doll files and checks what the extension and `doll lsp` do.

const assert = require("assert");
const path = require("path");
const vscode = require("vscode");

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** Waits until `check` returns something truthy, or fails after `ms`. */
async function until(what, check, ms = 30000) {
  const end = Date.now() + ms;
  for (;;) {
    const value = await check();
    if (value) return value;
    if (Date.now() > end) throw new Error(`Timed out waiting for ${what}`);
    await sleep(200);
  }
}

async function open(name) {
  const folder = vscode.workspace.workspaceFolders[0].uri.fsPath;
  const doc = await vscode.workspace.openTextDocument(path.join(folder, name));
  await vscode.window.showTextDocument(doc);
  return doc;
}

const steps = [
  async function theLanguageIsKnown() {
    const doc = await open("hello.doll");
    assert.strictEqual(doc.languageId, "doll");
    const ext = vscode.extensions.all.find((e) => e.packageJSON.name === "doll");
    await until("the extension to start", () => ext && ext.isActive);
    try {
      await until("the language server", () => ext.exports.status() === "running", 20000);
    } catch (e) {
      throw new Error(`${e.message}: ${ext.exports.status()} (DOLL_PATH=${process.env.DOLL_PATH})`);
    }
  },

  async function problemsShowWhereTheyAre() {
    const doc = await open("oops.doll");
    const problems = await until("problems", () => {
      const d = vscode.languages.getDiagnostics(doc.uri);
      return d.length > 0 && d;
    });
    assert.match(problems[0].message, /USD and EUR/);
    assert.strictEqual(problems[0].range.start.line, 1);
  },

  async function fixingTheProblemClearsIt() {
    const doc = await open("oops.doll");
    const editor = vscode.window.activeTextEditor;
    await editor.edit((e) => e.replace(doc.lineAt(1).range, "total is price + 5 USD;"));
    await until("problems to clear", () => vscode.languages.getDiagnostics(doc.uri).length === 0);
  },

  async function hoverSaysWhatANameIs() {
    const doc = await open("hello.doll");
    const line = doc.getText().split("\n").findIndex((l) => l.startsWith("show \"3 lattes"));
    const at = new vscode.Position(line, doc.lineAt(line).text.indexOf("latte *") + 1);
    const hovers = await until("a hover", async () => {
      const h = await vscode.commands.executeCommand("vscode.executeHoverProvider", doc.uri, at);
      return h && h.length > 0 && h;
    });
    const text = hovers[0].contents.map((c) => c.value || c).join(" ");
    assert.match(text, /latte.*an amount in USD/);
  },

  async function goToDefinition() {
    const doc = await open("hello.doll");
    const line = doc.getText().split("\n").findIndex((l) => l.startsWith("show \"3 lattes"));
    const at = new vscode.Position(line, doc.lineAt(line).text.indexOf("latte *") + 1);
    const where = await vscode.commands.executeCommand("vscode.executeDefinitionProvider", doc.uri, at);
    assert.ok(where.length > 0, "a definition");
    const target = where[0].range || where[0].targetRange;
    assert.match(doc.lineAt(target.start.line).text, /^latte is 4.50 USD;/);
  },

  async function completionOffersNames() {
    const doc = await open("hello.doll");
    const list = await vscode.commands.executeCommand(
      "vscode.executeCompletionItemProvider",
      doc.uri,
      new vscode.Position(doc.lineCount - 1, 0)
    );
    const labels = list.items.map((i) => (typeof i.label === "string" ? i.label : i.label.label));
    for (const wanted of ["latte", "formula", "npv"]) {
      assert.ok(labels.includes(wanted), `completion offers ${wanted}`);
    }
  },

  async function formattingTidiesTheFile() {
    const doc = await open("messy.doll");
    const edits = await vscode.commands.executeCommand("vscode.executeFormatDocumentProvider", doc.uri, {
      tabSize: 4,
      insertSpaces: true,
    });
    assert.ok(edits && edits.length > 0, `edits: ${JSON.stringify(edits)}`);
    // VS Code may split one edit into smaller ones; applied, they give the tidy file.
    const editor = vscode.window.activeTextEditor;
    await editor.edit((b) => edits.forEach((e) => b.replace(e.range, e.newText)));
    assert.strictEqual(
      doc.getText().replace(/\r\n/g, "\n"),
      "formula double(x as whole) {\n    answer x * 2;\n}\nshow double(21);\n"
    );
  },
];

async function run() {
  for (const step of steps) {
    try {
      await step();
      console.log(`  ok  ${step.name}`);
    } catch (e) {
      console.error(`  FAILED  ${step.name}: ${e.message}`);
      throw e;
    }
  }
  console.log(`Editor: all ${steps.length} checks passed.`);
}

module.exports = { run };
