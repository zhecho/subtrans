// Prints the license files of every library compiled into Subtrans.app, llama.cpp's included:
//   node tools/third-party-notices.mjs app/Cargo.toml
import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";

const meta = JSON.parse(execFileSync("cargo", ["metadata", "--locked", "--format-version", "1",
  "--filter-platform", "aarch64-apple-darwin", "--manifest-path", process.argv[2]], { maxBuffer: 1 << 28 }));
const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]));
const seen = new Set();
const visit = (id) => {
  if (seen.has(id)) return;
  seen.add(id);
  for (const d of nodes.get(id).deps) {
    if (d.dep_kinds.some((k) => k.kind === null)) visit(d.pkg); // not dev- or build-dependencies
  }
};
visit(meta.packages.find((p) => p.name === "subtrans").id);

const licenses = (dir) => readdirSync(dir).filter((f) => /^(licen[cs]e|copying|notice|unlicense)/i.test(f)).sort()
  .filter((f) => !/\.(rs|toml)$/.test(f)).map((f) => join(dir, f));
const out = [];
for (const p of meta.packages.filter((p) => seen.has(p.id) && p.name !== "subtrans").sort((a, b) => a.name.localeCompare(b.name))) {
  const dir = dirname(p.manifest_path);
  const files = licenses(dir);
  const bundled = join(dir, "llama.cpp");
  if (existsSync(bundled)) files.push(...licenses(bundled));
  out.push(`${"=".repeat(78)}\n${p.name} ${p.version}\nLicense: ${p.license ?? "see below"}\n${p.repository ?? ""}\n`);
  for (const f of files) {
    try { out.push(readFileSync(f, "utf8")); } catch (e) { if (e.code !== "EISDIR") throw e; }
  }
}
console.log(out.join("\n"));
