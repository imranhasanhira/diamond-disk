#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$ROOT_DIR"

DRY_RUN=0
NO_PUSH=0
TARGET=""

for arg in "$@"; do
  case "$arg" in
    --dry-run) DRY_RUN=1 ;;
    --no-push) NO_PUSH=1 ;;
    -h|--help)
      cat <<'EOF'
Usage: ./release.sh [patch|minor|major|X.Y.Z] [--dry-run] [--no-push]

Bumps the version across all manifests, commits, tags vX.Y.Z, and pushes
both the current branch and the tag to origin (triggers GitHub Release workflow).
EOF
      exit 0
      ;;
    *)
      if [[ -n "$TARGET" ]]; then
        echo "Error: unexpected argument '$arg'" >&2
        exit 2
      fi
      TARGET="$arg"
      ;;
  esac
done

TARGET="${TARGET:-patch}"

CURRENT_VERSION="$(python3 - <<'PY'
import re
from pathlib import Path
text = Path("scanner-core/Cargo.toml").read_text()
m = re.search(r'^version\s*=\s*"([^"]+)"', text, re.M)
if not m:
    raise SystemExit("Could not read version from scanner-core/Cargo.toml")
print(m.group(1))
PY
)"

NEW_VERSION="$(python3 - "$CURRENT_VERSION" "$TARGET" <<'PY'
import re, sys
cur, target = sys.argv[1], sys.argv[2]
target = target.removeprefix("v")

if target in ("patch", "minor", "major"):
    m = re.fullmatch(r"(\d+)\.(\d+)\.(\d+)", cur)
    if not m:
        raise SystemExit(f"Current version '{cur}' is not X.Y.Z; pass an explicit version.")
    major, minor, patch = map(int, m.groups())
    if target == "patch":
        patch += 1
    elif target == "minor":
        minor += 1
        patch = 0
    else:
        major += 1
        minor = 0
        patch = 0
    print(f"{major}.{minor}.{patch}")
else:
    if not re.fullmatch(r"\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?", target):
        raise SystemExit(f"Invalid version '{target}'. Use patch, minor, major, or X.Y.Z.")
    print(target)
PY
)"

TAG="v${NEW_VERSION}"
MSBUILD_BASE="${NEW_VERSION%%-*}"

echo "Current version: ${CURRENT_VERSION}"
echo "New version:     ${NEW_VERSION} (tag: ${TAG})"

if git rev-parse -q --verify "refs/tags/${TAG}" >/dev/null; then
  echo "Error: tag '${TAG}' already exists." >&2
  exit 1
fi

if [[ "$DRY_RUN" -eq 1 ]]; then
  echo "Dry run complete. No files changed, no commit or tag created."
  exit 0
fi

if [[ -n "$(git status --porcelain)" ]]; then
  echo "Error: working tree has uncommitted changes. Commit or stash them first." >&2
  git status -s >&2
  exit 1
fi

python3 - "$NEW_VERSION" "$MSBUILD_BASE" <<'PY'
import re, sys
from pathlib import Path

ver, msbuild = sys.argv[1], sys.argv[2]

def replace_once(path_str: str, pattern: str, repl: str, flags: int = 0) -> None:
    p = Path(path_str)
    text = p.read_text()
    new_text, count = re.subn(pattern, repl, text, count=1, flags=flags)
    if count != 1:
        raise SystemExit(f"Failed to update {path_str} (matched {count} times for {pattern})")
    p.write_text(new_text)

# Rust crates
replace_once("scanner-core/Cargo.toml", r'^version\s*=\s*"[^"]+"', f'version = "{ver}"', re.M)
replace_once("linux-app/Cargo.toml", r'^version\s*=\s*"[^"]+"', f'version = "{ver}"', re.M)

# Windows csproj
replace_once("windows-app/DiamondDisk/DiamondDisk.csproj", r"<Version>[^<]+</Version>", f"<Version>{ver}</Version>")
replace_once("windows-app/DiamondDisk/DiamondDisk.csproj", r"<AssemblyVersion>[^<]+</AssemblyVersion>", f"<AssemblyVersion>{msbuild}.0</AssemblyVersion>")
replace_once("windows-app/DiamondDisk/DiamondDisk.csproj", r"<FileVersion>[^<]+</FileVersion>", f"<FileVersion>{msbuild}.0</FileVersion>")

# macOS Info.plist
replace_once(
    "resources/Info.plist",
    r"(<key>CFBundleShortVersionString</key>\s*<string>)[^<]+(</string>)",
    rf"\g<1>{ver}\g<2>",
)
replace_once(
    "resources/Info.plist",
    r"(<key>CFBundleVersion</key>\s*<string>)[^<]+(</string>)",
    rf"\g<1>{ver}\g<2>",
)

# README Linux packaging command example
replace_once(
    "README.md",
    r"bash scripts/package-linux\.sh [0-9A-Za-z._-]+",
    f"bash scripts/package-linux.sh {ver}",
)
PY

VERSION_FILES=(
  scanner-core/Cargo.toml
  linux-app/Cargo.toml
  windows-app/DiamondDisk/DiamondDisk.csproj
  resources/Info.plist
  README.md
)

git add "${VERSION_FILES[@]}"
git commit -m "chore: release ${TAG}"
git tag -a "${TAG}" -m "Release ${TAG}"

if [[ "$NO_PUSH" -eq 1 ]]; then
  echo "Created commit and tag ${TAG} locally (--no-push)."
  echo "Push when ready: git push && git push origin ${TAG}"
  exit 0
fi

BRANCH="$(git rev-parse --abbrev-ref HEAD)"
echo "==> Pushing ${BRANCH} and tag ${TAG} to origin..."
git push origin "${BRANCH}"
git push origin "${TAG}"
echo "==> Done! Release workflow triggered for ${TAG}."
