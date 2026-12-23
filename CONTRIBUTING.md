# Contributing

DiamondDisk is a 100% offline disk analyzer. Pull requests should keep that guarantee.

## Checklist

- Keep the UI names **Marked for Trash** / **Trash Queue**. Do not reintroduce Collector.
- Do not add network clients, update checks, or analytics.
- Match the existing two-panel Home layout and circular Scan button on every platform.
- Run the platform check before opening a PR:

```bash
just check
```

Commits run `scripts/ci_local.sh` through the pre-commit hook. That gate uses Rust 1.100 or newer and checks macOS, Windows, and Linux.

On macOS this runs Rust clippy/tests and Swift tests. On Linux also build `linux-app`. On Windows also `dotnet test`.

## Privacy

CI fails if a binary links a network library or declares a network entitlement. `scripts/privacy_audit.sh` is the macOS check.

## Code

- Shared scanner: `scanner-core/`
- Frontends: `mac-app/`, `windows-app/`, `linux-app/`
- Plans live in `docs/planning_*.md`
