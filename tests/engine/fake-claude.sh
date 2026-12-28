#!/bin/sh
# A fake `claude` CLI for sandboxed tests (app-rs Sandbox puts it first on the
# daemon's and the sign-in terminal's PATH). Never the real CLI, never a real
# login: it answers the two commands Agent Studio runs.
#
#   claude auth status --json   the engine's getUsage (usage.cjs): signed in
#                               when the config folder has .claude.json
#   claude auth login …         the sign-in dialog (accountLoginCommand): prints
#                               (a success also removes .fake-expired, the
#                               fake adapter's "this login expired" marker)
#                               a sign-in link, reads a code with echo off like
#                               the real login, and on `<code>#<state>` writes a
#                               fake login into $CLAUDE_CONFIG_DIR
#
# FAKE_CLAUDE_EMAIL overrides the signed-in email.

dir="${CLAUDE_CONFIG_DIR:-$HOME/.claude}"
email="${FAKE_CLAUDE_EMAIL:-nguyễn.thảo.sandbox@ví-dụ.example}"

case "$1 $2" in
  "auth status")
    if [ -f "$dir/.claude.json" ]; then
      got=$(sed -n 's/.*"emailAddress":"\([^"]*\)".*/\1/p' "$dir/.claude.json")
      printf '{"loggedIn":true,"authMethod":"claude.ai","email":"%s","subscriptionType":"max"}\n' "$got"
      exit 0
    fi
    printf '{"loggedIn":false}\n'
    exit 1
    ;;
  "auth login")
    printf '\033[1mClaude Code\033[0m sign-in (sandbox fake)\n'
    printf 'Opening browser to sign in\342\200\246\n'
    printf "Browser didn't open? Use the url below to sign in:\n\n"
    printf 'https://claude.ai/oauth/authorize?code=true&client_id=sandbox-fake&state=sandbox-state\n\n'
    stty -echo 2>/dev/null
    printf 'Paste code here if prompted > '
    IFS= read -r code
    stty echo 2>/dev/null
    printf '\n'
    case "$code" in
      *#*#*) ;;
      ?*#?*)
        mkdir -p "$dir"
        printf '{"oauthAccount":{"emailAddress":"%s"}}\n' "$email" > "$dir/.claude.json"
        printf '{"claudeAiOauth":{"accessToken":"sandbox-fake-not-a-token"}}\n' > "$dir/.credentials.json"
        rm -f "$dir/.fake-expired"
        printf '\033[32mLogin successful.\033[0m Logged in as %s\n' "$email"
        exit 0
        ;;
    esac
    printf 'OAuth error: Invalid code\n'
    exit 1
    ;;
esac
printf 'fake claude: unsupported command: %s\n' "$*" >&2
exit 1
