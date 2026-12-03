# ADR-0223 — One job publishes a release once both systems' zips are built

- **Status:** Accepted
- **Decided by:** agent, ratified by Chris Paro
- **Date:** 2026-12-03
- **Issue:** #245
- **Architecture:** [Releases](../architecture/platform.md#releases)

## Context

Until now one macOS job tested, built and published a release, with `contents: write` throughout
([ADR-0142](0142-release-notices-are-generated-in-xtask-and.md)). With Windows there are two systems to build on. If each job
published its own zip, a failure in one would leave half a release, and both would run project code with the right to write.

## Decision

- A first job checks the tag against the version and the notes.
- A job for macOS and one for Windows each run the tests, build the zip and hand it on. They can only read.
- One publish job needs both. It alone has `contents: write`.
- Files pass between the jobs through GitHub's own `upload-artifact` and `download-artifact`, pinned to full commit SHAs
  ([ADR-0033](0033-github-actions-are-pinned-to-commit-shas-and.md)). Only `release.yml` uses them.

The rest of ADR-0142 stands: the notices, the tag, the notes file and one version for all crates.

## Alternatives considered

- **Each system's job adding its zip to a release:** whoever comes first publishes a release without the other's.
- **A draft release completed by hand:** a step to forget.
- **Building the Windows program on macOS:** it needs Microsoft's libraries there, and its tests could not run.

## Consequences

- A test that fails on one system stops the release for both.
- The publish job checks out nothing and runs no code of the project, so the notes reach it as an artifact too.
- The workflow runs only on a tag, so it cannot be tried before the first release that uses it.
