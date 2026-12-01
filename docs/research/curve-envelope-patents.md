# Patent status of drawn Bézier curve envelopes (sustain split, glide offset, Bézier key-scaling curves, baked piecewise-linear evaluation)

Research note, 2026-12-01. This is not legal advice. It records what primary sources show, so a
reviewer can check it. Builds on `docs/research/automation-curve-patents.md` (Bézier curve data,
the function-of-x validity rule, US7496416B2) and `docs/research/fm-synth-patents.md`
(rate/level envelopes, keyboard level and rate scaling).

## Planned design

A software synthesizer inside a DAW (Subtractive Synth: amp, filter, noise amp and noise filter
envelopes; FM Synth: six operator envelopes, one pitch envelope, and per-operator keyboard
scaling). The fixed-stage envelopes (ADSR on the Subtractive Synth, four-rate/four-level on the
FM Synth) and the FM Synth's keyboard level/rate scaling (break point, depths, curve types,
rate scaling amount) are replaced by curves the user draws.

1. **Curve data.** A curve is a sequence of anchors (x: `f64`; value in the curve's unit), each
   with an in-handle and an out-handle stored as (delta x, delta value) offsets. Consecutive
   anchors form cubic Bézier segments (P0 = anchor i, P1 = anchor i + out-handle,
   P2 = anchor i+1 + in-handle, P3 = anchor i+1). Every segment must be a function of x (the
   validity rule of `automation-curve-patents.md` element 2); an edit that fails it is refused.
   Anchor x is strictly increasing: no coincident anchors and no value steps.
2. **Envelope curves.** x is seconds from the start of the envelope. Units: amplitude in dB
   (−96 to 0), pitch in semitones (±48), filter and noise-filter amount 0 to 1. The first anchor
   is at x = 0.
3. **Sustain split.** An envelope has at most one anchor marked sustain. With none the envelope
   is one-shot: it plays from start to end on note-on and ignores key-off. With one, the part
   before and up to the sustain anchor plays on note-on (gate-on), the value then holds at the
   sustain anchor's value while the key is held, and the part after it plays from key-off
   (gate-off). The editor draws a fixed-width hatched gap at the sustain anchor to show the hold.
   The voice ends when the release part finishes (amplitude envelope).
4. **Glide offset (key-off before sustain, and retrigger).** The envelope never jumps. When
   gate-off arrives before the sustain anchor is reached, the release part starts at its own
   start but with an additive offset equal to (current level − release part's start value); the
   offset fades linearly to 0 over the release part's first segment. Retrigger (a new note-on on
   a sounding voice, e.g. during release) does the same with the attack part: offset = current
   level − attack start value, fading linearly to 0 over the attack part's first segment.
5. **Key-scaling curves (FM Synth, per operator).** Two curves over x = MIDI note number 0 to
   127, drawn the same way as element 1: a **level curve** (note → level offset in dB, ±48)
   added to the operator's output level, and a **rate curve** (note → log2 time factor, ±3)
   that multiplies the speed at which the operator's envelope plays (time is scaled by
   2^−value). Read at note start; a fractional note interpolates.
6. **Baked evaluation.** Off the audio thread, each curve is flattened into a piecewise-linear
   table: envelope curves by adaptive subdivision of each Bézier segment until the chord error is
   under a tolerance, capped at a fixed maximum point count; key curves sampled at the 128 note
   numbers. The table is handed to the audio thread in a shared pointer; the audio thread only
   linearly interpolates the table (envelope: by elapsed time, scaled by the rate factor; key
   curve: by note), per block, as the fixed-stage envelopes do today.
7. **Live handoff.** While the user edits a curve, the new baked table replaces the old one on
   the running instrument without rebuilding it: sounding voices keep playing and read the new
   table from their current time. The old table is freed off the audio thread.
8. **Editor UI.** Each envelope and each operator's key scaling shows a small tile of the
   curve's shape in the instrument's parameter dialog. Clicking it opens a large editor in the
   dialog (log-time x axis for envelopes; note axis with note names for key curves) with a close
   button. Anchors are added, moved and removed as in automation lanes; a modifier-click toggles
   an anchor's sustain mark. A drag is one undo step.

## Summary

Stage 1 (evidence gathering) and stage 2 (claim analysis of the one in-force candidate). Three
patent documents had a printed term end in the future or could still be live (Candidates rows 1 to
3); a human found only row 1, Casio US10635384B2, in force. It does not read on the design: each of
its independent claims (1, 11, 12) requires moving a sound information image or a module image on
the display and judging whether their changed positional relationship meets a predetermined
condition, and the design's curve tiles do not move and nothing tests their position (Claim
analysis). Rows 2 and 3 are lapsed or abandoned and were not analysed. The closest patent found to the whole design, Korg US5331111A (graphical multi-segment envelopes
with a sustain segment), expired in 2012, as did every older patent found for the sustain split,
the key-off-before-sustain release and the retrigger click. No post-2006 patent was found for
drawn key-scaling curves, for adaptive flattening of Bézier segments into tables, or for swapping
an envelope table on a running voice. Google Patents, USPTO and Espacenet queries could not be run
(see Refused or failed), so "no candidate found" means "not surfaced by the web searches in the
Search log", not an exhaustive database search. Builds on `automation-curve-patents.md`
(US7496416B2 in force to 2027-04-30; the design has no value step, so it does not read there) and
`fm-synth-patents.md` (DX7-style envelopes and keyboard scaling, no in-force candidate).

| Element | Stage 1 finding | Stage 2 verdict | Confidence |
|---|---|---|---|
| 1. Curve data (anchors, handles, Bézier segments) | Cleared in `automation-curve-patents.md` elements 1 and 2. New here: Scratchvox US20180225083A1 (Bézier paths for ADSR envelopes; listed abandoned, row 3). | No in-force candidate (row 3 abandoned, not analysed) | Low to medium |
| 2. Envelope curves (units, x = seconds) | No patent found for the units or a log-time axis. Korg US5331111A (expired) covers multi-segment user-drawn envelopes. | No in-force candidate | Low |
| 3. Sustain split (one sustain anchor, hold, one-shot) | Korg US5331111A (sustain setting names a segment; expired 2012). Only manuals after that (Absynth, Live, Sculpture). No in-term patent found. | No in-force candidate (row 2 lapsed, not analysed) | Low to medium |
| 4. Glide offset and retrigger | Casio US4426904A, Yamaha US4893539A, US5149903A, US5256831A (all expired) cover release from the current level and retrigger from the current level. The linear fade of an additive offset has no source either way. Kawai US7790977B2 (row 2, lapsed per Google) is marginal. | No in-force candidate (row 2 lapsed, not analysed) | Low to medium |
| 5. Key-scaling curves (level and rate by note) | Casio US4854209A and Yamaha US4957032A expired. Drawn breakpoint tracking tables appear only in manuals (Massive X). No in-term patent found. | No in-force candidate | Low |
| 6. Baked piecewise-linear evaluation | IBM US5408598A (error-bounded line segments from a cubic; expired 2012) and the AGG adaptive Bézier write-up. No audio patent found. | No in-force candidate | Low |
| 7. Live table handoff | No patent found for a lock-free table swap on a running voice; only pre-2000 patents on rewriting waveform memory. | No in-force candidate | Low |
| 8. Editor UI (tile, large editor, sustain mark, undo) | Casio US10635384B2 (row 1, in term) edits ADSR by dragging envelope icons; marginal. Manuals for node editors. | Candidate 1: Does not read (no move of an image changing a positional relationship, no judging of that relationship against a condition) | Medium (claims read; see Open uncertainties on quoting) |

## Prior art

Dates are as the cited page prints them. "Unverified" marks a fact seen only in a search summary or
on a citing page; "undated" marks a manual or help page with no date I could see. Patent pages were
read as Google Patents HTML, which truncates; in stage 1 claims were not read (stage 2 read those of
candidate 1 only; see Claim analysis).

- **Element 1 (Bézier anchors and handles).** See `automation-curve-patents.md` "Prior art",
  elements 1 and 2 (Bézier and de Casteljau, US6154221A, expired). Specific to envelopes:
  US20180225083A1, Scratchvox, priority 2017-02-03, published 2018-08-09: a sound engine in which
  users trace Bézier paths that define amplitude envelopes (an ADSR envelope, FIG. 1) and filter
  envelopes ([Google Patents](https://patents.google.com/patent/US20180225083A1/en); read from the
  page, first 100000 characters). It postdates the older Scratchvox application WO2013170368A1
  (priority 2012-05-18, ceased, see `automation-curve-patents.md`).
- **Element 2 (units and axes).** Dated sources not found. HALion's envelope has per-segment curve
  from linear to exponential ([Steinberg help](https://steinberg.help/halion/v7/en/halion/topics/editing_zones/sound_editor_envelope_section_r.html),
  undated, by search summary). A log-time editor axis: no source found.
- **Element 3 (sustain split, one-shot).**
  - US5331111A, Korg ("Sound model generator and synthesizer with graphical programming engine"),
    priority and filing 1992-10-27, granted 1994-07-19, anticipated expiry 2012-10-27
    ([Google Patents](https://patents.google.com/patent/US5331111A/en)). A search summary says its
    envelopes have any number of segments, each with its own time, level and curve shape, a sustain
    setting that names the segment held while the key is down, and a release setting that names the
    segment where release begins (unverified: I read the bibliographic data, not the text).
  - Manuals, all undated: Native Instruments Absynth 6, breakpoints with one marked sustain or
    release point ([manual](https://native-instruments.com/ni-tech-manuals/absynth-6-user-guide/en/envelope-page));
    Ableton Live 12, curved segments with Alt/Option drag and a single sustain breakpoint, loop
    toggle ([manual](https://www.ableton.com/en/live-manual/12/automation-and-editing-envelopes/));
    Apple Logic Sculpture, nodes for attack, loop, sustain and end
    ([help](https://help.apple.com/logicpro/mac/9.1.6/en/logicpro/instruments/chapter_14_section_16.html));
    Native Instruments Guitar Rig, sustain markers attached to nodes
    ([manual](https://native-instruments.com/ni-tech-manuals/guitar-rig-manual/en/modifiers));
    Applied Acoustics Multiphonics CV-3, eight-segment envelope with sustain and loop
    ([manual](https://www.applied-acoustics.com/multiphonics-cv-3/manual/99-8-segment-envelope)).
    Image-Line Sytrus and Xfer Serum: the Sytrus manual page came up
    ([manual](https://www.image-line.com/fl-studio-learning/fl-studio-online-manual/html/plugins/Sytrus.htm));
    I did not read it, and found nothing on Serum.
  - US4344347A (Faulkner, priority 1980-03-26, expired; `fm-synth-patents.md`): a breakpoint level
    that ends the first decay and starts a second, in place of a sustain stage
    ([Google Patents](https://patents.google.com/patent/US4344347)), per a search summary.
  - Kurzweil, Ensoniq, E-mu, Korg (hardware) and Roland: only manuals (Kurzweil Forte "key tracking"
    of envelope sections, [manual](https://www.manualsdir.com/manuals/848956/kurzweil-forte.html?page=150),
    undated). No Ensoniq, E-mu or Roland envelope-editor patent surfaced.
- **Element 4 (key-off before sustain, retrigger from the current level).**
  - US4426904A, Casio, priority 1980-08-01, granted 1984-01-24, expiry 2001-07-28: digital envelope
    with attack, decay, sustain and release data
    ([Google Patents](https://patents.google.com/patent/US4426904A/en)); a search summary says that
    on key-off during attack the release starts from the amplitude reached (unverified).
  - US4893539A, Yamaha (Nishimoto), priority 1986-05-13, granted 1990-01-16, expiry 2007-05-11:
    segment waveforms where the previous segment's final level is held and the level then moves at
    the selected rate ([Google Patents](https://patents.google.com/patent/US4893539A/en)); a search
    summary says the present level is kept when key-off arrives mid-segment (unverified).
  - US5149903A, Yamaha, priority 1990-03-19, granted 1992-09-22, expiry 2011-03-19: on key-on the
    envelope generator compares the current envelope value with a set value and sets the next
    envelope's initial value from the result, to avoid a click on fast repeated notes
    ([Google Patents](https://patents.google.com/patent/US5149903A/en)).
  - US5256831A, Yamaha, priority 1990-07-10, granted 1993-10-26, expiry 2011-07-09: on key-off the
    envelope's position is compared with a reference and key-off processing is either a preset
    decay shape or delayed ([Google Patents](https://patents.google.com/patent/US5256831A/en)).
  - US5422431A, Yamaha, priority 1992-02-27, granted 1995-06-06, expiry 2013-02-24: decay
    begins from the level at key-off (search summary, unverified; abstract read, about a damper
    pedal) ([Google Patents](https://patents.google.com/patent/US5422431A/en)).
  - Practice: forum posts describe analogue envelopes retriggering from the current level
    ([Moog forum](https://forum.moogmusic.com/t/envelope-generators-dont-start-at-zero/7244),
    [KVR](https://www.kvraudio.com/forum/viewtopic.php?p=7434101)), undated;
    an educational page describes the click when an envelope is ungated before sustain
    ([Indiana University](https://cmtext.indiana.edu/synthesis/chapter4_envelopes.php), undated).
  - The specific design (an additive offset equal to current level minus the release start value,
    fading linearly over the first segment): no source found.
- **Element 5 (key-scaling curves).** US4854209A, Casio, key scaling by interpolation between at
  least three set key numbers, priority 1987-06-04 (`fm-synth-patents.md` element 6;
  [Google Patents](https://patents.google.com/patent/US4854209)); US4957032A, Yamaha, user-set
  curves, priority 1986-11-28 (same note); US4344347A, envelope times scaled by pitch, priority
  1980-03-26 (same note). Drawn tracking curves: Native Instruments Massive X trackers, "any number
  of breakpoints" ([manual](https://native-instruments.com/ni-tech-manuals/massive-x-manual/en/trackers),
  undated); Steinberg HALion custom velocity curve with draggable nodes
  ([help](https://steinberg.help/halion/v7/en/halion/topics/midi_modules/velocity_curve_parameters_r.html),
  undated); Alesis Andromeda envelope key tracking by note number
  ([manual](https://www.manualsdir.com/manuals/39154/alesis-andromeda-a6.html?page=161), undated).
  A Bézier tracking table: no source found.
- **Element 6 (baked piecewise-linear evaluation).** US5408598A, IBM, priority 1991-05-23, granted
  1995-04-18, expiry 2012-04-18: predicts the number of subdivisions so that line segments
  approximating a cubic stay within an error threshold
  ([Google Patents](https://patents.google.com/patent/US5408598A/en)). Adaptive de Casteljau
  flattening with a flatness test: Anti-Grain Geometry
  ([write-up](https://agg.sourceforge.net/antigrain.com/research/adaptive_bezier/), undated).
  Table-lookup envelopes: Maher, JAES paper on envelope table lookup, by search summary
  ([PDF](https://exponent.montana.edu/rmaher/publications/maher_jaes_1291_934-944.pdf); I did not
  open it, so its date is not stated). Piecewise-linear envelopes as the usual form: a CMU course text
  ("4.3 Envelopes"; author not checked) ([page](https://www.cs.cmu.edu/~15322/book/ch04/03.html), undated). Capping the
  point count: no source.
- **Element 7 (live handoff).** US4805509A, Yamaha, rewriting waveform data in RAM while a tone
  sounds, per a search summary only ([USPTO PDF](https://image-ppubs.uspto.gov/dirsearch-public/print/downloadPdf/4805509);
  not opened, date unseen). No dated source found for replacing a table by shared pointer on the
  audio thread with the old one freed elsewhere.- **Element 8 (editor UI).** Node editors with an S marker and L marker: Logic Sculpture
  (above); Ableton Live 12 (above); node drag and click to add: Steinberg HALion
  ([help](https://steinberg.help/halion/v7/en/halion/topics/editing_zones/sound_editor_envelope_section_r.html)).
  A modifier-click toggling a sustain mark and an editor opened from a small tile: no source found.

## Candidates

Patents that might cover an element of the design and might still be in force. Status is filled
in by a human from Google Patents or USPTO Patent Center.

| # | Patent | Assignee | Priority / filing | Est. term end | Element it may touch | Link | Status |
|---|---|---|---|---|---|---|---|
| 1 | US10635384B2, Electronic device, musical sound control method, and storage medium (description: ADSR set by editing an envelope icon, applied to a module by dragging its icon toward the module; abstract names a module image and a sound-information image). Claims read in stage 2 (Claim analysis): Does not read. | Casio Computer Co., Ltd. | 2015-09-24 / 2016-09-19; granted 2020-04-28 | 2038-03-05 (Google "adjusted expiration"; page prints "Active") | 8 (marginal: envelope editing by touch; no curve, sustain split or Bézier in what I read) | [GP](https://patents.google.com/patent/US10635384B2/en) | In force (checked by Chris Paro, 2026-12-01) |
| 2 | US7790977B2 (application US20090049978A1), Component tone synthetic apparatus and method, a computer program for synthesizing component tone (abstract: a shared component tone is kept in sustain, not switched to release, while other keys sustain; an envelope generator at each sound source circuit). Claims not read. | Kawai Musical Instruments Mfg. Co., Ltd. | 2007-08-22 / 2008-08-05; granted 2010-09-07 | 2028-08-05 (Google "anticipated"; page prints "Expired - Fee Related") | 3, 4 (marginal: sustain and release state of an envelope; the design has one envelope per voice) | [GP](https://patents.google.com/patent/US7790977B2/en) | Lapsed (fees) (checked by Chris Paro, 2026-12-01) |
| 3 | US20180225083A1 (application 15/887,308), Methods, systems, and computer-readable storage media for enabling flexible sound generation/modifying utilities (abstract: users trace Bézier paths that define frequency, pitch and amplitude envelopes; ADSR drawn as Bézier paths). No granted family member seen; claims not read. | Scratchvox Inc | 2017-02-03 / 2018-02-02; published 2018-08-09 | None if abandoned (Google prints "Abandoned"); 2038-02-02 (filing + 20 years, my arithmetic) if a patent issued from it or a continuation | 1, 2, 8 (Bézier paths as amplitude and pitch envelopes) | [GP](https://patents.google.com/patent/US20180225083A1/en) | Abandoned, no family member granted (checked by Chris Paro, 2026-12-01) |

Status values: **In force**, **Lapsed (fees)**, **Expired (term)**, **Abandoned**, **Invalidated**,
**Not found**. Record who checked and when, under the table.

Expired by term (filing date + 20 years, plus any printed term adjustment, is in the past), listed
for completeness and needing no check. Expiry dates are as Google Patents prints them (it states
they are assumptions, not legal conclusions).

- [US5331111A](https://patents.google.com/patent/US5331111A/en), Korg, filed 1992-10-27, expiry
  2012-10-27. Graphical multi-segment envelopes with a sustain segment (elements 1 to 3, 8).
- [US4426904A](https://patents.google.com/patent/US4426904A/en), Casio, filed 1983-01-05 (priority
  1980-08-01), expiry 2001-07-28. Digital envelope; key-off during attack (elements 3, 4).
- [US4893539A](https://patents.google.com/patent/US4893539A/en), Yamaha, filed 1989-06-30
  (priority 1986-05-13), expiry 2007-05-11. Segmented control waveform, level held between
  segments (element 4).
- [US5149903A](https://patents.google.com/patent/US5149903A/en), Yamaha, filed 1991-03-19, expiry
  2011-03-19. Retrigger click avoided by setting the next envelope's start (element 4).
- [US5256831A](https://patents.google.com/patent/US5256831A/en), Yamaha, filed 1991-07-09, expiry
  2011-07-09. Key-off handling relative to the envelope position (element 4).
- [US5422431A](https://patents.google.com/patent/US5422431A/en), Yamaha, filed 1993-02-24, expiry
  2013-02-24. Decay from the level at key-off, slower with damper pedal (element 4).
- [US5408598A](https://patents.google.com/patent/US5408598A/en), IBM, filed 1994-02-25 (priority
  1991-05-23), expiry 2012-04-18 (Expired, fee related). Error-bounded line segments from a cubic
  (element 6).
- US4344347A (Faulkner), US4854209A (Casio), US4957032A (Yamaha), US6154221A (Microsoft / Avid),
  US7176373B1 (Longo): expired, see `fm-synth-patents.md` and `automation-curve-patents.md`.

Seen in search results only, not opened, term not checked (the numbers imply grants before 1990,
so by arithmetic they have ended; this is not a Google status): US4161128 (zero-crossing end of
envelope), US4524668 (envelope held at first decay level until key release), US5292997 (touch
responsive envelope shape generation, key-off switches to release shape), US4422363 (digital
control of envelope curve in a polyphonic synthesizer), US4805509 (waveform RAM rewrite).
US5824936 (linear approximation of an exponential decay, filed 1997 per a search summary) would
have ended by 2017.

Seen and not listed: US9040800B2 (Yamaha, priority 2011-01-20; Google prints "Expired - Fee
Related", adjusted 2032-03-12): decoding compressed waveform data, no envelope element
([Google Patents](https://patents.google.com/patent/US9040800B2/en)). US20090281793A1 (time-varying
processing of repeated audio samples per a user-defined effect) appeared in a result list, not
opened. Native Instruments' patent marking registry lists US 8,750,530 and eight others for
KOMPLETE and fifteen for MASCHINE ([registry](https://www.native-instruments.com/en/company/legal-information/patent-marking-registry/));
I did not open any, so their subjects are unknown (see Open uncertainties).

## Claim analysis

Stage 2, 2026-12-01. Claims were read from the Google Patents HTML text of US10635384B2 (offset
100000 of the page; the page shows no OCR marks and does not say whether its text is USPTO full
text or OCR) through a fetch tool that quotes at most about 125 characters at a time. Text in
quotation marks below is what the tool returned as verbatim fragments, joined in order; it has not
been checked against the patent PDF. Candidates 2 (lapsed) and 3 (abandoned) were not analysed.

### Candidate 1: US10635384B2 (Casio), priority 2015-09-24

Twelve claims. Independent claims: 1 (electronic device), 11 (control method), 12 (storage
medium). Claims 11 and 12 have the body of claim 1 in method form, and add to the module image's
module "wherein the module is at least one of an oscillator, an amplifier, or a filter;". Claim 1,
element by element:

| # | Claim element | Planned design |
|---|---|---|
| a | "An electronic device comprising:" "a processor configured to:" | Met: the DAW runs on a computer. |
| b | "control a display to display:" "a module image corresponding to a module used for sound processing; and" | Not met in the parameter dialog: element 8 shows curve tiles and a large editor, and no image standing for the amplifier, filter, noise source or operator that an envelope drives. Outside the planned design, the instrument's node on the patch board is an image of the whole instrument. |
| c | "a sound information image corresponding to sound information relating to generation of a sound" "which can be set in the module;" | Arguably met: each envelope tile and key-scaling tile (element 8) shows a curve's shape, and the curve is a setting of the instrument (elements 2, 5). |
| d | "receive an operation to move at least one of the sound information image and the module image" "to change a positional relationship of the module image and the sound information image on the display;" | Not met: tiles sit at fixed places in the dialog; clicking one opens the large editor and does not move it (element 8). Dragging an anchor moves a point inside the editor, not a tile relative to a module image. |
| e | "judge whether the positional relationship that has been changed satisfies one of a plurality of" "predetermined conditions; and" | Not met: nothing tests where a tile or any image is on the display. |
| f | "in response to judging that the positional relationship that has been changed satisfies" "the one of the plurality of predetermined conditions," "control the sound processing performed by setting the sound information according to the operation." | Not met as claimed: an edited curve is baked and handed to the running instrument after every edit (elements 6, 7), not in response to a positional condition. Which module a curve drives is fixed by the curve (amp, filter, operator N), not set by an operation on its image. |

Claims 11 and 12: elements a to f as above (method and medium wording). The added limitation
"wherein the module is at least one of an oscillator, an amplifier, or a filter;" would be met by
the amplitude and filter envelopes, but elements b, d and e are still missing.

Dependent claims seen, for the design's closest feature: claim 3 adds "a parameter setting image
which represents a form of an envelope applied to the module;" changed by an operation to "set a
parameter of the module according to the form of the envelope that has been changed", and claim 4
displays it "in response to receiving the operation to select the sound information image". These
resemble element 8 (click a tile, edit the curve in a large editor), but both depend on claim 1
and cannot be met while claim 1's elements d and e are not.

**Verdict: Does not read.** Decisive missing elements: d ("receive an operation to move at least
one of the sound information image and the module image to change a positional relationship") and
e ("judge whether the positional relationship that has been changed satisfies one of a plurality
of predetermined conditions"), in all of claims 1, 11 and 12; b (a module image) is also missing
from the parameter dialog. Prior art in this note predating the 2015-09-24 priority: Korg
US5331111A (priority 1992-10-27, graphical programming of envelopes, content from a search
summary), and the undated manuals under element 8, which cannot be dated before the priority from
this note. None is shown here to disclose moving an image to apply sound information to a module,
so they do not bear on validity; the verdict rests on non-infringement.

## Search log

All dates 2026-12-01. "Summary" means the web-search tool returned a prose summary and links, not a
result list I could page. Mode in brackets.

| Database | Query | Date | Hits | Result |
|---|---|---|---|---|
| Web search [extended] | patent envelope generator sustain point breakpoint envelope user-drawn curve synthesizer release from current level | 2026-12-01 | summary | US5331111, US4344347, US4174650, Issue #219 |
| Web search | patent musical tone envelope key-off before sustain release starts from current level avoid discontinuity click envelope generator | 2026-12-01 | summary | US5149903, US4161128, US4524668, US4893539, US5292997, US7790977 |
| Web search | patent keyboard tracking curve drawn user envelope time scaling note number breakpoint table synthesizer | 2026-12-01 | summary | US4344347, US4083286, US4283984, US4099439; no breakpoint note table |
| Web search | patent bezier curve flattened piecewise linear lookup table audio thread envelope real-time synthesizer | 2026-12-01 | summary | US20180225083A1 (Scratchvox), Maher JAES, CMU text; no flattening patent for audio |
| Web search | patent Native Instruments OR Ableton OR Image-Line OR Xfer envelope editor curve segments sustain loop synthesizer user interface | 2026-12-01 | summary | Manuals only (Logic, MainStage, HALion) |
| Web search [extended] | patent "envelope" "sustain point" user edits envelope curve graphical display sound synthesis software instrument granted 2010..2022 | 2026-12-01 | summary | US10635384 (Casio), US5331111, US4422363, US20090281793A1; manuals |
| Web search | US patent envelope generator "key-off" during attack release stage starts at current envelope value tone generator Roland OR Korg OR Casio after 2006 | 2026-12-01 | summary | US4426904, US5422431, US5412155; nothing after 2006 |
| Web search | patent "key scaling" OR "keyboard tracking" "envelope" level curve defined by user points note number lookup table synthesizer plug-in 2008 2012 2016 | 2026-12-01 | summary | Massive X manual, US5308917; no post-2006 patent |
| Web search | patent adaptive subdivision Bezier flatten polyline tolerance audio envelope automation curve digital audio workstation | 2026-12-01 | summary | US5408598, US5241654, US8217936, US8471852, AGG; no audio patent |
| Web search | patent update envelope table while note playing real-time swap waveform table lock-free voice synthesizer parameter change running voice | 2026-12-01 | summary | US4805509, US5300724, US4622877; nothing on lock-free swap |
| Web search [extended] | patent graphical envelope editor drag breakpoints curved segments sustain loop synthesizer Kurzweil OR Ensoniq OR E-mu OR Spectrasonics OR Arturia | 2026-12-01 | summary | US5331111, US7176373; Absynth, Live, Guitar Rig manuals; no Kurzweil, Ensoniq, E-mu patent |
| Web search | Google Patents envelope "multi-segment" envelope generator "loop" "sustain" digital audio software synthesizer user-defined envelope shape claims 2012 2015 2018 2021 | 2026-12-01 | summary | No patents; CV-3, JSyn pages |
| Web search | patent retrigger envelope from current level legato envelope not reset to zero re-attack voice steal click free synthesizer | 2026-12-01 | summary | No patent; forum posts only |
| Web search | Roland patent envelope generator offset key-off before sustain "current level" tone generator envelope calculating software 2007..2020 | 2026-12-01 | summary | US4426904, US5422431, US4440056, US4079650; no Roland patent |
| Web search | Yamaha patent envelope waveform generation apparatus attack decay sustain release "key-off" level at time of release start offset US B2 2012 2014 2016 | 2026-12-01 | summary | US5256831, US5422431, US5292997; no 2012 to 2016 Yamaha grant |
| Web search | patent "envelope" musical sound "touch" OR "graph" editing user draws envelope shape on screen synthesizer parameter breakpoints Korg OR Roland OR Yamaha OR Casio granted | 2026-12-01 | summary | No patent; manuals, NIME paper |
| Web search | patent keyboard scaling "rate scaling" envelope "break point" curve user-defined points musical instrument synthesizer after 2006 Roland Korg Kurzweil | 2026-12-01 | summary | US4344347, US4854209, US4957032; manuals |
| Web search | patent Kurzweil VAST envelope "key tracking" OR "keyboard tracking" "envelope" breakpoint function user-defined curve digital synthesizer | 2026-12-01 | summary | Kurzweil manuals; no patent |
| Web search | Native Instruments GmbH patent envelope OR "modulation" curve editor breakpoints synthesizer software granted US | 2026-12-01 | summary | NI patent marking registry (numbers only) |
| Web search | Ableton AG patent envelope breakpoint editing curve segment user interface audio clip automation granted US | 2026-12-01 | summary | No patent; Live manuals |
| Web search | Apple Inc patent software instrument envelope editing graphical display nodes sustain loop Logic Sculpture OR EXS24 envelope | 2026-12-01 | summary | No patent; Sculpture and MainStage help |
| Web search | patent modulation curve table lookup per-voice envelope precomputed table "linear interpolation" digital synthesizer envelope generator memory table user-defined shape 2008..2022 | 2026-12-01 | summary | US4344347, US5824936, US4953437, Maher; nothing 2008 to 2022 |
| Web search [extended] | patent ADSR envelope "Bezier" control points sound synthesizer envelope shape curve handles musical instrument US granted | 2026-12-01 | summary | No granted patent; US4178826, US4079650 (old) |
| Web search | patent velocity curve OR "key tracking" curve user drawn spline mapping MIDI note to parameter synthesizer user interface lookup table granted | 2026-12-01 | summary | No patent; HALion, Reason, SynthEdit, SFZ docs |
| Google Patents (page fetch) | US5331111A, US4893539A, US5149903A, US10635384B2, US20180225083A1, US9040800B2, US7790977B2, US4426904A, US5256831A, US5422431A, US5408598A | 2026-12-01 | 11 pages | Bibliographic data and abstracts used above; claims not read; pages truncate at 100000 characters, so "Cited By" lists were seen only for US5149903A and US4893539A |
| GitHub (page fetch) | cparo/debussy issue 219 | 2026-12-01 | 1 | Issue text, no external prior art or patents cited |
| Google Patents (page fetch, stage 2) | US10635384B2 claims (offsets 0 and 100000 of [the page](https://patents.google.com/patent/US10635384B2/en)) | 2026-12-01 | 12 claims | Independent claims 1, 11, 12 and dependent claims 3, 4 quoted in fragments; claims 2, 5 to 10 seen as tool summaries only; status "Active, expires 2038-03-05", no maintenance fee events listed on the page; source for Claim analysis |
| Web search (stage 2) | US10635384B2 Casio module image sound information image claims | 2026-12-01 | summary | USPTO PDF link (not opened) and Justia assignee pages; summary consistent with the claims read (module image, sound information image, display forms) |

Refused or failed: Google Patents query endpoint (`patents.google.com/xhr/query?...` with CPC
G10H7, priority after 2006-01-01, keywords envelope, sustain, curve) was refused by the permission
classifier, so no Google Patents query was run and I did not retry it. Justia class listing
`patents.justia.com/patents-by-us-classification/84/702` (envelope shaping) returned HTTP 403.
`uspto.report/patent/app/20180225083` returned HTTP 403 (the same application was read on Google
Patents instead). The Absynth 6 manual URL redirected to `docs.native-instruments.com`; I did not follow it, so that
manual is cited from a search summary. USPTO Patent Public Search, Patent Center and Espacenet were
not tried.

## Open uncertainties

- **Search coverage.** No patent-database query ran (Search log). A human should run, in Google
  Patents or USPTO Patent Public Search, CPC G10H 7/08, G10H 1/0091, G10H 1/0008, G10H 2210/ and
  G10H 2250/ queries limited to priority 2006 onward, and assignee queries for Native Instruments,
  Ableton, Image-Line, Apple, Steinberg, Roland, Korg, Yamaha, Kurzweil (Young Chang), Arturia,
  Moog, Output and Xfer. Terms to use: envelope, sustain, breakpoint, Bézier, spline, key
  tracking, key scaling.
- **Native Instruments patents.** The registry lists US 8,750,530 and others for KOMPLETE; I did
  not open them. A synthesizer envelope or tracker-editor patent among them is not excluded.
- **Candidate 1, Casio US10635384B2: quoting.** The stage 2 quotations came through a fetch tool
  limited to short verbatim fragments from the Google Patents HTML; they were not checked against
  the granted PDF (USPTO `image-ppubs.uspto.gov/dirsearch-public/print/downloadPdf/10635384`, not
  opened). A human should check claims 1, 11 and 12 against the PDF or Patent Center before relying
  on the verdict. The Google page lists no maintenance fee events, so the 4th-year fee (due 2024)
  was not seen either way; the human status check covers it.
- **Candidate 1 and future UI work.** The verdict depends on the dialog's tiles staying fixed. A
  change that let the user drag an envelope or curve tile onto an image of a module (an amp,
  filter, oscillator or operator, or a node on the patch board) to assign or apply it, or that
  set an effect's degree by the distance between two images (dependent claims 5 to 8, seen as
  summaries), would meet claim 1's elements b, d and e and needs a new reading. The patch board
  (dragging nodes and connecting them) is outside this note's Planned design and was not compared
  with the claims.
- **Candidate 3, Scratchvox.** The application is printed "Abandoned", but the page lists no
  family. The only Bézier-envelope document found that postdates 2006. A human should check Patent
  Center for a granted continuation or a divisional; a granted claim to Bézier paths as ADSR
  envelopes would touch elements 1, 2 and 8 directly.
- **US5331111A contents.** Its sustain-segment and per-segment curve description comes from a
  search summary; I read only its bibliographic data. If accurate, it is dated prior art
  (priority 1992-10-27) for elements 1 to 3 against any later patent.
- **Glide offset (element 4).** The old patents (US4426904A, US4893539A, US5149903A, US5256831A)
  are summarised from abstracts and search summaries; none was read for the exact mechanism. No
  source found for a fading additive offset in either direction. Since the fading is the design's
  own choice, a later patent claiming "offset decaying over the first segment" is not excluded.
- **Key-scaling curves (element 5).** No in-term patent found for drawn or Bézier tracking
  tables, but the search could not target post-2006 grants by CPC class; coverage is weak.
- **Baked evaluation and live handoff (elements 6 and 7).** Patents on graphics flattening
  (US5408598A, US5241654, US8217936, US8471852) were seen only by search summary; the last three
  are not in the note's tables because their terms and subject (surface tessellation, hardware
  flatness) are outside audio, but their dates were not checked. No audio patent found.
- **Dated prior art.** Everything after 1994 for sustain, loop and drawn envelopes rests on
  undated manuals. The earliest dated primary source is the Korg patent page (1992-10-27 priority).
- **Term ends.** As Google prints them; terminal disclaimers and term adjustment not otherwise
  seen. The Kawai row's "Expired - Fee Related" status is Google's, unchecked on Patent Center.
