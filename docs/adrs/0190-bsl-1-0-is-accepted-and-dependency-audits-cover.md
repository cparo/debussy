# ADR-0190 — BSL-1.0 is accepted and dependency audits cover Windows x86-64

- **Status:** Accepted
- **Decided by:** Chris Paro
- **Date:** 2026-12-03
- **Issue:** #235
- **Architecture:** [Dependency licences](../architecture/licensing.md#dependency-licences)

## Context

[ADR-0050](0050-cpal-is-added-and-dependency-audits-cover-apple.md) limited `cargo deny` to the
two Apple targets and said a port adds its target. With `x86_64-pc-windows-msvc` added (ADR-0188),
the advisories, bans and sources checks pass, and the licence check fails on one licence, BSL-1.0
(the Boost Software License 1.0), of two crates: `clipboard-win` 5.4.3 and `error-code` 3.4.0. They
are the Windows clipboard under `iced` (`iced_winit`, `window_clipboard`). A licence outside the
allowlist needs a human (`flag-risk`, tag `license`).

BSL-1.0 is permissive and OSI-approved. Its text must go with copies of the source, but not with
copies that are only compiled code.

## Decision

- `BSL-1.0` joins the allowlist in `deny.toml`.
- `[graph] targets` is `aarch64-apple-darwin`, `x86_64-apple-darwin` and
  `x86_64-pc-windows-msvc`. Every `cargo deny` check covers all three.
- This supersedes ADR-0050. Its other rule stands: `cpal` 0.18 is used with default features, by
  platform crates only, which now means both of them (ADR-0189).

## Alternatives considered

- **An exception for the two crates only:** stricter, but the allowlist holds licences whose terms
  we accept, and nothing in these terms depends on the crate.
- **Avoiding the crates:** `iced_winit` always depends on them on Windows, so this means patching
  `iced` or giving up the interface toolkit there.
- **Leaving Windows out of the audit:** ships code whose licences and advisories nobody checks.

## Consequences

- An advisory against a Windows-only dependency now fails CI on every pull request, macOS-only
  ones included.
- More duplicate-version warnings, such as `windows` 0.58 (under `wgpu`) beside 0.62 (under `cpal`).
  They do not fail the check.
- `clipboard-win` ships no licence file, so the Windows notices need the standard BSL-1.0 text (#245).
