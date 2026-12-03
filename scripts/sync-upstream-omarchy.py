#!/usr/bin/env python3
"""Check and safely sync Nomarchy manifests against upstream omacom/omarchy.

Safety guarantees:
  - Never auto-adds unknown upstream packages into headless server-base.
  - Automatically deduplicates packages that already live in omarchy-server-extra.packages
    (promoting them into omarchy-server.packages and dropping the duplicate from extra).
  - Defaults all other newly-added upstream packages to omarchy-server.dropped for
    explicit human triage in the generated Sync PR.
  - Validates all invariants via bin/omarchy-dev-check-server-packages after --apply.
"""

from __future__ import annotations

import argparse
import datetime as dt
import json
import pathlib
import subprocess
import sys
import urllib.error
import urllib.request


def read_pkg_list(path: pathlib.Path) -> list[str]:
    return [
        ln.strip()
        for ln in path.read_text(encoding="utf-8").splitlines()
        if ln.strip() and not ln.strip().startswith("#")
    ]


def write_sorted_pkg_list(path: pathlib.Path, pkgs: set[str], header: str | None = None) -> None:
    lines: list[str] = []
    if header:
        lines.append(header.rstrip("\n"))
    lines.extend(sorted(pkgs))
    path.write_text("\n".join(lines) + "\n", encoding="utf-8")


def http_get_text(url: str, timeout: int = 20) -> str:
    req = urllib.request.Request(
        url,
        headers={
            "User-Agent": "nomarchy-upstream-sync/1",
            "Accept": "application/vnd.github+json",
        },
    )
    with urllib.request.urlopen(req, timeout=timeout) as resp:
        return resp.read().decode("utf-8")


def fetch_upstream_head(repo: str, branch: str) -> str:
    out = subprocess.check_output(
        ["git", "ls-remote", f"https://github.com/{repo}.git", f"refs/heads/{branch}"],
        text=True,
        timeout=20,
    )
    for line in out.splitlines():
        parts = line.split()
        if len(parts) >= 2:
            return parts[0]
    raise RuntimeError(f"Could not resolve refs/heads/{branch} on {repo}")


def fetch_compare_summary(repo: str, base_sha: str, head_sha: str) -> dict[str, list[str]]:
    buckets: dict[str, list[str]] = {
        "bin/": [],
        "default/": [],
        "migrations/": [],
        "install/": [],
        "other": [],
    }
    if not base_sha or base_sha == head_sha:
        return buckets
    url = f"https://api.github.com/repos/{repo}/compare/{base_sha}...{head_sha}"
    try:
        data = json.loads(http_get_text(url))
    except (urllib.error.URLError, json.JSONDecodeError, TimeoutError):
        return buckets
    for f in data.get("files", []):
        name = f.get("filename", "")
        status = f.get("status", "modified")
        entry = f"`{name}` ({status})"
        placed = False
        for prefix in ("bin/", "default/", "migrations/", "install/"):
            if name.startswith(prefix):
                buckets[prefix].append(entry)
                placed = True
                break
        if not placed:
            buckets["other"].append(entry)
    return buckets


def format_markdown_report(
    repo: str,
    branch: str,
    prev_sha: str | None,
    head_sha: str,
    added: list[str],
    removed: list[str],
    promoted_from_extra: list[str],
    removed_from_kept: list[str],
    changed_files: dict[str, list[str]],
) -> str:
    lines: list[str] = [
        f"## Upstream Omarchy Sync (`{repo}@{branch}`)",
        "",
        f"- **Previous pinned commit:** `{prev_sha or 'unpinned (initial baseline)'}`",
        f"- **Latest upstream commit:** `{head_sha[:12]}` (`https://github.com/{repo}/commit/{head_sha}`)",
        "",
        "### Package Manifest Delta (`install/omarchy-base.packages`)",
        f"- **Added upstream ({len(added)}):** " + (", ".join(f"`{p}`" for p in added) if added else "_none_"),
        f"- **Removed upstream ({len(removed)}):** " + (", ".join(f"`{p}`" for p in removed) if removed else "_none_"),
    ]
    if promoted_from_extra:
        lines.append(
            f"- **Auto-promoted from `omarchy-server-extra.packages` → `omarchy-server.packages` ({len(promoted_from_extra)}):** "
            + ", ".join(f"`{p}`" for p in promoted_from_extra)
        )
    if removed_from_kept:
        lines.append(
            f"- **WARNING — Removed upstream packages previously in `omarchy-server.packages` ({len(removed_from_kept)}):** "
            + ", ".join(f"`{p}`" for p in removed_from_kept)
            + " *(move to `omarchy-server-extra.packages` if headless servers still need them)*"
        )

    triaged = [p for p in added if p not in promoted_from_extra]
    if triaged:
        lines.extend([
            "",
            "### New Upstream Packages (Defaulted to `omarchy-server.dropped` — Safe Opt-In Triage)",
            "Review each package below; move headless CLI/dev tools you want from `install/omarchy-server.dropped` to `install/omarchy-server.packages`:",
            "",
        ])
        for pkg in triaged:
            lines.append(f"- [ ] `{pkg}` — keep in `omarchy-server.packages` or leave dropped")

    any_files = any(changed_files.values())
    if any_files:
        lines.extend(["", "### Notable Upstream File Changes Since Last Pin"])
        for prefix in ("bin/", "default/", "migrations/", "install/"):
            hits = changed_files.get(prefix, [])
            if hits:
                lines.append(f"- **`{prefix}` ({len(hits)}):** " + ", ".join(hits[:15]) + (" …" if len(hits) > 15 else ""))

    lines.extend([
        "",
        "### Safety Checklist Before Merging",
        "- [ ] `ci.yml` passes (`omarchy-dev-check-server-packages`, live `pacman -Sp`, Caddy adapt, Rust TUI tests)",
        "- [ ] No GUI/Wayland/audio/Docker packages leaked into `omarchy-server.packages`",
        "- [ ] Any removed `kept` packages still needed by servers were preserved in `omarchy-server-extra.packages`",
    ])
    return "\n".join(lines) + "\n"


def main() -> int:
    ap = argparse.ArgumentParser(description="Check or apply upstream omacom/omarchy package sync.")
    ap.add_argument("--repo-root", default=str(pathlib.Path(__file__).resolve().parent.parent))
    ap.add_argument("--apply", action="store_true", help="Update manifests and UPSTREAM.json in place")
    ap.add_argument("--markdown", action="store_true", help="Emit Markdown PR report")
    ap.add_argument("--json", action="store_true", help="Emit JSON summary")
    ap.add_argument("--report-out", help="Optional path to write Markdown report")
    ap.add_argument("--fail-on-drift", action="store_true", help="Exit 10 if upstream drift exists")
    args = ap.parse_args()

    root = pathlib.Path(args.repo_root)
    upstream_file = root / "UPSTREAM.json"
    cfg = json.loads(upstream_file.read_text(encoding="utf-8"))
    om = cfg["omarchy"]
    upstream_repo = om["repo"]
    branch = om["branch"]
    prev_sha = om.get("synced_commit")

    head_sha = fetch_upstream_head(upstream_repo, branch)
    raw_base_url = f"https://raw.githubusercontent.com/{upstream_repo}/{head_sha}/install/omarchy-base.packages"
    upstream_base_raw = http_get_text(raw_base_url)

    local_base_path = root / "install/omarchy-base.packages"
    kept_path = root / "install/omarchy-server.packages"
    drop_path = root / "install/omarchy-server.dropped"
    extra_path = root / "install/omarchy-server-extra.packages"

    local_base = set(read_pkg_list(local_base_path))
    upstream_base = {
        ln.strip()
        for ln in upstream_base_raw.splitlines()
        if ln.strip() and not ln.strip().startswith("#")
    }
    kept = set(read_pkg_list(kept_path))
    drop = set(read_pkg_list(drop_path))
    extra = set(read_pkg_list(extra_path))

    added = sorted(upstream_base - local_base)
    removed = sorted(local_base - upstream_base)
    promoted_from_extra = sorted(set(added) & extra)
    removed_from_kept = sorted(set(removed) & kept)
    drift = bool(added or removed or (prev_sha != head_sha))

    changed_files = fetch_compare_summary(upstream_repo, prev_sha or "", head_sha)

    if args.apply and drift:
        # 1. Update omarchy-base.packages verbatim from upstream
        local_base_path.write_text(upstream_base_raw, encoding="utf-8")

        # 2. Prune removed packages from kept/drop
        new_kept = kept & upstream_base
        new_drop = drop & upstream_base
        new_extra = set(extra)

        # 3. Promote packages already in extra -> kept (avoiding extra/kept overlap)
        for pkg in promoted_from_extra:
            new_kept.add(pkg)
            new_extra.discard(pkg)

        # 4. Safely default all other newly added upstream packages to dropped (opt-in triage)
        for pkg in added:
            if pkg not in new_kept:
                new_drop.add(pkg)

        write_sorted_pkg_list(kept_path, new_kept)
        write_sorted_pkg_list(drop_path, new_drop)
        write_sorted_pkg_list(extra_path, new_extra)

        # 5. Update UPSTREAM.json
        om["synced_commit"] = head_sha
        om["synced_at"] = dt.datetime.now(dt.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
        upstream_file.write_text(json.dumps(cfg, indent=2) + "\n", encoding="utf-8")

        # 6. Validate invariants immediately (fail-closed)
        subprocess.run(
            [
                str(root / "bin/omarchy-dev-check-server-packages"),
                "--repo",
                str(root),
                "--base",
                str(local_base_path),
                "--skip-pacman",
            ],
            check=True,
        )

    md = format_markdown_report(
        repo=upstream_repo,
        branch=branch,
        prev_sha=prev_sha,
        head_sha=head_sha,
        added=added,
        removed=removed,
        promoted_from_extra=promoted_from_extra,
        removed_from_kept=removed_from_kept,
        changed_files=changed_files,
    )

    if args.report_out:
        pathlib.Path(args.report_out).write_text(md, encoding="utf-8")

    if args.json:
        print(
            json.dumps(
                {
                    "upstream_repo": upstream_repo,
                    "branch": branch,
                    "previous_commit": prev_sha,
                    "head_commit": head_sha,
                    "drift": drift,
                    "added_packages": added,
                    "removed_packages": removed,
                    "promoted_from_extra": promoted_from_extra,
                    "removed_from_kept": removed_from_kept,
                    "changed_files": changed_files,
                },
                indent=2,
            )
        )
    elif args.markdown:
        print(md)
    else:
        print(f"Upstream: {upstream_repo}@{branch} ({head_sha[:12]})")
        print(f"Pinned:   {prev_sha[:12] if prev_sha else 'unpinned'}")
        print(f"Drift:    {'YES' if drift else 'NO'} (+{len(added)} added, -{len(removed)} removed)")
        if added:
            print("  Added:    " + ", ".join(added))
        if removed:
            print("  Removed:  " + ", ".join(removed))
        if promoted_from_extra:
            print("  Promoted: " + ", ".join(promoted_from_extra))
        if removed_from_kept:
            print("  WARN removed from server-kept: " + ", ".join(removed_from_kept))

    if args.fail_on_drift and drift and not args.apply:
        return 10
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
