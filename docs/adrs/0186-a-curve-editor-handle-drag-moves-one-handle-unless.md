# ADR-0186 — A curve editor handle drag moves one handle unless Option is held

- **Status:** Accepted
- **Decided by:** Chris Paro
- **Date:** 2026-12-01
- **Issue:** —
- **Architecture:** [Curve editor](../architecture/node-dialogs.md#curve-editor)

## Context

[ADR-0183](0183-an-instrument-s-curves-are-edited-from-tiles-in.md) had a dragged handle turn its
opposite with it, keeping the curve smooth through the anchor, and ⌥ break the link. The
developer found the independent move the more common need when drawing envelopes, whose shapes
are mostly sharp-cornered stages, and asked for it as the default. The developer also asked for
the line of gesture hints under the editor to go.

## Decision

In the instrument curve editor a handle drag moves that handle alone; holding ⌥ turns the
opposite handle with it. The editor shows no hint text beneath the plot; the gestures are
described in the user guide. Automation lanes keep their own handle rule.

## Alternatives considered

- **Keep linked by default** — the developer's call was that independent moves are the usual
  intent here.
- **A heading toggle for linking** — more chrome for a modifier that already works per drag.
- **Change automation lanes too** — not asked for; lanes draw different shapes.

## Consequences

The instrument editor and automation lanes now disagree on what ⌥ does to a handle drag. Users
learn the gestures from `docs/user/curves.md` rather than from the editor itself.
