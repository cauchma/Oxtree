#!/usr/bin/env bash
# Construit l'installeur Windows : target/installer/oxtree-<version>-x64-setup.exe
# Prérequis : Inno Setup 6 (winget install JRSoftware.InnoSetup). Fermer Oxtree avant.
set -euo pipefail
cd "$(dirname "$0")/.."

find_iscc() {
  command -v iscc 2>/dev/null && return
  command -v ISCC.exe 2>/dev/null && return
  local local_app="" dir f
  [ -n "${LOCALAPPDATA:-}" ] && local_app="$(cygpath -u "$LOCALAPPDATA")/Programs"
  for dir in "$local_app" "/c/Program Files (x86)" "/c/Program Files"; do
    for f in "$dir"/Inno\ Setup\ */ISCC.exe; do
      [ -f "$f" ] && { echo "$f"; return; }
    done
  done
  return 1
}

iscc=$(find_iscc) || {
  echo "ISCC.exe introuvable : installer Inno Setup 6 (winget install JRSoftware.InnoSetup)" >&2
  exit 1
}

cargo build --release
cargo run --quiet --release --example installer_files -- target/installer
"$iscc" installer/oxtree.iss
ls -l target/installer/*-setup.exe
