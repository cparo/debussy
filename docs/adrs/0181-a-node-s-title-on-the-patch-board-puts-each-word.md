# ADR-0181 — A node's title on the patch board puts each word on its own line

- **Status:** Accepted
- **Decided by:** Chris Paro
- **Date:** 2026-12-01
- **Issue:** —
- **Architecture:** [Patch Board](../architecture/patch-board.md#patch-board)

## Context

With the synthesizers renamed to FM Synth and Subtractive Synth (ADR-0180), several node titles
are two or more words; on a patch-board node about 107 pixels wide, a long one runs to the box's
edges or past them. The developer asked for multi-word titles to break onto separate lines.

## Decision

- The patch board draws a node's title one word per line, centred, its first line level with the
  node's first port as before. A MIDI output's port name, after "MIDI", "Out:", keeps one line.
- A node is tall enough for its title: each line past the first adds a line's height, unless its
  ports already make it taller.
- Only the board's drawing changes. The node dialog's header and every other use of the title
  keep it on one line.

## Alternatives considered

- **Wrap the title to the node's width.** Where a title breaks would depend on the font and the
  width; a word per line is predictable and reads as a label.
- **Shorten names instead.** The names were just chosen for meaning (ADR-0180).

## Consequences

- One-port nodes with a two-word title (FM Synth, Subtractive Synth, MIDI Out, multi-word effect
  names) are a line taller, which can move the automatic layout of the nodes below them. Nodes the
  user placed keep their positions.
