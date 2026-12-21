#!/usr/bin/env bash
set -euo pipefail

DEST="${1:-/tmp/ds_test}"
COUNT="${2:-5000}"

# Clean up any prior test tree (restore perms first)
if [[ -d "${DEST}" ]]; then
    find "${DEST}" -type d -exec chmod u+rwx {} + 2>/dev/null || true
    rm -rf "${DEST}"
fi

mkdir -p "${DEST}"

# 1. Deep 15-level nested folders
DEEP="${DEST}/deep"
for i in $(seq 1 15); do
    DEEP="${DEEP}/lvl_${i}"
done
mkdir -p "${DEEP}"
printf 'deep payload' > "${DEEP}/bottom.txt"

# 2. Hidden dotfiles and chflags hidden
mkdir -p "${DEST}/.hidden_dir"
printf 'secret data' > "${DEST}/.hidden_dir/.secret"
printf 'flagged hidden' > "${DEST}/flagged_hidden.txt"
chflags hidden "${DEST}/flagged_hidden.txt" 2>/dev/null || true

# 3. 0-byte empty file
: > "${DEST}/empty_file.dat"

# 4. UTF-8, emoji, and NFD filenames
printf 'utf8' > "${DEST}/café_日本語_💎.txt"
python3 -c "import os, unicodedata; p = os.path.join('${DEST}', unicodedata.normalize('NFD', 'resumé_nfd.txt')); open(p, 'w').write('nfd')"

# 5. Hard-linked files
mkdir -p "${DEST}/hardlinks"
dd if=/dev/zero of="${DEST}/hardlinks/orig.bin" bs=1024 count=64 2>/dev/null
ln "${DEST}/hardlinks/orig.bin" "${DEST}/hardlinks/link_1.bin"
ln "${DEST}/hardlinks/orig.bin" "${DEST}/hardlinks/link_2.bin"

# 6. Circular directory symlink
mkdir -p "${DEST}/symdir"
ln -s .. "${DEST}/symdir/loop_parent"
ln -s "${DEST}/symdir/loop_parent" "${DEST}/symdir/loop_self"

# 7. Mock .photoslibrary bundle
mkdir -p "${DEST}/Sample.photoslibrary/originals/0"
printf 'photo-data-1234567890' > "${DEST}/Sample.photoslibrary/originals/0/IMG_0001.HEIC"
printf 'photo-data-0987654321' > "${DEST}/Sample.photoslibrary/originals/0/IMG_0002.HEIC"

# 8. Bulk synthetic files distributed across subdirectories (fast python generator)
python3 - "${DEST}" "${COUNT}" <<'PY'
import os, sys
dest = sys.argv[1]
count = int(sys.argv[2])
buckets = 20
for b in range(buckets):
    os.makedirs(os.path.join(dest, "bulk", f"dir_{b:02d}"), exist_ok=True)
payload = b"x" * 1024
for i in range(count):
    b = i % buckets
    path = os.path.join(dest, "bulk", f"dir_{b:02d}", f"file_{i:06d}.bin")
    with open(path, "wb") as f:
        if i % 10 == 0:
            f.write(payload * 4)
        else:
            f.write(b"a" * ((i % 128) + 1))
PY

# 9. Unreadable directory (chmod 000)
mkdir -p "${DEST}/unreadable_dir"
printf 'cannot read' > "${DEST}/unreadable_dir/locked.txt"
chmod 000 "${DEST}/unreadable_dir"

echo "Generated synthetic test tree at ${DEST} (${COUNT} bulk files + edge cases)"
