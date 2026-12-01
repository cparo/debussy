# The FM synthesizer

The **FM Synth** makes sound from six simple tones, called operators, that bend each
other's pitch very fast. A tone that bends another one adds overtones to it, so a few operators can
make bells, electric pianos, brass, basses and metallic textures that are hard to get from the
**Subtractive Synth**. Every setting has its own control, in real units: ratios, hertz, decibels and
seconds.

Debussy comes with one starting sound, a soft electric piano. It has no preset library.

## Setting it up

Add a MIDI track and choose **FM Synth** as its instrument, or add one from **Instruments** in
the **+** menu and wire the MIDI track's output to its input. Wire its output to a mixer or the
outputs. The sustain pedal holds notes, and the pitch-bend wheel bends them.

Click it on the patch board to open its controls. They sit in one row of strips: first the
controls for the whole sound, **Algorithm** and **LFO** (with the **Pitch envelope**), then one
strip per operator, **Operator 1** to **Operator 6**, each holding that operator's controls, its
envelope and its key scaling. If the controls do not fit, scroll them; the picture above them
stays in place.

The picture above the controls shows one note as you have set it up, as for the
[Subtractive Synth](effects.md#subtractive-synth): an A above middle C at full strength, held, then let go.

## How operators work together

Each operator is a pure tone with its own volume envelope. The **Algorithm** decides how they
connect:

- A **carrier** is heard. Its pitch sets the note you hear.
- A **modulator** is not heard directly. It bends the pitch of the operator it feeds, which
  adds overtones to that operator's sound. The louder the modulator, the brighter and harsher the
  result. Its envelope shapes how the brightness changes over the note.
- A modulator's **Ratio** to its carrier sets which overtones you get. Whole-number ratios (1, 2,
  3) give harmonic, instrument-like tones. Other ratios (1.41, 3.5) give bells and clangs.
- One operator in each algorithm can feed back into itself, or into another operator. **Feedback**
  turns a pure tone into a buzzy, saw-like one, and at the top into noise.

So a carrier's controls set the loudness and shape of the note, and a modulator's controls set its
tone.

## The whole sound

- **Algorithm*** — 1 to 32, default 5. Which operators feed which: see
  [The algorithms](#the-algorithms).
- **Feedback** — 0 to 1, default 0. How much the feedback operator feeds back.
- **Osc key sync** — on / off, default on. With it on, every note starts its operators at the same
  point, so notes sound alike. With it off, each note starts wherever the operators are, which
  sounds looser.
- **Transpose** — ±24 st, default 0. Shifts every operator in **ratio** mode by whole semitones.

### LFO

A slow wave that adds vibrato or tremolo to every voice. Its strip also holds the
**Pitch envelope**.

| Control | Range | Default | What it does |
|---|---|---|---|
| **Rate** | 0.01 – 50 Hz | 5 Hz | How fast it moves. |
| **Delay** | 0 – 5 s | 0 s | How long after a note starts the LFO is fully in. It fades in over the second half of this time. |
| **Shape** | triangle, saw down, saw up, square, sine, sample and hold | triangle | The wave. **Sample and hold** jumps to a new random value each cycle. |
| **Key sync** | on / off | off | With it on, every note restarts the wave. |
| **Pitch depth** | 0 – 1 | 0 | How much it moves the pitch (vibrato). |
| **Amp depth** | 0 – 1 | 0 | How much it lowers the volume of each operator whose **Amp mod** is up (tremolo, or a wobbling tone on modulators). |
| **Pitch mod sensitivity** | 0 – 1 | 0.5 | Scales **Pitch depth**. At 1 with full depth the pitch moves an octave each way. |

### Pitch envelope

Bends the pitch of every operator in **ratio** mode over the note, for a pitch drop on a drum or
a swoop into a brass note. It is a curve you draw, from −48 to +48 semitones (see
[Drawing envelopes and key scaling](curves.md)); by default it stays at 0.

## An operator

Every operator, **Operator 1** to **Operator 6**, has the same controls in its strip: its
**Envelope**, **Key level** and **Key rate** curves at the top, then the rest.

### Operator

- **Mode** — **ratio** or **fixed**, default ratio.
  - **ratio**: **Ratio**, 0.5 – 32. The operator plays the note times this ratio. **Fixed** is
    greyed out.
  - **fixed**: **Fixed**, 1 Hz – 10 kHz (default 440 Hz). The operator plays this pitch whatever
    key you press, and ignores pitch bend, the pitch envelope and the LFO. Use it for drum and
    noise sounds. **Ratio** is greyed out.
- **Detune** — ±50 cents. A small offset that makes the sound beat slowly against other
  operators.
- **Level** — −96 to 0 dB. The operator's volume: for a carrier, how loud it is heard; for a
  modulator, how bright it makes its carrier. At −96 dB it is silent.
- **Velocity** — 0 to 1. How much softer the operator is when you play softly. On a modulator,
  softer playing gives a duller tone.
- **Amp mod** — 0 to 1, default 0. How much the LFO's **Amp depth** affects this operator.

The starting sound's operators:

| Operator | Ratio | Detune | Level | Velocity |
|---|---|---|---|---|
| 1 | 1 | 0 | 0 dB | 0.5 |
| 2 | 1 | 0 | −12 dB | 0.8 |
| 3 | 1 | 7 cents | 0 dB | 0.5 |
| 4 | 14 | 0 | −24 dB | 0.8 |
| 5 | 0.5 | 0 | −18 dB | 0.5 |
| 6 | 1 | 0 | −96 dB | 0.8 |

### Envelope

Shapes the operator's volume over a note, from −96 dB (silent) to 0 dB, added to its **Level**.
It is a curve you draw (see [Drawing envelopes and key scaling](curves.md)). By default each
operator's envelope runs in straight lines through three stages to its sustain point, holds there
while you hold the key, then falls to silence when you let go; each operator's stages differ.

For a note that ends when you let go, end a carrier's envelope at −96 dB. A carrier whose envelope
ends higher keeps sounding after you let go, until its voice is needed for another note.

### Key scaling

Makes the operator louder or softer, and faster or slower, across the keyboard: for example, a
modulator that dims in the high notes so they don't get shrill. Two curves you draw over the
keyboard, both flat at 0 by default:

- **Key level** — −48 to +48 dB, added to the operator's level at each key.
- **Key rate** — −3 to +3. How much faster the envelope runs at each key: each step up doubles its
  speed, so at 1 the envelope takes half as long, and at −1 twice as long.

## The other controls

| Control | Range | Default | What it does |
|---|---|---|---|
| **Bend range** | 0 – 24 st | 2 st | How far the pitch-bend wheel bends. |
| **Voices** | 1 – 16 | 8 | How many notes can sound at once. |
| **Gain** | −48 – +12 dB | −12 dB | The overall volume. |

## The algorithms

Operators are numbered 1 to 6. In the **Modulation** column, **2→1** means operator 2 modulates
operator 1. In the **Feedback** column, a single number is an operator feeding back into itself;
**4 → 6** means operator 4 feeds back into operator 6.

| Algorithm | Carriers | Modulation | Feedback |
|---|---|---|---|
| 1 | 1, 3 | 2→1, 4→3, 5→4, 6→5 | 6 |
| 2 | 1, 3 | 2→1, 4→3, 5→4, 6→5 | 2 |
| 3 | 1, 4 | 2→1, 3→2, 5→4, 6→5 | 6 |
| 4 | 1, 4 | 2→1, 3→2, 5→4, 6→5 | 4 → 6 |
| 5 | 1, 3, 5 | 2→1, 4→3, 6→5 | 6 |
| 6 | 1, 3, 5 | 2→1, 4→3, 6→5 | 5 → 6 |
| 7 | 1, 3 | 2→1, 4→3, 5→3, 6→5 | 6 |
| 8 | 1, 3 | 2→1, 4→3, 5→3, 6→5 | 4 |
| 9 | 1, 3 | 2→1, 4→3, 5→3, 6→5 | 2 |
| 10 | 1, 4 | 2→1, 3→2, 5→4, 6→4 | 3 |
| 11 | 1, 4 | 2→1, 3→2, 5→4, 6→4 | 6 |
| 12 | 1, 3 | 2→1, 4→3, 5→3, 6→3 | 2 |
| 13 | 1, 3 | 2→1, 4→3, 5→3, 6→3 | 6 |
| 14 | 1, 3 | 2→1, 4→3, 5→4, 6→4 | 6 |
| 15 | 1, 3 | 2→1, 4→3, 5→4, 6→4 | 2 |
| 16 | 1 | 2→1, 3→1, 5→1, 4→3, 6→5 | 6 |
| 17 | 1 | 2→1, 3→1, 5→1, 4→3, 6→5 | 2 |
| 18 | 1 | 2→1, 3→1, 4→1, 5→4, 6→5 | 3 |
| 19 | 1, 4, 5 | 2→1, 3→2, 6→4, 6→5 | 6 |
| 20 | 1, 2, 4 | 3→1, 3→2, 5→4, 6→4 | 3 |
| 21 | 1, 2, 4, 5 | 3→1, 3→2, 6→4, 6→5 | 3 |
| 22 | 1, 3, 4, 5 | 2→1, 6→3, 6→4, 6→5 | 6 |
| 23 | 1, 2, 4, 5 | 3→2, 6→4, 6→5 | 6 |
| 24 | 1, 2, 3, 4, 5 | 6→3, 6→4, 6→5 | 6 |
| 25 | 1, 2, 3, 4, 5 | 6→4, 6→5 | 6 |
| 26 | 1, 2, 4 | 3→2, 5→4, 6→4 | 6 |
| 27 | 1, 2, 4 | 3→2, 5→4, 6→4 | 3 |
| 28 | 1, 3, 6 | 2→1, 4→3, 5→4 | 5 |
| 29 | 1, 2, 3, 5 | 4→3, 6→5 | 6 |
| 30 | 1, 2, 3, 6 | 4→3, 5→4 | 5 |
| 31 | 1, 2, 3, 4, 5 | 6→5 | 6 |
| 32 | 1, 2, 3, 4, 5, 6 | none | 6 |

---

\* Can only be changed while stopped or paused.
