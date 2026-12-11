import { create } from 'zustand'
import type { AcpUsageData, AcpUsageWindow, AcpUsageDetail } from '../../../shared/acp'

// Subscription usage (account + rate-limit windows) per Claude login: each
// host's own login, plus any of its Claude accounts (ClaudeAccount) that agents
// run on. Fetched out-of-band from the owning engine and refreshed on an
// interval — see App's polling effect.

/** Map key for a host: '' for the local engine, else "user@host". */
export const hostKey = (host?: string | null): string => host ?? ''

/** Map key for one Claude login: the host's key for its user's own login,
 *  plus "#<accountId>" for one of its Claude accounts. */
export const usageKey = (host?: string | null, accountId?: string | null): string =>
  accountId ? `${hostKey(host)}#${accountId}` : hostKey(host)

/** The login (host + account) a session's usage comes from. No session, or a
 *  session with no account of its own, falls back to the host's own login. */
export function usageTargetOf(
  session: { host?: string | null; accountId?: string | null } | null | undefined,
  fallbackHost: string | null = null
): { host: string | null; accountId: string | null } {
  if (!session) return { host: fallbackHost, accountId: null }
  return { host: session.host ?? null, accountId: session.accountId ?? null }
}

/** Shortens a long email for the status bar, keeping the domain where it fits:
 *  "averylongname@example.com" -> "averylo…@example.com". */
export function shortEmail(email: string, max = 24): string {
  if (email.length <= max) return email
  const at = email.lastIndexOf('@')
  const domain = at > 0 ? email.slice(at) : ''
  // Keep at least a few characters of the local part; else cut from the end.
  if (domain && domain.length <= max - 4) return `${email.slice(0, max - domain.length - 1)}…${domain}`
  return `${email.slice(0, max - 1)}…`
}

/** The rate-limit windows we surface, in display order, with human labels. */
export const USAGE_WINDOWS: { key: keyof AcpUsageData; label: string }[] = [
  { key: 'five_hour', label: '5-hour' },
  { key: 'seven_day', label: '7-day' },
  { key: 'seven_day_opus', label: '7-day Opus' },
  { key: 'seven_day_sonnet', label: '7-day Sonnet' }
]

const windowsOf = (u?: AcpUsageData | null): { label: string; win: AcpUsageWindow }[] =>
  u
    ? USAGE_WINDOWS.flatMap(({ key, label }) => {
        const win = u[key] as AcpUsageWindow | null | undefined
        return win ? [{ label, win }] : []
      })
    : []

/** Highest utilization (0–100) across the windows — drives the summary colour. */
export function peakUtil(u?: AcpUsageData | null): number {
  return windowsOf(u).reduce((m, { win }) => Math.max(m, win.utilization), 0)
}

/** Label of the window currently at peak utilization (null if none). */
export function peakWindowLabel(u?: AcpUsageData | null): string | null {
  let best: { label: string; util: number } | null = null
  for (const { label, win } of windowsOf(u)) {
    if (!best || win.utilization > best.util) best = { label, util: win.utilization }
  }
  return best?.label ?? null
}

interface UsageStore {
  /** usageKey -> latest detail (null while a first fetch is in flight). */
  byKey: Map<string, AcpUsageDetail | null>
  /** Fetch (or re-fetch) one login's usage — a host's own (no accountId), or
   *  one of its Claude accounts — and store the result. */
  refresh: (host?: string | null, accountId?: string | null) => Promise<void>
}

export const useUsageStore = create<UsageStore>((set, get) => ({
  byKey: new Map(),

  refresh: async (host, accountId) => {
    const key = usageKey(host, accountId)
    // Mark as loading only on the very first fetch, so a periodic refresh
    // doesn't flash the bar back to a placeholder.
    if (!get().byKey.has(key)) {
      set((s) => ({ byKey: new Map(s.byKey).set(key, null) }))
    }
    try {
      const detail = await window.studio.acp.getUsage(host ?? null, accountId ?? null)
      set((s) => ({ byKey: new Map(s.byKey).set(key, detail) }))
    } catch {
      // Leave the previous value in place on a transient failure.
    }
  },
}))
