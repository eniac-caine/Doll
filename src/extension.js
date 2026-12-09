// The Doll extension: starts `doll lsp` for problems, hover, completion, go to
// definition and formatting, and adds buttons to run a file and its tests.

const vscode = require("vscode");
const { LanguageClient } = require("vscode-languageclient/node");
const cp = require("child_process");
const fs = require("fs");
const os = require("os");
const path = require("path");

const GUIDE = "https://github.com/eniac-caine/Doll/blob/main/docs/getting-started.md";
/** The first Doll with `doll lsp`. */
const NEEDS = [0, 6, 2];

let client;
let terminal;
/** Whether the language server runs, or why not: for people and for the tests. */
let status = "starting";

/** Where the doll command is: the setting, DOLL_PATH, PATH, then ~/.doll/bin. */
function findDoll() {
  const setting = vscode.workspace.getConfiguration("doll").get("path");
  if (setting) return setting;
  if (process.env.DOLL_PATH) return process.env.DOLL_PATH;
  const exe = process.platform === "win32" ? "doll.exe" : "doll";
  for (const dir of (process.env.PATH || "").split(path.delimiter)) {
    if (dir && fs.existsSync(path.join(dir, exe))) return path.join(dir, exe);
  }
  const home = process.env.DOLL_INSTALL || path.join(os.homedir(), ".doll");
  const installed = path.join(home, "bin", exe);
  return fs.existsSync(installed) ? installed : undefined;
}

/** The version of a doll command, such as [0, 6, 2], or undefined if it won't run. */
function versionOf(doll) {
  try {
    const out = cp.execFileSync(doll, ["--version"], { encoding: "utf8", timeout: 10000 });
    const m = /(\d+)\.(\d+)\.(\d+)/.exec(out);
    return m ? m.slice(1, 4).map(Number) : undefined;
  } catch {
    return undefined;
  }
}

function older(a, b) {
  for (let i = 0; i < 3; i++) if (a[i] !== b[i]) return a[i] < b[i];
  return false;
}

function installCommand() {
  return process.platform === "win32"
    ? "irm https://raw.githubusercontent.com/eniac-caine/Doll/main/install.ps1 | iex"
    : "curl -fsSL https://raw.githubusercontent.com/eniac-caine/Doll/main/install.sh | sh";
}

async function offerInstall(message) {
  const choice = await vscode.window.showWarningMessage(message, "Install Doll", "Open the guide");
  if (choice === "Install Doll") {
    const t = vscode.window.createTerminal("Install Doll");
    t.show();
    t.sendText(installCommand());
  } else if (choice === "Open the guide") {
    vscode.env.openExternal(vscode.Uri.parse(GUIDE));
  }
}

async function startServer(context) {
  const doll = findDoll();
  if (!doll) {
    status = "Doll isn't installed, so problems, hover and formatting are off. Colours still work.";
    offerInstall(status);
    return;
  }
  const version = versionOf(doll);
  if (!version) {
    status = `${doll} doesn't run. Reinstall Doll, or set doll.path in Settings.`;
    offerInstall(status);
    return;
  }
  if (older(version, NEEDS)) {
    status = `Doll ${version.join(".")} is too old for the editor features (they need ${NEEDS.join(".")}). Install the newest Doll.`;
    offerInstall(status);
    return;
  }
  client = new LanguageClient(
    "doll",
    "Doll",
    { command: doll, args: ["lsp"] },
    {
      documentSelector: [{ scheme: "file", language: "doll" }],
      synchronize: { fileEvents: vscode.workspace.createFileSystemWatcher("**/{*.doll,doll.toml}") },
    }
  );
  try {
    await client.start();
    status = "running";
  } catch (e) {
    status = `The Doll language server didn't start: ${e.message}`;
    vscode.window.showErrorMessage(status);
    return;
  }
  context.subscriptions.push({ dispose: () => client && client.stop() });
}

/** Runs `doll <command> <file>` for the open file in the Doll terminal. */
async function runInTerminal(command) {
  const editor = vscode.window.activeTextEditor;
  if (!editor || editor.document.languageId !== "doll") {
    vscode.window.showInformationMessage("Open a .doll file first.");
    return;
  }
  await editor.document.save();
  const doll = findDoll();
  if (!doll) {
    offerInstall("Doll isn't installed yet.");
    return;
  }
  if (!terminal || terminal.exitStatus !== undefined) {
    terminal = vscode.window.createTerminal("Doll");
  }
  terminal.show(true);
  const file = editor.document.uri.fsPath;
  const quote = (s) => (process.platform === "win32" ? `& "${s}"` : `"${s}"`);
  const cd = `cd "${path.dirname(file)}"`;
  terminal.sendText(`${cd}; ${quote(doll)} ${command} "${path.basename(file)}"`);
}

async function activate(context) {
  context.subscriptions.push(
    vscode.commands.registerCommand("doll.run", () => runInTerminal("run")),
    vscode.commands.registerCommand("doll.test", () => runInTerminal("test")),
    vscode.commands.registerCommand("doll.restartServer", async () => {
      if (client) {
        await client.stop();
        client = undefined;
      }
      await startServer(context);
    }),
    vscode.window.onDidCloseTerminal((t) => {
      if (t === terminal) terminal = undefined;
    })
  );
  await startServer(context);
  return { status: () => status };
}

async function deactivate() {
  if (client) await client.stop();
}

module.exports = { activate, deactivate };
