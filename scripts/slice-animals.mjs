#!/usr/bin/env node
// One-off: slices the Vecteezy kawaii animal-face sheet (asset 87102205, see
// src/renderer/src/assets/animals/CREDITS.md) into one transparent PNG per
// animal in src/renderer/src/assets/animals/<name>.png.
//
//   node scripts/slice-animals.mjs <sheet.jpg> [outDir]
//
// No npm dependencies: `ffmpeg` (if on PATH; else macOS `sips`) converts the
// JPG to an uncompressed BMP in $TMPDIR, and everything else is plain Node
// (zlib for the PNG encoder). Nothing is installed.
//
// Steps:
//  1. Background = near-white pixels flood-filled from the image edges only,
//     so white inside a face (duck, sheep, panda, polar bear) stays opaque.
//  2. Foreground connected components (8-way) are grouped into the 9×6 grid
//     cell their centre falls in; each face is the union of its cell's
//     components (specks dropped), so loose bits like whiskers stay attached.
//  3. The edge pixels are matted against white (alpha from lightness, colour
//     un-blended) so faces don't carry a white halo onto the accent disc.
//  4. Each face is centred on a square with a little padding and downscaled
//     (area average, premultiplied) to SIZE px.

import { execFileSync } from 'node:child_process'
import { mkdirSync, readFileSync, writeFileSync, mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve, dirname } from 'node:path'
import { fileURLToPath } from 'node:url'
import { deflateSync } from 'node:zlib'

const COLS = 9
const ROWS = 6
const SIZE = 160
const PAD = 0.06 // of the square's side, each edge
const WHITE = 232 // min(r,g,b) above this counts as background white
const SPECK = 40 // components smaller than this (px) are noise
const MATTE = 2 // px of the face's rim matted against white

// Row-major, left to right — keep in sync with src/renderer/src/characters/animals.ts.
const NAMES = [
  'horse', 'cow', 'duck', 'chicken', 'hippo', 'bear', 'alpaca', 'frog', 'lion',
  'chick', 'fox', 'raccoon', 'sheep', 'zebra', 'hamster', 'pig', 'penguin', 'polar-bear',
  'giraffe', 'rhino', 'meerkat', 'yak', 'monkey', 'llama', 'bat', 'eagle', 'panda',
  'capybara', 'bison', 'beaver', 'squirrel', 'otter', 'sunflower-lion', 'parrot', 'red-squirrel', 'elephant',
  'deer', 'moose', 'koala', 'fennec', 'leopard', 'owl', 'serval', 'sloth', 'turkey',
  'crocodile', 'turtle', 'alligator', 'rabbit', 'mouse', 'mandrill', 'orangutan', 'ostrich', 'peacock'
]

const here = dirname(fileURLToPath(import.meta.url))
const [src, outArg] = process.argv.slice(2)
if (!src) {
  console.error('usage: node scripts/slice-animals.mjs <sheet.jpg|sheet.bmp> [outDir]')
  process.exit(1)
}
const outDir = resolve(outArg ?? join(here, '../src/renderer/src/assets/animals'))

// ---------------------------------------------------------------- decode

function loadRGB(path) {
  let bmpPath = path
  if (!/\.bmp$/i.test(path)) {
    const tmp = mkdtempSync(join(process.env.TMPDIR || tmpdir(), 'slice-animals-'))
    bmpPath = join(tmp, 'sheet.bmp')
    try {
      execFileSync('ffmpeg', ['-v', 'error', '-y', '-i', path, '-pix_fmt', 'bgr24', bmpPath])
    } catch {
      execFileSync('sips', ['-s', 'format', 'bmp', path, '--out', bmpPath])
    }
  }
  return decodeBMP(readFileSync(bmpPath))
}

/** 24- or 32-bit uncompressed (or BI_BITFIELDS) BMP → { w, h, rgb }. */
function decodeBMP(b) {
  if (b.toString('ascii', 0, 2) !== 'BM') throw new Error('not a BMP')
  const off = b.readUInt32LE(10)
  const w = b.readInt32LE(18)
  const hRaw = b.readInt32LE(22)
  const bpp = b.readUInt16LE(28)
  if (bpp !== 24 && bpp !== 32) throw new Error(`unsupported BMP depth ${bpp}`)
  const h = Math.abs(hRaw)
  const bottomUp = hRaw > 0
  const stride = Math.ceil((w * bpp) / 32) * 4
  const step = bpp / 8
  const rgb = new Uint8Array(w * h * 3)
  for (let y = 0; y < h; y++) {
    const row = off + (bottomUp ? h - 1 - y : y) * stride
    for (let x = 0; x < w; x++) {
      const p = row + x * step
      const o = (y * w + x) * 3
      rgb[o] = b[p + 2]
      rgb[o + 1] = b[p + 1]
      rgb[o + 2] = b[p]
    }
  }
  return { w, h, rgb }
}

// ---------------------------------------------------------------- encode

const CRC = new Int32Array(256).map((_, n) => {
  let c = n
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1
  return c
})
function crc32(buf) {
  let c = -1
  for (const v of buf) c = CRC[(c ^ v) & 0xff] ^ (c >>> 8)
  return (c ^ -1) >>> 0
}
function chunk(type, data) {
  const len = Buffer.alloc(4)
  len.writeUInt32BE(data.length)
  const td = Buffer.concat([Buffer.from(type, 'ascii'), data])
  const crc = Buffer.alloc(4)
  crc.writeUInt32BE(crc32(td))
  return Buffer.concat([len, td, crc])
}
function encodePNG(w, h, rgba) {
  const ihdr = Buffer.alloc(13)
  ihdr.writeUInt32BE(w, 0)
  ihdr.writeUInt32BE(h, 4)
  ihdr[8] = 8 // bit depth
  ihdr[9] = 6 // RGBA
  const raw = Buffer.alloc((w * 4 + 1) * h)
  for (let y = 0; y < h; y++) {
    raw[y * (w * 4 + 1)] = 0 // filter: none
    Buffer.from(rgba.buffer, rgba.byteOffset + y * w * 4, w * 4).copy(raw, y * (w * 4 + 1) + 1)
  }
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk('IHDR', ihdr),
    chunk('IDAT', deflateSync(raw, { level: 9 })),
    chunk('IEND', Buffer.alloc(0))
  ])
}

// ---------------------------------------------------------------- slice

const { w, h, rgb } = loadRGB(src)
const N = w * h
const minC = (i) => Math.min(rgb[i * 3], rgb[i * 3 + 1], rgb[i * 3 + 2])

// 1. Background: near-white, reachable from the border through near-white.
const bg = new Uint8Array(N)
const stack = []
const seed = (i) => {
  if (!bg[i] && minC(i) > WHITE) {
    bg[i] = 1
    stack.push(i)
  }
}
for (let x = 0; x < w; x++) seed(x), seed((h - 1) * w + x)
for (let y = 0; y < h; y++) seed(y * w), seed(y * w + w - 1)
while (stack.length) {
  const i = stack.pop()
  const x = i % w
  if (x > 0) seed(i - 1)
  if (x < w - 1) seed(i + 1)
  if (i >= w) seed(i - w)
  if (i < N - w) seed(i + w)
}

// 2. Foreground components, grouped by grid cell of their centre.
const label = new Int32Array(N).fill(-1)
const boxes = NAMES.map(() => null)
const cellOf = [] // component label → grid cell (-1: speck)
let comps = 0
for (let s = 0; s < N; s++) {
  if (bg[s] || label[s] >= 0) continue
  let n = 0, sx = 0, sy = 0, x0 = w, y0 = h, x1 = 0, y1 = 0
  label[s] = comps
  stack.push(s)
  while (stack.length) {
    const i = stack.pop()
    const x = i % w, y = (i / w) | 0
    n++, sx += x, sy += y
    if (x < x0) x0 = x
    if (x > x1) x1 = x
    if (y < y0) y0 = y
    if (y > y1) y1 = y
    for (let dy = -1; dy <= 1; dy++) {
      for (let dx = -1; dx <= 1; dx++) {
        const nx = x + dx, ny = y + dy
        if (nx < 0 || ny < 0 || nx >= w || ny >= h) continue
        const j = ny * w + nx
        if (!bg[j] && label[j] < 0) {
          label[j] = comps
          stack.push(j)
        }
      }
    }
  }
  const lbl = comps++
  cellOf[lbl] = -1
  if (n < SPECK) continue
  const col = Math.min(COLS - 1, Math.floor(((sx / n) / w) * COLS))
  const row = Math.min(ROWS - 1, Math.floor(((sy / n) / h) * ROWS))
  const k = row * COLS + col
  cellOf[lbl] = k
  const b = boxes[k]
  boxes[k] = b
    ? { x0: Math.min(b.x0, x0), y0: Math.min(b.y0, y0), x1: Math.max(b.x1, x1), y1: Math.max(b.y1, y1), n: b.n + n }
    : { x0, y0, x1, y1, n }
}

// Distance (in px, capped) from each foreground pixel to the background.
const dist = new Uint8Array(N).fill(255)
{
  let ring = []
  for (let i = 0; i < N; i++) if (bg[i]) dist[i] = 0, ring.push(i)
  for (let d = 1; d <= MATTE && ring.length; d++) {
    const next = []
    for (const i of ring) {
      const x = i % w
      for (const j of [x > 0 ? i - 1 : -1, x < w - 1 ? i + 1 : -1, i - w, i + w]) {
        if (j >= 0 && j < N && dist[j] === 255) dist[j] = d, next.push(j)
      }
    }
    ring = next
  }
}

mkdirSync(outDir, { recursive: true })
const report = []
NAMES.forEach((name, k) => {
  const b = boxes[k]
  if (!b) throw new Error(`no face found for ${name} (cell ${k})`)
  const bw = b.x1 - b.x0 + 1, bh = b.y1 - b.y0 + 1
  const side = Math.ceil(Math.max(bw, bh) / (1 - 2 * PAD))
  const ox = b.x0 - Math.floor((side - bw) / 2)
  const oy = b.y0 - Math.floor((side - bh) / 2)

  // Full-resolution RGBA square, premultiplied, with only this cell's pixels.
  const sq = new Float32Array(side * side * 4)
  // Only this face's components: a neighbour's may poke into the square.
  const own = (lbl) => cellOf[lbl] === k
  for (let y = 0; y < side; y++) {
    const sy = oy + y
    if (sy < 0 || sy >= h) continue
    for (let x = 0; x < side; x++) {
      const sxx = ox + x
      if (sxx < 0 || sxx >= w) continue
      const i = sy * w + sxx
      if (bg[i] || !own(label[i])) continue
      let r = rgb[i * 3], g = rgb[i * 3 + 1], bl = rgb[i * 3 + 2]
      let a = 1
      if (dist[i] <= MATTE) {
        // Rim: treat the pixel as the face blended over white and undo it.
        const m = minC(i)
        a = Math.min(1, Math.max(0.15, (255 - m) / (255 - 150)))
        r = (r - 255 * (1 - a)) / a
        g = (g - 255 * (1 - a)) / a
        bl = (bl - 255 * (1 - a)) / a
      }
      const o = (y * side + x) * 4
      sq[o] = Math.max(0, r) * a
      sq[o + 1] = Math.max(0, g) * a
      sq[o + 2] = Math.max(0, bl) * a
      sq[o + 3] = a
    }
  }

  // Area-average downscale to SIZE.
  const out = new Uint8Array(SIZE * SIZE * 4)
  const f = side / SIZE
  for (let y = 0; y < SIZE; y++) {
    const ya = y * f, yb = (y + 1) * f
    for (let x = 0; x < SIZE; x++) {
      const xa = x * f, xb = (x + 1) * f
      let r = 0, g = 0, bl = 0, a = 0, wsum = 0
      for (let sy = Math.floor(ya); sy < Math.ceil(yb); sy++) {
        const wy = Math.min(yb, sy + 1) - Math.max(ya, sy)
        for (let sx = Math.floor(xa); sx < Math.ceil(xb); sx++) {
          const wx = Math.min(xb, sx + 1) - Math.max(xa, sx)
          const wt = wx * wy
          const o = (sy * side + sx) * 4
          r += sq[o] * wt, g += sq[o + 1] * wt, bl += sq[o + 2] * wt, a += sq[o + 3] * wt
          wsum += wt
        }
      }
      const o = (y * SIZE + x) * 4
      if (a > 0) {
        out[o] = Math.round(Math.min(255, r / a))
        out[o + 1] = Math.round(Math.min(255, g / a))
        out[o + 2] = Math.round(Math.min(255, bl / a))
      }
      out[o + 3] = Math.round(Math.min(255, (a / wsum) * 255))
    }
  }
  writeFileSync(join(outDir, `${name}.png`), encodePNG(SIZE, SIZE, out))
  report.push(`${name.padEnd(15)} ${bw}×${bh} at ${b.x0},${b.y0}`)
})
console.log(report.join('\n'))
console.log(`wrote ${NAMES.length} faces to ${outDir}`)
