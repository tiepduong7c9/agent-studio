// The sign-in code for Claude's own login (`claude auth login`, run in a
// terminal by AccountPicker's LoginDialog), sent from a plain text field.
//
// While it waits for the code, the CLI puts its terminal in raw mode with echo
// off: a code pasted into the terminal is read, but never shown, so it looks
// like the paste failed — and pasting again silently doubles it. The dialog's
// field shows what's being sent and types it in with one Enter instead.

/** Bracketed-paste markers, in case the copied text carries them. */
const PASTE_MARKERS = /\x1b\[20[01]~/g

/** What to type into the login for a code the user pasted, or null when there is
 *  nothing to send. The code is one token (Claude's is `<code>#<state>`), so
 *  spaces, line breaks and control characters picked up when copying it from a
 *  browser page or a wrapped terminal line are dropped. Ends with the Enter the
 *  login waits for (a raw-mode terminal sends Enter as CR). */
export function loginCodeInput(raw: string): string | null {
  // eslint-disable-next-line no-control-regex
  const code = raw.replace(PASTE_MARKERS, '').replace(/[\s\x00-\x1f\x7f]+/g, '')
  return code ? `${code}\r` : null
}

/** Claude's code is `<code>#<state>`; anything else the login rejects. */
export function looksLikeLoginCode(raw: string): boolean {
  const input = loginCodeInput(raw)
  if (!input) return false
  const [code, state, ...rest] = input.slice(0, -1).split('#')
  return !!code && !!state && rest.length === 0
}
