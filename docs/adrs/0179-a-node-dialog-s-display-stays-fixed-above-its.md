# ADR-0179 — A node dialog's display stays fixed above its scrolling controls, under a black line

- **Status:** Accepted
- **Decided by:** Chris Paro
- **Date:** 2026-11-30
- **Issue:** —
- **Architecture:** [Node dialogs](../architecture/node-dialogs.md#node-dialogs)

## Context

An effect's or instrument's display was the first item in the dialog's scrolling body
(`docs/architecture/effect-displays.md` "Effect displays"), so scrolling down to reach lower
controls moved the display out of view, just when the developer wanted to watch it change as
those controls moved. The developer asked for the display to stay put with only the controls
scrolling beneath it, separated by a black line.

## Decision

- An effect's or instrument's dialog shows, from the top: the header, the display, a 1-pixel
  black horizontal line, then a scrolling body with the controls (for a sampler, its zones and
  then its controls). The display and line do not scroll and span the dialog's full inner width,
  outside the room the body keeps for its scrollbar.
- A dialog with no display (a mixer, a feedback delay, a bus, a MIDI output) has the header and
  the scrolling body only.

## Alternatives considered

- **Keep the display in the scrolling body.** The display leaves view while lower controls are
  adjusted, which is the problem.
- **Separate the display with spacing only, or the theme's grey rule.** The developer asked for a
  black line, which reads as a firm edge against the charcoal display and the panel.

## Consequences

- The scrolling body is shorter by the display's height (320 logical pixels, 160 for a note), so
  more dialogs scroll; Tab still scrolls the focused control into view (ADR-0109).
- A sampler's zones now sit below its display rather than above it.
