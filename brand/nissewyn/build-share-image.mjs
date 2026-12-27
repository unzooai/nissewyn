// The picture shown when a link to the site or the app is shared (1200 x 630):
//   node brand/nissewyn/build-share-image.mjs
// Run it where Palatino Linotype and Segoe UI are installed (Windows).
import { readFile, writeFile } from "node:fs/promises";
import sharp from "sharp";

const root = new URL("../../", import.meta.url);
const mark = (await readFile(new URL("nissewyn-mark.svg", import.meta.url))).toString("base64");
const nisse = (await sharp(await readFile(new URL("site/img/nisse-at-night.webp", root))).png().toBuffer()).toString("base64");
const stars = [[40, 300], [52, 560], [610, 60], [668, 180], [640, 560], [1150, 90], [1120, 300], [560, 40], [1010, 40], [330, 30], [690, 420]];
const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="630" viewBox="0 0 1200 630">
  <defs>
    <linearGradient id="side"><stop offset="0" stop-color="#000"/><stop offset=".12" stop-color="#fff"/></linearGradient>
    <mask id="fade"><rect x="610" y="-10" width="640" height="650" fill="url(#side)"/></mask>
  </defs>
  <rect width="1200" height="630" fill="#14273f"/>
  <image href="data:image/png;base64,${nisse}" x="610" y="-10" width="650" height="650" mask="url(#fade)"/>
  ${stars.map(([x, y], index) => `<circle cx="${x}" cy="${y}" r="${index % 3 ? 1.6 : 2.4}" fill="#ece7dc" opacity=".7"/>`).join("")}
  <image href="data:image/svg+xml;base64,${mark}" x="72" y="64" width="64" height="64"/>
  <text x="152" y="108" font-family="Segoe UI" font-size="34" font-weight="700" fill="#f6f1e7">Nissewyn</text>
  <g font-family="Palatino Linotype, Georgia, serif" font-size="68" font-weight="700" fill="#f6f1e7">
    <text x="72" y="262">The little AI helper</text><text x="72" y="340">that lives in your</text><text x="72" y="418">computer.</text>
  </g>
  <text x="72" y="494" font-family="Segoe UI" font-size="30" fill="#b7c0d4">It works while you sleep.</text>
</svg>`;
const image = await sharp(Buffer.from(svg)).png({ compressionLevel: 9 }).toBuffer();
for (const path of ["site/og.png", "public/og.png"]) await writeFile(new URL(path, root), image);
console.log(`share image written, ${Math.round(image.length / 1024)} KB`);
