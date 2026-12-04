#!/usr/bin/env bash
# Compatibility entry point for the original Oxrift URL (scripts/install.sh).
# It always runs the canonical installer at the repository root.
set -euo pipefail
here=$(cd "$(dirname "${BASH_SOURCE[0]:-}")" 2>/dev/null && pwd || true)
if [[ -n "$here" && -f "$here/../install.sh" ]]; then
    exec bash "$here/../install.sh" "$@"
fi
repo="${YOUYI_REPO:-g9m2bf684v-ai/youyi-backen}"
tmp=$(mktemp)
curl -fsSL --retry 3 --connect-timeout 10 --max-time 60 \
    "https://raw.githubusercontent.com/$repo/main/install.sh" -o "$tmp"
exec bash "$tmp" "$@"
