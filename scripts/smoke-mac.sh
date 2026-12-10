#!/usr/bin/env bash
set -uo pipefail

usage() { echo "usage: scripts/smoke-mac.sh [path/to/Inertial.app | path/to/Inertial.dmg]" >&2; exit 2; }
root="$(cd "$(dirname "$0")/.." && pwd)"
target="${1:-$(ls "$root"/dist/Inertial-*.dmg 2>/dev/null | head -1)}"
[ -n "$target" ] || usage

work="$(mktemp -d)"
mount=""
pid=""
cleanup() {
    [ -n "$pid" ] && kill -KILL "$pid" 2>/dev/null
    [ -n "$mount" ] && hdiutil detach -quiet "$mount" 2>/dev/null
    rm -rf "$work"
}
trap cleanup EXIT
trap 'exit 1' INT TERM HUP PIPE

case "$target" in
    *.dmg)
        mount="$work/mount"
        mkdir -p "$mount"
        hdiutil attach -nobrowse -quiet -readonly -mountpoint "$mount" "$target" || { echo "cannot mount $target" >&2; exit 1; }
        app="$mount/Inertial.app" ;;
    *.app) app="$target" ;;
    *) usage ;;
esac
browser="$app/Contents/MacOS/Inertial"
cli="$app/Contents/Helpers/inertial"
data="$work/data"
mkdir -p "$data"
export INERTIAL_DATA_DIR="$data"

failures=0
check() {
    local name="$1" ok="$2" detail="${3:-}"
    if [ "$ok" = 1 ]; then printf "%-34s PASS  %s\n" "$name" "$detail"; else printf "%-34s FAIL  %s\n" "$name" "$detail"; failures=$((failures + 1)); fi
}
wait_for() {
    local seconds="$1"; shift
    local deadline=$((SECONDS + seconds))
    while [ $SECONDS -lt $deadline ]; do "$@" >/dev/null 2>&1 && return 0; sleep 0.25; done
    return 1
}

INERTIAL_AGENT=1 "$browser" https://example.com >"$work/stderr.log" 2>&1 &
pid=$!
if wait_for 60 grep -q '^ready' "$data/inertial.log"; then
    check "boot to painted sidebar" 1 "$(grep '^ready' "$data/inertial.log" | tail -1 | awk '{print $2}') ms ($(grep '^boot' "$data/inertial.log" | tr '\n' ';'))"
else
    check "boot to painted sidebar" 0 "no ready line; see stderr"; tail -5 "$work/stderr.log"; exit 1
fi

status() { "$@" >/dev/null 2>&1 && echo 1 || echo 0; }

check "agent socket answers" "$(status wait_for 20 "$cli" tabs)" "$(ls -l "$data/agent.sock" 2>/dev/null | awk '{print $1}')"
check "launch URL opened as a tab" "$(status sh -c "'$cli' tabs | grep -q example.com")"

tab="$("$cli" open https://example.org 2>/dev/null | tail -1)"
check "agent open + see" "$(status wait_for 20 sh -c "'$cli' see --tab '$tab' | grep -q 'Example Domain'")" "tab $tab"
"$cli" close --tab "$tab" >/dev/null 2>&1
check "agent close" "$(status sh -c "! '$cli' tabs | grep -q '^$tab '")"

start=$SECONDS
"$browser" https://example.net >/dev/null 2>&1
check "second launch forwards and exits" "$([ $((SECONDS - start)) -lt 10 ] && echo 1 || echo 0)" "$((SECONDS - start)) s"
check "forwarded URL opened in running app" "$(status wait_for 10 sh -c "'$cli' tabs | grep -q example.net")"
check "history recorded" "$(status wait_for 15 grep -q example.com "$data/history.json")"
open -a "$app" https://example.edu
check "URL opened by macOS (open -a)" "$(status wait_for 15 sh -c "'$cli' tabs | grep -q example.edu")"

kill -TERM "$pid"
check "quits on SIGTERM" "$(status wait_for 15 sh -c "! kill -0 $pid")"
pid=""

if grep -E 'FATAL|Check failed' "$work/stderr.log" >/dev/null; then
    check "no fatal errors" 0 "$(grep -E 'FATAL|Check failed' "$work/stderr.log" | head -1)"
else
    check "no fatal errors" 1
fi
echo "$failures failure(s)"
exit $((failures > 0))
