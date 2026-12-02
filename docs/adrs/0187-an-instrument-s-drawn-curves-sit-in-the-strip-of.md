# ADR-0187 — An instrument's drawn curves sit in the strip of the controls they work with, and the synths' strips share one row

- **Status:** Accepted
- **Decided by:** Chris Paro
- **Date:** 2026-12-01
- **Issue:** —
- **Architecture:** [Curve envelopes](../architecture/instruments.md#curve-envelopes)

## Context

When the Subtractive Synth's and FM Synth's envelopes became drawn curves (ADR-0182), each curve
got a group of its own: `filter envelope`, `amp envelope`, `pitch envelope`,
`operator N envelope`, `operator N key scaling`. A group with only curves gets a strip of its own
([ADR-0175](0175-a-node-s-group-strips-are-laid-out-in-rows-aligned.md)), so the dialogs grew
many narrow strips, and a curve sat apart from the controls that scale it: the filter envelope
away from **Envelope amount**, an operator's envelope away from its **Level**, the amp envelope
away from **Amp velocity**. The FM Synth put each operator's three groups in a row of its own
([ADR-0177](0177-the-fm-synthesizer-is-six-sine-operators-in-32.md)), seven rows to scroll. The
Subtractive Synth put its noise chain in a second row under the oscillator chain, behind a caption
strip, "^ DCO Chain / Noise Chain >"
([ADR-0175](0175-a-node-s-group-strips-are-laid-out-in-rows-aligned.md)).

## Decision

A drawn curve is declared in the group of the controls it works with, captioned within it:

- Subtractive Synth: `filter envelope` and `amp envelope` in `filter` (with `amp velocity`);
  `noise filter envelope` and `noise amp envelope` in `noise filter` (with `noise amp velocity`).
- FM Synth: `pitch envelope` in `lfo`; `op N envelope`, `op N key level` and `op N key rate` in
  `operator N`.

Every FM Synth group is in row 0: algorithm, LFO, then operators 1 to 6. Every Subtractive Synth
group is in row 0 too, the noise chain's after the oscillator chain's, with no row caption.

## Alternatives considered

- **Keep a strip per curve.** Rejected: many narrow strips, each apart from the controls that
  set how far it reaches.
- **Keep one row per FM operator.** Rejected: once an operator is one strip, the six fit beside
  the global groups, and one row needs no vertical scrolling to compare them.
- **Keep the noise chain in a second row.** Rejected: with the envelopes folded into the filter
  strips, the noise chain's three strips fit after the oscillator chain's, and the caption strip
  only pointed between rows.
- **Amp envelopes in a strip of their own, with their velocity.** Rejected: the user asked for
  one strip per chain stage, the filter and amp envelopes together.

## Consequences

- Curve names and parameter names are unchanged, so saved projects load as before; only the
  dialog layout moves. Groups are not saved.
- No instrument uses a row caption now; the dialog keeps the feature (ADR-0175).
- The synths' rows are wide and scroll sideways; its operators no longer line up as a table
  under one another, and ADR-0177's row rule no longer holds.
- The Subtractive Synth's Tab order loses the `amp envelope` and `noise amp envelope` stops: their
  velocity controls are reached within the filter strips.
- A curve's editor title reads as its group and caption, such as "Lfo — Pitch envelope".
