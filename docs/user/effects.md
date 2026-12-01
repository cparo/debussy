# Routing and effects

The board on the right shows how tracks reach the output. Click **+** at its top right to add a
mixer, effect or instrument, drag from an output to an input to connect, and
click a node to open its controls. Changes are heard while you drag; letting go makes one undo step.
Effect and instrument settings are saved with the project.

## Effects

In the **+** menu, below the separator.

### Amplifier

Adds distortion: **Drive** pushes the sound into the **Shape**.

| Control | Range | Default | What it does |
|---|---|---|---|
| **Drive** | −12 – +36 dB | 0 dB | How hard the sound hits the shape. |
| **Bias** | −1 – 1 | 0 | Makes the distortion lopsided, for a richer, tube-like tone. |
| **Shape** | warm, crunched, harsh | warm | **Warm** rounds the peaks off gently, **crunched** a little harder, **harsh** clips them flat. |
| **Makeup** | −36 – +12 dB | 0 dB | The output level. |
| **Oversampling*** | off, 2×, 4× | off | Reduces harsh, out-of-tune overtones at high drive, at the cost of more CPU and a short delay. |

The picture shows how input becomes output, with red lines at full scale.

### Chorus

Thickens the sound with copies of it whose pitch wavers slowly. Presets: Subtle and Wide.

| Control | Range | Default | What it does |
|---|---|---|---|
| **Sync** | on / off | off | Times the wavering to the project tempo: shows **Note** and **Feel** in place of **Rate**. |
| **Rate** | 0.05 – 5 Hz | 0.8 Hz | How fast the copies waver. |
| **Note** | 1/16 – 4/1 | 1/1 | One waver per this note length, with Sync on. |
| **Feel** | straight, dotted, triplet | straight | Lengthens or shortens the note. |
| **Shape** | sine, triangle | sine | How the wavering moves: **sine** smoothly, **triangle** evenly. |
| **Delay** | 5 – 30 ms | 15 ms | How far behind the copies sit. |
| **Depth** | 0 – 10 ms | 3 ms | How far they swing. |
| **Voices** | 1 – 4 | 2 | How many copies. |
| **Spread** | 0 – 180° | 90° | Moves the left and right copies apart, from none (mono), for a wider sound. |
| **Mix** | 0 – 100 % | 50 % | How loud the copies are against the original. |

### Delay

Repeats the sound. Presets: Slapback, Ping-pong and Dub echo.

- **Time** — the gap between repeats, set one of two ways by **Sync**; only the controls for your
  choice are shown:
  - **Sync** off: **Time**, 1 – 4000 ms (default 375 ms).
  - **Sync** on: **Note**, 1/32 – 1/1 (default 1/8), and **Feel**, straight, dotted or triplet
    (default straight), following the project tempo.
- **Stereo**
  - **Mode** — **stereo** (default), or **ping-pong** to bounce the repeats between left and
    right.
  - **Offset**, ±50 ms (default 0 ms) — delays the right side a little more or less than the left.
- **Feedback**, 0 – 100 % (default 35 %) — how much of each repeat comes back again.
  - **Low-pass enabled** (default off) turns on the **Low-pass**, 200 Hz – 20 kHz (default
    6 kHz), which makes each repeat darker than the last.
  - **Saturation** (default off) lets loud repeats distort gently instead of growing.
- **Mix**, 0 – 100 % (default 30 %) — how loud the repeats are against the original.

The picture shows what you would hear after a single click: its level over time, left channel on
top and right below, from full level down to −96 dB. The spike at the start is the original
sound and the repeats are spikes after it. The time across fits the settings.

### Dynamics

A compressor, expander, gate or limiter. Pick one from **Preset** (Compressor, Expander, Gate,
Limiter) to set everything at once (one undo step), then adjust; **Preset** shows **Custom** once
you change a setting.

| Control | Range | Default | What it does |
|---|---|---|---|
| **Threshold** | −80 – 0 dB | −18 dB | The level the curve bends at. |
| **Ratio above** | 1 – ∞ | 4 | Turns the level down above the threshold; ∞ holds it there. |
| **Ratio below** | 1 – ∞ | 1 | Turns the level further down below the threshold… |
| **Range** | 0 – 96 dB | 96 dB | …by no more than this. |
| **Knee** | 0 – 24 dB | 6 dB | Softens the bend. |
| **Ceiling** | on / off; −24 – 0 dB | off; −1 dB | Keeps the output under this level. It is a soft limit and can pass it by a fraction of a dB. **Enabled** turns it on. |
| **Knee** (under Ceiling) | 0 – 12 dB | 0 dB | Softens the ceiling. |
| **Attack** | 0.01 – 200 ms | 10 ms | How fast it reacts to a rise. |
| **Release** | 1 – 3000 ms | 150 ms | How fast it lets go. |
| **Hold** | 0 – 500 ms | 0 ms | How long it waits before letting go. |
| **Detector** | peak, RMS | peak | Follows peaks or the average level. |
| **Lookahead*** | 0 – 10 ms | 0 ms | Reacts before a peak arrives, delaying the sound by as much. |
| **Makeup** | −24 – +24 dB | 0 dB | Adds gain back. |

### Equalizer

Shapes the tone with four bands, and can cut rumble or hiss with a filter at each end.

- **Band 1** to **Band 4** — each is **Disabled** until you click it to **Enabled**.

  | Control | Range | Default | What it does |
  |---|---|---|---|
  | **Type** | bell, low shelf, high shelf, notch | bell | **Bell** boosts or cuts around the frequency, the shelves everything below or above it, and **notch** removes a narrow range. |
  | **Frequency** | 20 Hz – 20 kHz | 100 Hz, 500 Hz, 2 kHz, 8 kHz | Where the band works. |
  | **Gain** | −24 – +24 dB | 0 dB | The boost or cut. |
  | **Q** | 0.1 – 18 | 0.71 | The width: higher is narrower. |

- **High-pass**, before the bands, removes what is below its cutoff, such as rumble; **Low-pass**,
  after them, removes what is above it, such as hiss. Each is **Disabled** until you turn it on.

  | Control | Range | Default | What it does |
  |---|---|---|---|
  | **Cutoff** | 20 Hz – 20 kHz | 80 Hz (high-pass), 12 kHz (low-pass) | Where the filter starts cutting. |
  | **Rolloff*** | 6 – 48 dB/octave | 12 dB/octave | How steeply it cuts beyond the cutoff, in steps of 6. |

### Feedback

Lets a wire loop back. A wire from a node back into an earlier node in the chain makes a loop,
and the board refuses a loop unless it passes through a **Feedback** node. It passes the sound
through unchanged, just later, so each trip around the loop arrives **Time** later than the one
before.

- **Time (seconds)** — typed in, 0.001 – 10 s (default 0.25 s). Shorter values are raised to
  1 ms. Changing it clears whatever is still travelling around the loop. Very short times make
  the computer work harder.

It has no level control, so put a **Mixer** in the loop and turn its channel down to keep the
repeats from growing. It carries audio only: MIDI cannot loop.

For repeating echoes, wire a track into a **Mixer** and the **Mixer** to the output, then wire
the **Mixer** into a **Feedback** node and the **Feedback** node back into the **Mixer**'s second
channel. That channel's level sets how quickly the echoes fade.

### Flanger

A sweeping, jet-like whoosh. Presets: Jet and Metallic. **Sync**, **Rate**, **Note**, **Feel**,
**Shape** and **Spread** work as in the [chorus](#chorus), with these defaults: Rate 0.25 Hz,
Note 2/1, Shape triangle.

| Control | Range | Default | What it does |
|---|---|---|---|
| **Delay** | 0.1 – 10 ms | 1 ms | A very short time behind the original. |
| **Depth** | 0 – 100 % | 70 % | How far the sweep swings around the delay. |
| **Feedback** | −95 – +95 % | 50 % | Makes the sweep ring: positive values sound hollow and bright, negative ones more metallic. |
| **Mix** | 0 – 100 % | 50 % | How loud the swept copy is against the original. |

### Reverb

Adds a sense of space.

| Control | Range | Default | What it does |
|---|---|---|---|
| **Algorithm*** | room, plate | room | **Room** is dense and natural, **plate** smooth and bright. A change starts the new one silent. |
| **Pre-delay** | 0 – 200 ms | 10 ms | Holds the reverb back a moment after the sound. |
| **Decay** | 0.2 – 20 s | 2 s | How long the reverb takes to die away. |
| **Damping** | 1 – 20 kHz | 8 kHz | Makes high frequencies die sooner: lower it for a darker, softer space. |
| **Mix** | 0 – 100 % | 25 % | How loud the reverb is against the original. |

The picture works like the [delay's](#delay); the reverb's tail is a falling slope after the
spike.

## Instruments

Under **Instruments** in the **+** menu.

### FM Synth

Builds sounds from six tones that bend each other's pitch: bells, electric pianos, brass and
metallic textures. See [The FM synthesizer](fm-synth.md) for its controls.

### Sampler

Plays your own audio files from notes: a recorded instrument across the keyboard, or a drum kit
from a folder of samples. See [The sampler](sampler.md) for how to set it up.

### Subtractive Synth

Turns notes into sound. Wire a MIDI track's output to its
input (the only input a MIDI track can reach) and its output to a mixer or the outputs. Each voice
mixes two oscillators, then a filter, shaped by two envelopes and an LFO. Beside them a noise
chain, off until you raise its **Level**, adds hiss shaped by a filter that follows the note, with
envelopes and an LFO of its own: for breath, chiff or a percussive attack. The sustain pedal holds
notes.

The picture above the controls shows one note as you have set it up: an A above middle C played at
full strength, held, then let go. On the left is the shape of its sound wave; on the right, which
pitches it holds and how loud, brightest where it is loudest. Both share one time line, long
enough to show the envelopes and the release, and redraw as you change a control.

- **Oscillator 1** and **Oscillator 2** — the same controls, labelled **Osc 1** or **Osc 2**:

  | Control | Range | Default | What it does |
  |---|---|---|---|
  | **Wave** | saw, pulse, triangle | saw | The tone. |
  | **Octave** | −3 – +3 | 0 | Shifts by whole octaves. |
  | **Detune** | ±100 cents | 0 (osc 1), 7 cents (osc 2) | Fine pitch; a little thickens the sound. |
  | **Pulse width** | 5 – 95 % | 50 % | The pulse wave's shape. Greyed out unless **Wave** is **pulse**. |
  | **Level** | 0 – 1 | 1 (osc 1), 0.5 (osc 2) | How loud it is in the mix. |

- **Filter** — removes what is above the cutoff. Its strip also holds the filter and amp
  envelopes and **Amp velocity**.

  | Control | Range | Default | What it does |
  |---|---|---|---|
  | **Rolloff*** | 6 – 24 dB/octave | 12 dB/octave | How steeply it cuts above the cutoff, in steps of 6: higher is darker and more pronounced. |
  | **Cutoff** | 20 Hz – 20 kHz | 2 kHz | Where it starts cutting. |
  | **Resonance** | 0.5 – 12 | 0.71 | Makes it ring at the cutoff. Greyed out at **6 dB**, which cannot ring. |
  | **Envelope amount** | ±5 oct | 2 oct | How far the filter envelope moves the cutoff when a note starts. |
  | **Velocity amount** | 0 – 4 oct | 0 oct | How much brighter harder playing is. |

  **Filter envelope** and **Amp envelope** are drawn curves (see
  [Drawing envelopes and key scaling](curves.md)). The filter envelope moves the cutoff, from 0
  to 1 of **Envelope amount**; by default it rises over 5 ms, falls to 0.3 over 0.3 s, holds
  while the key is down, and falls to 0 over 0.3 s once you let go. The amp envelope shapes each
  note's loudness, from −96 dB (silent) to 0 dB; by default it rises over 5 ms, falls to −2 dB
  over 0.2 s, holds, and fades out over 0.25 s. **Amp velocity**, 0 – 1 (default 0.7), sets how
  much louder harder playing is.

- **LFO** — wobbles the sound.

  | Control | Range | Default | What it does |
  |---|---|---|---|
  | **Rate** | 0.01 – 20 Hz | 5 Hz | How fast. |
  | **Shape** | sine, triangle, saw up, saw down, square, sample and hold | sine | How it moves. |
  | **Destination** | pitch, cutoff, amplitude | pitch | What it wobbles. |
  | **Depth** | 0 – 1 | 0 | How far; at 0 it does nothing. |

The noise controls sit in a second row of strips, each under the oscillator-chain strip it
mirrors: **Noise** under **Oscillator 2**, **Noise filter** under **Filter**, and so on. Both rows
scroll together, and Tab runs along the top row, then the bottom.

- **Noise** — the noise source.

  | Control | Range | Default | What it does |
  |---|---|---|---|
  | **Type** | white, pink, brown | white | The colour: **white** is bright hiss, **pink** softer, **brown** a deep rumble. |
  | **Level** | 0 – 1 | 0 | How loud it is in the mix; at 0 the noise is off. |

- **Noise filter** — boosts or cuts the noise around a centre that follows the note's pitch and
  the pitch wheel. Its strip also holds the noise's own filter and amp envelopes and
  **Amp velocity**.

  | Control | Range | Default | What it does |
  |---|---|---|---|
  | **Octave** | ±4 oct | 0 oct | Moves the centre above or below the note. |
  | **Gain** | ±24 dB | 12 dB | How much it boosts (or, below 0, cuts) at the centre. |
  | **Q** | 0.5 – 12 | 1 | How narrow: higher picks out a pitch from the noise. |
  | **Envelope amount** | ±5 oct | 0 oct | How far the noise filter envelope moves the centre. |

  Its **Filter envelope** and **Amp envelope** are drawn curves like the main filter and amp
  envelopes, with the same defaults. Its amp envelope shapes the noise's loudness on its own, so
  it can fade before the tone does or ring on after it; its **Amp velocity**, 0 – 1 (default
  0.7), sets how much louder harder playing makes the noise.
- **Noise LFO** — a second LFO with the same controls and defaults as the **LFO**, for the noise.
  Its **Destination** is **bell frequency** (the noise filter's centre), **bell gain** (its boost)
  or **amplitude**.

- **Bend range**, 0 – 24 st (default 2) — how far the pitch wheel bends, in semitones.
- **Voices**, 1 – 16 (default 8) — how many notes sound at once; a note beyond that takes over the
  quietest or oldest one.
- **Gain**, −48 – +12 dB (default −12 dB) — the output level.

## MIDI Out

Plays a MIDI track on a hardware synth (or another app, through the IAC bus).

- **Adding it** — choose **MIDI Out: <port>** from the track's ≡ menu, or add **MIDI Out** from the
  **+** menu and wire the track to it.
- **Port** — click the node to pick another port. If the port is unplugged its name turns grey and
  notes are dropped until it is back.
- **Latency (ms)** — how long your synth takes to sound a note. Notes are sent that much early, so
  the synth's audio, recorded back on an audio track, lines up with the notes. Remembered on this
  computer for that port, not in the project.

Stop and pause silence the synth. Export doesn't include hardware synths: record them back to audio
first.

---

\* Can only be changed while stopped or paused.
