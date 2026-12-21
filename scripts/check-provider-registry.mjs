// Checks the workspace provider registry (src/main/provider-registry.ts): SSH
// folders survive a reconnect, and studio-media:// stream URLs built for a chat
// image keep resolving to a provider rooted at the same folder.
// Run: npm run check:provider-registry  (Node 22.18+, which strips TS types)

import assert from 'assert/strict';
import { posix } from 'path';
import { ProviderRegistry } from '../src/main/provider-registry.ts';
import { mediaStreamUrl, wsHostId } from '../src/shared/mediaUrl.ts';
import { workspaceId } from '../src/shared/types.ts';

// A fake provider on a fake connection. `conn` names the ssh connection it was
// rooted on, so a test can tell an old provider from a re-rooted one.
let disposed = [];
const fake = (kind, rootPath, host, conn) => ({
  info: { id: workspaceId({ kind, host, rootPath }), kind, host, rootPath },
  conn,
  dispose() { disposed.push(this.info.id + '@' + conn); },
  // Mirrors SshProjectProvider.confine.
  confine(p) {
    const resolved = posix.normalize(p);
    if (resolved !== rootPath && !resolved.startsWith(rootPath + '/')) throw new Error('Path is outside the project folder');
    return resolved;
  },
});

// Connected hosts → their current connection.
const connected = new Map();
const reg = new ProviderRegistry((host, rootPath) => {
  const conn = connected.get(host);
  return conn ? fake('ssh', rootPath, host, conn) : undefined;
});

const HOST = 'tiepduong@agent-vm1';
const HOME = '/home/tiepduong/.agent-studio/agents/caredocs-developer-vz6jma';
const SHOT = `${HOME}/state/demo-1605/01-rules-list-deliver-to-column.png`;

connected.set(HOST, 'c1');
const home = reg.add(fake('ssh', HOME, HOST, 'c1'));
const local = reg.add(fake('local', '/Users/me/proj', undefined, 'local'));
const wsId = home.info.id;
assert.equal(wsId, `ssh:${HOST}:${HOME}`);

// The chat image's URL carries the workspace id and path; the protocol looks
// them up exactly like this (resolveStream: getProvider(ws), then the provider
// confines and reads p).
const resolve = (url) => {
  const u = new URL(url);
  const provider = reg.get(u.searchParams.get('ws'));
  if (!provider) return 'Project is not open';
  return { provider, path: provider.confine(u.searchParams.get('p')) };
};
const url = mediaStreamUrl(wsId, SHOT);
assert.equal(resolve(url).provider, home);
assert.equal(resolve(url).path, SHOT);
assert.throws(() => resolve(mediaStreamUrl(wsId, '/etc/passwd')), /outside the project folder/);

// Re-adding the same folder returns the existing provider and disposes the new one.
disposed = [];
assert.equal(reg.add(fake('ssh', HOME, HOST, 'c1')), home);
assert.deepEqual(disposed, [`${wsId}@c1`]);

// Reconnect (the bug): the host's providers go with the old connection, but the
// folder is remembered and re-rooted on the new one with the same id — so the
// renderer's workspace (and every image URL built from it) keeps working.
disposed = [];
reg.dropHost(HOST, { keepFolders: true });
assert.deepEqual(disposed, [`${wsId}@c1`]);
connected.delete(HOST);
assert.equal(resolve(url), 'Project is not open'); // not connected yet
connected.set(HOST, 'c2');
const revived = resolve(url).provider;
assert.equal(revived.conn, 'c2');
assert.equal(revived.info.id, wsId);
assert.equal(resolve(url).path, SHOT);
assert.equal(reg.get(wsId), revived); // registered, not re-created each time
assert.throws(() => resolve(mediaStreamUrl(wsId, `${HOME}/../x.png`)), /outside the project folder/);
// Site URLs (HTML preview) find it by its hashed host too.
reg.dropHost(HOST, { keepFolders: true });
assert.equal(reg.find((id) => wsHostId(id) === wsHostId(wsId)).conn, 'c2');
// Local providers are untouched by an ssh host's reconnect.
assert.equal(reg.get(local.info.id), local);

// Explicit disconnect forgets the host's folders.
reg.dropHost(HOST);
assert.equal(reg.get(wsId), undefined);
assert.equal(resolve(url), 'Project is not open');

// Closing a folder forgets it too, even across a reconnect.
const other = reg.add(fake('ssh', '/srv/app', HOST, 'c2'));
reg.close(other.info.id);
reg.dropHost(HOST, { keepFolders: true });
assert.equal(reg.get(other.info.id), undefined);

// A re-root that comes back under another id is refused, not registered.
const odd = new ProviderRegistry(() => fake('ssh', '/elsewhere', HOST, 'c3'));
const kept = odd.add(fake('ssh', '/srv/x', HOST, 'c1'));
odd.dropHost(HOST, { keepFolders: true });
assert.equal(odd.get(kept.info.id), undefined);

// clear() disposes everything and forgets the folders.
disposed = [];
reg.clear();
assert.deepEqual(disposed, [`${local.info.id}@local`]);
assert.equal(reg.get(local.info.id), undefined);

console.log('provider-registry: ok');
