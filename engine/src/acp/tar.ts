// A minimal tar (POSIX ustar + pax `path` records) writer and reader, enough
// for agent archives (agent-transfer.ts) without a dependency. Only plain files
// and folders are written; the reader reports every entry with its raw type so
// the caller can refuse links and anything else it doesn't expect.
//
// Plain erasable TypeScript (no enums, no parameter properties) so Node can
// load it directly in the unit tests.

const BLOCK = 512;

export interface TarEntry {
  /** Archive path, '/'-separated, no leading slash. Folders may end in '/'. */
  path: string;
  type: 'file' | 'dir';
  /** Permission bits (e.g. 0o644). */
  mode: number;
  /** Seconds since the epoch. */
  mtime?: number;
  /** File contents (files only). */
  data?: Buffer;
}

/** An entry as read, before the caller decides whether to accept it. */
export interface TarRawEntry {
  path: string;
  /** The ustar type flag: '0' file, '5' folder, '1' hard link, '2' symlink, … */
  typeflag: string;
  mode: number;
  size: number;
  linkname: string;
  data: Buffer;
}

function octal(value: number, width: number): string {
  // width - 1 digits and a NUL terminator.
  return value.toString(8).padStart(width - 1, '0') + '\0';
}

function writeString(buf: Buffer, offset: number, width: number, text: string): void {
  buf.write(text, offset, Math.min(width, Buffer.byteLength(text)), 'utf8');
}

/** One raw ustar header block. Exported for tests that build archives this
 *  writer never makes (links, other entry types). */
export function header(name: string, typeflag: string, size: number, mode: number, mtime: number, linkname = ''): Buffer {
  const h = Buffer.alloc(BLOCK, 0);
  writeString(h, 0, 100, name);
  writeString(h, 157, 100, linkname);
  writeString(h, 100, 8, octal(mode & 0o7777, 8));
  writeString(h, 108, 8, octal(0, 8));
  writeString(h, 116, 8, octal(0, 8));
  writeString(h, 124, 12, octal(size, 12));
  writeString(h, 136, 12, octal(Math.max(0, Math.floor(mtime)), 12));
  h.fill(0x20, 148, 156); // checksum counts as spaces while summing
  h[156] = typeflag.charCodeAt(0);
  writeString(h, 257, 6, 'ustar\0');
  writeString(h, 263, 2, '00');
  let sum = 0;
  for (let i = 0; i < BLOCK; i++) sum += h[i];
  writeString(h, 148, 8, sum.toString(8).padStart(6, '0') + '\0 ');
  return h;
}

function padding(size: number): Buffer {
  const rest = size % BLOCK;
  return rest ? Buffer.alloc(BLOCK - rest, 0) : Buffer.alloc(0);
}

/** One pax record: "<len> <key>=<value>\n", where len counts the whole record. */
export function paxRecord(key: string, value: string): string {
  const body = ` ${key}=${value}\n`;
  let len = Buffer.byteLength(body) + 1;
  while (String(len).length + Buffer.byteLength(body) !== len) len = String(len).length + Buffer.byteLength(body);
  return `${len}${body}`;
}

/** The blocks for one entry (a pax header first when the path is too long for
 *  ustar's 100-byte name field). */
export function tarEntryBlocks(entry: TarEntry): Buffer[] {
  const out: Buffer[] = [];
  let name = entry.type === 'dir' && !entry.path.endsWith('/') ? `${entry.path}/` : entry.path;
  const mtime = entry.mtime ?? Math.floor(Date.now() / 1000);
  if (Buffer.byteLength(name) > 99 || /[^\x20-\x7e]/.test(name)) {
    const pax = Buffer.from(paxRecord('path', name), 'utf8');
    out.push(header('PaxHeader', 'x', pax.length, 0o644, mtime), pax, padding(pax.length));
    // A readable stand-in for readers without pax support.
    name = Buffer.from(name, 'utf8').subarray(0, 99).toString('latin1').replace(/[^\x20-\x7e]/g, '_');
  }
  const data = entry.type === 'file' ? entry.data ?? Buffer.alloc(0) : Buffer.alloc(0);
  out.push(header(name, entry.type === 'dir' ? '5' : '0', data.length, entry.mode, mtime));
  if (data.length) out.push(data, padding(data.length));
  return out;
}

/** The two zero blocks that end an archive. */
export function tarEnd(): Buffer {
  return Buffer.alloc(BLOCK * 2, 0);
}

/** A whole archive in memory (tests and small archives). */
export function tarPack(entries: TarEntry[]): Buffer {
  return Buffer.concat([...entries.flatMap(tarEntryBlocks), tarEnd()]);
}

function readString(buf: Buffer, offset: number, width: number): string {
  const end = buf.indexOf(0, offset);
  return buf.toString('utf8', offset, end === -1 || end > offset + width ? offset + width : end);
}

function readOctal(buf: Buffer, offset: number, width: number, what: string): number {
  const text = readString(buf, offset, width).trim();
  if (!text) return 0;
  if (!/^[0-7]+$/.test(text)) throw new Error(`Not a valid archive: bad ${what} field.`);
  return parseInt(text, 8);
}

function parsePax(data: Buffer): Record<string, string> {
  const out: Record<string, string> = {};
  let pos = 0;
  while (pos < data.length) {
    const space = data.indexOf(0x20, pos);
    if (space === -1) break;
    const len = parseInt(data.toString('ascii', pos, space), 10);
    if (!Number.isFinite(len) || len <= 0 || pos + len > data.length) throw new Error('Not a valid archive: bad pax header.');
    const record = data.toString('utf8', space + 1, pos + len - 1);
    const eq = record.indexOf('=');
    if (eq > 0) out[record.slice(0, eq)] = record.slice(eq + 1);
    pos += len;
  }
  return out;
}

/** Every entry of an uncompressed archive, with pax `path` records applied.
 *  Throws on a corrupt archive (bad checksum, truncated data). */
export function tarParse(buf: Buffer): TarRawEntry[] {
  const out: TarRawEntry[] = [];
  let pos = 0;
  let paxPath: string | null = null;
  while (pos + BLOCK <= buf.length) {
    const h = buf.subarray(pos, pos + BLOCK);
    if (h.every((b) => b === 0)) break;
    const stored = readOctal(h, 148, 8, 'checksum');
    let sum = 0;
    for (let i = 0; i < BLOCK; i++) sum += i >= 148 && i < 156 ? 0x20 : h[i];
    if (sum !== stored) throw new Error('Not a valid archive: header checksum mismatch.');
    const size = readOctal(h, 124, 12, 'size');
    const typeflag = String.fromCharCode(h[156] || 0x30);
    const start = pos + BLOCK;
    if (start + size > buf.length) throw new Error('Not a valid archive: it is truncated.');
    const data = buf.subarray(start, start + size);
    pos = start + Math.ceil(size / BLOCK) * BLOCK;
    if (typeflag === 'x') {
      const pax = parsePax(data);
      if (pax.path !== undefined) paxPath = pax.path;
      continue;
    }
    const prefix = readString(h, 345, 155);
    const name = readString(h, 0, 100);
    const path = paxPath ?? (prefix ? `${prefix}/${name}` : name);
    paxPath = null;
    out.push({ path, typeflag, mode: readOctal(h, 100, 8, 'mode'), size, linkname: readString(h, 157, 100), data });
  }
  return out;
}
