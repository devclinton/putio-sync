# 38: Drop the stale RUSTSEC-2023-0071 audit ignore

**Status:** done. **Type:** `chore:`. **Branch:** `chore/drop-stale-audit-ignore`

## Goal

`cargo audit` runs with `--ignore RUSTSEC-2023-0071` (rsa, reached only through sqlx-mysql). No
`rsa` crate is in `Cargo.lock` any more, so the ignore hides nothing today and would hide a real
rsa advisory if one came back. Remove it; keep the chrono ignore (RUSTSEC-2026-0543), which still
matches.

## Files touched

- `.github/workflows/ci.yml` (the audit step and its comment)
- `scripts/ci-local.sh`

## Test plan

`cargo audit --deny warnings --ignore RUSTSEC-2026-0543` passes (checked: only the allowed chrono
warning). `make ci` passes.

## Success criteria

- [x] No mention of RUSTSEC-2023-0071 left in CI or scripts
- [x] `cargo audit` with only the chrono ignore passes locally, and `make ci` passes

Evidence (2026-12-20): `grep` finds no RUSTSEC-2023-0071 in `.github` or `scripts`; `cargo audit --deny
warnings --ignore RUSTSEC-2026-0543` exits 0. `make ci` runs with the full checks.
