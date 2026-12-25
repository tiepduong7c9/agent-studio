// `node --import ./tests/register.mjs`: lets the app's TypeScript modules load
// under Node's built-in type stripping (Node 22.18+), with no extra packages.
// The app imports siblings without an extension (`import { x } from './workspace'`,
// as Vite allows); this resolve hook retries such relative specifiers with .ts.

import { register } from 'node:module';

register('./ts-resolve.mjs', import.meta.url);
