#!/usr/bin/env bash
# The CI network leg every gate shares: install the build packages a step needs, and do not die when
# Canonical's own mirrors are unreachable from the runner.
#
#   server/ci/ci-apt.sh <package>...
#
# Measured 2026-11-30 (runs 46418740521, 46424299860, 46424299942): from hosted runners in westus2,
# port 80 to archive.ubuntu.com (91.189.92.22, 185.125.190.83) and security.ubuntu.com can time out
# for minutes — `apt-get update` ignores every InRelease, and the install that follows answers
# "Package 'ca-certificates' has no installation candidate", exit 100. A bounded retry on the mirror
# does not survive an outage that outlasts it (4 attempts 30 s apart failed all four), so this walks
# the mirrors: Canonical's, then the mirrors a hosted runner reaches by construction — Microsoft's
# (azure.archive.ubuntu.com, the mirror Azure runs for its own VMs) and the US carrier mirror
# (us.archive.ubuntu.com). Only the MIRROR changes: the packages and their Release signatures are
# Ubuntu's, pinned by apt itself.
#
# Root inside a container, sudo on a runner host: the script picks the privilege it has.
# Nothing here downloads from anywhere but the distro archive, and every attempt prints its mirror.
#
# Noninteractive, always. Measured 2026-12-01 on the v0.9.3 release chain: a job that installs a
# package with a debconf question (tzdata asks the geographic area) hangs the STEP, because apt's
# configure phase opens the dialog on the step's stdin and nothing ever writes to that pipe — the
# step sits until the job timeout. DEBIAN_FRONTEND=noninteractive makes debconf answer its own
# defaults, so no question is ever asked. The pre-checkout bootstrap steps (the ones that cannot
# call this script) export the same pair inline, and every package install in the workflows carries
# DEBIAN_FRONTEND on the apt-get line.
set -eu

export DEBIAN_FRONTEND=noninteractive
export LANG=C.UTF-8

SUDO=""
[ "$(id -u)" = 0 ] || SUDO="sudo"

mirrors() {
  printf '%s\n' \
    "http://archive.ubuntu.com/ubuntu" \
    "http://azure.archive.ubuntu.com/ubuntu" \
    "http://us.archive.ubuntu.com/ubuntu"
}

use_mirror() {
  # jammy (22.04) and noble (24.04) both ship the deb one-line format; rewriting the host keeps every
  # suite (jammy, jammy-updates, jammy-security, jammy-backports) pointed at ONE reachable mirror.
  # The host is the URL's authority — strip the scheme, then the path (measured on the first draft:
  # `${base%%/*}` on http://azure.archive.ubuntu.com/ubuntu gives `http:`, and the security line came
  # out as `deb http://http/ jammy-security …` = "Could not resolve 'http'").
  local base="$1" rest host
  rest="${base#*//}"; host="${rest%%/*}"
  [ -n "$host" ] && [ "$host" != "http:" ] || return 1
  $SUDO sh -c "printf '%s\n' \
    'deb ${base} ${CODENAME} main restricted universe multiverse' \
    'deb ${base} ${CODENAME}-updates main restricted universe multiverse' \
    'deb ${base} ${CODENAME}-security main restricted universe multiverse' \
    'deb ${base} ${CODENAME}-backports main restricted universe multiverse' \
    > /etc/apt/sources.list"
  echo "apt: sources.list points at ${host}"
}

codename() {
  # Only /etc/os-release. The first draft asked dpkg-vendor (`--derivesFrom`), which is not an option it
  # has: the bare containers never reached it (no dpkg-vendor installed) so the vendor steps looked
  # fine, and the runner HOSTS (which ship dpkg-dev) answered `dpkg-vendor: error: unknown option
  # '--derivesFrom'` and the step died with exit 2 in `ci.yml`'s shell job and `server.yml`'s corpus
  # step. os-release carries VERSION_CODENAME on every Ubuntu image, and it needs no package at all.
  local id="" codename=""
  if [ -r /etc/os-release ]; then
    # shellcheck disable=SC1091
    id="$(. /etc/os-release >/dev/null 2>&1; printf '%s' "${ID:-}")"
    codename="$(. /etc/os-release >/dev/null 2>&1; printf '%s' "${VERSION_CODENAME:-}")"
  fi
  [ "$id" = ubuntu ] || { echo "ci-apt: not an Ubuntu image (ID=${id:-unknown}) — this script's mirrors are Ubuntu's" >&2; return 2; }
  [ -n "$codename" ] || { echo "ci-apt: /etc/os-release has no VERSION_CODENAME" >&2; return 2; }
  printf '%s\n' "$codename"
}

update_with_retries() {
  local tries=0
  until $SUDO apt-get update -q; do
    tries=$((tries + 1))
    [ "$tries" -ge 4 ] && return 1
    echo "apt-get update: attempt $tries failed on $(awk 'NR==1{split($2,a,"//"); print a[2]}' /etc/apt/sources.list); retrying in 30 s"
    sleep 30
  done
}

install_with_retries() {
  local tries=0
  until $SUDO env DEBIAN_FRONTEND=noninteractive apt-get install -y -q --no-install-recommends "$@"; do
    tries=$((tries + 1))
    [ "$tries" -ge 4 ] && return 1
    echo "apt-get install: attempt $tries failed; retrying in 30 s"
    sleep 30
  done
}

main() {
  [ "$#" -gt 0 ] || { echo "ci-apt: no packages named" >&2; return 2; }
  CODENAME="$(codename)"
  [ -n "$CODENAME" ] || { echo "ci-apt: no Ubuntu codename (not an Ubuntu image?)" >&2; return 2; }

  if update_with_retries && install_with_retries "$@"; then
    echo "ci-apt: done on the configured mirror"
    return 0
  fi

  for base in $(mirrors); do
    use_mirror "$base" || continue
    echo "ci-apt: trying mirror ${base}"
    if update_with_retries && install_with_retries "$@"; then
      echo "ci-apt: done on ${base}"
      return 0
    fi
  done
  echo "ci-apt: no mirror served ${CODENAME} — the runner has no path to the distro archive" >&2
  return 1
}

main "$@"
