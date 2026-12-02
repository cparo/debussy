# Dialogs

## Node dialogs

**Node dialogs** cover the whole track pane for the selected node: a header with its name and a
close × with no button face, then a mixer's controls, a feedback delay's time in seconds, or a
built-in effect's controls; a bus or an effect this build does not know has only the header.
A dialog has no Delete button; Delete or Backspace on the patch board deletes the selected node
([ADR-0178](../adrs/0178-delete-or-backspace-deletes-a-selected-node-node.md)). An effect's or instrument's dialog has its
[display](effect-displays.md#effect-displays) fixed under the header at the dialog's full inner
width, then a 1-pixel black horizontal line, then the scrolling body (a sampler's zones, then the
controls); any other dialog has the header, then the scrolling body. The body is a window
filling the rest of the dialog that scrolls both ways, its scrollbars, when needed, down its right
edge and along its bottom; its content is at least the window's width and keeps room on its right
and bottom for them
([ADR-0179](../adrs/0179-a-node-dialog-s-display-stays-fixed-above-its.md)). An effect's controls are drawn from its parameters'
metadata (`docs/architecture/signal-graph.md` "Effect nodes"): ungrouped parameters in a row,
after a "Preset" pick list if the kind has presets (`docs/architecture/effects.md`
"Effect presets"), then one strip per group. The strips are laid out in rows, by the `row` of each group's first parameter (0 at the
top), and aligned in columns: column *k* is as wide as the widest *k*-th strip of any row, and
each row as tall as its tallest strip, every strip filling its cell with its content at the top. A row whose first group's first parameter has a `row_caption` starts
with a strip showing only that text, which takes no focus. Drawn order and Tab order are the
ungrouped parameters, then the groups row by row, within a row in the order they first appear
([ADR-0175](../adrs/0175-a-node-s-group-strips-are-laid-out-in-rows-aligned.md)). A linear parameter is a slider, a logarithmic one a slider over its logarithm, an
integer one a slider in whole steps, and a choice a pick list,
each under its name. A slider shows its value and unit only as a tooltip while hovered, hertz
from 1000 up as kilohertz. A toggle is one button, lit while on and unlit while off, with no
separate label; it shows the name of its current state if the parameter names its states, else
the parameter's name; in a group's strip, its unlit background is the
pick lists' background. A stopped-only parameter shows "Stop to change" in place of its
control while playing, at the height of a pick list for a choice and of a slider otherwise; a
toggle shows its name and that text within its button's height
([ADR-0093](../adrs/0093-effect-controls-show-slider-values-as-hover.md)).
A parameter shown only while a toggle is in a given state is left out otherwise: not drawn,
skipped by Tab, and unchanged by keys
([ADR-0116](../adrs/0116-a-parameter-may-be-shown-only-while-a-toggle-is-on.md)).
A parameter enabled only while a stepped parameter of its node holds given values
is disabled otherwise: greyed out (a slider in the curve-driven style, a pick list or toggle as
greyed text of its value in the control's room, as for "Stop to change"), still drawn and in Tab order, and unchanged by drags, presses and keys;
`signal_graph::check_conditions` refuses any other kind of deciding parameter
([ADR-0169](../adrs/0169-a-parameter-s-control-can-be-disabled-by-the-value.md),
[ADR-0173](../adrs/0173-a-control-can-be-disabled-by-any-stepped-parameter.md)).
A parameter may declare a label, shown in place of the one made from its name, and a display
factor, by which its shown value is multiplied; neither changes the value held or saved. Every
filter order is labelled "Rolloff" and shown in dB/octave, 6 per pole
([ADR-0170](../adrs/0170-a-filter-order-is-shown-as-a-rolloff-in-db-per.md)).
The mixer dialogs'
keyboard focus applies, over the controls in drawn order: up and down step a linear slider by
1 % of its range, a logarithmic one by 1 % of its logarithm's range, an integer by one and a
choice by one option, each press one step; right and left step a focused slider the same way;
Space or Enter flips a focused toggle
([ADR-0096](../adrs/0096-effect-dialogs-share-the-mixer-s-keyboard-focus.md)).
A parameter that declares a step replaces those steps with its own: an arrow press snaps the
value to that grid and moves it one step, a linear slider drags in that step, and its value
text has the step's decimal places
([ADR-0110](../adrs/0110-a-parameter-may-declare-its-step-the-mixer-strip.md)).

Beside each automatable parameter's control (not stopped-only, not stepped; see
`docs/architecture/automation.md` "Curves") is a 20-pixel curve port button: the
curve icon while the parameter has no port, else the port's number on a lavender face. A press,
or Space or Enter while it has the keyboard focus, gives the parameter the lowest free port or
takes its port and wire away, as one step, also while playing; arrows do nothing on it. A
parameter that is not automatable has a space as wide in its place. In Tab order each port button
comes just before its control. While a curve is wired to its port, the parameter is shown at the
curve's value at the playhead, mapped into its range: its slider is greyed out and follows the
curve, and drags and arrow keys leave it unchanged
([ADR-0126](../adrs/0126-curve-lanes-are-edited-by-refusing-invalid-shapes.md)).

## Curve editor

An instrument's drawn curves (`docs/architecture/instruments.md` "Curve envelopes") are tiles,
104 × 44 pixels, at the top of their groups' strips, under their captions if they have one,
indented by a port button's room so they line up with the controls below; a group with only curves has a strip after the last group of its row whose name begins its
own, else at its row's end. A tile press replaces the scrolling body with the editor, the
window's width and 300 pixels tall, under a heading with "Reset" (the kind's default, one step)
and × (back to the controls); the display above shows a dragged curve once the drag ends. An envelope's
time axis spaces `ln(1 + t / 10 ms)` evenly from 0 to 1.5 times its last anchor's time, at
least 0.5 s, fixed during a drag; its sustain anchor is hollow, with a thin vertical sustain bar
through it labelled "sustain" at the top (a tile draws the bar unlabelled). A keyboard curve's
axis is notes 0–127, labelled at every other C. A press off an anchor adds one, with horizontal
handles a third of the way to each neighbour; a drag moves an anchor or the selected anchor's
handle, the opposite handle staying put unless ⌥ is held, which turns it with the dragged one ([ADR-0186](../adrs/0186-a-curve-editor-handle-drag-moves-one-handle-unless.md)); Delete or Backspace removes the
selected anchor. A drag of the sustain bar (anchors and handles catch a press first) moves the
sustain to the anchor within 8 pixels along x, the nearest if several, else to a new anchor
splitting the segment there without changing the curve's shape, worked out from the curve as the
drag began. An envelope editor's heading has an "Enable Sustain" toggle, before "Reset": off
clears the sustain and keeps its anchor; on restores it by the same rule at the time it was
turned off while the editor stayed open, else at the default curve's sustain time
([ADR-0185](../adrs/0185-an-envelope-s-sustain-is-a-draggable-bar-toggled.md)). An envelope's first anchor stays at 0 s and cannot be
removed, nor can a curve's only anchor. A dragged handle that would reach past its neighbour, or a handle
facing a dragged anchor that would break its segment, is shortened along its direction; a
gesture that would still make an invalid curve is refused. Edits are allowed while playing; a drag is handed to the running node unrecorded, only its
latest shape once the last plan has been taken, and recorded as one step on release. Tiles and the editor take no keyboard focus, and Tab finds no
control while the editor is open
([ADR-0183](../adrs/0183-an-instrument-s-curves-are-edited-from-tiles-in.md)).

## Mixer dialogs

**Mixer dialogs** have a "Channels" field with up and down buttons, clamped on commit from one
past the highest connected input (at least 1) to 128 and applied as one step, above narrow
strips. A strip shows,
8 pixels apart: its channel number; Mute above Solo; a vertical gain slider between +12dB and -96dB labels, in whole-dB steps; and a vertical
pan slider between L (top) and R (bottom) labels. Each slider has a tic mark under its handle at
0 dB or centre, and shows its value only as a hover tip. Soloing a channel unsolos the mixer's
others in the same step. A keyboard focus, drawn as an accent ring, goes to a control when it is
pressed, leaves on a press on the dialog's background, and moves with Tab and Shift-Tab from the
field down each strip's mute, solo, gain and pan, strip by strip, wrapping. The gain
and pan each have a curve port button above their top label, as in any node dialog ("Node
dialogs"), before them in Tab order. The up and down
arrows step the focused field or slider (1 channel, 1 dB, 1 % pan with up to the left), each
press one step, never the hovered slider; Space or Enter presses a focused button
([ADR-0089](../adrs/0089-the-mixer-dialog-shows-narrow-numbered-strips-with.md)).
The gain and pan sliders take their range, step, tic position (the default) and the gain's
end labels and value text from their parameters' metadata, and arrow presses step them as any
parameter with a declared step; gain declares 1 dB and pan 0.01
([ADR-0110](../adrs/0110-a-parameter-may-declare-its-step-the-mixer-strip.md)).
In any node dialog, Tab or Shift-Tab scrolls the newly focused control into view, by the
least that shows it whole with a 12-pixel margin; its scrollbars never cover a control
([ADR-0109](../adrs/0109-moving-a-node-dialog-s-focus-with-tab-scrolls-the.md)).

## Sampler zones

A sampler's dialog has a "Zones" section above its parameters: one row per zone, in the
sampler's order, with its file's name; pick lists for its low key, high key and root key, named by
the first MIDI track feeding the sampler (`docs/architecture/track-pane.md` "Key and pitch names"):
in a gated zone, by pitch name in the track's key (sharps if no track); in a one-shot zone, by
drum: the track's own name for the key if its key is Indefinite, else the General MIDI drum name
(`project_model::notation::GM_DRUMS`), else the pitch name; a tune pick list from −24 to +24
semitones ("0 st" untuned); a button naming its mode, One-shot or
Gated, that switches it; a choke pick list, "No choke" or groups 1 to 16; and Remove. A low key
chosen above the high key raises the high key with it, and the reverse. Each change is one step.
Below the rows, "Add sample…" asks for one file and adds a gated zone on C3 (48) with root C3.
"Add kit…" asks for a folder and imports every audio file in it and its subfolders, sorted by path,
except hidden ones and without following links; a folder holding more than 128 is refused. Each
file becomes a one-shot single-key zone placed by the words of its path within the folder
(`debussy_ui::kit_map`): one naming a drum takes its General MIDI key, a second crash or ride the
second crash or ride key, a tom not named floor, low, mid or high the next free tom key; any other
file, or one whose drum is taken, takes the next free key from 82, and files past 127 are left out.
When the kit has more than one hi-hat (42, 44, 46), they share choke group 1. A file that cannot be
imported (too long, unreadable) is skipped; the status line counts the samples a kit added, and an
alert lists the files skipped (`docs/architecture/user-interface.md` "Files and devices"). A kit
that would take the sampler past 128 zones, an empty folder, or a folder of more than 128 files is
refused with an alert saying so. Each adds all its zones as one step after the existing ones, and both
are disabled while playing. Choosing a different instrument for the track removes the zones with the sampler
([ADR-0156](../adrs/0156-sampler-zones-are-edited-in-rows-in-the-sampler-s.md)).

