# Patent status of the FM synthesizer (six operators, 32 algorithms, rate/level envelopes)

Research note, 2026-11-29. This is not legal advice. It records what primary sources show, so a
reviewer can check it.

## Planned design

A polyphonic FM synthesizer node, "FM Synthesizer", with the internal architecture of the Yamaha
DX7 (1983) as its reference. Software, portable scalar Rust, clean floating point (no emulation of
the hardware's log-sine/exponent tables, integer phase or DAC). Each element as it will be built:

1. **Operators and phase modulation.** Six sine operators per voice. Each has an f64 phase
   accumulator advanced by `f / fs` per sample; output is
   `sin(2π · (phase + m))` times an amplitude, where `m` is the sum of the outputs of the
   operators modulating it (phase modulation, the form of FM used in the DX7).
2. **32 fixed algorithms.** A constant table of 32 topologies, as in the DX7: each entry says,
   for every operator, which operators modulate it, whether it is a carrier (its output is summed
   to the voice output), and which one operator has self-feedback. The user picks one by number.
3. **Self-feedback.** On the feedback operator, the modulation input is the average of its last
   two outputs times a feedback amount (0–1, scaled to at most about π radians), which keeps it
   stable.
4. **Operator frequency.** Either ratio mode, `f = note_hz · ratio · 2^(detune_cents / 1200)` with
   `ratio` in 0.5–32, or fixed mode, `f` = a set frequency in 1 Hz–10 kHz independent of the note.
5. **Rate/level envelopes.** Per operator, a four-segment envelope with times T1–T4 and levels
   L1–L4 in dB (−96 dB = silent). Key-on runs from the current level to L1 over T1, then to L2 over
   T2, then to L3 over T3, and holds at L3; key-off runs to L4 over T4. Each segment is linear in
   dB (exponential in amplitude) and takes its set time regardless of the distance covered.
   A pitch envelope of the same shape has levels in semitones (linear).
6. **Keyboard level scaling.** Per operator: a break-point note; left and right depths 0–48 dB;
   left and right curves, each one of −linear, −exponential, +exponential, +linear. The operator's
   level in dB is offset by the curve evaluated at the distance of the note from the break point.
7. **Keyboard rate scaling.** Per operator, an amount 0–1; the envelope's segment times are
   divided by a factor that grows with note number, so higher notes have faster envelopes.
8. **Velocity sensitivity.** Per operator, an amount 0–1 that scales its output level by note
   velocity.
9. **LFO with delay and sensitivities.** One LFO per node (the existing `modulation::Lfo` shapes:
   triangle, saw down, saw up, square, sine, sample-and-hold), with a rate, a delay after key-on
   before it fades in, optional key sync (restart on note-on), a pitch depth scaled by a pitch-mod
   sensitivity, and an amplitude depth applied to each operator by its own amp-mod sensitivity.
10. **Voices.** The existing voice pool (`voices::Pool`, cleared in
    `docs/research/synth-patents.md`, element 4) unchanged: free voice first, then quietest
    releasing, then oldest; ~3 ms steal fade; CC 64 sustain; pitch bend by a range in semitones;
    optional oscillator key sync (reset operator phases on note-on).

Voices are summed to mono and written to both channels of a stereo output.

## Summary

Stage 1 (evidence gathering) and stage 2 (claim analysis of the two in-force candidates). Neither
in-force candidate reads on the design: US8927847B2 claims a formant generator that weights
harmonic signals by their spectral proximity to a formant frequency, and US10262646B2 claims a
waveform concatenated by a switcher from source oscillators; the design has neither (Claim
analysis). The search tools available could fetch individual Google Patents pages but not run
Google Patents, USPTO or Espacenet queries (see Search log), so "no candidate found" below means
"not surfaced by the web searches listed", not an exhaustive database search. A human should
repeat the element queries in Google Patents (CPC G10H 7/08, G10H 7/002, G10H 2250/) before the
note is relied on.

| Element | Stage 1 finding | Stage 2 verdict | Confidence |
|---|---|---|---|
| 1. Operators, phase modulation | Core patents US4018121A (Stanford) and US4249447A (Yamaha) are expired. Three later patents touch FM or oscillators by title or abstract and have a term that may run: candidates 1 to 3. | Candidate 1: Does not read. Candidate 2: Does not read. Candidate 3 lapsed (not analysed). | Medium (claims read; see Open uncertainties on quoting) |
| 2. 32 algorithms table | US4554857A (Yamaha, user-selectable operator connections) expired 2003. No later candidate found. | No in-force candidate | Low to medium (search gap) |
| 3. Self-feedback, two-sample average | The averaging ("anti-hunting") is described in US4554857A (per a secondary source); expired. No later candidate found. | No in-force candidate (candidates 1 and 2 claim no feedback) | Low to medium |
| 4. Ratio and fixed frequency | No patent found; only manuals. US5033352A (per-operator ratio) expired 2009. | No in-force candidate claims it alone; within candidate 1 the integer-ratio case still lacks the formant element | Low |
| 5. Rate/level envelopes | No patent found for the DX7 envelope itself. Older envelope patents expired. | No in-force candidate | Low |
| 6. Keyboard level scaling | US4957032A, US4854209A, JPS637394B2 expired. No later candidate found. | No in-force candidate | Low to medium |
| 7. Keyboard rate scaling | US4344347A expired 2000. No later candidate found. | No in-force candidate | Low |
| 8. Velocity sensitivity | US5033352A expired 2009. No later candidate found. | No in-force candidate | Low |
| 9. LFO delay and sensitivities | No patent found; only manuals. LFO shapes cleared by ADR-0119. | No in-force candidate | Low |
| 10. Voices | Cleared in `docs/research/synth-patents.md`; not researched. | Oscillator key sync: candidate 2 Does not read (no switcher divisions, no concatenation) | n/a |

## Prior art

Dates are as the cited page prints them. "Unverified" marks a fact seen only in a search summary or
a citing page. Patent pages were read through the Google Patents HTML text, which truncates; claims
were not read.

- **Element 1 (FM by sine operators, phase modulation).**
  Chowning, "The Synthesis of Complex Audio Spectra by Means of Frequency Modulation", Journal of
  the Audio Engineering Society 21(7), pp. 526-534, 1973 (unverified: citation from a search
  summary; the [Michigan PDF](https://web.eecs.umich.edu/~fessler/course/100/misc/chowning-73-tso.pdf)
  is a scan with no extractable text). US4018121A, Stanford (inventor Chowning), priority
  1974-03-26, filed 1975-05-02, granted 1977-04-19
  ([Google Patents](https://patents.google.com/patent/US4018121A/en)). A search summary notes that
  Yamaha's implementation is phase modulation; Chowning's own claim wording was not read.
  US4249447A, Nippon Gakki (Yamaha), inventor Tomisawa, priority 1978-06-30, granted 1981-02-10:
  the output of a waveform memory times a parameter beta is added to the memory's input address
  ([Google Patents](https://patents.google.com/patent/US4249447A/en)). Ken Shirriff's DX7 analysis
  ([righto.com](https://www.righto.com/2021/12/yamaha-dx7-chip-reverse-engineering.html)) names
  US4554857 for the operator construction (phase modulation of the angle), and a DX7 technical
  article ([ajxs.me](https://ajxs.me/blog/Yamaha_DX7_Technical_Analysis.html)) cites US4249447 for
  feedback synthesis. Neither secondary source opened by me states more than that.
- **Element 2 (fixed table of algorithms, one chosen by number).** US4554857A, Nippon Gakki,
  inventor Nishimoto, priority 1982-06-04, filed 1983-05-31, granted 1985-11-26; abstract: units
  perform an FM operation and a setting section chooses how they are connected
  ([Google Patents](https://patents.google.com/patent/US4554857A/en)). A forum post says its chart
  shows algorithms close to the DX7's ([vgmrips](https://vgmrips.net/forum/viewtopic.php?p=8446);
  unverified, forum). US5698806A (Yamaha, priority 1995-06-02) adds user editing of the algorithm
  ([Google Patents](https://patents.google.com/patent/US5698806A/en)). The 32 tabulated DX7
  algorithms themselves: Yamaha DX7 and DX9 service manual on
  [archive.org](https://archive.org/download/synthmanual-yamaha-dx-7-and-dx-9-service-manual/yamahadx-7anddx-9servicemanual.pdf)
  (PDF metadata creation date 1999-04-24, a scan of the manual; its date of issue is not shown, and
  I could not read its text).
- **Element 3 (self-feedback, average of the last two outputs).** The righto.com page above says
  US4554857 contains an "anti-hunting" feature averaging the previous two self-feedback values
  (secondary source; I did not read the patent's text). US5033352A, Yamaha (inventors Kellogg),
  priority 1989-01-19: operators with feedback loops whose amount varies with key touch
  ([Google Patents](https://patents.google.com/patent/US5033352A/en)). A Native Instruments forum
  thread describes averaging the current and previous sample in a DX7-style feedback path
  ([thread](https://community.native-instruments.com/discussion/40317/phase-modulation-feedback-averaging-yiehaa);
  undated community post, unverified).
- **Element 4 (ratio and fixed-frequency operators, detune).** US5033352A (above): frequency-number
  data common to all operators with a ratio per operator. Fixed mode: Yamaha TX802 manual
  ([manualslib](https://www.manualslib.com/manual/1155768/Yamaha-Tx-802.html?page=27)), undated,
  not cited as prior art. No dated source found for fixed-frequency mode.
- **Element 5 (rate/level envelopes, pitch envelope).** Yamaha DX1 and DX9 manuals describe four
  levels and four rates ([DX1](https://www.manualslib.com/manual/1167572/Yamaha-Dx1.html?page=24),
  [DX9](https://www.manualslib.com/manual/1183925/Yamaha-Dx9.html?page=16)); undated. The ajxs.me
  article says the DX7's envelope value is a Q8 fixed-point base-2 logarithmic gain
  (secondary source). No dated primary source or patent for the DX7 rate/level envelope found.
  Older envelope generator patents, none of them the DX7's: US4344347A (individual inventor
  Faulkner, priority 1980-03-26, [Google Patents](https://patents.google.com/patent/US4344347A/en)),
  US4185532 and RE32726 (exponential envelopes from a counter; seen only as search-result titles).
- **Element 6 (keyboard level scaling: break point, depths, four curves).** Yamaha DX1 manual
  ([manualslib](https://www.manualslib.com/manual/1167572/Yamaha-Dx1.html?page=26)); undated.
  US4957032A, Yamaha, priority 1986-11-28: break point register, left depth, user-set curves
  ([Google Patents](https://patents.google.com/patent/US4957032))
  (break-point and depth detail from a search summary, unverified). US4854209A, Casio, priority
  1987-06-04: key scaling by interpolation between at least three set key numbers
  ([Google Patents](https://patents.google.com/patent/US4854209)). JPS637394B2, Yamaha, priority
  1981-10-15: attack and first-decay target levels depend on key pitch
  ([Google Patents](https://patents.google.com/patent/JPS637394B2/en)). The DX7 itself is dated
  1983 in the design preamble; I did not find a dated DX7 manual.
- **Element 7 (keyboard rate scaling).** Yamaha DX9 manual: operator envelope rate gets shorter as
  note frequency rises ([manualslib](https://www.manualslib.com/manual/1183925/Yamaha-Dx9.html?page=16),
  undated). US4344347A (above): envelope time constants scale with the note's pitch, priority
  1980-03-26.
- **Element 8 (velocity sensitivity per operator).** US5033352A (above): a velocity curve, and
  operator output level multiplied by velocity-derived data (as relayed by a search summary of the
  patent, unverified). Yamaha TX802 manual: each operator velocity sensitive
  ([manualslib](https://www.manualslib.com/manual/1155768/Yamaha-Tx-802.html?page=27)), undated.
- **Element 9 (LFO delay, pitch and amplitude sensitivity).** Roland JV-80 manual (delay between key
  on and the start of the LFO; [manualslib](https://www.manualslib.com/manual/1098993/Roland-Jv-80.html?page=96))
  and Korg Trinity manual ([manualslib](https://www.manualslib.com/manual/1584566/Korg-Trinity.html?page=25))
  describe an LFO delay; both undated. No patent and no dated source for the delayed-onset LFO
  found. Shapes: cleared by ADR-0119 (`docs/research/modulation-patents.md`).
- **Element 10.** Cleared in `docs/research/synth-patents.md`, element 4; not researched.

## Candidates

Patents that might cover an element of the design and might still be in force. Status is filled
in by a human from Google Patents or USPTO Patent Center.

| # | Patent | Assignee | Priority / filing | Est. term end | Element it may touch | Link | Status |
|---|---|---|---|---|---|---|---|
| 1 | US8927847B2, Glitch-free frequency modulation synthesis of sounds (inventor Chafe; abstract: formant from two harmonic phase signals, each frequency modulated, derived from a master phase signal). Claims not read. | Board of Trustees of the Leland Stanford Junior University | 2013-06-11 (provisional) / 2014-06-10; granted 2015-01-06 | 2034-06-10 (Google; term adjustment not seen) | 1 (marginal: FM synthesis in the title; the claimed formant method is not a fixed-algorithm operator FM) | [GP](https://patents.google.com/patent/US8927847B2/en) | In force |
| 2 | US10262646B2, Multi-source switched sequence oscillator waveform compositing system (abstract and claims as summarised by the fetch tool: segments of several source oscillators concatenated under a master clock, with optional hard-sync reset per segment; the page lists it as citing US4249447). Claims not read whole. | Media Overkill LLC | 2017-01-09 / 2018-01-09; granted 2019-04-16 | 2038-01-09 (Google says 2038; exact day not seen) | 1 and 10 (marginal: oscillator phase handling and key-sync reset; the design composites nothing) | [GP](https://patents.google.com/patent/US10262646B2/en) | In force |
| 3 | US7470849B2, Waveform generation for FM synthesis (abstract: a waveform built from segments of a stored prototype waveform; independent claim 1 as summarised: a segment modification matrix). Claims not read whole. | VIA Telecom Co., Ltd. (current listed assignee Intel Corp) | 2005-10-04 / 2006-10-04; granted 2008-12-30 | 2026-12-01 (Google estimate; two days after the date of this note); Google also says it lapsed for unpaid fees on 2021-02-01 | 1 (marginal: "FM synthesis" in the title; the design computes sine operators, not prototype segments) | [GP](https://patents.google.com/patent/US7470849B2/en) | Lapsed (fees) |

Statuses checked by Chris Paro on 2026-11-29: candidates 1 and 2 are in force; candidate 3 (US7470849B2) has lapsed for unpaid fees. The four unopened Yamaha citers of US4554857A (US6326537B1, US6509519B2, US6756532B2, USRE41757E1) are expired by term, and US6756532B2 also lapsed early for unpaid fees.

Status values: **In force**, **Lapsed (fees)**, **Expired (term)**, **Abandoned**, **Invalidated**,
**Not found**. Record who checked and when, under the table.

Expired by term (filing date + 20 years, plus any printed term adjustment, is in the past), listed
for completeness and needing no check. Expiry dates are as Google Patents prints them (it states
they are assumptions, not legal conclusions); for patents filed before mid-1995 Google applied
grant or filing date as it chose.

- [US4018121A](https://patents.google.com/patent/US4018121A/en), Stanford (Chowning), filed
  1975-05-02, expiry 1994-04-19. FM synthesis (element 1).
- [US4249447A](https://patents.google.com/patent/US4249447A/en), Nippon Gakki, filed 1979-06-27,
  expiry 1999-06-27. Address modulation of a waveform memory (element 1, 3).
- [US4246823A](https://patents.google.com/patent/US4246823A/en), Nippon Gakki, filed 1978-10-30,
  expiry 1998-10-30. Interpolated waveshape memory (element 1, sine table).
- [US4554857A](https://patents.google.com/patent/US4554857A/en), Nippon Gakki, filed 1983-05-31,
  expiry 2003-05-31. Selectable operator connections, feedback (elements 2, 3).
- [US4813326A](https://patents.google.com/patent/US4813326A/en), Yamaha, filed 1987-08-18, expiry
  2006-03-21. FM/AM with waveshape table modified by gating and shifting (element 1).
- [US4566364A](https://patents.google.com/patent/US4566364A/en), Nippon Gakki, filed 1984-06-12,
  expiry 2004-06-12. Waveshape weights by key scaling (element 6, loosely).
- [US4957032A](https://patents.google.com/patent/US4957032), Yamaha, filed 1987-11-24, expiry
  2007-11-24. Variable key scaling (element 6).
- [US4854209A](https://patents.google.com/patent/US4854209), Casio, filed 1988-05-31, expiry
  2008-05-31. Key scaling by interpolation (element 6).
- [JPS637394B2](https://patents.google.com/patent/JPS637394B2/en), Yamaha, filed 1981-10-15,
  listed Expired by Google (no expiry date printed; 20 years from filing is 2001-10-15). Key
  scaling of envelope levels, envelope dump (elements 5, 6).
- [US4344347A](https://patents.google.com/patent/US4344347A/en), individual (Faulkner), filed
  1980-03-26, expiry 2000-03-26. Envelope time constants scale with pitch (elements 5, 7).
- [US5033352A](https://patents.google.com/patent/US5033352A/en), Yamaha, filed 1990-07-20,
  priority 1989-01-19, expiry 2009-01-19. Per-operator ratio, feedback by touch, velocity
  (elements 3, 4, 8).
- [US5243124A](https://patents.google.com/patent/US5243124A/en), Sierra Semiconductor Canada,
  filed 1992-03-19, expiry 2012-03-19. Software FM with the modulation delayed one sample
  (element 1).
- [US5581045A](https://patents.google.com/patent/US5581045A/en), ESS Technology, filed 1994-09-13,
  expiry 2014-09-13. Four-operator routing (element 2).
- [US5644098A](https://patents.google.com/patent/US5644098A/en), Crystal Semiconductor, filed
  1995-06-30, expiry 2015-06-30. Multioperator FM with envelope (elements 1, 2).
- [US5719345A](https://patents.google.com/patent/US5719345A/en), OPTi, filed 1995-11-13, expiry
  2015-11-13. FM feeding back phase instead of the tone (elements 1, 3).
- [US5900570A](https://patents.google.com/patent/US5900570A/en), Creative Technology (Rossum),
  filed 1995-04-07, expiry 2016-05-04. FM with a filter in the modulation path, self-modulation
  (elements 1, 3).
- [US5744741A](https://patents.google.com/patent/US5744741A/en), Yamaha, filed 1996-01-11, expiry
  2016-01-11. Software DSP sections; the search summary said it stores self-feedback data (element 3).
- [US5698806A](https://patents.google.com/patent/US5698806A/en), Yamaha, filed 1996-05-29, expiry
  2016-05-29. User-edited algorithm in a computerized source (element 2).
- [US6011448A](https://patents.google.com/patent/US6011448A/en), IBM, filed 1997-10-14, expiry
  2017-10-14 (also lapsed 2008 for fees). FM by CORDIC and shifts (element 1).
- [US6051772A](https://patents.google.com/patent/US6051772A/en), Aureal Semiconductor, filed
  1997-07-15, expiry 2017-07-15. Emulating an FM chip in software (element 1).
- [US6410838B1](https://patents.google.com/patent/US6410838B1/en), Yamaha, filed 2000-12-08,
  expiry 2020-12-08. Nonlinear feedback phase synthesis (element 1, 3 by analogy).

Not listed as a patent: US20070107586A1 (Luminant Tech, harmonic-group wavetables), listed
abandoned in 2008 on its Google page.

## Claim analysis

Stage 2, 2026-11-29. Claims were read from the Google Patents HTML text of each patent (USPTO full
text, not OCR) through a fetch tool that quotes at most about 125 characters at a time. Text in
quotation marks below is what the tool returned as verbatim; text in square brackets is the
tool's paraphrase where it would not quote, and has not been checked against the patent PDF.

### Candidate 1: US8927847B2 (Stanford), priority 2013-06-11

Independent claims: 1 (method), 12 (storage medium), 23 (system), 28 (apparatus). Claims 12, 23
and 28 have the same body as claim 1 after their preambles (claim 28 recites "a master phase
generator" and "a formant generator" for the first two steps). Claim 1, element by element:

| # | Claim element | Planned design |
|---|---|---|
| a | "A method of synthesizing sound, comprising:" "at a computer-based sound synthesizer system including one or more processors" [and memory storing programs] | Met: software synthesizer node. |
| b | "generating a master phase signal, wherein the master phase signal varies in time at a modulation frequency" | Arguably met only loosely: each operator has its own phase accumulator (element 1); there is no single master phase from which the others are derived. |
| c | "generating one or more time-varying formants, each at a respective time-varying formant frequency" | Not met: the design has no formant or formant frequency; carriers are summed (element 2). |
| d | "generating a first harmonic phase signal having a first harmonic number in relation to the modulation frequency," "wherein the first harmonic phase signal is generated in proportion to the master phase signal" "modulo a factor corresponding to the first harmonic number;" | Not met as built: operator phases advance independently by `f / fs` (elements 1, 4). With integer ratios and key sync (element 10) an operator's phase equals ratio × fundamental phase modulo 1, which a claimant might call this; it is not how the design derives it. |
| e | "generating a first harmonic sound signal based on the first harmonic phase signal," "wherein the first harmonic sound signal has a spectral peak centered substantially at a frequency" "of the first harmonic phase signal;" | Partly: an unmodulated sine operator peaks at its frequency; a modulated one need not. |
| f | Second harmonic phase signal and second harmonic sound signal, worded as d and e with "second harmonic number". | As d and e. |
| g | "generating the time-varying formant at the time-varying formant frequency by generating a time-varying combination" "of the first harmonic sound signal and the second harmonic sound signal," "wherein the combination weights the first harmonic sound signal in accordance with a spectral proximity" "of the frequency the first harmonic phase signal to the formant frequency, and weights the second harmonic sound signal" "in accordance with a spectral proximity of the frequency of the second harmonic phase signal to the formant frequency." | Not met: carrier outputs are summed with weights from envelopes, keyboard level scaling, velocity and amp-mod LFO (elements 2, 5, 6, 8, 9), none of which depends on a frequency's proximity to a formant frequency. |

**Verdict: Does not read.** Missing elements: c and g (no formant; no weighting by "spectral
proximity ... to the formant frequency"). The same elements are missing from claims 12, 23 and 28.
Prior art in this note predating the 2013-06-11 priority: Chowning 1973, US4018121A, US4249447A,
US4554857A (FM synthesis generally). None of them is shown in this note to disclose the claimed
formant weighting, so they do not bear on validity here; the verdict rests on non-infringement.

### Candidate 2: US10262646B2 (Media Overkill), priority 2017-01-09

Independent claims: 1 (medium), 2 (system), 3 (method); claim 4 depends on 3 ("The method of
claim 3 wherein the frequency is less than 20 Hz."). Claim 3 is the broadest, element by element:

| # | Claim element | Planned design |
|---|---|---|
| a | "A method for generating a phase coherent concatenated waveform, the generation comprising:" | Not met: the voice output is a sum of carriers (element 2), not a concatenation of waveform segments. |
| b | "receiving performance data;" | Met: MIDI notes, velocity, pitch bend, CC 64 (elements 8, 10). |
| c | "setting properties of at least two source oscillators;" | Met: six operators with frequency and level (elements 1, 4). |
| d | "setting a number of switcher divisions corresponding to the number of source oscillators;" | Not met: the design has no switcher and no divisions. |
| e | "synchronously clocking the oscillators and switcher rate such that they are coupled in both phase and frequency;" | Not met for the switcher (there is none). Ratio mode couples operator frequencies to the note and optional key sync zeroes operator phases on note-on (elements 4, 10), but nothing is clocked with a switcher. |
| f | "selecting sample frames from the source oscillators; and," | Not met in the claimed sense: every operator is computed and contributes on every sample; no frames are selected from one oscillator in turn. |
| g | "outputting a phase coherent concatenated waveform." | Not met: summed output, as in a. |

Claims 1 and 2 add, among others, "setting a switch compositor with at least two switcher
divisions;", "setting phase positions for each switcher division;", "starting a master pitch
clock that is synchronized with both the source oscillators and the switch compositor at a rate,"
[based on the performance data], and "traversing each respective switcher division at the rate set
by the master pitch clock;" (claim 2 in the "set ... / traverse ..." form). None is met: the
design has no switch compositor.

**Verdict: Does not read.** Decisive missing element: "setting a number of switcher divisions
corresponding to the number of source oscillators;" (claim 3; "switch compositor" in claims 1 and
2), with "concatenated waveform" also unmet. Oscillator key sync (element 10) touches only the
phase-coupling part of element e and cannot complete any claim alone. Prior art in this note
predating the 2017-01-09 priority: US4249447A (which the patent cites) and the other FM patents
above; none is shown here to disclose switched concatenation, so they do not bear on validity.

## Search log

All dates 2026-11-29. "Summary" means the web-search tool returned a short summary and links, not a
result list I could page.

| Database | Query | Date | Hits | Result |
|---|---|---|---|---|
| Google Patents (page fetch) | US4018121A, US4249447A, US4246823A, US4554857A, US6011448A, US7470849B2, US6051772A, US5644098A, US5581045A, US5744741A, US5719345A, US5698806A, US8927847B2, US4566364A, US4344347A, US4813326A, US5900570A, US10262646B2, US6410838B1, US20070107586A1, US5243124A, US5033352A, US4854209, US4957032, JPS637394B2 | 2026-11-29 | 25 pages | Bibliographic data used above; claims not read; pages truncate at 100000 characters |
| Google Patents (citation lists) | "Cited By" of US4018121A (offset 100000), US4249447A (offset 100000), US4554857A (offset 100000) | 2026-11-29 | 3 | US4249447A: only post-2000 citers are US6410838B1 and US10262646B2. US4018121A: post-2000 citers are mostly unrelated (Stanford sonification, Outland Research, Google, Immersion), plus US6011448A and US6091269B1 (Creative, not opened). US4554857A: 43 citers; the ones published after 2000 are US6326537B1, US6509519B2, US6756532B2 and USRE41757E1 (all Yamaha, publication 2001-2010). None opened; their priority dates were not seen, so they are not ruled out by term (see Open uncertainties) |
| Web search | DX7 feedback operator patent Yamaha "feedback" FM tone generator average of two previous outputs US4554857 | 2026-11-29 | summary | Led to US4554857 and the righto.com pages |
| Web search | Yamaha patent envelope generator rate level segments "key scaling" OR "level scaling" break point FM tone generator Nippon Gakki 1980s | 2026-11-29 | summary | JPS637394B2, US4854209 (Casio) |
| Web search | patent software FM synthesis operator algorithm table feedback operator envelope key scaling Yamaha 2008..2022 granted | 2026-11-29 | summary | US6011448; no 2008+ Yamaha FM patent |
| Web search | Casio patent key scaling data interpolator reference keys envelope level electronic musical instrument | 2026-11-29 | summary | US4854209, US4957032 |
| Web search | FM synthesis software plugin patent "frequency modulation" operators carrier modulator algorithm granted 2015 2018 2020 musical instrument | 2026-11-29 | extended summary | US5596159 (already expired, in synth-patents.md), US7470849, US6051772, US5644098, US5581045 |
| Web search | Yamaha patent tone generator "envelope" "rate" "level" four segments logarithmic envelope generator FM DX7 US4616546 OR US4686889 OR US4658690 | 2026-11-29 | summary | Numbers in the query (supplied unverified) not found; only manuals |
| Web search | Yamaha patent FM-X OR "reface DX" OR Montage FM tone generator operators algorithm feedback patent US | 2026-11-29 | summary | No FM-X patent found |
| Web search | Korg opsix OR "volca fm" OR "Native Instruments FM8" patent FM synthesis operator modulation | 2026-11-29 | summary | No patent found |
| Web search | patent low frequency oscillator delay onset fade-in vibrato delay electronic musical instrument key-on LFO delay Yamaha Roland Casio | 2026-11-29 | summary | Manuals only, no patent |
| Web search | patent self-feedback phase modulation oscillator stability averaging previous output samples feedback FM synthesizer digital | 2026-11-29 | summary | US5744741, US5719345, US5399998 (frequency averaging of an FM modulator, not opened) |
| Web search | patent "FM synthesis" musical tone generating apparatus operators phase modulation Yamaha Corporation granted 2010 2012 2014 2016 US B2 | 2026-11-29 | extended summary | US8927847B2, US4813326A, US5900570A |
| Web search | patents.google.com envelope generator "key scaling" "rate scaling" FM operator software synthesizer patent after 2005 | 2026-11-29 | summary | US4344347, US4566364 |
| Web search | patent keyboard level scaling break point left right curve depth exponential linear envelope level electronic musical instrument Yamaha | 2026-11-29 | summary | US4957032, manuals |
| Web search | patent envelope generator segments each time independent of level difference logarithmic level "rate" DX7 Yamaha envelope "EG" ... 1982 1983 | 2026-11-29 | summary | Manuals; DX7 rates depend on level difference (see Open uncertainties) |
| Web search | Yamaha patent tone generator "frequency modulation" operator waveform "feedback" 2015 OR 2016 OR 2017 OR 2018 ... | 2026-11-29 | extended summary | US5033352 and older; none 2015-2018 |
| Web search | patent velocity sensitivity per operator output level FM tone generator touch response ... | 2026-11-29 | summary | US5033352 |
| Web search | patent fixed frequency operator FM synthesis operator frequency independent of key ratio mode ... | 2026-11-29 | summary | No patent, manuals only |
| Web search | Roland Corporation patent musical sound generation "frequency modulation" operator algorithm software synthesizer 2018 2020 2022 | 2026-11-29 | summary | No Roland FM patent found |
| Web search | Korg Inc patent "FM" operator tone generator "algorithm" ... 2019 2021 | 2026-11-29 | summary | Only US5756919A (Korg, filed 1994, not opened; expired by term by arithmetic, not listed above as checked) |
| Web search | patent envelope generator "time" segment "linear in decibels" OR "exponential in amplitude" multi-segment ... 2010..2023 | 2026-11-29 | summary | Only pre-2000 patents |
| Web search | Chowning ... JAES 1973 21(7) 526-534 | 2026-11-29 | summary | Citation confirmed by summary only |
| Google Patents (page fetch, stage 2) | US8927847B2 claims (offsets 0, 96000, 100000) | 2026-11-29 | 28 claims | Independent claims 1, 12, 23, 28 read; dependency of the rest recorded; source for Claim analysis |
| Google Patents (page fetch, stage 2) | US10262646B2 claims | 2026-11-29 | 4 claims | Independent claims 1, 2, 3 and dependent 4 read; parts of 1 and 2 paraphrased by the tool; 4th-year maintenance fee paid 2022-10-16 (small entity) |
| FreePatentsOnline (page fetch, stage 2) | 8927847, 10262646 | 2026-11-29 | 0 | HTTP 403 |

Refused or failed: Google Patents search page (`patents.google.com/?q=...&assignee=Yamaha&after=priority:20050101`)
returned only the page heading, so no Google Patents query could be run; USPTO Patent Center and
Espacenet were not queried (no fetchable search interface tried). The Michigan PDF of Chowning 1973
and the archive.org DX7 service manual PDF returned image-only scans with no readable text.
Patents US4616546, US4686889 and US4658690, named in the request as examples, were not found in
any source and are not in this note.

## Open uncertainties

- **Search coverage.** No Google Patents, USPTO or Espacenet query could be run (Search log). The
  absence of candidates for elements 2 to 9 reflects web-search coverage only. A human should run
  CPC G10H 7/08 and G10H 2250/ queries limited to priority 2003 onward, and assignee queries for
  Yamaha, Korg, Roland, Native Instruments, Arturia and Casio.
- **Yamaha FM-X (2016).** Yamaha's pages say the FM-X engine was built for the 2016 Montage; I found
  no patent for it, and a patent filed 2014-2017 would run to 2034-2037. Not excluded.
- **DX7 envelope behaviour.** A search summary of the DX7 manual says the DX7's real rate of change
  depends on the level difference (faster when rising, slower when falling). The Planned design
  instead gives each segment a set time regardless of distance. If that difference holds, the design
  departs from the DX7 here; whether it matters for claims is unknown until a DX7 envelope patent
  is found. The DX7's envelope patent itself was not identified.
- **Dated prior art for elements 4 to 9.** I have manuals but no dated source earlier than the DX7
  (1983) for fixed-frequency mode, keyboard rate scaling, velocity per operator and delayed LFO
  onset; the manuals are undated.
- **Feedback averaging.** That US4554857 contains the two-sample average rests on secondary sources
  (righto.com, ajxs.me). The patent's text was not read.
- **Unopened Yamaha citers of US4554857A.** US6326537B1, US6509519B2, US6756532B2 and
  USRE41757E1 (the reissue of US5981860A) cite the algorithm patent and may have terms to 2020 or
  later. Their claims and dates were not read; a human should open them first.
- **Candidate 3.** Google's term end (2026-12-01) is two days after this note, but the patent
  lapsed in 2021. A human should confirm the lapse on Patent Center.
- **Claim text not checked against the PDFs.** The stage 2 quotations came through a fetch tool
  limited to short quotes; a few phrases in US10262646B2 claims 1 and 2 are its paraphrase (in
  square brackets). Neither verdict turns on a paraphrased phrase, but a human should check the
  quoted elements against the granted PDFs or Patent Center before relying on them.
- **Candidate 1, element d.** With integer ratios and key sync, an operator's phase equals
  ratio × fundamental phase modulo 1, which is close to the claimed "harmonic phase signal ...
  in proportion to the master phase signal modulo a factor". The verdict does not depend on it
  (the formant weighting is absent), but a future change that weighted carriers by their
  closeness to a target frequency (a formant or "spectral tilt" control) would need a new reading
  of claim 1.
- **Candidate 2 and future work.** A design change that switched between oscillators in sequence
  within a cycle (for example a "wave sequencing" or segment-switching operator) would need a new
  reading of US10262646B2; the current design has no switcher.
- **US5756919A (Korg, "pseudo-sinusoidal wave operator")** and **US5399998 (digital FM modulator)**
  appeared only in lists; not opened. From their dates in citation lists (1998 grant, 1994 filing
  for the first), the first would have expired by term; this is my arithmetic, not a Google status.
