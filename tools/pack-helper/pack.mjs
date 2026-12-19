// Packs Subtrans Link (helper/) for the Chrome Web Store: `node tools/pack-helper/pack.mjs`
// Writes build/subtrans-link-<version>.zip with manifest.json at the top of the archive, without the
// tests and without the manifest's `key` (the store refuses it and assigns its own ID).
import { execFileSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";

/// Files of the helper folder that go into the package: no tests, no hidden files.
export function packaged(name) {
  return !name.startsWith(".") && !name.endsWith(".test.mjs");
}

/// The manifest as the store wants it, plus what to fix before uploading.
export function storeManifest(manifest) {
  const { key: _key, ...out } = manifest;
  const errors = [];
  const warnings = [];
  if (!/^\d+(\.\d+){0,3}$/.test(out.version ?? "")) errors.push(`version "${out.version}" is not 1 to 4 numbers`);
  if (!out.name) errors.push("no name");
  if (!out.icons?.["128"]) warnings.push('no 128 px icon in "icons": the store shows a blank tile');
  return { manifest: out, errors, warnings };
}

/// The files the manifest names (service worker, content scripts, icons).
export function referenced(manifest) {
  const files = [];
  if (manifest.background?.service_worker) files.push(manifest.background.service_worker);
  for (const cs of manifest.content_scripts ?? []) files.push(...(cs.js ?? []), ...(cs.css ?? []));
  files.push(...Object.values(manifest.icons ?? {}));
  return files;
}

function main() {
  const root = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
  const helper = join(root, "helper");
  const { manifest, errors, warnings } = storeManifest(JSON.parse(readFileSync(join(helper, "manifest.json"), "utf8")));
  const missing = referenced(manifest).filter((f) => !packaged(f) || !existsSync(join(helper, f)));
  errors.push(...missing.map((f) => `manifest names ${f}, which is not in the package`));
  for (const w of warnings) console.warn(`warning: ${w}`);
  if (errors.length) {
    for (const e of errors) console.error(`error: ${e}`);
    process.exit(1);
  }

  const name = `subtrans-link-${manifest.version}`;
  const build = join(root, "build");
  const stage = join(build, name);
  const zip = join(build, `${name}.zip`);
  rmSync(stage, { recursive: true, force: true });
  rmSync(zip, { force: true });
  mkdirSync(stage, { recursive: true });
  for (const entry of readdirSync(helper)) {
    if (packaged(entry) && entry !== "manifest.json") cpSync(join(helper, entry), join(stage, entry), { recursive: true });
  }
  writeFileSync(join(stage, "manifest.json"), JSON.stringify(manifest, null, 2) + "\n");
  // -X: no macOS extra attributes; run inside the folder so manifest.json is at the top.
  execFileSync("zip", ["-X", "-r", "-q", zip, "."], { cwd: stage });
  rmSync(stage, { recursive: true, force: true });

  console.log(`${relative(root, zip)}  (${manifest.name} ${manifest.version})`);
  console.log(execFileSync("unzip", ["-l", zip], { encoding: "utf8" }).trimEnd());
  console.log("Each upload needs a higher version than the last one in the store: raise it in helper/manifest.json.");
}

if (process.argv[1] === fileURLToPath(import.meta.url)) main();
