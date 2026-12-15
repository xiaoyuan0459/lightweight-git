import fs from "node:fs";
import path from "node:path";
import zlib from "node:zlib";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const iconsDir = path.resolve(__dirname, "..", "src-tauri", "icons");
fs.mkdirSync(iconsDir, { recursive: true });

const crcTable = (() => {
  const table = new Uint32Array(256);
  for (let n = 0; n < 256; n += 1) {
    let c = n;
    for (let k = 0; k < 8; k += 1) {
      c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    }
    table[n] = c >>> 0;
  }
  return table;
})();

function crc32(buf) {
  let c = 0xffffffff;
  for (let i = 0; i < buf.length; i += 1) {
    c = crcTable[(c ^ buf[i]) & 0xff] ^ (c >>> 8);
  }
  return (c ^ 0xffffffff) >>> 0;
}

function makeChunk(type, data) {
  const typeBuf = Buffer.from(type, "ascii");
  const lenBuf = Buffer.alloc(4);
  lenBuf.writeUInt32BE(data.length, 0);
  const crcInput = Buffer.concat([typeBuf, data]);
  const crcBuf = Buffer.alloc(4);
  crcBuf.writeUInt32BE(crc32(crcInput), 0);
  return Buffer.concat([lenBuf, typeBuf, data, crcBuf]);
}

function encodePng(width, height, rgba) {
  const signature = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 6; // RGBA
  ihdr[10] = 0;
  ihdr[11] = 0;
  ihdr[12] = 0;

  const stride = width * 4;
  const raw = Buffer.alloc((stride + 1) * height);
  for (let y = 0; y < height; y += 1) {
    const rowStart = y * (stride + 1);
    raw[rowStart] = 0;
    rgba.copy(raw, rowStart + 1, y * stride, (y + 1) * stride);
  }

  const idat = zlib.deflateSync(raw, { level: 9 });
  return Buffer.concat([
    signature,
    makeChunk("IHDR", ihdr),
    makeChunk("IDAT", idat),
    makeChunk("IEND", Buffer.alloc(0)),
  ]);
}

function blendPixel(buf, width, height, x, y, r, g, b, a) {
  if (x < 0 || y < 0 || x >= width || y >= height || a <= 0) {
    return;
  }
  const idx = (y * width + x) * 4;
  const srcA = a / 255;
  const dstA = buf[idx + 3] / 255;
  const outA = srcA + dstA * (1 - srcA);
  if (outA <= 0) {
    return;
  }
  buf[idx] = Math.round((r * srcA + buf[idx] * dstA * (1 - srcA)) / outA);
  buf[idx + 1] = Math.round((g * srcA + buf[idx + 1] * dstA * (1 - srcA)) / outA);
  buf[idx + 2] = Math.round((b * srcA + buf[idx + 2] * dstA * (1 - srcA)) / outA);
  buf[idx + 3] = Math.round(outA * 255);
}

function distToSegment(px, py, x1, y1, x2, y2) {
  const dx = x2 - x1;
  const dy = y2 - y1;
  const lenSq = dx * dx + dy * dy;
  if (lenSq === 0) {
    return Math.hypot(px - x1, py - y1);
  }
  const t = Math.max(0, Math.min(1, ((px - x1) * dx + (py - y1) * dy) / lenSq));
  return Math.hypot(px - (x1 + t * dx), py - (y1 + t * dy));
}

function coverageFromSdf(sdf, aa = 1.1) {
  return Math.max(0, Math.min(1, 0.5 - sdf / aa));
}

function renderEmblem(size) {
  const buf = Buffer.alloc(size * size * 4);
  const pad = size * 0.08;
  const radius = size * 0.22;
  const half = size / 2;
  const boxHalf = half - pad - radius;

  // Rounded square background + crisp branch-node emblem
  for (let y = 0; y < size; y += 1) {
    for (let x = 0; x < size; x += 1) {
      const px = x + 0.5;
      const py = y + 0.5;

      const qx = Math.abs(px - half) - boxHalf;
      const qy = Math.abs(py - half) - boxHalf;
      const roundedSdf =
        Math.hypot(Math.max(qx, 0), Math.max(qy, 0)) + Math.min(Math.max(qx, qy), 0) - radius;
      const bgCov = coverageFromSdf(roundedSdf, 1.2);
      if (bgCov > 0) {
        const t = py / size;
        const r = Math.round(32 + t * 8);
        const g = Math.round(38 + t * 10);
        const b = Math.round(52 + t * 14);
        blendPixel(buf, size, size, x, y, r, g, b, Math.round(bgCov * 255));

        const borderCov = coverageFromSdf(Math.abs(roundedSdf + size * 0.015) - size * 0.012, 1.0);
        if (borderCov > 0) {
          blendPixel(buf, size, size, x, y, 76, 128, 224, Math.round(borderCov * 210));
        }
      }

      const strokeW = Math.max(1.6, size * 0.042);
      // Main trunk line
      const mainX = size * 0.36;
      const dTrunk = distToSegment(px, py, mainX, size * 0.24, mainX, size * 0.76) - strokeW;
      const cTrunk = coverageFromSdf(dTrunk, 1.1);
      if (cTrunk > 0) {
        blendPixel(buf, size, size, x, y, 91, 155, 249, Math.round(cTrunk * 255));
      }

      // Branch merge line
      const brX = size * 0.65;
      const dBranch = distToSegment(px, py, mainX, size * 0.64, brX, size * 0.42) - strokeW;
      const cBranch = coverageFromSdf(dBranch, 1.1);
      if (cBranch > 0) {
        blendPixel(buf, size, size, x, y, 106, 171, 115, Math.round(cBranch * 255));
      }

      // Three commit nodes
      const nodeR = Math.max(2.5, size * 0.088);
      const nodes = [
        [mainX, size * 0.24, 240, 244, 250],
        [mainX, size * 0.74, 240, 244, 250],
        [brX, size * 0.40, 124, 212, 134],
      ];
      for (const [nx, ny, nr, ng, nb] of nodes) {
        const dn = Math.hypot(px - nx, py - ny) - nodeR;
        const cn = coverageFromSdf(dn, 1.1);
        if (cn > 0) {
          blendPixel(buf, size, size, x, y, nr, ng, nb, Math.round(cn * 255));
        }
      }
    }
  }
  return encodePng(size, size, buf);
}

function buildIco(frames) {
  const header = Buffer.alloc(6);
  header.writeUInt16LE(0, 0);
  header.writeUInt16LE(1, 2); // icon type
  header.writeUInt16LE(frames.length, 4);

  const dirEntries = [];
  let offset = 6 + frames.length * 16;
  for (const frame of frames) {
    const entry = Buffer.alloc(16);
    entry[0] = frame.size >= 256 ? 0 : frame.size;
    entry[1] = frame.size >= 256 ? 0 : frame.size;
    entry[2] = 0;
    entry[3] = 0;
    entry.writeUInt16LE(1, 4);
    entry.writeUInt16LE(32, 6);
    entry.writeUInt32LE(frame.png.length, 8);
    entry.writeUInt32LE(offset, 12);
    dirEntries.push(entry);
    offset += frame.png.length;
  }

  return Buffer.concat([header, ...dirEntries, ...frames.map((f) => f.png)]);
}

function buildIcns(entries) {
  const chunks = entries.map((entry) => {
    const typeBuf = Buffer.from(entry.type, "ascii");
    const lenBuf = Buffer.alloc(4);
    lenBuf.writeUInt32BE(entry.png.length + 8, 0);
    return Buffer.concat([typeBuf, lenBuf, entry.png]);
  });
  const totalLen = 8 + chunks.reduce((sum, c) => sum + c.length, 0);
  const header = Buffer.alloc(8);
  header.write("icns", 0, "ascii");
  header.writeUInt32BE(totalLen, 4);
  return Buffer.concat([header, ...chunks]);
}

const png32 = renderEmblem(32);
const png128 = renderEmblem(128);
const png256 = renderEmblem(256);

fs.writeFileSync(path.join(iconsDir, "32x32.png"), png32);
fs.writeFileSync(path.join(iconsDir, "128x128.png"), png128);
fs.writeFileSync(path.join(iconsDir, "128x128@2x.png"), png256);
fs.writeFileSync(
  path.join(iconsDir, "icon.ico"),
  buildIco([
    { size: 32, png: png32 },
    { size: 128, png: png128 },
  ]),
);
fs.writeFileSync(
  path.join(iconsDir, "icon.icns"),
  buildIcns([
    { type: "ic07", png: png128 },
    { type: "ic08", png: png256 },
  ]),
);
console.log("Generated icons in", iconsDir);
