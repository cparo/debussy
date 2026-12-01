# ADR-0183 — An instrument's curves are edited from tiles in its group strips in a large editor that replaces the dialog's controls

- **Status:** Accepted
- **Decided by:** agent, unratified
- **Date:** 2026-12-01
- **Issue:** #219
- **Architecture:** [Curve editor](../architecture/node-dialogs.md#curve-editor)

## Context

ADR-0182 settled that a synth's envelopes and keyboard scaling are drawn curves, shown as tiles in
their group strips and edited in a large editor inside the dialog, with ⌘-click for sustain. It
left the details to the editor's pull request: where tiles go for groups that now have no
parameters (the filter envelopes, the FM Synth's pitch envelope, operator envelopes and key
scaling), how time is laid out when envelopes span 1 ms attacks and multi-second releases, how a
drag reaches a playing synth, and whether tiles join the dialog's keyboard focus.

## Decision

- A drawn curve is a tile (104 × 44) at the top of its group's strip, above the group's controls.
  A group that holds only curves gets a strip placed after the last group in its row whose name
  begins its own (and after siblings already placed there), else at the end of its row.
- A tile press replaces the dialog's scrolling body with the editor, as wide as the body's window
  and 300 px tall, with "Reset" (back to the kind's default, one step) and × (back to the
  controls). The display above shows a dragged curve once the drag ends: it renders a whole
  note, too slow to redo on every pointer move.
- An envelope's time axis spaces `ln(1 + t / 10 ms)` evenly, from 0 to 1.5 times its last anchor
  (at least 0.5 s), held fixed while a drag lasts. The sustain anchor is hollow and followed by
  a 28-pixel hatched gap. A keyboard curve's axis runs linearly over notes 0–127, labelled at
  every other C.
- Gestures follow the automation lanes: a press off an anchor adds one, a drag moves an anchor or
  the selected anchor's handle, ⌥ breaks a handle's link, Delete removes the selected anchor; an
  envelope's first anchor stays at 0 s. ⌘-press on an anchor sets or clears the sustain there.
  A drag shortens a handle that would pass a neighbour, rather than refusing the move; a
  gesture that would still make an invalid curve is refused.
- Edits are allowed while playing. A drag is handed to the running node unrecorded
  (`Bridge::draw_live`), only its latest shape and only once the last plan has been taken, and
  recorded as one `SetInstrumentCurve` on release.
- Tiles and the editor take no keyboard focus; with the editor open, Tab finds no control.

## Alternatives considered

- **A linear time axis** — a 5 ms attack is invisible beside a 2 s release.
- **A pure log axis** — it cannot show 0 s, where every envelope starts.
- **An editor in a popup over the dialog** — ADR-0182 chose the dialog body, which keeps the
  note display in view.
- **Recording each drag step, or only showing the drag until release as lanes do** — the first
  floods the undo history; the second would not let the user hear the shape while drawing, the
  point of the live handoff in ADR-0182.
- **Tiles in Tab order, opened by Space** — wanted, but the Tab order is built from parameters
  alone; adding curves to it reworks `tab_order` and the focus enum. Left for later.
- **A caption field per curve only where needed** — `CurveSpec::label` is empty for a group's
  only curve and names the curve otherwise ("Level", "Rate").

## Consequences

- Curves cannot be edited from the keyboard beyond Delete; a follow-up can add tiles to the Tab
  order and arrow-key nudges.
- The placement rule for curve-only groups relies on group names extending one another; a kind
  whose names do not gets its curve groups at the end of their rows.
- Each shape handed over bakes the curves and compiles a plan on the interface thread; shapes
  between plans are dropped, so the sound follows a fast drag in steps.
- The display renders its note only when the node's values or curves change, not on every
  redraw.
