# ADR-0184 — A node dialog's parameter controls are drawn in the control colour

- **Status:** Accepted
- **Decided by:** Chris Paro
- **Date:** 2026-12-01
- **Issue:** —
- **Architecture:** [Layout](../architecture/user-interface.md#layout)

## Context

A node dialog's sliders, lit toggles and pick list highlights took the theme's primary colour,
the audio colour (orange in the dark tone, blue in the light; ADR-0071), while the curve port
button beside each control, the curve lanes that drive parameters and the instrument curve editor
were lavender, the control colour. A parameter is a control value whether a hand or a curve sets
it, so the dialog mixed two colours for one kind of thing. The developer asked for every
parameter control to take the curve colour.

## Decision

In mixer, effect and instrument dialogs, every control that sets a parameter is drawn in the
control colour (`#B3A6E8`), the same in both tones: a slider's filled rail and handle (lighter
while hovered, darker while dragged), a toggle's lit face with black text, a mute or solo
button's lit face, and a pick list's hover and open outline and its menu's highlighted option
(black text). This covers the preset picker. A curve-driven or disabled slider stays greyed as
before, now from lavender. Controls that set no parameter (sampler zone rows, a MIDI Out node's
port, the toolbar, the tempo and export dialogs) keep the audio colour.

## Alternatives considered

- **Keep the audio colour** — the dialog would go on mixing two colours for parameters.
- **Make lavender the theme's primary colour** — every toolbar button, menu and field outside
  the dialogs would change too, and the audio colour would no longer mark audio.

## Consequences

- The dialogs carry little orange or blue: the audio colour stays on audio signals and the
  chrome's selected buttons.
- A new parameter control must take `theme::control_slider`, `control_pick_list` and
  `control_menu`, or `Accent::Control`, rather than `iced`'s defaults.
