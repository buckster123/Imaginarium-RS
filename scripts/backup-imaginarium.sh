#!/usr/bin/env bash
# scripts/backup-imaginarium.sh — WAL-safe multi-home SQLite + binary + git bundle capsule
# Usage: ./scripts/backup-imaginarium.sh [--tag <label>]
set -euo pipefail
umask 077

TAG="manual"
while [[ $# -gt 0 ]]; do
    case "$1" in
        --tag) TAG="${2:-manual}"; shift 2 ;;
        -h|--help)
            sed -n '2,3p' "${BASH_SOURCE[0]}"
            exit 0
            ;;
        *) echo "Unknown arg: $1 (usage: $0 [--tag <label>])" >&2; exit 2 ;;
    esac
done

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
STAMP="$(date -u +%Y%m%dT%H%M%SZ)-${TAG}"
BACKUP_BASE="${IMAGINARIUM_BACKUP_DIR:-$HOME/.backups/imaginarium-rs}"
DEST="${BACKUP_BASE}/${STAMP}"

mkdir -p "${BACKUP_BASE}/blob-cache" "${DEST}/dbs" "${DEST}/binaries" "${DEST}/git" "${DEST}/plan"
chmod 700 "${BACKUP_BASE}" "${BACKUP_BASE}/blob-cache" "${DEST}"

python3 -I - "${REPO_ROOT}" "${BACKUP_BASE}" "${DEST}" <<'PY'
import datetime, hashlib, json, os, pathlib, shutil, sqlite3, subprocess, sys

repo_root = pathlib.Path(sys.argv[1])
backup_base = pathlib.Path(sys.argv[2])
dest = pathlib.Path(sys.argv[3])
blob_cache = backup_base / "blob-cache"

avail_gb = shutil.disk_usage(str(backup_base)).free / (1024 ** 3)
if avail_gb < 1.5:
    raise SystemExit(f"ABORT: low disk space ({avail_gb:.2f} GB free < 1.50 GB safety floor)")

has_zstd = shutil.which("zstd") is not None

def sha256_file(p: pathlib.Path) -> str:
    h = hashlib.sha256()
    with open(p, "rb") as f:
        for chunk in iter(lambda: f.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()

manifest = {
    "created_utc": datetime.datetime.now(datetime.timezone.utc).isoformat(),
    "repo": str(repo_root),
    "head_sha": subprocess.check_output(["git", "-C", str(repo_root), "rev-parse", "HEAD"], text=True).strip(),
    "branch": subprocess.check_output(["git", "-C", str(repo_root), "rev-parse", "--abbrev-ref", "HEAD"], text=True).strip(),
    "disk_free_gb": round(avail_gb, 2),
    "databases": [],
    "binaries": [],
    "git_artifacts": [],
    "docs_mirrored": [],
}

db_slots = [
    ("dev_imaginarium_db", pathlib.Path.home() / ".local/share/imaginarium/imaginarium.db"),
    ("dev_tokens_db", pathlib.Path.home() / ".local/share/imaginarium/tokens.db"),
    ("service_imaginarium_db", pathlib.Path("/var/lib/imaginarium/imaginarium.db")),
    ("service_tokens_db", pathlib.Path("/var/lib/imaginarium/tokens.db")),
]
if os.environ.get("IMAGINARIUM_HOME"):
    env_home = pathlib.Path(os.environ["IMAGINARIUM_HOME"])
    for fname, tag in (("imaginarium.db", "env_imaginarium_db"), ("tokens.db", "env_tokens_db")):
        cand = env_home / fname
        if all(cand != p for _, p in db_slots):
            db_slots.append((tag, cand))

for label, src in db_slots:
    try:
        exists = src.exists()
    except PermissionError:
        manifest["databases"].append({"label": label, "source": str(src), "status": "permission_denied"})
        continue
    if not exists:
        manifest["databases"].append({"label": label, "source": str(src), "status": "absent"})
        continue
    if not os.access(src, os.R_OK):
        manifest["databases"].append({"label": label, "source": str(src), "status": "permission_denied"})
        continue

    raw_dst = dest / "dbs" / f"{label}.db"
    src_conn = sqlite3.connect(f"file:{src}?mode=ro", uri=True)
    dst_conn = sqlite3.connect(str(raw_dst))
    with dst_conn:
        src_conn.backup(dst_conn)
    src_conn.close()
    os.chmod(raw_dst, 0o600)

    cur = dst_conn.cursor()
    integrity = cur.execute("PRAGMA integrity_check;").fetchone()[0]
    tables = {r[0] for r in cur.execute("SELECT name FROM sqlite_master WHERE type='table';").fetchall()}
    counts = {}
    for t in sorted(tables):
        if t.startswith("sqlite_"):
            continue
        counts[t] = cur.execute(f'SELECT COUNT(*) FROM "{t}";').fetchone()[0]
    dst_conn.close()
    if integrity != "ok":
        raise SystemExit(f"ABORT: PRAGMA integrity_check failed on {label}: {integrity}")

    final_file = raw_dst
    raw_sha = sha256_file(raw_dst)
    if has_zstd:
        zst_dst = dest / "dbs" / f"{label}.db.zst"
        subprocess.run(["zstd", "-q", "-3", "--rm", str(raw_dst), "-o", str(zst_dst)], check=True)
        os.chmod(zst_dst, 0o600)
        final_file = zst_dst

    manifest["databases"].append({
        "label": label,
        "source": str(src),
        "backup_file": str(final_file.relative_to(dest)),
        "bytes": final_file.stat().st_size,
        "raw_db_sha256": raw_sha,
        "sha256": sha256_file(final_file),
        "integrity_check": integrity,
        "row_counts": counts,
    })

bins = [
    ("usr_local_imaginarium", pathlib.Path("/usr/local/bin/imaginarium")),
    ("usr_local_imaginarium_mcp", pathlib.Path("/usr/local/bin/imaginarium-mcp")),
    ("home_local_imaginarium", pathlib.Path.home() / ".local/bin/imaginarium"),
    ("home_local_imaginarium_mcp", pathlib.Path.home() / ".local/bin/imaginarium-mcp"),
    ("target_release_imaginarium", repo_root / "target/release/imaginarium"),
    ("target_release_imaginarium_mcp", repo_root / "target/release/imaginarium-mcp"),
]
for label, bp in bins:
    if not bp.exists() or not os.access(bp, os.R_OK):
        continue
    digest = sha256_file(bp)
    cached = blob_cache / digest
    if not cached.exists():
        shutil.copy2(bp, cached)
        os.chmod(cached, 0o700)
    link_dst = dest / "binaries" / label
    os.link(cached, link_dst)
    manifest["binaries"].append({
        "label": label,
        "source": str(bp),
        "backup_file": str(link_dst.relative_to(dest)),
        "bytes": link_dst.stat().st_size,
        "sha256": digest,
    })

bundle = dest / "git" / "Imaginarium-RS-all.bundle"
subprocess.run(["git", "-C", str(repo_root), "bundle", "create", str(bundle), "--all"],
               check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
subprocess.run(["git", "-C", str(repo_root), "bundle", "verify", str(bundle)],
               check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
os.chmod(bundle, 0o600)
manifest["git_artifacts"].append({
    "file": str(bundle.relative_to(dest)),
    "bytes": bundle.stat().st_size,
    "sha256": sha256_file(bundle),
})

diff_txt = subprocess.check_output(["git", "-C", str(repo_root), "diff"], text=True)
if diff_txt.strip():
    patch = dest / "git" / "working-tree.patch"
    patch.write_text(diff_txt)
    os.chmod(patch, 0o600)
    manifest["git_artifacts"].append({
        "file": str(patch.relative_to(dest)),
        "bytes": patch.stat().st_size,
        "sha256": sha256_file(patch),
    })

for rel_doc in (
    "GEMINI.md",
    "BACKLOG.md",
    "docs/CHARTER.md",
    "docs/gotchas.md",
    "docs/reviews/2026-12-26-FULL-REVIEW.md",
):
    src_doc = repo_root / rel_doc
    if src_doc.exists():
        dst_doc = dest / "plan" / src_doc.name
        shutil.copy2(src_doc, dst_doc)
        os.chmod(dst_doc, 0o600)
        manifest["docs_mirrored"].append({
            "source": rel_doc,
            "file": str(dst_doc.relative_to(dest)),
            "sha256": sha256_file(dst_doc),
        })

(dest / "MANIFEST.json").write_text(json.dumps(manifest, indent=2) + "\n")
os.chmod(dest / "MANIFEST.json", 0o600)

sums = []
for dp, _, fns in os.walk(dest):
    for fn in sorted(fns):
        if fn == "SHA256SUMS":
            continue
        fp = pathlib.Path(dp) / fn
        sums.append(f"{sha256_file(fp)}  {fp.relative_to(dest)}")
sums.sort(key=lambda s: s.split("  ", 1)[1])
(dest / "SHA256SUMS").write_text("\n".join(sums) + "\n")
os.chmod(dest / "SHA256SUMS", 0o600)
subprocess.run(["sha256sum", "-c", "SHA256SUMS"], cwd=dest, check=True, stdout=subprocess.DEVNULL)
print(f"OK: backup capsule verified at {dest} ({len(manifest['databases'])} db slots, {len(manifest['binaries'])} binaries)")
PY
