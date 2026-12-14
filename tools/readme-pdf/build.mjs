// Render a Markdown file (README.md by default) to PDF with its Mermaid diagrams drawn.
//
//   cd tools/readme-pdf && npm ci && npm run pdf            # README.md -> build/README.pdf
//   node build.mjs <input.md> <output.pdf>                  # any other file
//
// Markdown is converted with `marked`, diagrams are drawn by `mermaid` inside the page, and the
// installed Google Chrome prints the PDF through `puppeteer-core` (no browser is downloaded).
// Set CHROME to use another Chrome or Chromium binary. Exits 1 if any diagram fails to render.

import { mkdir, readFile, writeFile } from "node:fs/promises";
import { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { Marked } from "marked";
import puppeteer from "puppeteer-core";

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, "../..");
const input = path.resolve(process.argv[2] ?? path.join(root, "README.md"));
const output = path.resolve(process.argv[3] ?? path.join(root, "build", "README.pdf"));
const chrome = process.env.CHROME ?? "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
const mermaidJs = createRequire(import.meta.url).resolve("mermaid/dist/mermaid.min.js");

const escapeHtml = (s) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

// GitHub/GitLab-style heading anchors, so links like [How it works](#how-it-works) keep working.
function slugger() {
  const seen = new Map();
  return (text) => {
    const base = text.toLowerCase().trim().replace(/[^\p{L}\p{N}\s-]/gu, "").replace(/\s/g, "-");
    const n = seen.get(base) ?? 0;
    seen.set(base, n + 1);
    return n === 0 ? base : `${base}-${n}`;
  };
}

function toHtml(markdown) {
  const slug = slugger();
  const marked = new Marked({ gfm: true });
  marked.use({
    renderer: {
      heading({ tokens, depth, text }) {
        return `<h${depth} id="${slug(text)}">${this.parser.parseInline(tokens)}</h${depth}>\n`;
      },
      code({ text, lang }) {
        // Mermaid reads the element's text, so the escaped source comes back exactly as written.
        return lang === "mermaid" ? `<pre class="mermaid">${escapeHtml(text)}</pre>\n` : false;
      },
    },
  });
  return marked.parse(markdown);
}

const CSS = `
  @page { size: A4; margin: 16mm 14mm 18mm; }
  body { font: 10.5pt/1.5 -apple-system, "Helvetica Neue", Arial, sans-serif; color: #1f2328; }
  h1, h2, h3 { line-height: 1.25; break-after: avoid; }
  h1 { font-size: 22pt; border-bottom: 1px solid #d0d7de; padding-bottom: 4pt; }
  h2 { font-size: 16pt; border-bottom: 1px solid #d0d7de; padding-bottom: 3pt; margin-top: 22pt; }
  h3 { font-size: 12.5pt; margin-top: 16pt; }
  a { color: #0969da; text-decoration: none; }
  code { font: 9pt ui-monospace, Menlo, monospace; background: #f3f4f6; padding: 1px 4px; border-radius: 4px; }
  pre { background: #f6f8fa; padding: 8pt 10pt; border-radius: 6px; overflow: hidden; white-space: pre-wrap; }
  pre code { background: none; padding: 0; }
  table { border-collapse: collapse; margin: 8pt 0; font-size: 9.5pt; break-inside: avoid; }
  th, td { border: 1px solid #d0d7de; padding: 4pt 7pt; vertical-align: top; text-align: left; }
  th { background: #f6f8fa; }
  pre.mermaid { background: none; padding: 0; text-align: center; break-inside: avoid; margin: 10pt 0; }
  /* Tall diagrams shrink to fit one page instead of being cut across two. */
  pre.mermaid svg { max-width: 100% !important; height: auto; max-height: 185mm; }
`;

const markdown = await readFile(input, "utf8");
const html = `<!doctype html><html><head><meta charset="utf-8">
<base href="${pathToFileURL(path.dirname(input) + path.sep)}">
<title>${escapeHtml(path.basename(input))}</title><style>${CSS}</style></head>
<body>${toHtml(markdown)}</body></html>`;

await mkdir(path.dirname(output), { recursive: true });
const htmlPath = output.replace(/\.pdf$/i, "") + ".html";
await writeFile(htmlPath, html);

const browser = await puppeteer.launch({ executablePath: chrome, headless: true });
try {
  const page = await browser.newPage();
  await page.goto(pathToFileURL(htmlPath).href, { waitUntil: "load" });
  await page.addScriptTag({ path: mermaidJs });
  const failures = await page.evaluate(async () => {
    mermaid.initialize({ startOnLoad: false, securityLevel: "strict", theme: "default", flowchart: { wrappingWidth: 420 } });
    const failed = [];
    for (const [i, el] of [...document.querySelectorAll("pre.mermaid")].entries()) {
      try {
        await mermaid.run({ nodes: [el] });
      } catch (e) {
        failed.push(`diagram ${i + 1}: ${e.message || e}`);
      }
    }
    return failed;
  });
  await page.evaluate(() => document.fonts.ready);
  await page.pdf({
    path: output,
    format: "A4",
    printBackground: true,
    displayHeaderFooter: true,
    headerTemplate: "<span></span>",
    footerTemplate:
      '<div style="font-size:8px;width:100%;text-align:center;color:#888"><span class="pageNumber"></span> / <span class="totalPages"></span></div>',
    margin: { top: "16mm", bottom: "18mm", left: "14mm", right: "14mm" },
  });
  const diagrams = await page.$$eval("pre.mermaid", (els) => els.length);
  console.log(`wrote ${path.relative(process.cwd(), output)} (${diagrams} diagrams)`);
  if (failures.length) {
    console.error(failures.join("\n"));
    process.exitCode = 1;
  }
} finally {
  await browser.close();
}
