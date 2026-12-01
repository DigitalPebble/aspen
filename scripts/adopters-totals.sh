#!/usr/bin/env bash
# Builds a shields.io endpoint file with the number of adopters listed in
# ADOPTERS.md and their combined footprint, normalised to 30 days.
# Each adopter badge is scaled to a daily rate using its `period` (e.g. 7d),
# then multiplied by 30. Badges without `co2eq_g` (older Aspen versions) or that
# cannot be fetched are still counted as adopters but add nothing to the totals.
# Usage: adopters-totals.sh [ADOPTERS.md] [output.json]
set -euo pipefail

LIST="${1:-ADOPTERS.md}"
OUT="${2:-adopters.json}"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

repos=0
: > "$WORK/badges.jsonl"

while read -r url; do
  repos=$((repos + 1))
  raw="$(echo "$url" | sed -E 's#https://github.com/([^/]+/[^/]+)/blob/#https://raw.githubusercontent.com/\1/#')"
  if body="$(curl -fsSL --max-time 30 "$raw")" && echo "$body" | jq -e '.co2eq_g? | numbers' >/dev/null 2>&1; then
    echo "$body" | jq -c '{period, co2eq_g, energy_wh, water_cooling_l, water_electricity_l}' >> "$WORK/badges.jsonl"
  else
    echo "No co2eq_g in $raw, counted as adopter only" >&2
  fi
done < <(grep -oE '\]\(https://github\.com/[^)]+\)' "$LIST" | sed -E 's/^\]\((.*)\)$/\1/')

jq -s --argjson repos "$repos" '
  def days: ((.period // "") | capture("^(?<n>[0-9]+)d$").n | tonumber) // null;
  def per30(f): [.[] | select(days != null) | (f // 0) / days * 30] | add // 0;
  def fmt: if . >= 1000 then "\((. / 1000 * 100 | round) / 100) kgCO2e" else "\((. * 10 | round) / 10) gCO2e" end;
  {
    schemaVersion: 1,
    label: "Aspen adopters",
    message: "\($repos) repos · \(per30(.co2eq_g) | fmt)/30d",
    color: "c0c0c0",
    repos: $repos,
    repos_with_data: ([.[] | select(days != null)] | length),
    period: "30d",
    co2eq_g: (per30(.co2eq_g) * 1000 | round / 1000),
    energy_wh: (per30(.energy_wh) * 1000 | round / 1000),
    water_cooling_l: (per30(.water_cooling_l) * 1000 | round / 1000),
    water_electricity_l: (per30(.water_electricity_l) * 1000 | round / 1000)
  }' "$WORK/badges.jsonl" > "$OUT"
cat "$OUT"
