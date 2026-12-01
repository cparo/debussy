//! [`Fm`]: the built-in polyphonic FM synthesizer (`docs/architecture/instruments.md`
//! "FM Synth", ADR-0177).
//!
//! Each voice runs six sine operators connected by one of 32 algorithms: modulators move their
//! targets' phase, one operator feeds back, and the carriers are summed. Every operator has a
//! drawn envelope in dB, drawn keyboard level and rate curves (ADR-0182), and velocity and LFO
//! sensitivities; a drawn pitch envelope and the shared LFO move every operator's pitch. Voices are
//! summed to mono and written to both output channels.

use std::sync::Arc;

use audio_buffers::Layout;
use dsp::{db_to_gain, note_to_hz};
use midi::Kind;
use modulation::{CurvePlayer, Lfo};
use signal_graph::{Inputs, Node, NodeData, Outputs, Parameter, Port, Ramp};

use crate::curves::BakedCurves;
use crate::error::Error;
use crate::synth::choice;
use crate::voices::{GATE, Pool, SUSTAIN_PEDAL, Sound, Voice};

mod algorithms;
mod note;
mod operator;
mod parameters;

use algorithms::{ALGORITHMS, Algorithm, OPERATORS};
use operator::{FEEDBACK_CYCLES, MODULATION_CYCLES, Operator};
use parameters::{Parameters, SILENT_DB};

pub(crate) use note::{note_curve, render_note};
pub(crate) use parameters::curve_specs;

/// Where the FM synth's curves are in [`BakedCurves`], in the order [`curve_specs`] declares
/// them: the pitch envelope, then operator *i*'s envelope at `OP_ENV + i`; operator *i*'s
/// keyboard level curve at `KEY_LEVEL + i` and its rate curve at `KEY_RATE + i`.
const PITCH_ENV: usize = 0;
const OP_ENV: usize = 1;
const KEY_LEVEL: usize = 0;
const KEY_RATE: usize = OPERATORS;

/// The most voices an FM synth plays at once; the `voices` parameter limits it further.
const VOICES: usize = 16;
/// The pitch range of the LFO at full depth and full sensitivity, in semitones each way.
const LFO_PITCH_SEMITONES: f32 = 12.0;
/// The pitch-bend value at rest, and its half range.
const BEND_CENTRE: f32 = 8192.0;
/// The LFO's random seed, fixed so a render repeats.
const LFO_SEED: u64 = 0xF3_5EED;

/// What stays fixed for a block: the rate and the stepped and per-note settings.
#[derive(Debug, Clone, Copy)]
struct Block {
    sample_rate: f32,
    algorithm: Algorithm,
    fixed: [bool; OPERATORS],
    /// Semitones added to every ratio-mode operator.
    transpose: f32,
    /// The LFO delay, in samples.
    delay: f32,
}

impl Block {
    /// The block's settings from the parameters, at `sample_rate`.
    fn new(p: &Parameters, sample_rate: f32) -> Block {
        let ops = &p.operators;
        Block {
            sample_rate,
            algorithm: ALGORITHMS[p.algorithm_index()],
            fixed: ops.each_ref().map(|op| op.is_fixed()),
            transpose: p.transpose.get().round(),
            delay: p.lfo_delay.get() * sample_rate,
        }
    }

    /// The frame for one sample at `values`, with the LFO at `lfo` (−1 to 1).
    fn frame(&self, v: &Values, lfo: f32) -> Frame {
        let mut multiplier = [0.0; OPERATORS];
        for (i, m) in multiplier.iter_mut().enumerate() {
            let log2 = if self.fixed[i] {
                v.fixed[i]
            } else {
                v.ratio[i]
            };
            *m = (log2 + v.detune[i] / 1_200.0).exp2();
        }
        Frame {
            sample_rate: self.sample_rate,
            algorithm: self.algorithm,
            fixed: self.fixed,
            multiplier,
            level: v.level,
            velocity: v.velocity,
            amp_mod: v.amp_mod,
            feedback: v.feedback * FEEDBACK_CYCLES * 0.5,
            pitch: self.transpose + v.bend,
            lfo_pitch: lfo * v.lfo_pitch * v.sensitivity * LFO_PITCH_SEMITONES,
            tremolo: v.lfo_amp * 0.5 * (1.0 - lfo),
            delay: self.delay,
        }
    }
}

/// The values one sample's [`Frame`] is built from: the ramps' values while running, or the
/// parameters' own for a note preview.
#[derive(Debug, Clone, Copy)]
struct Values {
    /// The pitch bend, in semitones.
    bend: f32,
    /// Per operator: level (dB), detune (cents), ratio (log2), fixed frequency (log2 Hz),
    /// velocity and amp-mod sensitivity.
    level: [f32; OPERATORS],
    detune: [f32; OPERATORS],
    ratio: [f32; OPERATORS],
    fixed: [f32; OPERATORS],
    velocity: [f32; OPERATORS],
    amp_mod: [f32; OPERATORS],
    feedback: f32,
    lfo_pitch: f32,
    lfo_amp: f32,
    sensitivity: f32,
}

impl Values {
    /// The parameters' values as they stand, with no pitch bend.
    fn of(p: &Parameters) -> Values {
        let ops = &p.operators;
        Values {
            bend: 0.0,
            level: ops.each_ref().map(|op| op.level.get()),
            detune: ops.each_ref().map(|op| op.detune.get()),
            ratio: ops.each_ref().map(|op| op.ratio.get().log2()),
            fixed: ops.each_ref().map(|op| op.fixed.get().log2()),
            velocity: ops.each_ref().map(|op| op.velocity.get()),
            amp_mod: ops.each_ref().map(|op| op.amp_mod.get()),
            feedback: p.feedback.get(),
            lfo_pitch: p.lfo_pitch_depth.get(),
            lfo_amp: p.lfo_amp_depth.get(),
            sensitivity: p.pitch_mod_sensitivity.get(),
        }
    }
}

/// What every voice needs for one sample.
#[derive(Debug, Clone, Copy)]
struct Frame {
    sample_rate: f32,
    algorithm: Algorithm,
    fixed: [bool; OPERATORS],
    /// Per operator: its frequency as a multiple of the note's (ratio mode), or in Hz (fixed
    /// mode), detune included.
    multiplier: [f32; OPERATORS],
    level: [f32; OPERATORS],
    velocity: [f32; OPERATORS],
    amp_mod: [f32; OPERATORS],
    /// The feedback path's gain on the sum of the last two outputs, in cycles.
    feedback: f32,
    /// Semitones added to every ratio-mode note: transpose and bend.
    pitch: f32,
    /// Semitones the LFO adds once a voice's delay has passed.
    lfo_pitch: f32,
    /// How far the LFO lowers an operator at full amp-mod sensitivity, 0 to 1, once a voice's
    /// delay has passed.
    tremolo: f32,
    /// The LFO delay, in samples.
    delay: f32,
}

/// How much of the LFO a voice `age` samples into its note gets with a delay of `delay` samples:
/// none for the first half of the delay, rising linearly to all of it at the delay.
fn lfo_fade(age: u32, delay: f32) -> f32 {
    if delay > 0.0 {
        // Ages are counted in samples, exact in `f32` to 2^24 and saturating past it.
        #[allow(clippy::cast_precision_loss)]
        let share = age as f32 / delay;
        (2.0 * share - 1.0).clamp(0.0, 1.0)
    } else {
        1.0
    }
}

/// The FM synth's part of a voice: its operators, their envelopes and the pitch envelope.
#[derive(Debug, Clone)]
struct Tone {
    ops: [Operator; OPERATORS],
    envelopes: [CurvePlayer; OPERATORS],
    pitch: CurvePlayer,
    /// The feedback operator's last two outputs, newest first.
    feedback: [f32; 2],
    /// Whether a note has started since the last reset.
    active: bool,
    /// The algorithm's carriers, a mask as in [`Algorithm::carriers`].
    carriers: u8,
    /// Per operator: the keyboard level offset for the note, in dB.
    key_level: [f32; OPERATORS],
    /// Samples since the note started.
    age: u32,
}

impl Tone {
    fn new() -> Self {
        Tone {
            ops: Default::default(),
            envelopes: Default::default(),
            pitch: CurvePlayer::new(),
            feedback: [0.0; 2],
            active: false,
            carriers: 0,
            key_level: [0.0; OPERATORS],
            age: 0,
        }
    }

    /// A pool of `count` tones at `sample_rate`. Allocates.
    fn pool(count: usize, sample_rate: f32) -> Pool<Tone> {
        Pool::new(count, sample_rate, Tone::new)
    }

    /// Sets the keyboard level offsets and envelope rate scales for `note` from `curves`.
    fn scale_to(&mut self, note: u8, curves: &BakedCurves) {
        let note = f32::from(note);
        for i in 0..OPERATORS {
            self.key_level[i] = curves.keys[KEY_LEVEL + i].value_at(note);
            let rate = curves.keys[KEY_RATE + i].value_at(note).exp2();
            self.envelopes[i].set_rate_scale(rate);
        }
    }

    /// Whether operator `i` is a carrier.
    fn is_carrier(&self, i: usize) -> bool {
        self.carriers & (1 << i) != 0
    }
}

impl Sound for Tone {
    /// Whether the operators' phases restart at the note (`osc key sync`).
    type Start = bool;
    type Context = BakedCurves;

    fn start(&mut self, note: u8, _velocity: f32, sync: bool, c: &BakedCurves) {
        self.scale_to(note, c);
        if sync {
            for op in &mut self.ops {
                op.reset();
            }
            self.feedback = [0.0; 2];
        }
        for (i, env) in self.envelopes.iter_mut().enumerate() {
            env.gate_on(&c.envelopes[OP_ENV + i]);
        }
        self.pitch.gate_on(&c.envelopes[PITCH_ENV]);
        self.active = true;
        self.age = 0;
    }

    fn release(&mut self, c: &BakedCurves) {
        for (i, env) in self.envelopes.iter_mut().enumerate() {
            env.gate_off(&c.envelopes[OP_ENV + i]);
        }
        self.pitch.gate_off(&c.envelopes[PITCH_ENV]);
    }

    fn reset(&mut self, c: &BakedCurves) {
        for op in &mut self.ops {
            op.reset();
        }
        for (i, env) in self.envelopes.iter_mut().enumerate() {
            env.reset(&c.envelopes[OP_ENV + i]);
        }
        self.pitch.reset(&c.envelopes[PITCH_ENV]);
        self.feedback = [0.0; 2];
        self.active = false;
    }

    fn sounding(&self) -> bool {
        self.active
            && (0..OPERATORS).any(|i| {
                let env = &self.envelopes[i];
                self.is_carrier(i) && !(env.is_idle() && env.level() <= SILENT_DB)
            })
    }

    fn level(&self) -> f32 {
        let loudest = (0..OPERATORS)
            .filter(|&i| self.is_carrier(i))
            .map(|i| self.envelopes[i].level())
            .fold(SILENT_DB, f32::max);
        if loudest <= SILENT_DB {
            0.0
        } else {
            db_to_gain(loudest)
        }
    }
}

/// Sets `voice`'s gate, envelope rates and keyboard scaling from the block's settings and
/// `curves`. An envelope at rest rests at its curve's end, so a new note starts from there.
fn configure(voice: &mut Voice<Tone>, block: &Block, curves: &BakedCurves) {
    let rate = block.sample_rate;
    voice.amp.set(GATE[0], GATE[1], GATE[2], GATE[3], rate);
    let tone = &mut voice.sound;
    tone.carriers = block.algorithm.carriers;
    for env in &mut tone.envelopes {
        env.set_sample_rate(rate);
    }
    tone.pitch.set_sample_rate(rate);
    tone.scale_to(voice.note, curves);
}

/// The next sample of `voice`, with its envelopes read from `curves`.
fn render(voice: &mut Voice<Tone>, f: &Frame, curves: &BakedCurves) -> f32 {
    let velocity = voice.velocity;
    let tone = &mut voice.sound;
    tone.age = tone.age.saturating_add(1);
    let fade = lfo_fade(tone.age, f.delay);
    let pitch = tone.pitch.next_value(&curves.envelopes[PITCH_ENV]);
    let note_hz = note_to_hz(f32::from(voice.note) + f.pitch + pitch + f.lfo_pitch * fade);
    let tremolo = f.tremolo * fade;
    let rate = f64::from(f.sample_rate);
    let a = &f.algorithm;
    let mut out = [0.0; OPERATORS];
    for i in (0..OPERATORS).rev() {
        let mut modulation = 0.0;
        for (j, &o) in out.iter().enumerate().skip(i + 1) {
            if a.modulators[i] & (1 << j) != 0 {
                modulation += o;
            }
        }
        modulation *= MODULATION_CYCLES;
        if i == a.feedback.1 {
            modulation += f.feedback * (tone.feedback[0] + tone.feedback[1]);
        }
        let env = tone.envelopes[i].next_value(&curves.envelopes[OP_ENV + i]);
        let db = (env + f.level[i] + tone.key_level[i]).min(0.0);
        let amplitude = if db <= SILENT_DB {
            0.0
        } else {
            db_to_gain(db)
                * (1.0 - f.velocity[i] * (1.0 - velocity))
                * (1.0 - f.amp_mod[i] * tremolo)
        };
        let hz = if f.fixed[i] {
            f.multiplier[i]
        } else {
            note_hz * f.multiplier[i]
        };
        out[i] = tone.ops[i].next(f64::from(hz) / rate, modulation, amplitude);
    }
    tone.feedback = [out[a.feedback.0], tone.feedback[0]];
    (0..OPERATORS)
        .filter(|&i| a.is_carrier(i))
        .map(|i| out[i])
        .sum()
}

/// The ramped values, read once per block and stepped every sample.
struct Ramps {
    bend: Ramp,
    level: [Ramp; OPERATORS],
    detune: [Ramp; OPERATORS],
    ratio: [Ramp; OPERATORS],
    fixed: [Ramp; OPERATORS],
    velocity: [Ramp; OPERATORS],
    amp_mod: [Ramp; OPERATORS],
    feedback: Ramp,
    lfo_pitch: Ramp,
    lfo_amp: Ramp,
    sensitivity: Ramp,
    /// The output gain, linear.
    gain: Ramp,
}

impl Ramps {
    fn new(p: &Parameters, sample_rate: u32) -> Self {
        let v = Values::of(p);
        let ramp = |value: f32| Ramp::new(value, sample_rate);
        let each = |values: [f32; OPERATORS]| values.map(ramp);
        Ramps {
            bend: ramp(0.0),
            level: each(v.level),
            detune: each(v.detune),
            ratio: each(v.ratio),
            fixed: each(v.fixed),
            velocity: each(v.velocity),
            amp_mod: each(v.amp_mod),
            feedback: ramp(v.feedback),
            lfo_pitch: ramp(v.lfo_pitch),
            lfo_amp: ramp(v.lfo_amp),
            sensitivity: ramp(v.sensitivity),
            gain: ramp(db_to_gain(p.gain.get())),
        }
    }

    /// Takes each parameter's reading, once per block.
    fn read(&mut self, p: &Parameters) {
        for (i, op) in p.operators.iter().enumerate() {
            self.level[i].approach(op.level.read());
            self.detune[i].approach(op.detune.read());
            self.ratio[i].approach(op.ratio.read().map(f32::log2));
            self.fixed[i].approach(op.fixed.read().map(f32::log2));
            self.velocity[i].approach(op.velocity.read());
            self.amp_mod[i].approach(op.amp_mod.read());
        }
        self.feedback.approach(p.feedback.read());
        self.lfo_pitch.approach(p.lfo_pitch_depth.read());
        self.lfo_amp.approach(p.lfo_amp_depth.read());
        self.sensitivity.approach(p.pitch_mod_sensitivity.read());
        self.gain.approach(p.gain.read().map(db_to_gain));
    }

    /// The values for the next sample.
    fn next(&mut self) -> Values {
        let each = |ramps: &mut [Ramp; OPERATORS]| ramps.each_mut().map(|r| r.next_value());
        Values {
            bend: self.bend.next_value(),
            level: each(&mut self.level),
            detune: each(&mut self.detune),
            ratio: each(&mut self.ratio),
            fixed: each(&mut self.fixed),
            velocity: each(&mut self.velocity),
            amp_mod: each(&mut self.amp_mod),
            feedback: self.feedback.next_value(),
            lfo_pitch: self.lfo_pitch.next_value(),
            lfo_amp: self.lfo_amp.next_value(),
            sensitivity: self.sensitivity.next_value(),
        }
    }
}

/// Sets the LFO's rate and shape from the parameters.
fn configure_lfo(lfo: &mut Lfo, p: &Parameters) {
    lfo.set_frequency(f64::from(p.lfo_rate.get()));
    lfo.set_shape(p.lfo_shape());
}

/// The running state, made in `prepare`.
struct Running {
    sample_rate: f32,
    pool: Pool<Tone>,
    lfo: Lfo,
    ramps: Ramps,
    /// The pitch-bend position, −1 to 1.
    bend: f32,
}

/// The built-in polyphonic FM synthesizer, kind id `"fm"`: event input 0 (notes, on any
/// channel) and stereo audio output 0. See `docs/architecture/instruments.md` "FM Synth"
/// for its signal flow and parameters.
pub struct Fm {
    parameters: Parameters,
    /// The envelopes and keyboard curves, baked; replaced whole by [`Node::set_data`].
    curves: Arc<BakedCurves>,
    running: Option<Running>,
}

impl Fm {
    /// An FM synth at its defaults. Allocates.
    ///
    /// # Errors
    ///
    /// [`Error::Parameter`] if a parameter cannot be made, which does not happen for the fixed
    /// ranges here.
    pub fn new() -> Result<Self, Error> {
        Ok(Fm {
            parameters: Parameters::new()?,
            curves: Arc::new(BakedCurves::defaults(&curve_specs())),
            running: None,
        })
    }
}

impl Node for Fm {
    fn inputs(&self) -> Vec<Port> {
        vec![Port::event("notes")]
    }

    fn outputs(&self) -> Vec<Port> {
        vec![Port::audio("out", Layout::Stereo)]
    }

    fn parameters(&self) -> Vec<Parameter> {
        self.parameters.all()
    }

    fn prepare(&mut self, sample_rate: u32, _max_frames: usize) {
        let sample_rate = sample_rate.max(1);
        // Sample rates are exact in `f32` well past any audio rate.
        #[allow(clippy::cast_precision_loss)]
        let rate = sample_rate as f32;
        let mut pool = Tone::pool(VOICES, rate);
        let block = Block::new(&self.parameters, rate);
        for voice in pool.voices.iter_mut() {
            configure(voice, &block, &self.curves);
            voice.reset(&self.curves);
        }
        self.running = Some(Running {
            sample_rate: rate,
            pool,
            lfo: Lfo::new(sample_rate, LFO_SEED),
            ramps: Ramps::new(&self.parameters, sample_rate),
            bend: 0.0,
        });
    }

    fn set_data(&mut self, data: NodeData) -> Option<NodeData> {
        match data.downcast::<BakedCurves>() {
            Ok(curves) if curves.fits(1 + OPERATORS, 2 * OPERATORS) => {
                Some(std::mem::replace(&mut self.curves, curves) as NodeData)
            }
            Ok(curves) => Some(curves as NodeData),
            Err(data) => Some(data),
        }
    }

    fn reset(&mut self) {
        if let Some(running) = self.running.as_mut() {
            running.pool.reset(&self.curves);
            running.lfo.reset(0.0);
            running.bend = 0.0;
            running.ramps.bend.set_target_over(0.0, 1);
            running.ramps.bend.next_value();
        }
    }

    fn process(&mut self, inputs: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        let p = &self.parameters;
        let curves: &BakedCurves = &self.curves;
        let Some(running) = self.running.as_mut() else {
            if let Some((left, right)) = outputs.stereo_mut(0) {
                left.fill(0.0);
                right.fill(0.0);
            }
            return;
        };
        let Some((left, right)) = outputs.stereo_mut(0) else {
            return;
        };
        // Read once per block (ADR-0128).
        running.ramps.read(p);
        let block = Block::new(p, running.sample_rate);
        for voice in running.pool.voices.iter_mut() {
            configure(voice, &block, curves);
        }
        configure_lfo(&mut running.lfo, p);
        let bend_range = p.bend_range.get();
        let limit = choice(p.voices.get(), VOICES + 1).max(1);
        let osc_sync = p.osc_key_sync.get() >= 0.5;
        let lfo_sync = p.lfo_key_sync.get() >= 0.5;

        let mut events = inputs.events(0).peekable();
        for n in 0..left.len() {
            // Every event due at this frame, in order, before its sample.
            while let Some(event) = events.next_if(|e| e.frame as usize <= n) {
                match event.message.kind() {
                    Kind::NoteOn { note, velocity } if velocity > 0 => {
                        let velocity = f32::from(velocity) / 127.0;
                        running
                            .pool
                            .note_on(note, velocity, limit, 0.0, false, (osc_sync, curves));
                        if lfo_sync {
                            running.lfo.reset(0.0);
                        }
                    }
                    Kind::NoteOn { note, .. } | Kind::NoteOff { note, .. } => {
                        running.pool.note_off(note, curves);
                    }
                    Kind::ControlChange { controller, value } if controller == SUSTAIN_PEDAL => {
                        running.pool.set_pedal(value >= 64, curves);
                    }
                    Kind::PitchBend { value } => {
                        running.bend =
                            ((f32::from(value) - BEND_CENTRE) / BEND_CENTRE).clamp(-1.0, 1.0);
                    }
                    _ => {}
                }
            }
            let r = &mut running.ramps;
            r.bend.set_target(running.bend * bend_range);
            let frame = block.frame(&r.next(), running.lfo.next_value());
            let gain = r.gain.next_value();
            let mut sum = 0.0;
            for i in 0..running.pool.voices.len() {
                if running.pool.voices[i].is_free() {
                    continue;
                }
                let sample = render(&mut running.pool.voices[i], &frame, curves);
                sum += sample * running.pool.step_fade(i, 0.0, curves);
            }
            let out = sum * gain;
            left[n] = out;
            right[n] = out;
        }
    }
}
