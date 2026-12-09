// Starts a real VS Code with this extension and runs test/suite in it. The doll
// command it uses comes from DOLL_PATH (set by CI and by the person running the test).

const path = require("path");
const fs = require("fs");
const os = require("os");
const { runTests } = require("@vscode/test-electron");

async function main() {
  if (!process.env.DOLL_PATH) {
    console.error("Set DOLL_PATH to the doll command to test with.");
    process.exit(1);
  }
  // A fresh copy of the test folder, so the test can change files freely.
  const work = fs.mkdtempSync(path.join(os.tmpdir(), "doll-vscode-"));
  fs.cpSync(path.join(__dirname, "fixture"), work, { recursive: true });
  try {
    await runTests({
      extensionDevelopmentPath: path.join(__dirname, ".."),
      extensionTestsPath: path.join(__dirname, "suite"),
      launchArgs: [work, "--disable-extensions", "--skip-welcome", "--skip-release-notes"],
    });
  } catch (e) {
    console.error("The editor tests failed:", e);
    process.exit(1);
  } finally {
    fs.rmSync(work, { recursive: true, force: true });
  }
}

main();
