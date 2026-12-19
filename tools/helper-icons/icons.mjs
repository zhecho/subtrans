// Draws the Subtrans Link icons: `node tools/helper-icons/icons.mjs`
// helper/icons/icon{16,32,48,128}.png for the extension (icon128 is also the store icon), and
// build/store/promo-440x280.png, the store's small promo tile. A blue rounded square with two
// subtitle bars: the original line in white, its translation in amber. No dependencies: shapes
// are sampled 8 × 8 per pixel and written as PNG with node:zlib.
import { deflateSync, crc32 } from "node:zlib";
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const TOP = [37, 99, 235]; // gradient of the square, top to bottom
const BOTTOM = [30, 58, 138];
const WHITE = [255, 255, 255];
const AMBER = [251, 191, 36];

function inRoundRect(x, y, r) {
  if (x < r.x || y < r.y || x > r.x + r.w || y > r.y + r.h) return false;
  const rad = Math.min(r.r, r.w / 2, r.h / 2);
  const cx = Math.min(Math.max(x, r.x + rad), r.x + r.w - rad);
  const cy = Math.min(Math.max(y, r.y + rad), r.y + r.h - rad);
  return (x - cx) ** 2 + (y - cy) ** 2 <= rad * rad;
}

/// The artwork in a square of side `a` at (`ox`, `oy`): the color at a point, or null outside.
function artwork(ox, oy, a) {
  const square = { x: ox, y: oy, w: a, h: a, r: a * 0.22 };
  // Bars at least 2 px tall at 16 px, so they stay visible in the toolbar.
  const h = Math.max(a * 0.14, 2);
  const bar1 = { x: ox + a * 0.18, y: oy + a * 0.5, w: a * 0.64, h, r: h / 2 };
  const bar2 = { x: ox + a * 0.3, y: oy + a * 0.5 + h * 1.6, w: a * 0.4, h, r: h / 2 };
  return (x, y) => {
    if (!inRoundRect(x, y, square)) return null;
    if (inRoundRect(x, y, bar1)) return WHITE;
    if (inRoundRect(x, y, bar2)) return AMBER;
    const t = (y - oy) / a;
    return TOP.map((c, i) => c + (BOTTOM[i] - c) * t);
  };
}

/// RGBA pixels of a `w` × `h` image; `paint(x, y)` gives a color or null (transparent).
function render(w, h, paint, background = null) {
  const S = 8;
  const px = Buffer.alloc(w * h * 4);
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      let [r, g, b, n] = [0, 0, 0, 0];
      for (let sy = 0; sy < S; sy++) {
        for (let sx = 0; sx < S; sx++) {
          const c = paint(x + (sx + 0.5) / S, y + (sy + 0.5) / S) ?? background?.(x, y);
          if (c) [r, g, b, n] = [r + c[0], g + c[1], b + c[2], n + 1];
        }
      }
      const o = (y * w + x) * 4;
      if (n) [px[o], px[o + 1], px[o + 2], px[o + 3]] = [r / n, g / n, b / n, (255 * n) / (S * S)];
    }
  }
  return px;
}

function png(w, h, rgba) {
  const chunk = (type, data) => {
    const len = Buffer.alloc(4);
    len.writeUInt32BE(data.length);
    const body = Buffer.concat([Buffer.from(type), data]);
    const crc = Buffer.alloc(4);
    crc.writeUInt32BE(crc32(body));
    return Buffer.concat([len, body, crc]);
  };
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(w, 0);
  ihdr.writeUInt32BE(h, 4);
  ihdr.set([8, 6, 0, 0, 0], 8); // 8 bit, RGBA
  const rows = Buffer.alloc((w * 4 + 1) * h);
  for (let y = 0; y < h; y++) rgba.copy(rows, y * (w * 4 + 1) + 1, y * w * 4, (y + 1) * w * 4);
  return Buffer.concat([
    Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    chunk("IHDR", ihdr),
    chunk("IDAT", deflateSync(rows, { level: 9 })),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

const root = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
const write = (path, w, h, rgba) => {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, png(w, h, rgba));
  console.log(path.slice(root.length + 1));
};

// Chrome's guideline: a 128 px icon has 96 px of artwork and 16 px of transparent margin; the small
// sizes use almost the whole square.
for (const [size, margin] of [[16, 0], [32, 1], [48, 2], [128, 16]]) {
  const a = size - 2 * margin;
  write(join(root, "helper", "icons", `icon${size}.png`), size, size, render(size, size, artwork(margin, margin, a)));
}

// Promo tile: the artwork on a lighter field of the same blue.
const field = () => [219, 234, 254];
write(join(root, "build", "store", "promo-440x280.png"), 440, 280, render(440, 280, artwork(150, 70, 140), field));
