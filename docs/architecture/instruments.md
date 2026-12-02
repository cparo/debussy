# Instruments

The built-in instrument nodes, in the `instruments` crate. Their ports and how they are saved are
in `docs/architecture/signal-graph.md` "Instruments".

## Subtractive Synth

`instruments::Synth`, kind id `synth`, shown as **Subtractive Synth**: a polyphonic subtractive
synthesizer. Event input 0 takes notes on any channel; stereo output 0 carries the voices summed to
mono, the same signal on both channels. Synthesizer kinds are shown by their kind of synthesis
([ADR-0180](../adrs/0180-synthesizer-instruments-are-named-by-their-kind-of.md)).

- **Voices.** A fixed pool of 16 voices, made in `prepare`; `process` allocates nothing. The
  `voices` parameter (1 to 16) limits which voices a new note may take; voices above it finish
  their notes.
- **Signal flow per voice.** Two oscillators (`dsp::Oscillator`: saw, pulse or triangle,
  band-limited by `dsp::MinBlep`, or sine, which needs no band-limiting), each at the note plus its octave and detune and scaled by its
  level, are summed (`pulse width` is disabled unless the wave is pulse;
  [ADR-0173](../adrs/0173-a-control-can-be-disabled-by-any-stepped-parameter.md)); a 5 Hz one-pole high-pass removes their DC; a low-pass of the chosen order
  filters them (see **Filter order**); the amplitude envelope's gain scales the result.
  The voice's noise chain (see **Noise**) is added to that, before `gain`.
- **Noise.** Per voice, white, pink or brown noise (`dsp::Noise`, `dsp::Pink`, `dsp::Brown`, each
  ×2) through a bell (`dsp::SvfCoefficients::bell`), scaled by the noise amp envelope,
  `noise level` and the noise LFO. The bell's centre, in log2 Hz, is the note plus the pitch bend
  (not the LFO), plus `noise filter octave`, plus `noise filter envelope amount` times the noise
  filter envelope, plus the noise LFO, clamped as the cutoff is; its gain is `noise filter gain`
  plus the noise LFO, clamped to ±24 dB; its Q is `noise filter q`. Voice *i*'s noise is seeded
  with a fixed seed plus *i*. The chain is on while `noise level` or its ramp is above 0; while off
  it adds nothing and does not keep a voice busy, so a synth at `noise level` 0 sounds as one
  without the chain
  ([ADR-0174](../adrs/0174-the-synth-sums-a-per-voice-noise-chain-with-its.md)).
- **Pitch.** 12-tone equal temperament from A4 = 440 Hz (`dsp::note_to_hz`). Pitch bend moves
  every voice by the bend position (−1 to 1, from the 14-bit value centred on 8192) times
  `bend range` semitones, ramped.
- **Cutoff.** In log2 Hz per sample: the `cutoff` parameter, plus `envelope amount` octaves times
  the filter envelope (0 to 1), plus `velocity amount` octaves times the note's velocity (0 to 1),
  plus the LFO; clamped to 20 Hz and to the lower of 20 kHz and 0.49 of the sample rate.
- **Filter order.** `filter order` (poles, 1 to 4, default 2; shown as **Rolloff**, 6 to
  24 dB/octave, [ADR-0170](../adrs/0170-a-filter-order-is-shown-as-a-rolloff-in-db-per.md)) picks the
  low-pass stages: 6 dB a one-pole (`dsp::OnePole`); 12 dB a state-variable filter (`dsp::Svf`);
  18 dB a state-variable filter then a one-pole; 24 dB two state-variable filters in series. Every
  stage takes the same cutoff, and every state-variable stage the same Q, `resonance`, which is
  disabled at 6 dB. The order is stopped-only; a new order takes effect at the next block with
  every voice's filter stages reset to zero, with no crossfade
  ([ADR-0168](../adrs/0168-the-synth-s-low-pass-has-a-stopped-only-order-of-6.md)).
- **Envelopes.** Drawn curves (see "Curve envelopes"): `amp envelope` and `noise amp envelope`
  in dB, silent at −96 dB, their gains scaled by `1 − amp velocity · (1 − velocity)` and
  `1 − noise amp velocity · (1 − velocity)`; `filter envelope` and `noise filter envelope` from 0
  to 1. The pool's own amplitude envelope only gates the voice (attack 1 ms, sustain 1, release
  3 ms).
- **LFO.** One `modulation::Lfo` shared by all voices, its phase reset by `reset`. At full
  `lfo depth` it moves pitch ±2 semitones, cutoff ±4 octaves, or amplitude down to 0 at the
  bottom of its cycle (`1 − depth · (1 − lfo) / 2`). A second LFO, the noise LFO, reset with it,
  moves the bell's centre ±4 octaves, its gain ±24 dB, or the noise's amplitude the same way.
- **Notes.** A note-on with velocity 0 is a note-off. A note-on takes, in order: the voice already
  playing that note, retriggered; a free voice; the quietest released voice; the voice whose
  note started first. Taking a sounding voice steals it: it fades out over 3 ms, then the new note
  starts from silence. A voice is free once its gate has closed, neither amp envelope still sounds
  (running, or resting above −96 dB) since its note started, and no note waits for it; it is
  released while its gate releases, or has closed while it still sounds, and its loudness is the
  louder of the two amp envelopes' gains. A
  note-off releases its voice, unless the sustain pedal (controller 64,
  down at 64 and above) is down, in which case the voice releases when the pedal lifts. Other
  messages are ignored.
- **Parameters.** Read once per block; continuous ones are ramped (the cutoff in log2 Hz). The
  choices (`osc N wave`, `lfo shape`, `lfo destination`, `noise type`, `noise lfo shape`,
  `noise lfo destination`) and whole numbers (`osc N octave`, `filter order`,
  `voices`) are stepped and take effect at the next block; every other parameter is automatable.

  | Group | Parameters |
  |---|---|
  | oscillator 1, 2 | wave, octave (±3), detune (±100 cents), pulse width (5–95%), level (0–1) |
  | filter | filter order (1–4 poles, shown as 6–24 dB/octave), cutoff (20 Hz–20 kHz), resonance (Q 0.5–12), envelope amount (±5 oct), velocity amount (0–4 oct), amp velocity (0–1) |
  | lfo | rate (0.01–20 Hz), shape, destination (pitch, cutoff, amplitude), depth (0–1) |
  | noise | noise type (white, pink, brown), noise level (0–1, default 0) |
  | noise filter | octave (±4 oct), gain (±24 dB), Q (0.5–12), envelope amount (±5 oct), noise amp velocity (0–1) |
  | noise lfo | as the lfo, destination bell frequency, bell gain or amplitude |
  | (none) | bend range (0–24 st), voices (1–16), gain (−48 to +12 dB) |
- **Reset.** Every voice falls silent at once, the pedal lifts, the bend returns to centre and the
  LFOs return to phase 0.
- **Dialog rows.** Every group is in row 0, the noise groups after the oscillator chain's. No
  row has a caption
  ([ADR-0187](../adrs/0187-an-instrument-s-drawn-curves-sit-in-the-strip-of.md)).
- **Display.** Its dialog shows one note it plays, as described in
  `docs/architecture/effect-displays.md` "Synth note display".

The design follows [ADR-0148](../adrs/0148-the-synth-s-oscillators-use-minblep-with-polyblep.md)
and [ADR-0149](../adrs/0149-the-synthesizer-is-a-fixed-pool-of-two-oscillator.md).

## FM Synth

`instruments::Fm`, kind id `fm`, shown as **FM Synth**: a polyphonic six-operator FM
synthesizer. Event input 0 takes notes on any channel; stereo output 0 carries the voices summed to
mono, the same signal on both channels. Its names and interface carry no trademark, and it ships
one original default patch and no factory patches.

- **Voices.** The Synthesizer's pool, notes, stealing, sustain pedal and pitch bend, with 16
  voices and the same `voices`, `bend range` and `gain` parameters. The pool's amplitude envelope
  only gates the voice (attack 1 ms, sustain 1, release 3 ms) and does not scale the sound. A
  voice is sounding while any carrier's envelope is running or rests above −96 dB since its note
  started; its loudness
  is the loudest carrier envelope's.
- **Operators.** Six sine operators per voice, each an f64 phase accumulator read as
  `amplitude · sin(2π · (phase + modulation))`. An operator's modulation, in cycles, is 2 times
  the sum of its modulators' outputs (4π radians at full amplitude); operators are computed from 6
  down to 1. On the algorithm's feedback operator it also takes `feedback · 0.25` times the sum of
  the feedback source's last two outputs (π radians at full feedback and amplitude).
- **Algorithms.** `algorithm` (1 to 32, stopped-only) picks a fixed topology of the classic
  six-operator chart: each operator's modulators, the carriers summed into the output, and one
  feedback path, which is self-feedback except algorithm 4 (operator 4 to 6) and algorithm 6
  (operator 5 to 6). The table is `fm::algorithms::ALGORITHMS`.
- **Frequency.** In `ratio` mode an operator plays `note · op N ratio · 2^(op N detune / 1200)`,
  where the note is in 12-TET from A4 = 440 Hz and is the key plus `transpose`, the pitch bend, the
  pitch envelope and the LFO, in semitones. In `fixed` mode it plays `op N fixed` Hz times the
  detune, whatever the key, bend, pitch envelope or LFO. `op N ratio` is enabled only in ratio
  mode and `op N fixed` only in fixed mode.
- **Amplitude.** In dB: the operator's envelope plus `op N level` plus its keyboard level
  curve's value, capped at 0 dB and silent at −96 dB or below; as a gain, times
  `1 − op N velocity · (1 − velocity)` and `1 − op N amp mod · tremolo`.
- **Envelopes.** Each operator has a drawn envelope in dB, `op N envelope`, and the voice a
  drawn `pitch envelope` in semitones (see "Curve envelopes"). With `osc key sync` on, a note
  restarts the operators' phases and clears the feedback.
- **Keyboard scaling.** Per operator, `op N key level` adds its value at the key, in dB, to the
  operator's level, and `op N key rate` plays its envelope `2^value` times as fast; both are read
  when a note starts and at every block.
- **LFO.** One `modulation::Lfo` shared by all voices, its phase reset by `reset` and, with
  `lfo key sync` on, by every note-on. Per voice, its depth is 0 for the first half of `lfo delay`
  after the note-on and rises linearly to full at the delay. It moves pitch by
  `lfo · lfo pitch depth · pitch mod sensitivity · 12` semitones, and sets
  `tremolo = lfo amp depth · (1 − lfo) / 2`.
- **Parameters.** Read once per block; continuous ones are ramped (`op N ratio` in log2,
  `op N fixed` in log2 Hz). The choices (`algorithm`, `op N mode`, `lfo shape`), toggles
  (`osc key sync`, `lfo key sync`) and whole numbers (`transpose`, `voices`) are stepped and take
  effect at the next block; every other parameter is automatable. `lfo delay` is read per block,
  unramped.

  | Group | Parameters |
  |---|---|
  | algorithm | algorithm (1–32), feedback (0–1), osc key sync, transpose (±24 st) |
  | lfo | lfo rate (0.01–50 Hz), lfo delay (0–5 s), lfo shape (triangle, saw down, saw up, square, sine, sample and hold), lfo key sync, lfo pitch depth, lfo amp depth, pitch mod sensitivity (0–1) |
  | operator N (1–6) | op N mode (ratio, fixed), op N ratio (0.5–32), op N fixed (1 Hz–10 kHz), op N detune (±50 cents), op N level (−96 to 0 dB), op N velocity, op N amp mod (0–1) |
  | (none) | bend range (0–24 st), voices (1–16), gain (−48 to +12 dB) |
- **Reset.** Every voice falls silent at once, the pedal lifts, the bend returns to centre and the
  LFO returns to phase 0.
- **Dialog rows.** Every group is in row 0: algorithm, LFO, then operator 1 to 6. No row has a
  caption ([ADR-0187](../adrs/0187-an-instrument-s-drawn-curves-sit-in-the-strip-of.md)).
- **Display.** Its dialog shows one note it plays, as described in
  `docs/architecture/effect-displays.md` "Synth note display".

The design follows [ADR-0177](../adrs/0177-the-fm-synthesizer-is-six-sine-operators-in-32.md).

## Curve envelopes

The Subtractive Synth's and FM Synth's envelopes, and the FM Synth's keyboard scaling, are curves
the user draws, saved on the instrument node; the Sampler keeps its ADSR.

- **Curves.** Drawn, sustained, glided and baked as `docs/architecture/modulation.md`
  "Instrument curves" sets out. Each kind declares its curves in its registry entry
  (`instruments::curve_specs`): name, envelope or keyboard curve, range, unit, dialog group,
  caption (empty when the group's heading names it) and default; the dialog draws them as
  `docs/architecture/node-dialogs.md` "Curve editor" sets out. Units: amp dB (−96 to 0), pitch semitones (±48), filter and noise-filter amount (0–1),
  key level dB (±48), key rate log2 time factor (±3, `oct`).
- **Names.** Subtractive Synth: `filter envelope`, `amp envelope`, `noise filter envelope`,
  `noise amp envelope`. FM Synth: `pitch envelope`, `op N envelope`, `op N key level` and
  `op N key rate` for N from 1 to 6. A curve a kind does not declare, or one outside its rules,
  is refused; a node of an unknown kind keeps up to 64 curves within the limits of 64 finite
  anchors and a sustain index among them.
- **Groups.** Each curve is drawn in the group of the controls it works with, captioned: the
  Subtractive Synth's `filter envelope` and `amp envelope` in `filter`, its noise envelopes in
  `noise filter`; the FM Synth's `pitch envelope` in `lfo`, and `op N envelope`,
  `op N key level` and `op N key rate` in `operator N`
  ([ADR-0187](../adrs/0187-an-instrument-s-drawn-curves-sit-in-the-strip-of.md)).
- **Defaults.** The Subtractive Synth's amp envelopes rise from −96 dB to 0 dB over 5 ms on a
  curve that rises fast and eases in, fall to −1.94 dB over 0.2 s, hold, and fall to −96 dB
  over 0.25 s; its filter envelopes rise to 1 over 5 ms, ease down to 0.3 over 0.3 s, hold,
  and ease down to 0 over 0.3 s. Each FM operator's envelope runs in straight lines from its
  rest level through the default patch's three levels, holding at the third, and back to rest;
  the pitch envelope holds at 0; the keyboard curves are flat at 0.
- **Key scaling.** Per FM operator, a level curve (dB added to its level) and a rate curve (its
  envelope runs 2^value times as fast), read at note start and every block; fractional notes
  interpolate.
- **Delivery.** A changed curve is baked off the audio thread and handed to the running node as
  its data (`docs/architecture/signal-graph.md` "Node data"), without a rebuild.
- **Saving.** Curves are a per-instrument map by name (format 14); a missing curve is its kind's
  default. Envelope shapes and key scaling are not automatable parameters.

The design follows [ADR-0182](../adrs/0182-synth-envelopes-and-fm-key-scaling-are-drawn-b.md).

## Sampler

`instruments::Sampler`, kind id `sampler`, shown as **Sampler**: plays the project's own audio
files, mapped to notes by zones. Event input 0 takes notes on any channel; stereo output 0 carries
the voices summed, a stereo zone's channels on their own sides and a mono zone's on both.

- **Zones.** A sampler node carries a list of zones, each a file in the bundle's `audio/`
  directory (mono or stereo), a key range (`low` to `high`, 0–127), a root key, a mode (one-shot or
  gated), an optional choke group (1–16) and a tune in whole semitones (−24 to 24, default 0;
[ADR-0158](../adrs/0158-each-sampler-zone-has-its-own-semitone-tune-saved.md)), at most 128 zones. Only a `sampler` instrument has
  zones; choosing a different instrument removes them. Zone files count as used for cleanup
  (`docs/architecture/project.md` "Cleanup").
- **Loading.** Zone samples are imported like any other audio, at the project rate, and are at
  most 60 s long (`project_model::MAX_ZONE_SECONDS`, enforced by `import_export::import_sample`).
  The engine bridge reads them whole into memory off the audio thread (`engine_bridge::Samples`,
  cached by file name) and builds a new sampler node when the zones change; a missing or
  unreadable file leaves its zone silent and is reported as a warning
  ([ADR-0154](../adrs/0154-sampler-zones-are-saved-on-the-instrument-node-and.md)).
- **Notes.** A note-on plays the first zone whose range holds the note; a note in no zone is
  ignored. Voices come from the synthesizer's pool (16 voices, the same choice of voice, steal
  fade and sustain pedal, `instruments::voices`), except that a repeated note fades its voice out
  over 3 ms and restarts it rather than retriggering in place. A one-shot zone ignores note-off and
  the pedal; a gated zone releases through the amplitude envelope.
- **Playback.** Each voice steps a fractional playhead from the sample's first frame by
  `2^((note − root + zone tune + tune + bend · bend range)/12)` frames per sample, `tune` being the
sampler's parameter and reads it by 4-point
  Hermite interpolation (`dsp::hermite`); frames outside the sample read as zero. A voice frees
  itself when its playhead passes the end.
- **Choke.** A note-on in choke group g fades out over 3 ms every other voice sounding, or waiting
  to start, in group g.
- **Velocity.** The amplitude envelope peaks at `1 − amp velocity · (1 − velocity)`.
- **Parameters.** Read once per block; continuous ones are ramped, `voices` is stepped.

  | Group | Parameters |
  |---|---|
  | amp envelope | attack, decay, release (1 ms–10 s), sustain (0–1); amp velocity (0–1) |
  | (none) | tune (±12 st), bend range (0–24 st), voices (1–16), gain (−48 to +12 dB) |
- **Reset.** Every voice falls silent at once, the pedal lifts and the bend returns to centre.

The design follows [ADR-0155](../adrs/0155-the-sampler-s-varispeed-playback-zones-one-shot.md).
