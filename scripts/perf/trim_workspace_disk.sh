#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/../.." && pwd -P)"

mode=
include_intermediates=0

usage() {
  echo "usage: bash scripts/perf/trim_workspace_disk.sh [--dry-run|--apply] [--include-intermediates]" >&2
  exit 2
}

for arg in "$@"; do
  case "$arg" in
    --dry-run|--apply)
      [ -z "$mode" ] || usage
      mode="$arg" ;;
    --include-intermediates)
      [ "$include_intermediates" -eq 0 ] || usage
      include_intermediates=1 ;;
    *) usage ;;
  esac
done

# Require the entire path to stay inside the physical checkout, including
# managed build roots whose bin/obj directory itself may not be a symlink.
rebuildable() {
  local path="$1" relative tracked
  relative="${path#"$ROOT_DIR"/}"
  [[ "$path" == "$ROOT_DIR/"* && "$path" != *$'\n'* ]] || return 1
  [ -d "$path" ] && [ "$(cd "$path" && pwd -P)" = "$path" ] || return 1
  git -C "$ROOT_DIR" check-ignore -q -- "./$relative" || return 1
  tracked="$(git -C "$ROOT_DIR" --literal-pathspecs ls-files -- "$relative")" || return 1
  [ -z "$tracked" ]
}

for output_dir in "$ROOT_DIR/target" "$ROOT_DIR/target/debug" "$ROOT_DIR/target/lean"; do
  if [ -L "$output_dir" ]; then
    echo "refusing symlinked Cargo output: $output_dir" >&2
    exit 2
  fi
done

check_profile() {
  if [ -d "$1" ] && ! rebuildable "$1"; then
    echo "refusing non-disposable Cargo output: $1" >&2
    exit 2
  fi
}

check_profile "$ROOT_DIR/target/debug"
check_profile "$ROOT_DIR/target/lean"

find_cleanup_dirs() {
  emit_if_rebuildable() {
    if rebuildable "$1"; then
      printf '%s\n' "$1"
    fi
  }

  {
    if [ "$include_intermediates" -eq 1 ]; then
      for path in "$ROOT_DIR"/target/dev-workflow/{control,desktop}/dotnet-artifacts/{bin,obj}; do
        emit_if_rebuildable "$path"
      done
      # Don't reset only part of a release build if one cache isn't ours.
      release_cache=()
      for path in "$ROOT_DIR"/target/release/{.fingerprint,build,deps,incremental}; do
        if [ -e "$path" ] || [ -L "$path" ]; then
          if ! rebuildable "$path"; then
            echo "skipping release caches: $path is not disposable" >&2
            release_cache=()
            break
          fi
          release_cache+=("$path")
        fi
      done
      if [ "${#release_cache[@]}" -gt 0 ]; then
        printf '%s\n' "${release_cache[@]}"
      fi
    fi

    while IFS= read -r -d '' entry; do
      if [ -d "$entry" ]; then
        emit_if_rebuildable "$entry"
      else
        emit_if_rebuildable "${entry%/*}/bin"
        emit_if_rebuildable "${entry%/*}/obj"
      fi
    done < <(
      find "$ROOT_DIR" \
        \( \
          -path "$ROOT_DIR/.git" -o \
          -path "$ROOT_DIR/target" -o \
          -path "$ROOT_DIR/artifacts" -o \
          -path "$ROOT_DIR/apps/leserpent-avalonia/osx-arm64" -o \
          -name '*.app' -o \
          -path "$ROOT_DIR/apps/leserpent/src/Leserpent/data" \
        \) -prune -o \
        -type d \( -name node_modules -o -name __pycache__ -o -name .pytest_cache \) \
        -print0 -prune -o -type f -name '*.csproj' -print0
    )
  } | sort -u
}

cleanup_dirs="$(find_cleanup_dirs)"

echo "gewyvern workspace disk trim"
echo "  root: $ROOT_DIR"
echo

echo "rebuildable Cargo profiles (release deliverables, packages and validation evidence are retained):"
for profile_dir in "$ROOT_DIR/target/debug" "$ROOT_DIR/target/lean"; do
  if [ -d "$profile_dir" ]; then
    du -sh "$profile_dir"
  fi
done

if [ -n "$cleanup_dirs" ]; then
  echo
  echo "rebuildable directories:"
  while IFS= read -r path; do
    du -sh "$path"
  done <<< "$cleanup_dirs"
else
  echo
  echo "rebuildable directories:"
  echo "  nothing to remove"
fi

if [ "$mode" != --apply ]; then
  echo
  echo "dry run only, no files removed; use --apply while builds and applications are idle"
  exit 0
fi

echo
echo "removing Rust build output..."
for profile in dev lean; do
  profile_dir="$ROOT_DIR/target/$profile"
  if [ "$profile" = dev ]; then
    profile_dir="$ROOT_DIR/target/debug"
  fi
  if [ -d "$profile_dir" ]; then
    check_profile "$profile_dir"
    (
      cd "$ROOT_DIR"
      cargo clean --locked --offline --profile "$profile" --target-dir "$ROOT_DIR/target"
    )
  fi
done

if [ -n "$cleanup_dirs" ]; then
  echo
  echo "removing rebuildable directories..."
  while IFS= read -r path; do
    if ! rebuildable "$path"; then
      echo "refusing changed cleanup candidate: $path" >&2
      exit 2
    fi
    rm -rf -- "$path"
    echo "  removed $path"
  done <<< "$cleanup_dirs"
fi

echo
echo "top-level usage after cleanup:"
du -sh "$ROOT_DIR"/* "$ROOT_DIR"/.git 2>/dev/null | sort -hr | sed -n '1,20p'
