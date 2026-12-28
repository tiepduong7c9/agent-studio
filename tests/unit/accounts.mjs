// Accounts, sign-in and usage (ACCT-002…007, STATUS-001, STATUS-004…006).
// The helpers of usage-store.ts and login-code.ts are the real ones; the logic
// that is inline in components / hooks is transcribed here — keep in step with:
//   StatusBar.tsx      level, fmtResets, planLabel, the usage button (email,
//                      dot, "5h N% · 7d M%", "Usage…" / "Usage —", tooltip),
//                      UsageBar rows and the popover (title, email, extra
//                      usage, "Usage data unavailable.")
//   usage-warnings.ts  useUsageWarnings, as one pure step over the warned map
//   App.tsx            the usage polling targets (usageTargets)
//   AccountPicker.tsx  LoginDialog's texts, the code hint and Send enabled;
//                      the "Add account…" field (Add enabled, the trimmed name)
//   acp-ipc.ts         accounts:* errors ("unknown command" → too old) and the
//                      renderer's errText
// The Rust port (app-rs/crates/core/src/accounts.rs) runs the same fixture:
// docs/rewrite/fixtures/accounts.json.

import { peakUtil, peakWindowLabel, shortEmail, usageKey, usageTargetOf } from '../../src/renderer/src/acp/usage-store.ts';
import { loginCodeInput, looksLikeLoginCode } from '../../src/renderer/src/login-code.ts';

export { peakUtil, peakWindowLabel, shortEmail, usageKey, usageTargetOf, loginCodeInput, looksLikeLoginCode };

/** StatusBar `level`: the meter / dot colour class. */
export const level = (pct) => (pct >= 90 ? 'danger' : pct >= 75 ? 'warn' : '');

/** StatusBar `fmtResets`. */
export function fmtResets(iso) {
  if (!iso) return '';
  const ms = new Date(iso).getTime() - Date.now();
  if (ms <= 0) return 'Resets now';
  const m = Math.floor(ms / 60000);
  if (m < 60) return `Resets in ${m}m`;
  const h = Math.floor(m / 60);
  if (h < 24) return `Resets in ${h}h`;
  return `Resets in ${Math.floor(h / 24)}d`;
}

/** StatusBar `planLabel` (STATUS-001). */
export const planLabel = (t) => (t ? `Claude ${t.charAt(0).toUpperCase()}${t.slice(1)}` : null);

/** The usage button (STATUS-004 / ACCT-004). `detail`: undefined = never
 *  fetched, null = the first fetch in flight, else the engine's answer. */
export function usageButton(detail) {
  const usage = detail?.usage ?? null;
  const account = detail?.account ?? null;
  const email = account?.email || null;
  const five = usage?.five_hour ? Math.round(usage.five_hour.utilization) : null;
  const seven = usage?.seven_day ? Math.round(usage.seven_day.utilization) : null;
  return {
    plan: planLabel(account?.subscriptionType),
    email: email ? shortEmail(email) : null,
    tooltip: email ? `Subscription usage — ${email}` : 'Subscription usage',
    dot: usage ? level(peakUtil(usage)) : null,
    summary: usage ? `5h ${five ?? 0}% · 7d ${seven ?? 0}%` : null,
    placeholder: usage ? null : detail === null ? 'Usage…' : 'Usage —',
  };
}

/** The popover (STATUS-005 / ACCT-005): UsageBar per window present. */
export function usagePopover(detail) {
  const usage = detail?.usage ?? null;
  const email = detail?.account?.email || null;
  const bars = [
    ['Session (5h)', usage?.five_hour],
    ['Weekly (7d)', usage?.seven_day],
    ['Weekly Opus', usage?.seven_day_opus],
    ['Weekly Sonnet', usage?.seven_day_sonnet],
  ];
  const rows = usage
    ? bars
        .filter(([, win]) => win)
        .map(([label, win]) => {
          const pct = Math.max(0, Math.min(100, Math.round(win.utilization)));
          return { label, pct, level: level(pct), resets: fmtResets(win.resets_at) };
        })
    : [];
  const x = usage?.extra_usage;
  return {
    title: 'Subscription usage',
    email,
    rows,
    extra: usage && x && x.used_credits > 0 ? `${x.used_credits} ${x.currency}` : null,
    empty: usage ? null : 'Usage data unavailable.',
  };
}

const THRESHOLDS = [75, 50];

/** useUsageWarnings as one step: `warned` = usageKey → band last seen, `byKey`
 *  = [[usageKey, detail | null]] in the store's order. Returns the new map and
 *  the toasts raised. */
export function usageWarnings(warned, byKey) {
  const next = { ...warned };
  const toasts = [];
  for (const [key, detail] of byKey) {
    const usage = detail?.usage;
    if (!usage) continue;
    const pct = Math.round(peakUtil(usage));
    const crossed = THRESHOLDS.find((t) => pct >= t) ?? 0;
    const prev = next[key] ?? 0;
    next[key] = crossed;
    if (crossed <= prev) continue;
    const host = key.split('#')[0];
    const email = key.includes('#') ? detail?.account?.email : null;
    const who = `Claude usage${email ? ` for ${email}` : ''}${host ? ` on ${host}` : ''}`;
    const label = peakWindowLabel(usage);
    toasts.push({ kind: crossed >= 75 ? 'danger' : 'warn', text: `${who} has reached ${pct}%${label ? ` of the ${label} limit` : ''}.` });
  }
  return { warned: next, toasts };
}

/** App.tsx `usageTargets` (ACCT-006): the local login, each remote host's own
 *  login, every (host, account) a session runs on — once each, in this order. */
export function pollTargets(remoteHosts, sessions) {
  const keys = new Set();
  const out = [];
  const add = (host, accountId) => {
    const k = usageKey(host, accountId);
    if (!keys.has(k)) {
      keys.add(k);
      out.push({ host, accountId });
    }
  };
  add(null, null);
  remoteHosts.forEach((h) => add(h, null));
  for (const s of sessions) if (s.accountId) add(s.host ?? null, s.accountId);
  return out;
}

/** LoginDialog's texts (ACCT-003). */
export function loginDialog(host, account) {
  return {
    title: `Sign in: ${account.name}`,
    detail:
      `Claude's login runs below${host ? ` on ${host}` : ''}. Sign in with the Claude account this should use — it ` +
      `opens your browser${host ? ', or gives you a link to open' : ''}. If the page shows a code, paste it in ` +
      `the box below the terminal and press Send. When it says you're logged in, close this.`,
    placeholder: 'Paste the code from the sign-in page',
  };
}

/** The line under the code field, and whether Send is enabled. */
export function loginCodeState(code, sent, started) {
  const hint =
    code.trim() && !looksLikeLoginCode(code)
      ? "That doesn't look like the whole code — copy all of it (it has a # in the middle)."
      : sent
        ? 'Sent. The terminal says whether it worked.'
        : null;
  return { hint, canSend: !!started && !!loginCodeInput(code), input: loginCodeInput(code) };
}

/** The "Add account…" field (ACCT-002): Add enabled, the name sent. */
export function addAccount(name) {
  return { canAdd: !!name.trim(), name: name.trim() };
}

/** What an accounts:create / loginCommand error shows (acp-ipc tooOld + errText). */
export function accountError(message) {
  if (/unknown command/i.test(message || '')) {
    return "This host's Agent Studio engine is too old for Claude accounts. Reconnect it to update the engine.";
  }
  return String(message).replace(/^Error invoking remote method '[^']*': (?:Error: )?/, '');
}
