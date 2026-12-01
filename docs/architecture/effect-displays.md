# Effect Displays

## Effect displays

An effect's or instrument's dialog shows a display area between its header and its controls:
the dialog's width less its padding, 320 logical pixels tall (160 for an instrument's note),
fixed while the controls below it scroll (`docs/architecture/node-dialogs.md` "Node dialogs"). The area shows the picture of the `Curve` an effect's parameter
values (the dragged one while dragging) ask for (`docs/architecture/effects.md` "Effect curves"),
or of the `NoteCurve` an instrument's play (see "Synth note display"). `draw` in
`crates/debussy_ui/src/effect_display.rs` matches on the picture's variant and calls that kind of
picture's `render`, given a `DisplayContext`: the tone, the area's size in physical pixels and
its height in logical pixels. It
returns non-premultiplied RGBA pixels, stretched to the area. A kind with no curve, or a picture
that cannot be drawn, leaves the area charcoal grey (`#2B2B2B`) in both tones
([ADR-0105](../adrs/0105-effect-curves-are-described-per-kind-in-audio.md)). It runs on the
interface thread only when the curve, the tone or the area's physical size changes, and depends
on nothing else ([ADR-0095](../adrs/0095-rasters-reach-the-gpu-in-strips-under-the-renderer.md)).

## Display plots

Displays that plot values on axes draw with the toolkit in `crates/debussy_ui/src/plot.rs`; each
display's `render` calls it in order and chooses its own axes, marks, line colours and where
undefined values go.

- The plot runs to the area's top and right edges, with gutters of 46 logical pixels on the left
  and 20 at the bottom for labels.
- Grid lines are 1 logical pixel wide and span the plot; a line on the plot's edge is drawn just
  inside it.
- Labels are 9 logical pixels to the capital height, in light grey, 5 logical pixels from the plot
  or their line. Labels below the plot are centred on their marks; labels in the left gutter are
  right-aligned, centred on theirs. Each label is moved inward as far as needed to stay inside the
  area.
- When any two neighbouring marks on an axis lie closer than 1.4 times the widest label's extent
  along it, only every other mark is labelled, starting from the low end of the axis.
- The curve is a 2-logical-pixel line in the tone's audio colour, sampled twice per physical
  column. Values beyond the axes are drawn on the plot's edge, the line kept wholly inside the
  plot on all four sides.
- The background is transparent, so the area's charcoal shows through.
- Labels are drawn through the `Typeface` trait (`crates/debussy_ui/src/typeface.rs`);
  `StrokeFont`, an in-house face of straight strokes, implements it
  ([ADR-0092](../adrs/0092-equaliser-displays-plot-the-exact-digital.md),
  [ADR-0104](../adrs/0104-effect-displays-share-a-plot-toolkit-the-curve.md)).

## Equaliser displays

A `Response` curve, which `parametric-eq` gives, is drawn by
`crates/debussy_ui/src/response_display.rs`. It plots the exact magnitude response their parameter
values ask for at the project's sample rate (`docs/architecture/effects.md` "Frequency
response"):

- Axes are fixed: 20 Hz to 20 kHz on a log scale across, +12 dB at the top to −96 dB at the
  bottom, drawn as in "Display plots".
- Grid lines, the same grey in both tones, mark 20, 50, 100, 200, 500 Hz, 1, 2, 5, 10 and 20 kHz,
  and every 12 dB; the 0 dB line is brighter.
- Each label carries its unit with no space, such as `20Hz`, `1kHz`, `+12dB` and `−96dB`:
  frequencies below the plot and gains to its left.
- The curve is also sampled at each notch's centre, which is drawn on the plot's bottom edge;
  nothing is drawn from the Nyquist frequency up
  ([ADR-0092](../adrs/0092-equaliser-displays-plot-the-exact-digital.md)).

## Dynamics display

A `Transfer` curve, which `dynamics` gives, is drawn by `crates/debussy_ui/src/transfer_display.rs`.
It plots the steady-state output level over the detected input level that the parameter values ask
for: the curve, makeup and the ceiling if it is on, by the same mapping processing uses. Ballistics, lookahead and the detector mode are not shown.

- Axes are fixed: input from −96 dBFS at the left to +12 dBFS at the right, output from +12 dBFS at
  the top to −96 dBFS at the bottom, drawn as in "Display plots". Grey grid lines, the same in both
  tones, run every 12 dB on both axes, with gain labels on both.
- The 0 dBFS lines of both axes are 1 logical pixel wide and red (`#D03030`) in both tones, in
  place of the brighter 0 dB grey.
- An undefined output level is drawn at −96 dBFS; levels beyond the axes, such as a gate's
  floor, lie on the plot's edge ([ADR-0101](../adrs/0101-the-dynamics-display-plots-the-steady-state.md)).

## Amplifier display

A `Shaper` curve, which `amplifier` gives, is drawn by `crates/debussy_ui/src/amplifier_display.rs`.
It plots the static curve the parameter values ask for (see `docs/architecture/effects.md`
"Amplifier"): output over input sample, passing through the
origin. The DC filter's response and oversampling are not shown.

- Both axes are linear in sample value, from −10^(3/20) to +10^(3/20) (±3 dBFS),
  drawn as in "Display plots".
- Grey lines run through 0 on both axes. Lines at ±1 (0 dBFS) on both axes are 1 logical pixel wide
  and red (`#D03030`), as in "Dynamics display".
- Labels are shown only at ±1 (`0dB`) and at the axes' edges (`+3dB`), on both axes.
- An undefined output is drawn at 0
  ([ADR-0103](../adrs/0103-the-amplifier-display-plots-the-recentred-static.md)).

## Impulse response display

An `Impulse` curve, which `delay` and `reverb` give, is drawn by
`crates/debussy_ui/src/impulse_display.rs`. It plots the node's output after a unit impulse into
both channels at frame 0, from silence: the dry impulse at `1 − mix` at time 0 and the wet
response scaled by `mix`. `ImpulseCurve::peak_levels` computes it by running the effect's own
per-frame processing, at its values with no ramps, at the project's sample rate and, for `delay`,
the project tempo's whole note. Building the curve copies the values; the simulation runs only
when the picture is drawn.

- The span, in seconds, is fitted to the values and clamped to 0.05 to 20: for `reverb`,
  `pre-delay + decay × 96/60`; for `delay`, `(n + 1) × t`, where `t` is the base time plus any
  positive offset and `n` is the number of echoes the feedback takes to fall 96 dB (1 with no
  feedback, unbounded at 100 %).
- Two lanes stack in the plot, left channel above right, each half the plot's height less half
  of an 8-logical-pixel gap. The gutter beside each lane carries its tag, `L` or `R`, at −24 dB.
- Each lane's vertical axis runs from 0 dB at the top to −96 dB at the bottom, with grey lines
  every 24 dB, the 0 dB line brighter, and labels `0dB`, `−48dB` and `−96dB`.
- Time runs linearly from 0 to the span across both lanes. Marks fall every 1, 2 or 5 × 10ᵏ
  seconds, the smallest step giving at most 8 marks; each draws a vertical line in both lanes and
  is labelled below the bottom lane only, as `0`, `250ms`, `1s` or `1.5s`.
- The curve is drawn as in "Display plots": the plot's columns are equal slices of the span, each
  point the slice's peak absolute output in dB at the slice's middle; silence and undefined
  values lie on the bottom edge
  ([ADR-0115](../adrs/0115-delay-and-reverb-displays-plot-a-simulated-impulse.md)).

## Modulation display

A `Spectrogram` curve, which `chorus` and `flanger` give, is drawn by
`crates/debussy_ui/src/gain_display.rs`. It plots the node's gain over 10 seconds
(`audio_effects::SPECTROGRAM_SPAN`) of seeded pink noise (`dsp::Pink`), the same noise into both
channels: per channel, the output's level against the noise's, by time and frequency.
`SpectrogramCurve::gains` computes it by running the effect's own per-frame processing, at its
values with no ramps and LFO phase 0, for the project tempo's whole note, at the project's sample
rate or 48 kHz (`gain_spectrogram::MAX_RATE`), whichever is lower. Building the curve copies the
values; the simulation runs only when the picture is drawn.

- The effect runs for half a second and half an analysis window before time 0. The window is a
  Hann window (`dsp::Stft`) of the power of two nearest 43 ms at the simulated rate (2048 frames
  at 44.1 and 48 kHz), centred on the middle of each column's equal slice of the span. There are
  as many columns as the lane has physical pixels, up to 480 (`SPECTROGRAM_MAX_COLUMNS`); with
  fewer columns than pixels, each column spans whole pixels.
- A cell's gain is `10·log10(Σ|Y|² / Σ|X|²)` over the bins whose centres lie in its row's band, `Y`
  the output and `X` the noise; a band narrower than one bin interpolates the power of the two
  bins around its centre. A band whose centre is at or above the Nyquist frequency, or where the
  noise has no power, is undefined.
- Two lanes stack as in "Impulse response display", left channel above right, tagged `L` and `R`
  at 3.16 kHz. Time runs linearly from 0 to 10 s with that section's marks, labelled below the
  bottom lane only.
- Each lane's vertical axis runs from 20 Hz at the bottom to 20 kHz at the top on a log scale,
  rows log-spaced, with grey lines and labels at `100Hz`, `1kHz` and `10kHz`, thinned as in
  "Display plots".
- There is one row per physical pixel of each lane's height. A cell's colour is on the spectrum ramp
  (`theme::spectrum_colour`) over charcoal: −48 dB and below and undefined cells are left as
  background, 0 dB is the tone's audio colour, and +12 dB and above the ramp's hot end
  ([ADR-0121](../adrs/0121-chorus-and-flanger-displays-plot-the-gain-over-10.md)).

## Synth note display

An instrument kind's `display` column in `instruments::INSTRUMENTS` names the function that builds
its `NoteCurve`; `instruments::note_curve` looks it up. The synthesizer and the FM synthesizer
have one; the sampler has none, and its area stays blank. `crates/debussy_ui/src/note_display.rs` draws it.

- The note is an A4 at velocity 127, from rest, held and then released. `NoteCurve::render`
  renders it with the synth's own per-sample voice code on state of its own: fixed values with no
  ramps, no pitch bend, both LFOs at phase 0 with their fixed seeds, the noise from the first
  voice's seed, after the output gain, at the
  project's sample rate or 48 kHz, whichever is lower. Building the curve copies the values; the
  rendering runs only when the picture is drawn, and the display keeps it while the curve is
  unchanged. Building the curve copies the values and the drawn curves, which are baked when it
  renders. Values that cannot change the note (`voices`, `bend range`, `amp velocity`,
  `noise amp velocity`, each LFO's rate, shape and destination at zero depth, and every noise
  parameter and noise envelope at `noise level` 0) are set to their defaults in the curve.
- An envelope *settles* at its sustain anchor's time, or at its end without one; its *release*
  is the time from its sustain anchor to its end, 0 without one. The span, in seconds, is
  `held + release`, at most 10, where `held` is the latest settle of the envelopes that sound,
  plus 0.25, and `release` the longest release of the amp envelopes that sound; the noise
  envelopes sound while `noise level` is above 0. The note is released at the lower of `held`
  and three quarters of the span.
- The FM synthesizer's note is rendered the same way with its own voice code. Its `held` and
  `release` come from the carriers' envelopes, each time divided by its keyboard rate factor at
  A4. Values that cannot change its note (`voices`, `bend range`, every
  `op N velocity`, and the LFO's rate, delay, shape, key sync and `pitch mod sensitivity` while
  both LFO depths are 0) are set to their defaults in the curve.
- The plot splits into two halves 12 logical pixels apart, each with its own left gutter, sharing
  one linear time axis from 0 to the span with the marks of "Impulse response display", labelled
  below both halves.
- The left half plots the waveform from −1 to +1, with grey lines at ±1 and a brighter one at 0,
  labelled `+1`, `0` and `−1`. Each physical column fills, in the tone's audio colour, from the
  lowest sample in its equal slice of the note to the highest, at least one physical pixel tall;
  values beyond ±1 lie on the edge.
- The right half is a spectrogram of the note's absolute level, with the frequency axis, rows,
  columns and analysis window of "Modulation display". Each column's window is centred on its
  slice, with silence before the note-on and after the span. A cell's level is
  `10·log10(Σ|X|²)` over its band (`dsp::Bands`), a sine at a bin centre reading its amplitude;
  bands at or above the Nyquist frequency are undefined. Colours are on the spectrum ramp over
  charcoal: −72 dBFS and below and undefined cells are background, −12 dBFS is the tone's audio
  colour, 0 dBFS and above the hot end
  ([ADR-0172](../adrs/0172-an-instrument-s-display-is-a-note-curve-from-a.md)).
