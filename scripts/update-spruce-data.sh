#!/usr/bin/env bash
# Copies the factors Aspen uses with --locations from SPRUCE
# (https://github.com/DigitalPebble/spruce) into resources/spruce/, byte for byte,
# and records the commit they come from in resources/spruce/SOURCE.
#
# The files are compiled into the binary, so a change to them only takes effect
# after a rebuild. Review the diff before committing it.
#
# Needs git and curl.
# Usage: update-spruce-data.sh [ref]   (branch, tag or commit of SPRUCE, default: main)
set -euo pipefail

REF="${1:-main}"
REPO="DigitalPebble/spruce"
DEST="$(cd "$(dirname "$0")/.." && pwd)/resources/spruce"

# Files under src/main/resources of SPRUCE, copied to the same name under resources/spruce
FILES=(
  ember/ember_co2_intensity.csv
  azure-pue-wue.csv
  aws-pue-wue.csv
  wcf.csv
)

# Resolve the ref to a commit, so that every file comes from the same one
if [[ "$REF" =~ ^[0-9a-f]{40}$ ]]; then
  COMMIT="$REF"
else
  # a branch first, then a tag; `^{}` is the commit an annotated tag points to
  REFS=$(git ls-remote "https://github.com/$REPO.git")
  COMMIT=""
  for candidate in "refs/heads/$REF" "refs/tags/$REF^{}" "refs/tags/$REF"; do
    COMMIT=$(awk -v r="$candidate" '$2 == r { print $1 }' <<<"$REFS")
    [[ -n "$COMMIT" ]] && break
  done
fi
if [[ -z "$COMMIT" ]]; then
  echo "Unknown SPRUCE ref: $REF" >&2
  exit 1
fi

TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT

for f in "${FILES[@]}"; do
  mkdir -p "$TMP/$(dirname "$f")"
  curl -fsSL "https://raw.githubusercontent.com/$REPO/$COMMIT/src/main/resources/$f" -o "$TMP/$f"
done

# Only replace the files once all of them were downloaded
mkdir -p "$DEST"
for f in "${FILES[@]}"; do
  mkdir -p "$DEST/$(dirname "$f")"
  mv "$TMP/$f" "$DEST/$f"
done
cat > "$DEST/SOURCE" <<EOF
https://github.com/$REPO/tree/$COMMIT/src/main/resources
EOF

echo "Copied ${#FILES[@]} files from $REPO@$COMMIT ($REF) to $DEST"
