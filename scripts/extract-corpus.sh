#!/usr/bin/env bash
# Export each commit of the ynab4-file-structure repo as a numbered snapshot folder.
# Usage: extract_corpus.sh <repo> <outdir>
set -euo pipefail
repo=$(cd "$1" && pwd); out=$2
mkdir -p "$out"
G=(git -C "$repo" -c safe.directory="$repo" -c core.fsmonitor=false -c core.hooksPath=/dev/null)
i=0
"${G[@]}" rev-list --reverse HEAD | while read -r sha; do
  i=$((i+1))
  subj=$("${G[@]}" log -1 --format=%s "$sha")
  slug=$(printf '%s' "$subj" | tr 'A-Z' 'a-z' | sed -E 's/[^a-z0-9]+/-/g; s/^-|-$//g' | cut -c1-60)
  dir=$(printf '%s/%02d-%s' "$out" "$i" "$slug")
  mkdir -p "$dir"
  # only the budget package, without zipped backups and Windows desktop files
  "${G[@]}" archive "$sha" YNAB | tar -x -C "$dir" --exclude='*.y4backup' --exclude='desktop.ini' --exclude='*.ico'
  printf '%s\n%s\n' "$sha" "$subj" > "$dir/COMMIT"
done
