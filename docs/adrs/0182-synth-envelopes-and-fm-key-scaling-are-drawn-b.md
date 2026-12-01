# ADR-0182 — Synth envelopes and FM key scaling are drawn Bézier curves with one sustain anchor, baked off the audio thread

- **Status:** Accepted
- **Decided by:** Chris Paro
- **Date:** 2026-12-01
- **Issue:** #219
- **Architecture:** [Curve envelopes](../architecture/instruments.md#curve-envelopes)

## Context

Issue #219 asks for synth envelopes the user draws instead of fixed stages: the Subtractive
Synth's four ADSR envelopes (amp, filter, noise amp, noise filter) and the FM Synth's six operator
and one pitch rate/level envelopes. It also asks to replace the FM Synth's keyboard level and rate
scaling (break point, depths, curve types, rate scaling) with curves drawn over note number. An
envelope still needs a sustain: notes are gated by key-off and the sustain pedal. Curves must be
editable while notes play, and the audio thread must stay free of allocation, locks and Bézier
root-finding. The project format has to save the curves. No release has shipped an instrument
(v0.1.0 is format 6), so the synth parameters can change without a migration
(`docs/architecture/project.md`; CLAUDE.md "Breaking Changes").

Patent evidence is in `docs/research/curve-envelope-patents.md`, with statuses checked by Chris
Paro on 2026-12-01. One candidate is in force: Casio US10635384B2 (GUI that edits an ADSR by moving
envelope and module images). Its independent claims 1, 11 and 12 do not read on the design, which
moves no image and tests no positional relationship. Kawai US7790977B2 has lapsed for unpaid fees,
and Scratchvox US20180225083A1 (traced Bézier envelopes) was abandoned with no family member
granted. Every other patent found for multi-segment envelopes with a sustain segment, release from
the current level, retrigger and keyboard scaling has expired (for example Korg US5331111A,
expired 2012). Bézier data and the function-of-x rule were already cleared in ADR-0123; Apple
US7496416B2, in force until 2027-04-30, needs a value step, which this design forbids.

## Decision

- **Curves.** An instrument curve is a list of anchors, each with an in-handle and an out-handle,
  forming cubic Bézier segments that are each a function of x (the rule of
  `modulation::Curve::validate`, ADR-0123). Anchor x is `f64` and strictly increasing: anchors
  never coincide and the value never steps. Envelope curves start at x = 0 and run in seconds.
  Key curves run over note 0 to 127. Values are in the curve's unit: dB −96 to 0 (amp), semitones
  ±48 (pitch), 0 to 1 (filter and noise-filter amount), dB ±48 (key level), log2 time factor ±3
  (key rate).
- **Sustain.** An envelope has at most one sustain anchor. With none, it is one-shot: it plays
  through on note-on and ignores key-off. With one, the part up to the sustain anchor plays on
  gate-on, then holds at that value until gate-off, and the part after it plays from gate-off. The
  editor draws a fixed-width hatched gap at the sustain anchor.
- **Glide.** An envelope never jumps. A gate-off before the sustain is reached, and a retrigger,
  start the target part with an additive offset (current level minus that part's start value).
  The offset fades linearly to 0 over the part's first segment.
- **Key scaling.** Each FM operator has a level curve (note → dB added to its level) and a rate
  curve (note → log2 factor; the envelope's time runs 2^value times as fast). Both are read at note
  start and at every block, and a fractional note interpolates.
- **Real-time evaluation.** Curves are baked off the audio thread into piecewise-linear tables:
  envelopes by adaptive flattening to an error bound, with a fixed maximum point count, and key
  curves to 128 entries. The tables are shared through an `Arc`. The audio thread only
  interpolates them.
- **Live handoff.** A graph node can take a data slot. `Graph::set_node_data` sends a new `Arc` in
  the next compiled plan, and the runner passes it to the node through `Node::set_data` without
  allocating. The replaced `Arc` returns on the retire queue and is dropped in `Graph::collect`.
  Voices keep playing and read the new table from their current time.
- **Model and format.** `NodeKind::Instrument` gains `curves: BTreeMap<String, InstrumentCurve>`,
  saved as an optional field in format 14. Each kind's registry entry declares its curves (name,
  kind, range and default), and a missing curve means the default. The 13 → 14 migration does
  nothing: unknown parameter keys from format 13 load and are ignored. The edit
  `SetInstrumentCurve` returns its inverse, and a drag records one step.
- **Automation.** Envelope times and levels, and the keyboard-scaling settings, stop being
  parameters. Velocity amounts and envelope amounts stay scalar parameters.
- **Editor.** Each envelope or key-scaling group strip shows a fixed tile of the curve. Clicking
  the tile opens a large editor in the dialog's parameter area, with × to go back. Anchors are
  added, moved and removed as in automation lanes, and ⌘-click toggles sustain.

## Alternatives considered

- **Keep fixed stages, add curvature per stage.** This is cheaper, but it cannot draw the shapes
  the issue asks for (multi-peak attacks, swells) or key curves.
- **Coincident anchors for steps or instant attacks.** These would put the design inside
  US7496416B2's claim. A short steep segment gives the same sound.
- **Evaluate Bézier segments on the audio thread (bisection per sample or block).** This costs
  more per voice and needs root-finding in the callback. A baked table bounds the error and makes a
  read O(1).
- **Rebuild the node on each curve edit**, as sampler zones do. Rebuilding cuts off sounding voices
  while the user drags.
- **Sustain loops (a looped segment while held).** No one asked for them, and they make the glide
  and the editor more complex. A later record can add them.
- **Convert saved ADSR and rate/level settings to curves (a real 13 → 14 migration).** No release
  wrote those settings. Chris Paro chose to ship without a migration through `flag-risk`
  (`product`).
- **Store curves inside the parameter map.** Parameters are scalars with automation semantics.
  Curves are structured data like zones (ADR-0154).

## Consequences

- Breaking change: projects saved in format 13 with a Subtractive or FM Synth lose their envelope
  and key-scaling settings and load with default curves. Each PR in the series says so.
- Envelope shapes can no longer be automated. If that is wanted later, it needs a new record.
- `signal_graph` gains a general per-node data slot that other kinds can use (for example sampler
  zones).
- The Sampler keeps `modulation::Adsr`. The shared `EnvelopeParameters` stays only for it.
- If the editor ever lets a tile be dragged onto a module image, Casio US10635384B2 must be read
  again (see the research note's Open uncertainties).
- Delivered in stages under #219: modulation core and handoff, then model, format and engines,
  then the editor and user docs.
