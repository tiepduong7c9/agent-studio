// The agent dialogs (AGENT-001…005), the account picker (ACCT-001), the
// Characters dialog and Character submenu (CHAR-003/004), the session menu
// (SESS-006), the gear menu (NAV-004) and About (UI-006). Their logic is
// inline in React components, transcribed here — keep them in step:
//   AgentSettingsDialog.tsx  AllowedFoldersEditor add, the Save "changed" rule,
//                            the dialog's title / detail / notes, trashOf and
//                            DeleteAgentDialog's texts, ipcError
//   NewAgentDialog.tsx       create enabled, button label, what create sends
//   AccountPicker.tsx        the select's options and the status line
//   CharactersDialog.tsx     row texts, the assigned line, Duplicate's name
//   session-actions.tsx      characterMenuItems, useSessionMenu's items
//   ActivityBar.tsx          the gear menu; Dialogs.tsx AboutDialog
// The modules they call (session-format, characters-store) are the real ones.
// The Rust port (app-rs/crates/core/src/agents.rs) runs the same fixture:
// docs/rewrite/fixtures/agents.json.

import { hostLabel } from '../../src/renderer/src/session-format.ts';
import { GENERIC_CHARACTER, characterLabel } from '../../src/renderer/src/characters-store.ts';

// AgentSettingsDialog.tsx AllowedFoldersEditor `add`: trimmed, trailing slashes
// dropped, duplicates and empties ignored.
export function addFolder(folders, typed) {
  const dir = typed.trim().replace(/\/+$/, '');
  return dir && !folders.includes(dir) ? [...folders, dir] : folders;
}

// AgentSettingsDialog: Save is enabled only when something changed.
export function settingsChanged(agent, edit) {
  return (
    !!agent &&
    (JSON.stringify(edit.folders) !== JSON.stringify(agent.allowedFolders ?? []) ||
      edit.allowGh !== !!agent.allowGh ||
      edit.accountId !== (agent.accountId ?? null))
  );
}

// AgentSettingsDialog's texts (agent null = not found on its host).
export function settingsTexts(agent, host, changed) {
  return {
    title: agent ? `${agent.name}: settings` : 'Agent settings',
    detail: agent ? `Lives on ${hostLabel(host)} · home ${agent.home}` : null,
    error: agent ? null : 'This agent was not found. Is its host connected?',
    restartNote: changed ? 'Saving restarts its idle sessions so they pick this up (their conversations reload).' : null,
    permissionsNote: agent
      ? `Its sessions run in auto mode. Permission rules come from ${agent.home}/.claude/settings.json (and settings.local.json), and its instructions from CLAUDE.md there. Edit them by hand; the agent can't change its settings files. They apply to its chat and tasks from their next session start.`
      : null,
  };
}

/** Where `remove` moves an agent's home: agents/.trash beside it. */
export const trashOf = (home) => home.replace(/[\\/][^\\/]+[\\/]?$/, '') + '/.trash';

// DeleteAgentDialog's texts. `missing` = its host answered without it.
export function deleteTexts(agent, host, missing) {
  const open = agent?.openTasks ?? 0;
  return {
    title: agent ? `Delete agent “${agent.name}”?` : 'Delete agent?',
    lines: agent
      ? [
          `Its sessions are stopped${open > 0 ? `, including ${open} open task${open === 1 ? '' : 's'}` : ''}.`,
          `Its home (ROLE.md, MEMORY.md, state, cloned repos and task worktrees) is moved to ${trashOf(agent.home)}${host ? ` on ${hostLabel(host)}` : ''}, not erased.`,
          'Branches are kept, including any already pushed to remotes.',
        ]
      : [],
    missing: missing ? `It no longer exists on ${hostLabel(host)}. Remove it from the Team list?` : null,
    confirm: missing ? 'Remove from team' : 'Delete agent',
  };
}

/** Strips Electron's "Error invoking remote method '…': Error:" wrapper. */
export const ipcError = (msg) => String(msg).replace(/^Error invoking remote method '[^']*': (?:Error: )?/, '');

// NewAgentDialog: "Create and set up" needs a name; what `create` sends.
export function newAgent(form) {
  return {
    canCreate: !!form.name.trim() && !form.busy,
    button: form.busy ? 'Creating…' : 'Create and set up',
    request: { host: form.host || null, name: form.name.trim(), role: form.role.trim() || undefined, allowedFolders: form.folders, allowGh: form.allowGh, accountId: form.accountId },
    character: { name: form.name.trim(), role: form.role.trim(), look: form.look },
  };
}

// AccountPicker: the select's options (value '' = own login, '__add' = Add
// account…) and the status line under a selected account.
export function accountPicker(accounts, value, host) {
  const options = [{ value: '', label: `Your own Claude login${host ? ` on ${host}` : ''}` }];
  for (const a of accounts) options.push({ value: a.id, label: `${a.name}${a.loggedIn ? (a.email ? ` — ${a.email}` : '') : ' — not signed in'}` });
  const selected = value ? accounts.find((a) => a.id === value) : null;
  if (value && !selected && accounts.length > 0) options.push({ value, label: '(missing account)' });
  options.push({ value: '__add', label: 'Add account…' });
  const status = selected
    ? {
        text: selected.loggedIn ? `Signed in${selected.email ? ` as ${selected.email}` : ''}.` : "Not signed in: the agent can't work until it is.",
        warn: !selected.loggedIn,
        button: selected.loggedIn ? 'Sign in again' : 'Sign in',
      }
    : null;
  return { options, status };
}

// CharactersDialog: list rows, the assigned line, Duplicate's name.
export function charactersDialog(chars, selectedId) {
  const count = (id) => Object.values(chars.assignments).filter((cid) => cid === id).length;
  const row = (c) => ({ id: c.id, label: characterLabel(c), sub: c.id === GENERIC_CHARACTER.id ? 'Unassigned sessions' : c.role || '—', count: count(c.id) });
  const selected = chars.characters.find((c) => c.id === selectedId) ?? GENERIC_CHARACTER;
  const n = count(selected.id);
  return {
    rows: [row(GENERIC_CHARACTER), ...chars.characters.map(row)],
    selected: selected.id,
    assigned:
      selected.id === GENERIC_CHARACTER.id
        ? null
        : n === 0
          ? 'Not assigned yet — assign it from a session’s right-click menu (Character).'
          : `Assigned to ${n} session${n === 1 ? '' : 's'}.`,
    duplicateName: selected.name ? `${selected.name} 2` : '',
  };
}

// session-actions.tsx characterMenuItems (labels; ✓ on the current one).
export function characterMenu(characters, current) {
  return [
    ...characters.map((c) => ({ label: `${characterLabel(c)}${c.role.trim() ? ` · ${c.role.trim()}` : ''}`, checked: current === c.id })),
    ...(characters.length ? [{ separator: true }] : []),
    { label: 'Generic', checked: !current },
    { separator: true },
    { label: 'New character…' },
    { label: 'Manage characters…' },
  ];
}

// session-actions.tsx useSessionMenu: the items, in order (submenus by label).
export function sessionMenu(s, st) {
  const busy = !!st.busy;
  return [
    { label: st.pinned ? 'Unpin' : 'Pin' },
    { label: st.unread ? 'Mark as read' : 'Mark as unread' },
    // Electron's "Tag ▸" here: tags are dropped from the rewrite (PLAN D21).
    { label: 'Character', submenu: true },
    ...(s.agentId ? [{ label: 'Agent settings…' }] : []),
    // On the agent's front chat (not its tasks): AGENT-008 / AGENT-010 / AGENT-005.
    ...(s.agentId && !s.agentTask ? [{ label: 'Export agent…' }, { label: 'Copy agent to host…' }, { label: 'Delete agent…' }] : []),
    { separator: true },
    { label: 'Rename' },
    { label: 'Regenerate title', enabled: !busy },
    { label: 'Restart session', enabled: !busy },
    ...(s.host ? [] : [{ label: s.controller ? 'Remove Controller Role' : 'Make Controller Session', enabled: !busy }]),
    { separator: true },
    { label: 'Delete Session' },
  ];
}

// ActivityBar.tsx: the gear (Manage) menu; Dialogs.tsx AboutDialog.
export const gearMenu = () => [
  { label: 'New Agent…' },
  { label: 'Import Agent…' },
  { separator: true },
  { label: 'Skills' },
  // Electron's "Tags" here: tags are dropped from the rewrite (PLAN D21).
  { label: 'Characters' },
  { label: 'Ticket Patterns' },
  { label: 'Remote Hosts' },
  { separator: true },
  { label: 'About' },
];

// SessionRoster.tsx AgentRow: a not-running agent's right-click menu (ROSTER-007).
export const agentRowMenu = () => [
  { label: 'Agent settings…' },
  { label: 'Export…' },
  { label: 'Copy to host…' },
  { separator: true },
  { label: 'Delete agent…' },
];

// SessionRoster.tsx: the Team header's "…" menu (ROSTER-005, AGENT-009).
export const teamMenu = () => [{ label: 'New agent…' }, { label: 'Import agent…' }];

export const about = (version) => ({
  title: 'Agent Studio',
  version: `Version ${version ?? '—'}`,
  detail: 'Desktop workspace for Claude Code agents.',
  credits:
    'Animal faces: ‘Charming kawaii animal face graphic’ by Vecteezy — https://www.vecteezy.com/ (asset 87102205), Free License, attribution required.',
});
