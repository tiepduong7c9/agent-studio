#!/usr/bin/env bash
# Run the window probes (AGENT_STUDIO_PROBE=…) against the sandbox engine and
# print one summary line each. A probe that fails is rerun once; passing the
# second time is reported as FLAKY (not a failure). Exit code 1 when any probe
# failed twice (or timed out / crashed twice).
#
#   scripts/probes.sh all                 # the 14 debug window probes
#   scripts/probes.sh board links         # only these
#   scripts/probes.sh all load            # plus the release load probe
#   scripts/probes.sh --no-build theme    # skip the cargo build
#
# Options: --no-build, --timeout <s> (per run, default 900),
#          --shots <dir> (AGENT_STUDIO_PROBE_SHOTS), --no-rerun.
# Logs: target/probes/<probe>.log (and <probe>.rerun.log).
#
# Every run uses --sandbox (its own engine and data folder); nothing touches
# the real daemon or profile. The probe window opens in the background without
# taking focus (crates/app/src/quiet.rs). On macOS the script also watches the
# frontmost app while each probe runs and reports "TOOK FOCUS" if the probe
# ever came to the front (that counts as a failure).

set -u
cd "$(dirname "$0")/.." || exit 2
export PATH="$HOME/.cargo/bin:$PATH"

ALL="composer cards media m5 stress roster agents tasks board accounts theme links transfer hosts remote"

build=1
rerun=1
timeout_s=900
shots=""
probes=""
while [ $# -gt 0 ]; do
  case "$1" in
    --no-build) build=0 ;;
    --no-rerun) rerun=0 ;;
    --timeout) shift; timeout_s="$1" ;;
    --shots) shift; shots="$1" ;;
    -h|--help) sed -n '2,20p' "$0"; exit 0 ;;
    all) probes="$probes $ALL" ;;
    load) probes="$probes load" ;;
    *)
      case " $ALL " in
        *" $1 "*) probes="$probes $1" ;;
        *) echo "unknown probe: $1 (known: $ALL load, or all)" >&2; exit 2 ;;
      esac
      ;;
  esac
  shift
done
if [ -z "$probes" ]; then
  echo "usage: scripts/probes.sh [--no-build] [--timeout s] [--shots dir] [--no-rerun] all | load | <probe>..." >&2
  echo "probes: $ALL load" >&2
  exit 2
fi

need_debug=0
need_release=0
for p in $probes; do
  if [ "$p" = load ]; then need_release=1; else need_debug=1; fi
done
if [ "$build" = 1 ]; then
  if [ "$need_debug" = 1 ]; then
    cargo build --features screenshot >/dev/null 2>&1 || { echo "cargo build --features screenshot failed" >&2; exit 2; }
  fi
  if [ "$need_release" = 1 ]; then
    cargo build --release --features screenshot >/dev/null 2>&1 || { echo "cargo build --release --features screenshot failed" >&2; exit 2; }
  fi
fi

logs=target/probes
mkdir -p "$logs"

front_app() {
  if command -v lsappinfo >/dev/null 2>&1; then
    lsappinfo info -only name "$(lsappinfo front)" 2>/dev/null | sed 's/.*"="//; s/"$//'
  fi
}

# run_one <probe> <log>: run it, sets rc (0 pass, 1 fail, 124 timeout,
# other = crash) and took_focus (1 if the probe app was ever frontmost).
run_one() {
  local name="$1" log="$2" pid watch
  took_focus=0
  if [ "$name" = load ]; then
    AGENT_STUDIO_PROBE=load AGENT_STUDIO_DEMO=resume ./target/release/agent-studio-gpui --sandbox >"$log" 2>&1 &
  elif [ -n "$shots" ]; then
    AGENT_STUDIO_PROBE="$name" AGENT_STUDIO_PROBE_SHOTS="$shots" ./target/debug/agent-studio-gpui --sandbox --demo >"$log" 2>&1 &
  else
    AGENT_STUDIO_PROBE="$name" ./target/debug/agent-studio-gpui --sandbox --demo >"$log" 2>&1 &
  fi
  pid=$!
  local start=$SECONDS
  while kill -0 "$pid" 2>/dev/null; do
    if [ $((SECONDS - start)) -ge "$timeout_s" ]; then
      kill "$pid" 2>/dev/null
      sleep 2
      kill -9 "$pid" 2>/dev/null
      wait "$pid" 2>/dev/null
      rc=124
      return
    fi
    case "$(front_app)" in
      agent-studio-gpui*) took_focus=1 ;;
    esac
    sleep 1
  done
  wait "$pid"
  rc=$?
}

# describe <log>: "N passed, M failed" from the probe's last line.
describe() {
  local line
  line=$(grep -E '^\[probe\] [0-9]+ passed, [0-9]+ failed' "$1" | tail -1)
  if [ -n "$line" ]; then echo "${line#\[probe\] }"; else echo "no result line"; fi
}

verdict() {
  if [ "$rc" = 124 ]; then echo "timed out after ${timeout_s}s"
  elif [ "$took_focus" = 1 ]; then echo "$(describe "$1"), TOOK FOCUS"
  else describe "$1"
  fi
}

ok() { [ "$rc" = 0 ] && [ "$took_focus" = 0 ] && grep -qE '^\[probe\] [0-9]+ passed, 0 failed' "$1"; }

failed=0
echo "front app before: $(front_app)"
for p in $probes; do
  log="$logs/$p.log"
  t0=$SECONDS
  run_one "$p" "$log"
  if ok "$log"; then
    printf 'PASS   %-9s %s (%ss)\n' "$p" "$(verdict "$log")" $((SECONDS - t0))
    continue
  fi
  first="$(verdict "$log")"
  if [ "$rerun" = 0 ]; then
    printf 'FAIL   %-9s %s (%ss) — %s\n' "$p" "$first" $((SECONDS - t0)) "$log"
    grep -E '^\[probe\] FAIL' "$log" | head -5 | sed 's/^/         /'
    failed=$((failed + 1))
    continue
  fi
  rlog="$logs/$p.rerun.log"
  run_one "$p" "$rlog"
  if ok "$rlog"; then
    printf 'FLAKY  %-9s first: %s; rerun: %s (%ss) — %s\n' "$p" "$first" "$(verdict "$rlog")" $((SECONDS - t0)) "$log"
    grep -E '^\[probe\] FAIL' "$log" | head -5 | sed 's/^/         /'
  else
    printf 'FAIL   %-9s first: %s; rerun: %s (%ss) — %s\n' "$p" "$first" "$(verdict "$rlog")" $((SECONDS - t0)) "$rlog"
    grep -E '^\[probe\] FAIL' "$rlog" | head -5 | sed 's/^/         /'
    failed=$((failed + 1))
  fi
done
echo "front app after: $(front_app)"
if [ "$failed" -gt 0 ]; then
  echo "$failed probe(s) failed"
  exit 1
fi
exit 0
