#!/usr/bin/env bash
# Downloads the free, open-source VST3 plugins listed in scripts/bundled-plugins.json and copies
# their .vst3 bundles into app/resources/plugins/, which `tauri build` ships inside the app
# (Contents/Resources/plugins, scanned with every plugin list).
#
# macOS only (ditto, hdiutil, pkgutil, lipo). Every archive is checked against its pinned
# sha256 and the build fails on a mismatch. Nothing from a download is ever run: archives are
# unpacked with ditto, disk images are attached read-only, installer packages are only expanded
# (pkgutil --expand-full, their scripts are never executed). No sudo, no xattr, no Gatekeeper changes.
#
# Usage: scripts/fetch-bundled-plugins.sh [manifest] [destination]
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
manifest=${1:-$root/scripts/bundled-plugins.json}
dest=${2:-$root/app/resources/plugins}

[ "$(uname -s)" = Darwin ] || { echo "fetch-bundled-plugins: macOS only" >&2; exit 1; }
command -v jq >/dev/null || { echo "fetch-bundled-plugins: jq is required" >&2; exit 1; }

work=$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/bundled-plugins.XXXXXX")
mounted=""
cleanup() {
  if [ -n "$mounted" ]; then hdiutil detach -quiet "$mounted" || hdiutil detach -force -quiet "$mounted" || true; fi
  rm -rf "$work"
}
trap cleanup EXIT

mkdir -p "$dest"
count=$(jq '.plugins | length' "$manifest")

# A directory named "$2" under "$1" (bundles are not searched inside): the first with Apple
# Silicon code when an installer carries more than one build of it (Intel-only and universal).
find_bundle() {
  local first="" b bin
  while IFS= read -r -d '' b; do
    [ -n "$first" ] || first="$b"
    bin=$(find "$b/Contents/MacOS" -maxdepth 1 -type f -print -quit 2>/dev/null || true)
    if [ -n "$bin" ] && case " $(lipo -archs "$bin" 2>/dev/null) " in *" arm64 "*) true ;; *) false ;; esac; then
      echo "$b"; return
    fi
  done < <(find "$1" -type d -name "$2" -prune -print0)
  [ -z "$first" ] || echo "$first"
}

# The folder "$1" (a path such as Some.pkg/Payload/Presets) in the places searched.
find_data() {
  local s
  for s in "${search[@]}"; do
    if [ -d "$s/$1" ]; then echo "$s/$1"; return; fi
  done
}

# Expands installer packages (payloads only; their scripts are never run) and adds them to the
# places searched: the downloaded package itself, or the packages at the top of the disk image.
expand_pkgs() {
  local n=0 pkg
  if [ "$kind" = pkg ]; then
    pkgutil --expand-full "$file" "$dir/pkg-0"
    search+=("$dir/pkg-0")
  else
    while IFS= read -r -d '' pkg; do
      pkgutil --expand-full "$pkg" "$dir/pkg-$n"
      search+=("$dir/pkg-$n")
      n=$((n + 1))
    done < <(find "${search[0]}" -maxdepth 2 -name '*.pkg' -print0)
  fi
  expanded=1
}

for ((i = 0; i < count; i++)); do
  name=$(jq -r ".plugins[$i].name" "$manifest")
  url=$(jq -r ".plugins[$i].url" "$manifest")
  sha=$(jq -r ".plugins[$i].sha256" "$manifest")
  kind=$(jq -r ".plugins[$i].archive" "$manifest")
  echo "== $name ($kind)"

  sub=$(jq -r ".plugins[$i].subdir // empty" "$manifest")
  target="$dest${sub:+/$sub}"
  mkdir -p "$target"
  dir="$work/$i"
  mkdir -p "$dir/unpacked"
  file="$dir/download.$kind"
  curl --fail --location --silent --show-error --retry 3 "$url" -o "$file"
  echo "$sha  $file" | shasum -a 256 -c - || { echo "::error::$name: sha256 mismatch for $url"; exit 1; }

  case "$kind" in
    zip)
      ditto -x -k "$file" "$dir/unpacked"
      ;;
    dmg)
      mnt="$dir/mnt"
      mkdir -p "$mnt"
      hdiutil attach -nobrowse -readonly -noautoopen -mountpoint "$mnt" "$file" >/dev/null
      mounted="$mnt"
      ;;
    pkg)
      ;;
    *)
      echo "::error::$name: unknown archive type $kind"; exit 1
      ;;
  esac

  # Where the bundles may be: the unpacked zip or the mounted image, then (if a bundle is not
  # there) the payloads of the installer packages in it, expanded without running their scripts.
  search=("$dir/unpacked")
  [ "$kind" = dmg ] && search=("$dir/mnt")
  expanded=0
  [ "$kind" = pkg ] && expand_pkgs

  while IFS= read -r bundle; do
    found=""
    for s in "${search[@]}"; do found=$(find_bundle "$s" "$bundle"); [ -n "$found" ] && break; done
    if [ -z "$found" ] && [ "$expanded" = 0 ]; then
      expand_pkgs
      for s in "${search[@]}"; do found=$(find_bundle "$s" "$bundle"); [ -n "$found" ] && break; done
    fi
    [ -n "$found" ] || { echo "::error::$name: $bundle not found in $url"; exit 1; }
    binary=$(find "$found/Contents/MacOS" -maxdepth 1 -type f -print -quit)
    [ -n "$binary" ] || { echo "::error::$name: $bundle has no executable"; exit 1; }
    archs=$(lipo -archs "$binary")
    case " $archs " in
      *" arm64 "*) ;;
      *) echo "::error::$name: $bundle has no Apple Silicon code ($archs)"; exit 1 ;;
    esac
    rm -rf "${target:?}/$bundle"
    ditto "$found" "$target/$bundle"
    # resources the plugin reads from inside its own bundle but its installer puts elsewhere
    # (Cardinal: /Library/Application Support/Cardinal); the bundle is signed again (ad hoc)
    # so its seal covers them
    res=$(jq -r ".plugins[$i].bundle_resources // empty" "$manifest")
    if [ -n "$res" ]; then
      from=$(find_data "$res")
      [ -n "$from" ] || { echo "::error::$name: $res not found in $url"; exit 1; }
      mkdir -p "$target/$bundle/Contents/Resources"
      ditto "$from" "$target/$bundle/Contents/Resources"
      codesign --force --sign - "$target/$bundle"
    fi
    echo "   $bundle ($archs, $(du -sh "$target/$bundle" | cut -f1))"
  done < <(jq -r ".plugins[$i].bundles[]" "$manifest")

  # factory sounds the installer puts outside the bundle (patches, wavetables, presets), copied
  # where the plugin finds them from inside the app (see `data` in the manifest)
  while IFS=$'\t' read -r from to; do
    found=$(find_data "$from")
    if [ -z "$found" ] && [ "$expanded" = 0 ]; then expand_pkgs; found=$(find_data "$from"); fi
    if [ -z "$found" ]; then
      echo "::error::$name: $from not found in $url"
      for s in "${search[@]}"; do find "$s" -maxdepth 3 -type d | head -40; done
      exit 1
    fi
    rm -rf "${dest:?}/$to"
    mkdir -p "$(dirname "$dest/$to")"
    ditto "$found" "$dest/$to"
    echo "   $to ($(find "$dest/$to" -type f | wc -l | tr -d ' ') files, $(du -sh "$dest/$to" | cut -f1))"
  done < <(jq -r ".plugins[$i].data[]? | [.from, .to] | @tsv" "$manifest")

  if [ -n "$mounted" ]; then
    hdiutil detach -quiet "$mounted"
    mounted=""
  fi
  rm -rf "$dir"
done

echo "Bundled plugins in $dest:"
du -sh "$dest"/*
