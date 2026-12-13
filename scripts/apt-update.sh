#!/usr/bin/env bash
# apt-get update, then install the packages passed as arguments.
#
# GitHub's Ubuntu 26.04 image lists packages.microsoft.com. That repo
# returns 403, and apt-get update exits 100. Drop those list files and
# update again before installing.
set -euo pipefail

drop_microsoft_apt_sources() {
  local dir=/etc/apt/sources.list.d
  [ -d "$dir" ] || return 0
  local f
  while IFS= read -r -d '' f; do
    if grep -q 'packages.microsoft.com' "$f"; then
      echo "removing broken apt source: $f"
      sudo rm -f "$f"
    fi
  done < <(find "$dir" -type f \( -name '*.list' -o -name '*.sources' \) -print0)
}

if ! sudo apt-get update; then
  drop_microsoft_apt_sources
  sudo apt-get update
fi

if [ "$#" -gt 0 ]; then
  sudo apt-get install -y "$@"
fi
