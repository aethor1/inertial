#!/usr/bin/env bash
set -uo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
url_file="$root/bench/urls.txt"
targets="Inertial,Chrome"
tabs="10"
idle=60
settle=""
app=""
chrome="/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
dry_run=0

usage() {
    cat >&2 <<'EOF'
usage: bench/bench.sh [--app Inertial.app|Inertial.dmg] [--chrome PATH] [--url-file FILE]
                      [--targets Inertial,Chrome] [--tabs 10,50,All] [--idle-seconds 60]
                      [--settle-seconds N] [--dry-run]
EOF
    exit 2
}
while [ $# -gt 0 ]; do
    case "$1" in
        --app) app="$2"; shift 2 ;;
        --chrome) chrome="$2"; shift 2 ;;
        --url-file) url_file="$2"; shift 2 ;;
        --targets) targets="$2"; shift 2 ;;
        --tabs) tabs="$2"; shift 2 ;;
        --idle-seconds) idle="$2"; shift 2 ;;
        --settle-seconds) settle="$2"; shift 2 ;;
        --dry-run) dry_run=1; shift ;;
        *) usage ;;
    esac
done
[ -n "$app" ] || app="$(ls "$root"/dist/Inertial-*.dmg 2>/dev/null | head -1)"
[ -n "$app" ] || app="/Applications/Inertial.app"

urls=()
while IFS= read -r line; do
    line="${line%%#*}"; line="$(echo "$line" | xargs)"
    case "$line" in http://*|https://*) urls+=("$line") ;; "") ;; *) echo "not an http(s) URL: $line" >&2; exit 1 ;; esac
done < "$url_file"
[ ${#urls[@]} -gt 0 ] || { echo "no URLs in $url_file" >&2; exit 1; }

work="$(mktemp -d)"
mount=""
launched=()
cleanup() {
    for pid in "${launched[@]:-}"; do [ -n "$pid" ] && kill_tree "$pid"; done
    [ -n "$mount" ] && hdiutil detach -quiet "$mount" 2>/dev/null
    rm -rf "$work"
}
trap cleanup EXIT
trap 'exit 1' INT TERM HUP PIPE

tree() {
    ps -A -o pid=,ppid= | awk -v root="$1" '
        { parent[$1] = $2; pids[NR] = $1 }
        END {
            keep[root] = 1; changed = 1
            while (changed) { changed = 0; for (i in pids) { p = pids[i]; if (!(p in keep) && (parent[p] in keep)) { keep[p] = 1; changed = 1 } } }
            for (p in keep) print p
        }'
}
kill_tree() {
    local pids; pids="$(tree "$1")"
    kill -TERM $pids 2>/dev/null; sleep 2; kill -KILL $pids 2>/dev/null
}
to_mb() {
    awk '{ v = $1; sub(/[+-]$/, "", v); u = substr(v, length(v)); n = v + 0
           if (u == "G") n *= 1024; else if (u == "K") n /= 1024; else if (u == "B") n /= 1048576
           s += n } END { printf "%.1f", s }'
}
measure() {
    local pids args count mem sample
    pids="$(tree "$1")"
    count="$(echo "$pids" | wc -w | xargs)"
    args="$(for p in $pids; do printf -- '-pid %s ' "$p"; done)"
    sample="$(top -l 2 -s "$idle" -c d -stats pid,cpu,idlew $args 2>/dev/null | awk '/^PID/ { header++; next } header == 2 && NF >= 3 { cpu += $2; wakeups += $3 } END { printf "%.2f %.1f", cpu, wakeups }')"
    top -l 1 -stats pid,mem $args 2>/dev/null | awk '/^PID/ { on = 1; next } on && NF >= 2 { print $1, $2 }' > "$work/mem.txt"
    mem="$(awk '{ print $2 }' "$work/mem.txt" | to_mb)"
    ps -A -o pid=,command= | awk '
        function mb(v,  u, n) { sub(/[+-]$/, "", v); u = substr(v, length(v)); n = v + 0
            if (u == "G") n *= 1024; else if (u == "K") n /= 1024; else if (u == "B") n /= 1048576; return n }
        NR == FNR { mem[$1] = $2; next }
        ($1 in mem) {
            kind = "browser"
            if (match($0, /--type=[a-z-]+/)) kind = substr($0, RSTART + 7, RLENGTH - 7)
            if (kind == "utility" && match($0, /--utility-sub-type=[a-z]+/)) kind = substr($0, RSTART + 19, RLENGTH - 19)
            total[kind] += mb(mem[$1]); count[kind]++
        }
        END { for (k in total) { printf "%s%s %d MB%s", sep, k, total[k], (count[k] > 1 ? " (" count[k] ")" : ""); sep = ", " } }' "$work/mem.txt" - > "$work/breakdown.txt"
    set -- $sample
    echo "$count $mem $1 $(awk -v w="$2" -v s="$idle" 'BEGIN { printf "%.1f", w / s }')"
}
wait_for() {
    local seconds="$1"; shift
    local deadline=$((SECONDS + seconds))
    while [ $SECONDS -lt $deadline ]; do "$@" >/dev/null 2>&1 && return 0; sleep 0.25; done
    return 1
}

case "$app" in
    *.dmg) mount="$work/mount"; mkdir -p "$mount"; [ $dry_run = 1 ] || hdiutil attach -nobrowse -quiet -readonly -mountpoint "$mount" "$app"; inertial_app="$mount/Inertial.app" ;;
    *) inertial_app="$app" ;;
esac
browser="$inertial_app/Contents/MacOS/Inertial"
cli="$inertial_app/Contents/Helpers/inertial"

counts=()
for t in ${tabs//,/ }; do
    if [ "$t" = All ]; then counts+=("${#urls[@]}"); else counts+=("$t"); fi
done
for n in "${counts[@]}"; do
    [ "$n" -le "${#urls[@]}" ] || { echo "--tabs $n is more than the ${#urls[@]} URLs in the file" >&2; exit 1; }
done

hosts="$(printf '%s\n' "${urls[@]}" | awk -F/ '{print $3}' | sort -u | wc -l | xargs)"
sha="$(shasum -a 256 "$url_file" | awk '{print $1}')"
url_note="bench/urls.txt (${#urls[@]} URLs, $hosts hosts)"
[ "$url_file" -ef "$root/bench/urls.txt" ] || url_note="private URL file (${#urls[@]} URLs, $hosts hosts), SHA256 $sha"
rows=()
row() { rows+=("| $1 | $2 | $3 | $4 | $5 | $6 | $7 | $8 |"); }

run_inertial() {
    local n="$1" profile data pid ids ready
    profile="$work/inertial-$n"; data="$profile/data"; mkdir -p "$data"
    python3 - "$data" "${urls[@]:0:$n}" <<'PY'
import json, sys, time
data, urls = sys.argv[1], sys.argv[2:]
now = int(time.time() * 1000)
tabs = [{"id": f"bench-{i}", "workspace": "bench", "pinned": False, "url": u, "title": f"Tab {i + 1}",
         "favicon": "", "sleep": "discarded", "lastActive": now} for i, u in enumerate(urls)]
state = {"activeWorkspace": "bench",
         "workspaces": [{"id": "bench", "name": "Benchmark", "icon": "B",
                         "theme": {"accent": "#8ca7ff", "gradient": ["#20263b", "#161b2c"], "grain": 0.04, "mode": "dark"}}],
         "essentials": [], "bookmarks": [], "folders": [], "tabs": tabs, "activeTab": "bench-0",
         "split": None, "glance": None, "compact": False, "agentEnabled": True, "settings": {"agentEnabled": True}}
json.dump(state, open(f"{data}/session.json", "w"))
json.dump({"agentEnabled": True}, open(f"{data}/settings.json", "w"))
PY
    INERTIAL_DATA_DIR="$data" "$browser" >"$profile/stderr.log" 2>&1 &
    pid=$!; launched+=("$pid")
    if ! wait_for 60 grep -q '^ready' "$data/inertial.log"; then row Inertial "$n tabs" n/a n/a n/a n/a n/a "did not reach ready"; kill_tree "$pid"; return; fi
    ready="$(grep '^ready' "$data/inertial.log" | tail -1 | awk '{print $2}')"
    if ! wait_for 20 env INERTIAL_DATA_DIR="$data" "$cli" tabs; then row Inertial "$n tabs" "$ready" n/a n/a n/a n/a "agent socket unavailable"; kill_tree "$pid"; return; fi
    ids="$(INERTIAL_DATA_DIR="$data" "$cli" tabs | awk '$1 ~ /^bench-/ {print $1}')"
    for id in $ids; do INERTIAL_DATA_DIR="$data" "$cli" eval --tab "$id" 1 >/dev/null 2>&1; done
    sleep "${settle:-$((30 + n / 2))}"
    set -- $(measure "$pid")
    row Inertial "$n tabs" "$ready" "$1" "$2" "$3" "$4" "settle=${settle:-$((30 + n / 2))}s; $(cat "$work/breakdown.txt")"
    kill_tree "$pid"
}

run_chrome() {
    local n="$1" profile pid
    profile="$work/chrome-$n"; mkdir -p "$profile"
    "$chrome" --user-data-dir="$profile" --no-first-run --no-default-browser-check --disable-sync "${urls[@]:0:$n}" >/dev/null 2>&1 &
    pid=$!; launched+=("$pid")
    sleep "${settle:-$((30 + n / 2))}"
    set -- $(measure "$pid")
    row Chrome "$n tabs" n/a "$1" "$2" "$3" "$4" "settle=${settle:-$((30 + n / 2))}s; $(cat "$work/breakdown.txt")"
    kill_tree "$pid"
}

for target in ${targets//,/ }; do
    for n in "${counts[@]}"; do
        if [ $dry_run = 1 ]; then
            case "$target" in
                Inertial) row Inertial "$n tabs" planned planned planned planned planned "app=$(basename "$app")" ;;
                Chrome) row Chrome "$n tabs" planned planned planned planned planned "chrome exists=$([ -x "$chrome" ] && echo yes || echo no)" ;;
                *) echo "unknown target $target (Inertial, Chrome)" >&2; exit 2 ;;
            esac
            continue
        fi
        case "$target" in
            Inertial) run_inertial "$n" ;;
            Chrome)
                if [ -x "$chrome" ]; then run_chrome "$n"; else row Chrome "$n tabs" n/a n/a n/a n/a n/a "Chrome not found"; fi ;;
            *) echo "unknown target $target (Inertial, Chrome)" >&2; exit 2 ;;
        esac
    done
done

report="$(cat <<EOF

## Benchmark $(date '+%Y-%m-%d %H:%M:%S %z')

Machine: $(sysctl -n machdep.cpu.brand_string); logical cores: $(sysctl -n hw.ncpu); RAM: $(( $(sysctl -n hw.memsize) / 1073741824 )) GiB; macOS $(sw_vers -productVersion).

Versions: Inertial $(/usr/libexec/PlistBuddy -c 'Print CFBundleShortVersionString' "$inertial_app/Contents/Info.plist" 2>/dev/null || echo '?'); Chrome $("$chrome" --version 2>/dev/null | awk '{print $NF}' || echo 'not found').

Parameters: targets=$targets; tabs=$tabs; idle=${idle}s; settle=${settle:-30 + N/2}s; dry run=$([ $dry_run = 1 ] && echo yes || echo no). URLs: $url_note.

Fresh profiles. Inertial tabs are seeded as a session and woken through the agent CLI, then left to its sleep policy; Chrome gets the same URLs on its command line. Memory is the sum of each process's physical footprint (top MEM, the Activity Monitor figure). CPU is the sum of per-process %CPU over the idle window (one core = 100). Idle wakeups are per second over the same window. Boot is Inertial's ready line (process start to painted sidebar).

| Browser | Case | Boot ms | Processes | Memory MB | CPU % | Idle wakeups/s | Notes |
| --- | --- | ---: | ---: | ---: | ---: | ---: | --- |
$(printf '%s\n' "${rows[@]}")
EOF
)"
echo "$report"
if [ $dry_run = 0 ]; then
    mkdir -p "$root/bench/results"
    echo "$report" >> "$root/bench/results/$(date +%Y-%m-%d)-macos.md"
fi
