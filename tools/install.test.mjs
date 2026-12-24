// install.sh against a local folder standing in for GitHub Releases, with a small fake app.
import { after, before, test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync, spawn, spawnSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const SCRIPT = new URL("../install.sh", import.meta.url).pathname;
const ZIP = "Subtrans-macos-arm64.zip";
let root, release;

function makeApp(dir, version) {
  const c = join(dir, "Subtrans.app/Contents");
  mkdirSync(join(c, "MacOS"), { recursive: true });
  writeFileSync(join(c, "Info.plist"), `<?xml version="1.0"?><plist version="1.0"><dict><key>CFBundleExecutable</key><string>subtrans</string><key>CFBundleIdentifier</key><string>test.subtrans</string><key>CFBundleShortVersionString</key><string>${version}</string></dict></plist>`);
  // With an argument it ignores SIGTERM, like an app that does not quit.
  execFileSync("cc", ["-x", "c", "-", "-o", join(c, "MacOS/subtrans")], { input: "#include <signal.h>\n#include <unistd.h>\nint main(int n,char**a){if(n>1)signal(SIGTERM,SIG_IGN);write(1,\"up\",2);sleep(60);}" });
  execFileSync("codesign", ["--force", "--sign", "-", join(dir, "Subtrans.app")], { stdio: "ignore" });
}

before(() => {
  root = realpathSync(mkdtempSync(join(tmpdir(), "subtrans-install-")));
  release = join(root, "release");
  makeApp(release, "new");
  execFileSync("ditto", ["-c", "-k", "--keepParent", join(release, "Subtrans.app"), join(release, ZIP)]);
  writeFileSync(join(release, `${ZIP}.sha256`), execFileSync("shasum", ["-a", "256", ZIP], { cwd: release }));
});
after(() => rmSync(root, { recursive: true, force: true }));

function target(installed) {
  const dir = mkdtempSync(join(root, "apps-"));
  if (installed) makeApp(dir, installed);
  return dir;
}
// Piped into sh, as `curl … | sh` does.
const install = (dir, env = {}, script = readFileSync(SCRIPT)) => spawnSync("sh", [], {
  input: script, encoding: "utf8",
  env: { ...process.env, SUBTRANS_URL: `file://${release}`, SUBTRANS_APP_DIR: dir, SUBTRANS_NO_OPEN: "1", ...env },
});
const version = (dir) => readFileSync(join(dir, "Subtrans.app/Contents/Info.plist"), "utf8").match(/VersionString<\/key><string>(\w+)/)[1];
const clean = (dir) => assert.deepEqual(readdirSync(dir).filter((f) => f !== "Subtrans.app"), []);
const start = async (dir, ...args) => {
  const p = spawn(join(dir, "Subtrans.app/Contents/MacOS/subtrans"), args);
  await new Promise((ok) => p.stdout.once("data", ok));
  return p;
};
// A command earlier on the PATH than the real one.
function fake(name, body) {
  const bin = mkdtempSync(join(root, "bin-"));
  writeFileSync(join(bin, name), `#!/bin/sh\n${body}\n`);
  chmodSync(join(bin, name), 0o755);
  return { PATH: `${bin}:${process.env.PATH}` };
}

test("fresh install", () => {
  const dir = target();
  const r = install(dir);
  assert.equal(r.status, 0, r.stderr);
  assert.equal(version(dir), "new");
  clean(dir);
});

test("update closes the running app and replaces it", async () => {
  const dir = target("old");
  const p = await start(dir);
  const gone = new Promise((ok) => p.once("exit", ok));
  const r = install(dir);
  assert.equal(r.status, 0, r.stderr);
  await gone;
  assert.equal(version(dir), "new");
  clean(dir);
});

test("an app that does not quit is left alone", async () => {
  const dir = target("old");
  const p = await start(dir, "stubborn");
  try {
    const r = install(dir);
    assert.notEqual(r.status, 0);
    assert.match(r.stderr, /still running/);
    assert.equal(version(dir), "old");
    clean(dir);
  } finally {
    p.kill("SIGKILL");
  }
});

test("a damaged download changes nothing", () => {
  const bad = mkdtempSync(join(root, "bad-"));
  writeFileSync(join(bad, ZIP), "not the zip");
  writeFileSync(join(bad, `${ZIP}.sha256`), readFileSync(join(release, `${ZIP}.sha256`)));
  const dir = target("old");
  const r = install(dir, { SUBTRANS_URL: `file://${bad}` });
  assert.notEqual(r.status, 0);
  assert.match(r.stderr, /checksum/);
  assert.equal(version(dir), "old");
  clean(dir);
});

test("the old app comes back when the new one cannot be moved in", () => {
  const dir = target("old");
  const r = install(dir, fake("mv", 'case "$1" in */new/*) exit 1;; esac\nexec /bin/mv "$@"'));
  assert.notEqual(r.status, 0);
  assert.equal(version(dir), "old");
  clean(dir);
});

test("opening is tried again when macOS refuses at first", () => {
  const dir = target();
  const calls = join(dir, "../open-calls");
  const r = install(dir, { SUBTRANS_NO_OPEN: "", ...fake("open", `echo "$1" >> "${calls}"\n[ "$(wc -l < "${calls}")" -ge 3 ]`) });
  assert.equal(r.status, 0, r.stderr);
  assert.deepEqual(readFileSync(calls, "utf8").trim().split("\n"), Array(3).fill(join(dir, "Subtrans.app")));
  assert.doesNotMatch(r.stdout, /open it yourself|did not open/);
});

test("Intel Macs and old macOS are refused", () => {
  const dir = target();
  assert.match(install(dir, fake("sysctl", "echo 0")).stderr, /Apple Silicon/);
  assert.match(install(dir, fake("sw_vers", "echo 14.1")).stderr, /14\.2/);
  assert.ok(!existsSync(join(dir, "Subtrans.app")));
});

test("a script that was cut off does nothing", () => {
  const dir = target();
  const text = readFileSync(SCRIPT, "utf8");
  install(dir, {}, text.slice(0, text.indexOf("Installed $app")));
  assert.deepEqual(readdirSync(dir), []);
});
