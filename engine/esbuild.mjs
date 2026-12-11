// Bundles the engine (daemon + smoke) into single Node ESM files under dist/.
// esbuild transpiles the vendored VS Code TypeScript without type-checking
// (that's not our code to typecheck) and tree-shakes what the IPC layer doesn't
// use. A tiny resolver maps VS Code's explicit `.js` import specifiers onto the
// `.ts` files on disk.

import esbuild from 'esbuild';
import { createHash } from 'crypto';
import fs from 'fs';
import path from 'path';

// Build id: a content hash of everything that decides what the engine is — its
// sources, its locked dependencies and the build/pack scripts. Identical code
// gives the same id; any change gives a new one. The engine's identity
// (VERSION+BUILD_ID, see src/constants.ts) keys the daemon socket and the remote
// install dir, so a changed engine gets a fresh daemon and is re-provisioned on
// remotes without anyone bumping VERSION. dist/ and dist-pack/engine.tgz are
// always produced together from this build, so client.js and the tarball agree.
function buildId() {
  const files = [];
  const walk = (dir) => {
    for (const ent of fs.readdirSync(dir, { withFileTypes: true })) {
      if (ent.name.startsWith('.')) continue; // .DS_Store and the like
      const p = path.join(dir, ent.name);
      if (ent.isDirectory()) walk(p);
      else if (ent.isFile()) files.push(p);
    }
  };
  walk('src');
  files.push('package.json', 'package-lock.json', 'tsconfig.json', 'esbuild.mjs', 'scripts/pack.mjs');
  const h = createHash('sha256');
  for (const f of files.map((f) => f.split(path.sep).join('/')).sort()) {
    h.update(f).update('\0').update(fs.readFileSync(f)).update('\0');
  }
  return h.digest('hex').slice(0, 8);
}
const BUILD_ID = buildId();

/** Resolve relative `./foo.js` imports to `./foo.ts` when only the .ts exists. */
const jsToTs = {
  name: 'js-to-ts',
  setup(build) {
    build.onResolve({ filter: /\.js$/ }, (args) => {
      if (args.kind === 'entry-point' || !args.path.startsWith('.')) return;
      const tsPath = path.resolve(args.resolveDir, args.path).replace(/\.js$/, '.ts');
      if (fs.existsSync(tsPath)) return { path: tsPath };
      return; // leave real .js files to the default resolver
    });
  },
};

await esbuild.build({
  entryPoints: ['src/daemon.ts', 'src/cli.ts', 'src/client.ts', 'src/smoke.ts', 'src/smoke-acp.ts', 'src/smoke-tunnel.ts', 'src/studio-mcp.ts'],
  outdir: 'dist',
  bundle: true,
  platform: 'node',
  format: 'esm',
  target: 'node18',
  // The ACP SDK and the Claude adapter are resolved from node_modules at runtime
  // (the adapter is spawned as a subprocess by path), so keep them external.
  external: ['@agentclientprotocol/sdk', '@agentclientprotocol/claude-agent-acp'],
  sourcemap: true,
  logLevel: 'info',
  // Use engine/tsconfig.json so esbuild applies legacy (experimental) decorators
  // and classic class-field semantics — what the vendored VS Code code expects.
  tsconfig: 'tsconfig.json',
  // ESM output + node builtins: keep dynamic require() working if any vendored
  // code reaches for it, and shim __dirname/import.meta for CJS-style vendored code.
  banner: {
    js: "import { createRequire as __cr } from 'module'; const require = __cr(import.meta.url);",
  },
  plugins: [jsToTs],
  define: { __ENGINE_BUILD_ID__: JSON.stringify(BUILD_ID) },
});

console.log(`engine build complete -> dist/ (build ${BUILD_ID})`);
