// Every icon file, from the two drawings beside this script:
//   node brand/nissewyn/build-icons.mjs
import { readFile, writeFile, copyFile } from "node:fs/promises";
import sharp from "sharp";

const root = new URL("../../", import.meta.url);
const at = (path) => new URL(path, root);
const full = await readFile(new URL("nissewyn-mark.svg", import.meta.url));
const small = await readFile(new URL("nissewyn-mark-small.svg", import.meta.url));

/** The mark at one size; small sizes use the drawing made for them. */
const png = (size, svg = size <= 48 ? small : full) =>
  sharp(svg, { density: Math.max(72, (72 * size * 2) / 1024) }).resize(size, size).png({ compressionLevel: 9 }).toBuffer();

/** macOS leaves a margin around the tile: 824 of 1024. */
async function macPng(size, points) {
  const tile = Math.round((size * 824) / 1024);
  const edge = Math.floor((size - tile) / 2);
  const rest = size - tile - edge;
  return sharp(await png(tile, points <= 32 ? small : full))
    .extend({ top: edge, left: edge, bottom: rest, right: rest, background: "#0000" })
    .png({ compressionLevel: 9 })
    .toBuffer();
}

/** 16 and 32 px in the format every macOS reads: packed RGB planes and a mask. */
async function rawChunks(type, mask, size) {
  const pixels = await sharp(await macPng(size, size)).ensureAlpha().raw().toBuffer();
  const plane = (channel) => Buffer.from(Array.from({ length: size * size }, (_, index) => pixels[index * 4 + channel]));
  const packed = [0, 1, 2].flatMap((channel) => {
    const bytes = plane(channel);
    const runs = [];
    for (let from = 0; from < bytes.length; from += 128) {
      const run = bytes.subarray(from, from + 128);
      runs.push(Buffer.from([run.length - 1]), run);
    }
    return runs;
  });
  return [{ type, data: Buffer.concat(packed) }, { type: mask, data: plane(3) }];
}

function ico(images) {
  const head = Buffer.alloc(6 + 16 * images.length);
  head.writeUInt16LE(1, 2);
  head.writeUInt16LE(images.length, 4);
  let offset = head.length;
  images.forEach(({ size, data }, index) => {
    const entry = 6 + 16 * index;
    head.writeUInt8(size % 256, entry);
    head.writeUInt8(size % 256, entry + 1);
    head.writeUInt16LE(1, entry + 4);
    head.writeUInt16LE(32, entry + 6);
    head.writeUInt32LE(data.length, entry + 8);
    head.writeUInt32LE(offset, entry + 12);
    offset += data.length;
  });
  return Buffer.concat([head, ...images.map((image) => image.data)]);
}

function icns(images) {
  const chunks = images.map(({ type, data }) => {
    const head = Buffer.alloc(8);
    head.write(type, "ascii");
    head.writeUInt32BE(data.length + 8, 4);
    return Buffer.concat([head, data]);
  });
  const body = Buffer.concat(chunks);
  const head = Buffer.alloc(8);
  head.write("icns", "ascii");
  head.writeUInt32BE(body.length + 8, 4);
  return Buffer.concat([head, body]);
}

const icons = "apps/nissewyn/src-tauri/icons/";
const sizes = {
  "brand/nissewyn/nissewyn-mark-1024.png": 1024,
  "brand/nissewyn/nissewyn-mark-256.png": 256,
  "public/nissewyn-mark.png": 512,
  // The phone page, kept on a home screen.
  "public/app-icon.png": 512,
  "site/apple-touch-icon.png": 180,
  [`${icons}icon.png`]: 512,
  [`${icons}128x128@2x.png`]: 256,
  [`${icons}128x128.png`]: 128,
  [`${icons}64x64.png`]: 64,
  [`${icons}32x32.png`]: 32,
  [`${icons}StoreLogo.png`]: 50,
};
for (const size of [30, 44, 71, 89, 107, 142, 150, 284, 310]) sizes[`${icons}Square${size}x${size}Logo.png`] = size;
for (const [path, size] of Object.entries(sizes)) await writeFile(at(path), await png(size));

// Browsers show these at 16 to 32 px, whatever size the file is.
for (const path of ["public/nissewyn-favicon.png", "site/favicon.png"]) await writeFile(at(path), await png(64, small));
await copyFile(new URL("nissewyn-mark-small.svg", import.meta.url), at("site/favicon.svg"));
for (const path of ["public/nissewyn-mark.svg", "site/mark.svg"]) await copyFile(new URL("nissewyn-mark.svg", import.meta.url), at(path));

const icoSizes = [16, 24, 32, 48, 64, 256];
await writeFile(at(`${icons}icon.ico`), ico(await Promise.all(icoSizes.map(async (size) => ({ size, data: await png(size) })))));

const icnsSizes = [["ic11", 32, 16], ["ic12", 64, 32], ["ic07", 128, 128], ["ic13", 256, 128], ["ic08", 256, 256], ["ic14", 512, 256], ["ic09", 512, 512], ["ic10", 1024, 512]];
const chunks = await Promise.all(icnsSizes.map(async ([type, size, points]) => ({ type, data: await macPng(size, points) })));
await writeFile(at(`${icons}icon.icns`), icns([...(await rawChunks("is32", "s8mk", 16)), ...(await rawChunks("il32", "l8mk", 32)), ...chunks]));
console.log("icons written");
