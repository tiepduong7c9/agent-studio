// Module resolve hook (see register.mjs): a relative, extension-less import made
// from a .ts file resolves to the sibling .ts file (or index.ts).

import fs from 'node:fs';
import { fileURLToPath, pathToFileURL } from 'node:url';

export async function resolve(specifier, context, next) {
  const fromTs = context.parentURL?.startsWith('file:') && context.parentURL.endsWith('.ts');
  if (fromTs && (specifier.startsWith('./') || specifier.startsWith('../')) && !/\.[cm]?[jt]sx?$/.test(specifier)) {
    const base = new URL(specifier, context.parentURL);
    for (const cand of [`${fileURLToPath(base)}.ts`, `${fileURLToPath(base)}/index.ts`]) {
      if (fs.existsSync(cand)) return next(pathToFileURL(cand).href, context);
    }
  }
  return next(specifier, context);
}

// Module load hook: Vite's `import.meta.glob(…)` (e.g. characters/animals.ts,
// which globs the animal PNGs) has no Node equivalent; it becomes a function
// returning no matches, so the module's logic can still run under Node.
export async function load(url, context, next) {
  const out = await next(url, context);
  if (!url.startsWith('file:') || !url.endsWith('.ts') || out.source == null) return out;
  const src = String(out.source);
  if (!src.includes('import.meta.glob')) return out;
  return { ...out, source: src.replaceAll('import.meta.glob', '(() => ({}))') };
}
