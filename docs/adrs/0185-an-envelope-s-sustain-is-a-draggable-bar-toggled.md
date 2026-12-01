# ADR-0185 — An envelope's sustain is a draggable bar toggled from the curve editor's heading

- **Status:** Accepted
- **Decided by:** Chris Paro
- **Date:** 2026-12-01
- **Issue:** —
- **Architecture:** [Curve editor](../architecture/node-dialogs.md#curve-editor)

## Context

[ADR-0183](0183-an-instrument-s-curves-are-edited-from-tiles-in.md) drew an envelope's sustain
anchor hollow, followed by a 28-pixel hatched gap, and set or cleared it with ⌘-press on an anchor.
The gap shifted every anchor after the sustain sideways, so the time axis was not one continuous
scale; the ⌘ gesture was undiscoverable; and moving the sustain meant clearing it and setting it
again on an anchor that had to exist already. The developer asked for a sustain that is present
by default, toggled from a button, and dragged along the time axis.

## Decision

The sustain is drawn as a thin vertical bar at the sustain anchor's time, labelled "sustain" at its
top, on an unbroken time axis. A drag of the bar moves the sustain: within 8 pixels of an anchor it
snaps to that anchor; otherwise it holds at a new anchor inserted by splitting the segment there,
so the curve's shape does not change. Each drag position is worked out afresh from the curve as
the drag began, so passing over the curve leaves no anchors behind. An "Enable Sustain" toggle in
the editor's heading turns the sustain off, keeping its anchor, and back on at the time it was
turned off (else the default curve's sustain time), by the same snap-or-split rule. ⌘-press no
longer touches the sustain. The saved format is unchanged: the sustain is still an anchor index.

## Alternatives considered

- **Keep the hatched gap and add a drag to it** — the broken time axis was part of the problem,
  and a gap is not "a single thin line".
- **A sustain time free of any anchor** — would change the saved format and the envelope
  player's gate-on/gate-off split, which is defined at an anchor
  (`docs/architecture/modulation.md`); an inserted anchor that keeps the shape gives the same
  freedom without either change.
- **Insert the new anchor as a click does, with horizontal handles** — would bend the curve
  wherever the bar was dropped.
- **Keep ⌘-press alongside the bar** — two ways to do one thing, one of them hidden.

## Consequences

Dropping the bar off every anchor adds an anchor, which counts against the anchor limit and stays
when the sustain is turned off; the developer asked for that. A curve already at the anchor limit
can still snap the bar to existing anchors but not to new places. The toggle's restore time lives
only while the editor is open on that curve.
