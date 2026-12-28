// PLAN D19 (2026-12-28): sign-in without a visible terminal, and an expired
// login in a session. The Electron app has none of this — an expired login is
// just an error line in its chat — so these rules are the reference the Rust
// app (`studio_core::signin`) is checked against (fixture `sign-in.json`), and
// what a later Electron port would reuse.
//
// Where an expired login shows up today:
// - The ACP adapter (@agentclientprotocol/claude-agent-acp ≥ 0.10x) fails the
//   turn with JSON-RPC error -32000 `Authentication required[: <CLI text>]`
//   (RequestError.authRequired) — the engine's acp-session emits it as
//   `{ type: 'acp_error', message }`; a session that can't start says
//   `Failed to start Claude (ACP): Authentication required…`.
// - Older adapters let the CLI's synthetic text through as the reply: "Not
//   logged in · Please run /login", "Login expired · Run /login to sign in
//   again, …", "Invalid API key · Please run /login" (the adapter matches
//   /\brun \/login\b/i, minus usage-limit banners that also mention /login).
// - Raw API failures: "API Error: 401 {…"authentication_error"…}", "OAuth token
//   has expired".

const USAGE_LIMIT = /usage limit|hit your limit|rate limit|limit reached|resets? (at|in)\b/i;

/** The short reason when `text` (an error or a reply) says the login is gone,
 *  else null. */
export function loginProblem(text) {
  if (typeof text !== 'string' || !text.trim()) return null;
  const t = text.trim();
  const auth = /authentication required/i.test(t);
  const runLogin = /\brun \/login\b/i.test(t) && !USAGE_LIMIT.test(t);
  const http = /\b401\b/.test(t) && /(auth|unauthori[sz]ed|invalid|token|credential)/i.test(t);
  const token = /authentication_error|oauth token has expired|invalid api key|invalid x-api-key|not logged in|login expired|session expired/i.test(t) && !USAGE_LIMIT.test(t);
  if (!auth && !runLogin && !http && !token) return null;
  return reasonOf(t);
}

function reasonOf(t) {
  let s = t.split('\n')[0];
  s = s.replace(/^Failed to (start|resume) Claude \(ACP\):\s*/i, '').replace(/^API Error:\s*/i, '');
  const after = s.match(/^Authentication required:\s*(.+)$/i);
  if (after) s = after[1];
  s = s.split(' · ')[0];
  // "Session expired. Please run /login to sign in again." → "Session expired"
  s = s.replace(/[.!]?\s*(please )?run \/login\b.*$/i, '');
  s = s.replace(/\s*\{.*$/, '').trim();
  // The first sentence: "OAuth token has expired. Please obtain …" → "OAuth token has expired"
  s = s.split(/(?<=\p{Ll})\. /u)[0].replace(/[.:]$/, '');
  if (/^401\b/.test(s) || !s) s = 'Authentication failed (401)';
  if (/^authentication required$/i.test(s)) s = 'Authentication required';
  return [...s].length > 80 ? [...s].slice(0, 79).join('') + '…' : s;
}

/** The login problem of the last turn: walk back from the end to the last user
 *  prompt; an error or a reply that `loginProblem` recognises. `items` are
 *  `{ kind: 'user' | 'assistant' | 'error' | 'other', text }`. */
export const TURN_LOOKBACK = 64;
export const REPLY_MAX = 400;
export function turnLoginProblem(items) {
  // Bounded, as it runs on every thread change: the last 64 items, and only
  // short replies (the CLI's login texts are one line; a long answer that
  // happens to mention /login is not one).
  for (let i = items.length - 1; i >= Math.max(0, items.length - TURN_LOOKBACK); i--) {
    const it = items[i];
    if (it.kind === 'user') return null;
    if (it.kind === 'assistant' && [...it.text].length > REPLY_MAX) continue;
    if (it.kind === 'error' || it.kind === 'assistant') {
      const r = loginProblem(it.text);
      if (r) return r;
    }
  }
  return null;
}

/** The sign-in dialog without a terminal: what it shows for the hidden
 *  terminal's text and links, whether the login runs, has exited (code, or
 *  null when unknown), whether a code was sent, and an error starting it. */
export function signInView({ text, links, started, exited, sent, error }) {
  const url = links.find((l) => /oauth|authorize|login/i.test(l)) ?? links.find((l) => /claude\.(ai|com)/i.test(l)) ?? null;
  const ok = text.match(/Login successful\.?(?:\s*Logged in as ([^\s]+))?/i);
  const fail = text.match(/^.*\b(OAuth error|Login failed|Invalid code|Error:)[^\n]*$/im);
  let phase, line;
  if (error) [phase, line] = ['failed', error];
  else if (ok) [phase, line] = ['signedIn', ok[1] ? `Signed in as ${ok[1]}.` : 'Signed in.'];
  else if (fail) [phase, line] = ['failed', `Sign-in failed: ${clip(fail[0].trim().replace(/^Error:\s*/i, ''))}`];
  else if (exited !== undefined && exited !== false) [phase, line] = ['failed', `The sign-in stopped${typeof exited === 'number' ? ` (exit code ${exited})` : ''}. Start again.`];
  else if (sent) [phase, line] = ['codeSent', 'Code sent — waiting for Claude to confirm…'];
  else if (url) [phase, line] = ['waiting', 'Open the sign-in page, sign in, then paste the code it shows here.'];
  else if (started) [phase, line] = ['starting', 'Starting Claude’s sign-in…'];
  else [phase, line] = ['starting', 'Preparing the sign-in…'];
  return { phase, line, url, canOpen: !!url && phase !== 'signedIn' };
}

function clip(s) {
  return [...s].length > 100 ? [...s].slice(0, 99).join('') + '…' : s;
}

/** The card in a chat whose login is gone, before and after signing in. */
export function signedOutCard(account, reason, signedIn) {
  const who = account || 'Your Claude login';
  return signedIn
    ? { title: `${who} is signed in again`, detail: 'Send the last prompt again, or restart the session if it still fails.', actions: ['Retry', 'Restart session'] }
    : { title: `${who} is signed out — Sign in`, detail: reason, actions: ['Sign in'] };
}

/** The command for this machine's own login (a session without an account):
 *  what the engine's `accountLoginCommand` builds, without CLAUDE_CONFIG_DIR. */
export function ownLoginCommand(binary) {
  const q = (s) => `'${s.replace(/'/g, `'\\''`)}'`;
  return `${q(binary)} auth login --claudeai`;
}
