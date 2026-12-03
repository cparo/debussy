# Patents

## Patent policy

A codec or algorithm may be implemented in-house, or used through a crate, only when every patent
covering it has expired or its owners have declared it royalty-free, with that evidence recorded
in an ADR. Otherwise it must be used through a platform SDK that licenses it, or approved by a
human through the `flag-risk` skill (tag `patent`) ([ADR-0023](../adrs/0023-expired-or-royalty-free-patents-may-be-implemented.md)).

The algorithms implemented in-house under this policy, each with its evidence: TPDF dither
([ADR-0025](../adrs/0025-wav-is-built-in-house-and-integer-exports-are.md)), the xorshift64*
noise source seeded by SplitMix64 ([ADR-0035](../adrs/0035-the-dither-noise-source-is-xorshift64-seeded-by.md)),
exact rational polyphase resampling ([ADR-0036](../adrs/0036-sample-rate-conversion-is-exact-rational-polyphase.md)), the radix-2 FFT with
real-input packing and the Hann-windowed STFT ([ADR-0039](../adrs/0039-the-fft-is-radix-2-cooley-tukey-with-real-input.md)), the
intensity-graded waveform trace ([ADR-0064](../adrs/0064-the-intensity-graded-trace-may-be-built-in-house.md)), and the
trapezoidal state-variable and one-pole filters with their bell, shelf, notch and Butterworth
designers, prewarped bilinear transform and log-frequency smoothing
([ADR-0088](../adrs/0088-equalisers-are-built-on-a-trapezoidal-state.md)), and the feed-forward
dynamics processor: peak or RMS detection linked by the louder channel, attack, release and hold
on the level, the two-sided quadratic-knee curve with range and soft ceiling, and the lookahead
delay, without a windowed-peak limiter path
([ADR-0099](../adrs/0099-dynamics-is-one-feed-forward-effect-with-level.md)), and the amplifier:
pre-amp gain and bias, the atan, tanh and hard-clip shapes with a crossfade between them, the
Butterworth DC filter, and 2× or 4× oversampling around the shaper with the polyphase resampler
([ADR-0102](../adrs/0102-the-amplifier-is-a-memoryless-waveshaper-with-pre.md)), and the
delay: whole-frame taps, tempo-synced times, crossfaded tap changes, stereo and ping-pong
feedback, and the low-pass and saturation in the feedback path
([ADR-0112](../adrs/0112-the-delay-reads-whole-frame-taps-from-a-4-second.md)), and the
reverb: the fixed-length eight-line Hadamard feedback delay network with outputs taken before the
matrix, and Dattorro's plate with linear-interpolated modulated allpasses, with no size control and
no crossfade between them
([ADR-0113](../adrs/0113-the-reverb-is-a-fixed-length-feedback-delay.md)), and the LFO: the
phase accumulator, sine, triangle, saw, square and sample-and-hold shapes, offset reads for stereo
spread and tempo-synced periods, without a smooth-random shape
([ADR-0119](../adrs/0119-lfo-shapes-are-sine-triangle-saws-square-and.md)), and the chorus and
flanger: LFO-modulated delays read by 4-point Hermite interpolation, with in-node flanger
feedback and without through-zero flanging
([ADR-0120](../adrs/0120-chorus-and-flanger-are-lfo-modulated-delays-read.md)), and pink noise:
white noise through a cascade of first-order sections with alternating real poles and zeros, one
pole per octave ([ADR-0122](../adrs/0122-pink-noise-is-a-seeded-alternating-pole-zero.md)), and
brown noise: white noise through one leaky integrator with a real pole at 5 Hz
([ADR-0171](../adrs/0171-brown-noise-is-a-seeded-leaky-integrator-with-a-5.md)), and
automation curves: cubic Bézier segments kept functions of time, read by fixed-count bisection,
without split-value steps ([ADR-0123](../adrs/0123-automation-curves-are-cubic-b-zier-segments-kept.md)), and the synthesizer:
MinBLEP-corrected saw and pulse oscillators and a triangle integrated from the MinBLEP square,
without PolyBLEP or hard sync; the ADSR envelope of exponential one-pole segments retriggered from
its current level; voice allocation of a free, then the quietest released, then the oldest held
voice with a fade-out of a stolen voice, without unison, legato or mono note priority; and 12-TET
pitch with ranged pitch bend, velocity scaling and sustain
([ADR-0148](../adrs/0148-the-synth-s-oscillators-use-minblep-with-polyblep.md)), and the synth
low-pass's stopped-only order: a one-pole, one state-variable filter, a state-variable filter then
a one-pole, or two equal-Q state-variable filters in series, changed from rest without a crossfade
([ADR-0168](../adrs/0168-the-synth-s-low-pass-has-a-stopped-only-order-of-6.md)), and the sampler:
varispeed playback of whole in-memory samples stepped by the note's ratio to a root key and read
by 4-point Hermite interpolation, first-match key-range zones without velocity layers or
round-robin, one-shot or gated playback, choke groups faded over 3 ms, and velocity to gain
([ADR-0155](../adrs/0155-the-sampler-s-varispeed-playback-zones-one-shot.md)), and the FM
synthesizer: six sine operators by phase modulation in a fixed table of 32 algorithms, one
self-feedback operator averaged over its last two outputs, ratio or fixed-frequency operators,
four-segment rate/level envelopes linear in dB with fixed segment times, keyboard level and rate
scaling, per-operator velocity sensitivity, and an LFO with a delayed onset and pitch and amplitude
sensitivities, without formant weighting or switched oscillator segments
([ADR-0176](../adrs/0176-the-fm-synthesizer-s-operators-algorithms-feedback.md)), and curve
envelopes: drawn Bézier envelopes with one sustain anchor splitting gate-on and gate-off parts, a
linearly fading offset on early release and retrigger, Bézier keyboard level and rate curves over
note number, and baked piecewise-linear tables, without coincident anchors or sustain loops
([ADR-0182](../adrs/0182-synth-envelopes-and-fm-key-scaling-are-drawn-b.md)), and flushing decayed
values: replacing a sample below a fixed threshold with 0 in recursive state, node inputs and stored
audio, without added noise or offset, processor flush modes or silence detection
([ADR-0196](../adrs/0196-decayed-state-is-flushed-to-zero-in-the-dsp-code.md)), and input
alignment: the capture time of a recorded frame from the latest packet's device timestamp and the frames between,
gaps measured in each stream's own timestamps, silence for missing input and discarding of late input,
without smoothed timestamps, drift correction, test signals or comparison of recorded sound
([ADR-0208](../adrs/0208-recorded-input-is-kept-in-line-by-counting-frames.md)), and timed MIDI
output: a queue in order of due time, a timer and an event that wake one sender thread, waiting messages
sent or discarded on closing, places in the queue kept for messages that end a note, and input times from
a fixed origin, limited by the time of arrival, without clock synchronisation
([ADR-0210](../adrs/0210-windows-midi-goes-through-the-windows-runtime-with.md)).
