import { useEffect, useRef } from 'react'
import { useToastStore } from '../toast-store'
import { peakUtil, peakWindowLabel, useUsageStore } from './usage-store'

// Warn once each time a login's (a host's own, or one of its Claude accounts)
// peak rate-limit utilisation climbs past a threshold. Checked descending so a single jump reports the highest band
// reached. The per-host record is reset when usage falls back below a band
// (e.g. after a window resets), so a later climb warns again.
const THRESHOLDS = [75, 50]

/** Watch per-login usage and raise a toast when it crosses 50% / 75%. */
export function useUsageWarnings(): void {
  const byKey = useUsageStore((s) => s.byKey)
  // usageKey -> highest threshold currently crossed (0 if below the lowest).
  const warned = useRef<Map<string, number>>(new Map())

  useEffect(() => {
    const push = useToastStore.getState().push
    for (const [key, detail] of byKey) {
      const usage = detail?.usage
      if (!usage) continue
      const pct = Math.round(peakUtil(usage))
      const crossed = THRESHOLDS.find((t) => pct >= t) ?? 0
      const prev = warned.current.get(key) ?? 0
      warned.current.set(key, crossed)
      if (crossed <= prev) continue // no new band reached
      // "user@host#account" -> host part; name the account by its email.
      const host = key.split('#')[0]
      const email = key.includes('#') ? detail?.account?.email : null
      const who = `Claude usage${email ? ` for ${email}` : ''}${host ? ` on ${host}` : ''}`
      const label = peakWindowLabel(usage)
      push(
        crossed >= 75 ? 'danger' : 'warn',
        `${who} has reached ${pct}%${label ? ` of the ${label} limit` : ''}.`
      )
    }
  }, [byKey])
}
