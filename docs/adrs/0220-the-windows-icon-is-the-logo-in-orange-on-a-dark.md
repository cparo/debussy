# ADR-0220 — The Windows icon is the logo in orange on a dark tile

- **Status:** Accepted
- **Decided by:** agent, ratified by Chris Paro
- **Date:** 2026-12-03
- **Issue:** #245
- **Architecture:** [Windows program](../architecture/platform.md#windows-program)

## Context

[ADR-0219](0219-debussy-exe-gets-its-icon-and-version-details-from.md) has the icon made from `debussy.svg`. That file is black
on nothing; the interface gives it a colour. As it is, it cannot be seen on a dark taskbar. It is also drawn with thin
lines, which mostly vanish at 16 pixels.

## Decision

- The logo is drawn in the orange of the dark tone, `#FF8000`, on a tile of that tone's `#333333`, as it
  looks in the window Debussy opens with.
- The icon holds 16, 20, 24, 32, 40, 48, 64 and 256 pixels, each drawn from the SVG and not scaled from another.
- The logo fills more of the tile at the small sizes: 94 % of the width below 32 pixels, 88 % below 64 and 82 % from there.
- 256 pixels is stored as PNG and the others as bitmaps, as Windows' own icons are.

## Alternatives considered

- **Sage green, as in the light tone, without a tile:** visible on both taskbars, but weak on both, above all at 16 pixels.
- **Sage green on the tile:** darker than the orange, and not how the window looks when it opens.
- **A simpler drawing for the small sizes:** would read better at 16 pixels, but it is a new piece of artwork for a person to make.

## Consequences

- At 16 pixels the D and its arrowhead can be seen, and the curls are only a shade.
- The Explorer and the taskbar show the icon. The window's title bar does not, as `winit` gives the window none (#263).
- `Debussy.app` still has no icon on macOS.
- The icon can be replaced at any time without breaking anything.
