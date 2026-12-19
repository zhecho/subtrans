// `node --test tools/pack-helper/`
import test from "node:test";
import assert from "node:assert/strict";
import { packaged, referenced, storeManifest } from "./pack.mjs";

test("the store manifest has no key, the rest unchanged", () => {
  const { manifest, errors } = storeManifest({ name: "Subtrans Link", version: "0.2.0", key: "MIIB…", permissions: ["storage"] });
  assert.deepEqual(manifest, { name: "Subtrans Link", version: "0.2.0", permissions: ["storage"] });
  assert.deepEqual(errors, []);
});

test("a bad version is an error, a missing icon a warning", () => {
  const { errors, warnings } = storeManifest({ name: "Subtrans Link", version: "0.2.0-beta" });
  assert.equal(errors.length, 1);
  assert.match(warnings[0], /128 px icon/);
  assert.deepEqual(storeManifest({ name: "x", version: "1.2", icons: { 128: "i.png" } }).warnings, []);
});

test("tests and hidden files stay out of the package", () => {
  assert.equal(packaged("sw.js"), true);
  assert.equal(packaged("sw.test.mjs"), false);
  assert.equal(packaged(".DS_Store"), false);
});

test("every script the manifest names is checked", () => {
  const files = referenced({
    background: { service_worker: "sw.js" },
    content_scripts: [{ js: ["tracks.js", "page-hook.js"] }, { js: ["relay.js"] }],
    icons: { 128: "icon128.png" },
  });
  assert.deepEqual(files, ["sw.js", "tracks.js", "page-hook.js", "relay.js", "icon128.png"]);
});
