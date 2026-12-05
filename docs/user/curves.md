# Drawing envelopes and key scaling

The **Subtractive Synth** and the **FM Synth** shape their notes with curves you draw: each
envelope, and the FM Synth's key scaling. You can draw any shape, not only a few fixed stages.

## Tiles

In the synth's controls, each curve is a small picture at the top of the strip it belongs to,
called a tile, under a caption that names it: the **Filter** strip's **Filter envelope** and
**Amp envelope**, for instance, or an FM operator's **Envelope**, **Key level** and **Key rate**.
Click a tile to open that curve in the editor.

## The editor

The editor takes the place of the controls, with the curve's name above it. Click **×** to go
back to the controls, or **Reset** to put the curve back to how it started.

- **Add a point** — click anywhere off a point. Debussy adds one there, on a smooth curve.
- **Move a point** — drag it. A point can't pass its neighbours, and an envelope's first point
  stays at the start of the note.
- **Shape the curve** — click a point to select it and show its two handles, then drag a handle to
  bend the curve on that side. The other handle stays where it is; hold **⌥** (Option, or Alt on Windows) while
  dragging to turn the other handle with it, keeping the curve smooth through the point.
- **Remove a point** — select it and press **Delete**. A curve keeps at least one point.

A handle dragged past the next point stops at it, and dragging a point close to its neighbour
shortens the handles between them. A shape the synth can't play, such as a handle that bends the
curve back in time, is refused: the point stays where it last could be.

You can draw while a song plays. The synth plays your shape as you drag, and the picture above the
controls shows it when you let go. Each drag, added point or removed point is one step to undo.

## Envelopes

An envelope runs from left to right over the time since you pressed the key. The time line is
stretched at the start, so a quick attack of a few milliseconds is as easy to draw as a release of
several seconds; it runs a little past the envelope's last point.

The thin vertical line labelled **sustain** marks where the note holds. When you press a key,
the envelope plays up to that line and stays there while you hold the key; when you let go, it
plays the rest. Drag the line left or right to move it: dropped within a few pixels of a point it
snaps to that point (drawn hollow), and anywhere else it adds a new point there without changing
the curve's shape.

Click **Enable Sustain**, next to **Reset**, to turn the sustain off; its point stays. Click it
again to put the sustain back where it was. With no sustain the envelope plays straight through
when you press a key, and
letting go makes no difference: use it for drums and plucks.

If you let go before the envelope reaches the sustain point, or play a note again while it is
still fading, the envelope glides from where it is into the next part rather than jumping, so it
never clicks.

## Key scaling

A key-scaling curve runs from left to right over the keyboard, from the lowest MIDI note to the
highest, marked at every other C. Draw it higher where you want more and lower where you want
less; between and beyond its points it follows the curve, flat past the first and last points.
