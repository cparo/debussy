# Patch Board

## Patch board

The patch board draws the routing; it pans horizontally with its own scrollbar when wider than
its pane, is never narrower than its pane, and does not zoom.

- The gutter is drawn in the board's colour and holds one port per lane, centred vertically on
  the lane with its left edge 4 pixels from the divider. A port's hover tip names its track, with
  " L" or " R" for one side of a stereo port
  ([ADR-0089](../adrs/0089-the-mixer-dialog-shows-narrow-numbered-strips-with.md)). Each curve
  lane has a lavender port at its centre, its hover tip the curve's name.
- Every wire is mono, in the audio colour, or lavender from a curve ([Layout](user-interface.md#layout)); a selected
  wire's tint is mixed from its own colour. A stereo port is drawn as two circles, left above right; a
  connection that names a side joins that circle, and a whole-port connection is drawn as a wire
  per side.
- The board is drawn at two-thirds of its base sizes: node ports are about 32 pixels apart and a
  node about 107 pixels wide. Outline strokes are never thinner than one pixel, and press
  tolerances keep their base sizes
  ([ADR-0159](../adrs/0159-the-patch-board-is-drawn-at-two-thirds-size-node.md)).
- Node inputs are on the left and outputs on the right; a node's first and last ports sit 8
  pixels in from its top and bottom edges, its height follows from its taller side, and its title
  is centred level with its first port. The title is drawn one word per line below that, a MIDI
  output's port name on one line, and a node grows by a line's height for each line past the
  first when its ports do not already make it taller ([ADR-0181](../adrs/0181-a-node-s-title-on-the-patch-board-puts-each-word.md)). A mixer has a mono input per channel and a stereo output; a bus or
  feedback delay one port of its layout each way; an effect is drawn with one stereo port each way. A node's curve
  ports, one per assigned parameter, are spread along its bottom edge in port order, lavender
  with the port's number inside, and not counted in its height
  ([ADR-0126](../adrs/0126-curve-lanes-are-edited-by-refusing-invalid-shapes.md),
  [ADR-0159](../adrs/0159-the-patch-board-is-drawn-at-two-thirds-size-node.md)). A wire into a
  curve port, and the preview of one drawn from a curve, arrives from straight below unless its
  end handle is set.
- A node the user has moved stays where they put it. The rest are placed automatically in
  columns by graph depth (one past the deepest node feeding them), each column ordered by the
  height of what feeds it.
- The project output's L and R sit just inside the board's right edge, to the right of every node,
  at the height the user dragged them to, or else level with what feeds them.

Editing ([ADR-0061](../adrs/0061-node-positions-and-the-outputs-height-are-saved-as.md)):

- Drag from an output to an input to connect; at a stereo port the connection names its side. An
  input takes one wire; a drop on an occupied input, an output, empty board, or an input of the
  other signal kind (a curve on an audio input, audio on a curve port) does nothing.
- A press on an input that takes a wire picks up that wire's far end. Dropped on an input the
  connection may join, the connection moves there as one undo step, keeping its source and pan,
  its wires back on the automatic curve; a connection drawn as a pair of wires moves as a whole
  port, a single wire to the side it is dropped on. A drop anywhere else changes nothing
  ([ADR-0160](../adrs/0160-a-wire-s-input-end-is-dragged-to-another-input-to.md)).
- Drag a node, or the L and R outputs (vertically), to move them; the move is one undo step.
- A connection whose two node pins coincide is a joint: drawn as one pin, its output's circle
  with a seam across it, with no wire, and not a hit target, so a press there catches the node
  under the pointer. Pins that coincide but are not connected are ordinary pins.
- A dragged node snaps flush, in the preview and on drop, to the nearest place within 8 pixels
  across and up or down where its edge meets another node's opposite edge with their pin rows in
  step, if at least one output and input pin meet there and every pair that meets carries the
  same kind of signal and is wired to nothing but the other. The drop connects each pair not yet
  wired (one whole-port connection when both sides of a stereo port meet both sides of another in
  order, otherwise one per pin), resets joined connections' shapes, and pins an automatically
  placed neighbour where it is drawn, all as one undo step; if the signal graph refuses it,
  nothing changes. Pulling butted nodes apart leaves their connections as wires. ⌥-drag moves a
  node with every node reachable from it through joints
  ([ADR-0161](../adrs/0161-butting-nodes-joins-their-aligned-ports.md)).
- A selected wire shows its two end handles as circles on stems from their pins, at the
  automatic place when unset, and its points as squares about 5 pixels across; a selected point shows its two
  handles. A whole-port stereo connection's second wire passes its points moved as far as its
  pins are from the first wire's. A press on a grip selects and drags it, kept on the board, as
  one undo step; dragging a point's handle keeps the other pointing the opposite way at its own
  length, and ⌥ breaks that link. A press on the selected wire adds a point there without
  changing its course, as one step, and selects it. Delete or Backspace removes the selected
  point, or returns the selected end handle to the automatic curve
  ([ADR-0134](../adrs/0134-wire-handles-are-saved-as-optional-offsets-from-a.md)).
- Click a node or wire to select it; a node's dialog opens. Delete or Backspace removes a
  selected wire, or a selected node and its connections as one step, closing its dialog, except
  while text is being typed
  ([ADR-0178](../adrs/0178-delete-or-backspace-deletes-a-selected-node-node.md)). A click on empty board clears the selection and
  closes the dialog.
- The "+" at the board's top right adds a two-channel mixer or a MIDI output, or, below a
  separator, each built-in effect at its defaults, by the name shown in
  `docs/architecture/effects.md` "Effect kinds", and a stereo feedback delay titled "Feedback",
  all in name order ignoring case. A node's title is that name. It does not add a
  bus ([ADR-0164](../adrs/0164-the-board-s-menu-no-longer-adds-a-bus.md),
  [ADR-0165](../adrs/0165-the-feedback-delay-is-shown-as-feedback-among-the.md)).

([ADR-0060](../adrs/0060-the-window-is-laid-out-as-top-bar-track-pane.md))
