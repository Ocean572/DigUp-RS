#!/usr/bin/env bash
# Log + resource sampler for the crash probe (CI side).
#
# The suite's failing fixtures hand LiveApp a config dir built by tmp_path_factory, so their
# server.log lives under pytest's basetemp — which pytest DELETES at session end. This sampler
# copies those logs out every second while the suite runs (fixture lifecycles are far longer
# than 1 s, so nothing is lost), and records the container's cgroup memory + process table on
# the same tick, so a death has its memory context attached.
#
#   crash_probe_sampler.sh <watch-dir> <keep-dir>      (runs until killed)
set -uo pipefail
WATCH="${1:?watch dir}"
KEEP="${2:?keep dir}"
mkdir -p "$KEEP"
cgroup_max() {
  for f in /sys/fs/cgroup/memory.max /sys/fs/cgroup/memory/memory.limit_in_bytes; do
    [ -r "$f" ] && { printf 'limit='; cat "$f"; return; }
  done
  printf 'limit=?'
}
cgroup_cur() {
  for f in /sys/fs/cgroup/memory.current /sys/fs/cgroup/memory/memory.usage_in_bytes; do
    [ -r "$f" ] && { printf 'current='; cat "$f"; return; }
  done
  printf 'current=?'
}
tick=0
while :; do
  tick=$((tick + 1))
  find "$WATCH" \( -name server.log -o -name 'jobs*.jsonl' \) 2>/dev/null | while read -r f; do
    flat=$(printf '%s' "${f#$WATCH/}" | tr / +)
    mkdir -p "$KEEP/$flat"
    cp -u "$f" "$KEEP/$flat/" 2>/dev/null
  done
  {
    printf '=== tick %s ' "$tick"
    cgroup_max
    printf ' '
    cgroup_cur
    printf '\n'
    ps -eo pid,ppid,rss,comm 2>/dev/null | head -14
  } >> "$KEEP/resources.log" 2>/dev/null
  sleep 1
done
