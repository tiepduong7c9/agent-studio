// Agent export / import / copy (AGENT-008…010): the inline logic of
// AgentTransferDialog.tsx and acp-ipc.ts, transcribed here — keep them in step:
//   acp-ipc.ts               agents:export's default file name, transferTooOld
//   AgentTransferDialog.tsx  sizeLabel, HOST_NAME, SkippedList's split, the
//                            dialogs' titles / buttons / notes, the folder
//                            row's flag text, the character re-created on
//                            import, appData
// The pure helpers it calls (agent-transfer.ts, session-format, animals) are
// the real ones. The Rust port (app-rs/crates/core/src/transfer.rs) runs the
// same fixture: docs/rewrite/fixtures/agent-transfer.json.

import { hostLabel } from '../../src/renderer/src/session-format.ts';
import { toAnimal } from '../../src/renderer/src/characters/animals.ts';
import { ipcError } from './agents.mjs';

// AgentTransferDialog.tsx HOST_NAME.
export const hostName = (h) => (h ? hostLabel(h) : 'this computer');

// acp-ipc.ts agents:export: the save dialog's default file name.
export function exportFileName(name) {
  const safe = name.trim().replace(/[\\/:*?"<>|\x00-\x1f]+/g, '-').replace(/^\.+/, '') || 'agent';
  return `${safe}.agent-studio-agent`;
}

// AgentTransferDialog.tsx sizeLabel.
export const sizeLabel = (n) =>
  n < 1024 ? `${n} B` : n < 1024 * 1024 ? `${(n / 1024).toFixed(1)} KB` : `${(n / 1024 / 1024).toFixed(1)} MB`;

// acp-ipc.ts transferTooOld, then the dialog's ipcError.
export function transferError(msg) {
  if (/unknown command/i.test(msg || '')) return "This host's Agent Studio engine is too old to move agents. Reconnect it to update the engine.";
  return ipcError(msg);
}

// SkippedList: "<path> — <why>" (the why may itself contain " — ").
export function skippedRow(s) {
  return { path: s.split(' — ')[0], why: s.split(' — ').slice(1).join(' — ') };
}

// ExportDialog's texts. `done` = { path, size } after saving, else null.
export function exportTexts(name, host, done) {
  return {
    title: name ? `Export “${name}”` : 'Export agent',
    detail: done
      ? `Saved to ${done.path} (${sizeLabel(done.size)}). Import it on any host with Team → Import agent….`
      : `Saves the agent from ${hostName(host)} to one .agent-studio-agent file you can import on another host.`,
  };
}

// The folder row's flag under a kept row (null when not flagged).
export function flagText(row, host, flagged) {
  if (!flagged) return null;
  return row.target.trim() ? `Not a folder on ${hostName(host)}.` : 'Enter a folder, or remove it.';
}

// ImportDialog's chrome: title, the host field's label, the button, the
// line while there is no source yet.
export function importChrome(copyName, copying, phase) {
  const verb = copying ? 'Copy' : 'Import';
  return {
    title: copying ? `Copy “${copyName ?? '…'}” to another host` : 'Import agent',
    hostLabel: copying ? 'Copy to' : 'Import to',
    button: phase === 'importing' ? `${verb === 'Copy' ? 'Copying' : 'Importing'}…` : verb,
    sourceLine: copying ? `Exporting ${copyName ?? 'the agent'}…` : 'Choose an agent file…',
    doneTitle: copying ? 'Copied' : 'Imported',
  };
}

// The notes under the name and the account picker.
export function importNotes(manifestName, accountName, accountMatch, nameTaken, host) {
  return {
    nameTaken: nameTaken ? `“${manifestName}” already exists on ${hostName(host)}: it gets a new name, and the existing agent is left alone.` : null,
    account: accountName && !accountMatch ? `It ran on the account “${accountName}”, which ${hostName(host)} doesn’t have.` : null,
    permissions: `Its permission files are made fresh on ${hostName(host)} (as for a new agent), keeping its own deny and ask rules.`,
  };
}

// The done step's line.
export function doneText(agent, host) {
  return `“${agent.name}” now lives on ${hostName(host)} (home ${agent.home}).${agent.setupDone ? '' : ' It has no ROLE.md yet: its chat starts with the setup interview.'}`;
}

// ImportDialog run(): the character re-created for the imported agent
// (look null = a random one; the store picks it).
export function importedCharacter(agent, app) {
  const saved = app?.character ?? null;
  return {
    name: agent.name,
    role: typeof saved?.role === 'string' ? saved.role : agent.role,
    look: saved?.look !== undefined ? toAnimal(saved.look) : null,
    agent: { id: agent.id, host: agent.host ?? null },
  };
}

// ImportDialog's preview face.
export const previewLook = (app, name) => toAnimal(app?.character?.look ?? name);

// appData: what an export carries of the agent's character.
export const appData = (c) => (c ? { character: { name: c.name, role: c.role, look: c.look } } : null);
