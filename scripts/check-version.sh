#!/usr/bin/env bash
# Is the version right for what changed since BASE? What people install can only change with the next version:
# a fix 0.5.0 -> 0.5.1, a feature 0.6.0, and 1.0.0 when it's time. Merging that to main releases it.
set -euo pipefail
base=${1:?"which commit to compare with, like origin/main"}
version() { sed -n 's/^version = "\(.*\)"$/\1/p' | head -1; }
old=$(git show "$base:Cargo.toml" | version)
new=$(version < Cargo.toml)

if [ "$new" = "$old" ]; then
  changed=$(git diff --name-only "$base...HEAD" -- src harness Cargo.toml Cargo.lock Dockerfile)
  if [ -z "$changed" ]; then
    echo "Nothing that people install has changed, so this stays $old and makes no release."
    exit 0
  fi
  echo "This changes what people install, so it needs a new version in Cargo.toml (now $old):"
  echo "$changed"
  exit 1
fi

IFS=. read -r major minor patch <<< "$old"
for next in "$major.$minor.$((patch + 1))" "$major.$((minor + 1)).0" "$((major + 1)).0.0"; do
  if [ "$new" = "$next" ]; then
    echo "$old -> $new. Merging this releases it."
    exit 0
  fi
done
echo "After $old comes $major.$minor.$((patch + 1)) (a fix), $major.$((minor + 1)).0 (a feature) or $((major + 1)).0.0, not $new."
exit 1
