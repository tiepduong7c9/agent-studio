import { create } from 'zustand'
import type { SandboxCheck } from '../../shared/sandbox-check'

// Per-host sandbox prerequisite results (pushed by main on connect), which
// banners the user dismissed this session, and which host's "How to fix"
// dialog is open.

/** Host key for a session/agent host: null = this machine. */
export const sandboxKey = (host: string | null | undefined): string => (host ? `ssh:${host}` : 'local')

interface SandboxState {
  checks: Record<string, SandboxCheck>
  dismissed: Record<string, true>
  /** Host key whose fix dialog is open. */
  fixFor: string | null
  /** Host keys being re-checked. */
  checking: Record<string, true>
  setCheck: (c: SandboxCheck) => void
  dismiss: (hostKey: string) => void
  openFix: (hostKey: string) => void
  closeFix: () => void
  recheck: (hostKey: string) => Promise<void>
}

export const useSandboxStore = create<SandboxState>((set) => ({
  checks: {},
  dismissed: {},
  fixFor: null,
  checking: {},
  setCheck: (c) =>
    set((s) => {
      const dismissed = { ...s.dismissed }
      // A host that's fixed and then breaks again should warn again.
      if (c.ok) delete dismissed[c.hostKey]
      return { checks: { ...s.checks, [c.hostKey]: c }, dismissed }
    }),
  dismiss: (hostKey) => set((s) => ({ dismissed: { ...s.dismissed, [hostKey]: true } })),
  openFix: (hostKey) => set({ fixFor: hostKey }),
  closeFix: () => set({ fixFor: null }),
  recheck: async (hostKey) => {
    set((s) => ({ checking: { ...s.checking, [hostKey]: true } }))
    try {
      // main pushes the result through onStatus too; set it here as well in
      // case the probe came back unchecked (no push).
      const r = await window.studio.sandbox.check(hostKey)
      if (r.checked) useSandboxStore.getState().setCheck(r)
    } finally {
      set((s) => {
        const checking = { ...s.checking }
        delete checking[hostKey]
        return { checking }
      })
    }
  }
}))

/** Hosts whose sandbox can't run, as known so far. */
export const failingChecks = (checks: Record<string, SandboxCheck>): SandboxCheck[] =>
  Object.values(checks).filter((c) => c.checked && !c.ok)

/** Subscribe to main's pushes and load results already known. Call once. */
export function startSandboxSync(): () => void {
  const off = window.studio.sandbox.onStatus((c) => useSandboxStore.getState().setCheck(c))
  window.studio.sandbox
    .list()
    .then((list) => list.forEach((c) => useSandboxStore.getState().setCheck(c)))
    .catch(() => {})
  return off
}
