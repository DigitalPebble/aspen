#!/usr/bin/env bash
# Collects the badge of each adopter listed in a YAML file from the artifact of the
# latest successful run of their workflow, and writes it to
# <output dir>/badge/<owner>/<repo>/<output>.
#
# Each entry of the list has:
#   repo           owner/name of the adopter
#   repository_id  numeric id of the repository, checked so that a renamed or recreated
#                  repository is never published under the wrong name
#   workflow       file name of the workflow that produces the badge
#   branch         branch the run must have been triggered on
#   artifact       name of the artifact holding the badge
#   file           file inside the artifact when it is zipped (default: the artifact name)
#   output         file name of the published badge (default: carbon.json)
#
# The id of the run a badge came from is kept in <output>.run next to it, so a run is
# only downloaded and validated once.
#
# The badge is never copied as it is: it is validated, and only the known keys are
# written. Entries that fail are reported and skipped, and the script exits 1 at the end.
# Only badges of new runs are written to the output dir, so that it can be published
# as it is (see publish-badge.sh). The previous badges and run ids are read from the
# state dir, the checkout of the branch they are published to (default: the output dir).
# Needs gh (with GH_TOKEN), jq, yq and unzip.
# Usage: fetch-badges.sh [adopters-nobadge.yml] [output dir] [state dir]
set -uo pipefail

LIST="${1:-adopters-nobadge.yml}"
OUT="${2:-.}"
STATE="${3:-$OUT}"
MAX_BYTES=10240
MAX_DOWNLOAD=1048576

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

NAME='[A-Za-z0-9_.-]+'

process() (
  set -euo pipefail
  entry="$1"
  field() { jq -r --arg k "$1" --arg d "${2:-}" '(.[$k] // $d) | tostring' <<<"$entry"; }

  repo="$(field repo)"
  rid="$(field repository_id)"
  workflow="$(field workflow)"
  branch="$(field branch)"
  artifact="$(field artifact)"
  file="$(field file "$artifact")"
  output="$(field output carbon.json)"

  die() { echo "::error::${repo:-?}: $*" >&2; exit 1; }

  [[ "$repo" =~ ^$NAME/$NAME$ ]] || die "invalid repo"
  [[ "$rid" =~ ^[0-9]+$ ]] || die "repository_id is required and must be a number"
  [[ "$workflow" =~ ^$NAME\.ya?ml$ ]] || die "invalid workflow"
  [[ "$branch" =~ ^[A-Za-z0-9._/-]+$ ]] || die "invalid branch"
  [[ "$artifact" =~ ^[A-Za-z0-9._-]+$ ]] || die "invalid artifact"
  [[ "$file" =~ ^[A-Za-z0-9._/-]+$ ]] || die "invalid file"
  [[ "$output" =~ ^[A-Za-z0-9_.-]+\.json$ ]] || die "invalid output"

  actual="$(gh api "repos/$repo" --jq .id)" || die "cannot read the repository"
  [ "$actual" = "$rid" ] || die "repository_id is $actual, expected $rid: renamed or recreated?"

  run="$(gh api "repos/$repo/actions/workflows/$workflow/runs?branch=$branch&status=success&per_page=30" |
    jq -c --argjson rid "$rid" --arg branch "$branch" --arg path ".github/workflows/$workflow" '
      [.workflow_runs[]
       | select((.event == "schedule" or .event == "workflow_dispatch")
                and .head_branch == $branch
                and .path == $path
                and .repository.id == $rid
                and .head_repository.id == $rid)]
      | sort_by(.created_at) | last // empty')" || die "cannot list the runs"
  [ -n "$run" ] || die "no successful run of $workflow on $branch (schedule or workflow_dispatch)"
  run_id="$(jq -r .id <<<"$run")"

  dest="$OUT/badge/$repo"
  previous="$STATE/badge/$repo"
  if [ -f "$previous/$output" ] && [ "$(cat "$previous/$output.run" 2>/dev/null)" = "$run_id" ]; then
    echo "$repo: run $run_id already processed"
    exit 0
  fi

  art="$(gh api "repos/$repo/actions/runs/$run_id/artifacts?per_page=100" |
    jq -c --arg n "$artifact" --argjson rid "$rid" '
      [.artifacts[] | select(.name == $n and .expired == false
                             and .workflow_run.head_repository_id == $rid)]
      | first // empty')" || die "cannot list the artifacts of run $run_id"
  [ -n "$art" ] || die "no artifact $artifact in run $run_id"
  art_id="$(jq -r .id <<<"$art")"
  digest="$(jq -r '.digest // ""' <<<"$art")"

  dl="$WORK/download"
  gh api "repos/$repo/actions/artifacts/$art_id/zip" >"$dl" || die "cannot download the artifact"
  [ "$(stat -c %s "$dl")" -le "$MAX_DOWNLOAD" ] || die "artifact larger than $MAX_DOWNLOAD bytes"

  if [ -n "$digest" ]; then
    [ "sha256:$(sha256sum "$dl" | cut -d' ' -f1)" = "$digest" ] || die "digest mismatch"
  else
    echo "::warning::$repo: the artifact has no digest to check" >&2
  fi

  raw="$WORK/raw"
  if [ "$(head -c2 "$dl")" = "PK" ]; then
    { unzip -p "$dl" "$file" | head -c $((MAX_BYTES + 1)) >"$raw"; } 2>/dev/null || true
  else
    head -c $((MAX_BYTES + 1)) "$dl" >"$raw"
  fi
  size="$(stat -c %s "$raw")"
  [ "$size" -gt 0 ] || die "empty badge (is '$file' in the artifact?)"
  [ "$size" -le "$MAX_BYTES" ] || die "badge larger than $MAX_BYTES bytes"

  clean="$WORK/clean"
  jq -S -c '
    def num: type == "number" and . >= 0;
    def str($re): type == "string" and test($re);
    if (type == "object"
        and .schemaVersion == 1
        and (.label | str("^[ -~]{1,64}$"))
        and (.message | str("^[ -~]{1,64}$"))
        and (.color | str("^[0-9a-fA-F]{6}$"))
        and (.period | str("^[0-9]+d$"))
        and (.source | . == "jobs" or . == "billing")
        and (.aspen_version | str("^[0-9A-Za-z.+-]{1,32}$"))
        and (.co2eq_g | num) and (.energy_wh | num) and (.minutes | num)
        and (.water_cooling_l | num) and (.water_electricity_l | num)
        and ((has("locations") | not) or (.locations | type == "boolean")))
    then {schemaVersion, label, message, color, aspen_version, source, period,
          co2eq_g, energy_wh, minutes, water_cooling_l, water_electricity_l}
         + (if has("locations") then {locations} else {} end)
    else error("invalid badge") end' "$raw" >"$clean" 2>/dev/null || die "the badge is not valid"

  mkdir -p "$dest"
  cp "$clean" "$dest/$output.tmp"
  mv "$dest/$output.tmp" "$dest/$output"
  echo "$run_id" >"$dest/$output.run"
  echo "$repo: $dest/$output from run $run_id ($(jq -r .message "$clean"))"
)

failed=0
count=0
while IFS= read -r entry; do
  count=$((count + 1))
  process "$entry" || failed=$((failed + 1))
done < <(yq -o=json -I=0 '.[]' "$LIST")

echo "$((count - failed)) of $count badges collected"
[ "$failed" -eq 0 ]
