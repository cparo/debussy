# Patent status of software subnormal flushing in recursive audio DSP state

Research note, 2026-12-03. This is not legal advice. It records what primary sources show, so a
reviewer can check it.

## Planned design

Flushing subnormal (denormal) floating-point values out of recursive audio DSP state, in software,
so decaying tails do not slow x86-64 CPUs.

This is the design as built (corrected from the plan on 2026-12-03, when it was implemented for
#238; what changed is listed below).

1. **Helper.** `dsp::flush` takes an f32 value and returns 0.0 if its magnitude is below 1e-30 (far
   below audibility, and above the smallest normal number), otherwise the value unchanged.
2. **Where it is applied.** Once per sample, to:
   a. the state of the state-variable and one-pole filters;
   b. the level-detector ballistics;
   c. the delay effect's feedback writes;
   d. the feedback-delay-network and plate reverb lines, their allpasses and the plate's band-limit;
   e. the flanger's feedback (and the chorus, which has none but uses the same delay line);
   f. every audio input of every node in the signal graph, after its connections are summed, which
      includes the write into user-patched feedback loops;
   g. stored audio: a clip's samples as they are read, and a sampler's file as it is loaded.
3. **What is not used.** No CPU flush-to-zero or denormals-are-zero mode, and no noise or DC offset
   injected.
4. **Same path everywhere.** The same DSP path runs in real-time playback and offline export, so
   both give identical output.

Changed from the plan the search was made for: the helper is f32 only, not f32 or f64; it is never
applied once per block; element 2f was only the write into feedback loops; and element 2g is new. 2f
and 2g use the same helper at more places, on values that are not recursive state. No in-force claim
below turns on where a flush is applied. The dated prior art includes flushing a whole buffer ("Denormalization
preventer", 2006). No further search was made for 2f and 2g. Separately, the dynamics effect
raises its detected level to 1e-30 before taking the logarithm for its gain; this floors a control value and
adds nothing to the audio.

Not in the design: detecting silence to switch processing off, or power management of effects.

## Summary

| Technique | Verdict | Confidence |
|---|---|---|
| Software magnitude-threshold flush of recursive state (elements 1-4) | No patent found that claims a software magnitude-threshold flush. All six candidates treated as in force **do not read** on the design: US 8,996,600, US 8,214,417, US 9,830,129, US 10,108,398, US 11,010,131 and US 12,710,924. Their independent claims cover adder hardware or its operation, not replacing a small value with 0.0 (see Claim analysis). Three candidates are shown as fee-expired on Google Patents (US 9,092,256, US 9,092,257 and US 8,898,214); their claim text was not read. | Low to moderate: Google Patents, Espacenet and USPTO full-text search could not be run through the tools available (see Search log), so the search rests on web-search engines and citation lists. A human should repeat the queries in the log on those databases. |

## Prior art

Element numbers refer to Planned design.

- **Elements 1 and 2 (flush denormals in feedback structures by testing and replacing with 0):**
  Laurent de Soras, "Denormal numbers in floating point signal processing applications", hosted at
  <https://www.musicdsp.org/en/latest/_downloads/d81fc9af8a9fa63332b248772fbb4a54/denormal.pdf>.
  A web-search summary of it says the first approach is to replace every denormal by 0, which needs
  detecting them, and that feedback structures and IIR filters are most affected, and that the
  feedback path matters more than the output. A search result gave its date as 2002.01.11. I could
  not read the PDF text myself (the fetch returned compressed binary), so the quotes and the date
  are unverified: see Open uncertainties. Dated pages that link to it, which I did read: the
  musicdsp.org entry "Denormal numbers" (created 2002-01-17,
  <https://www.musicdsp.org/en/latest/Other/51-denormal-numbers.html>), and the entry "Denormal
  numbers, the meta-text" by Laurent de Soras (created 2002-02-15,
  <https://www.musicdsp.org/en/latest/Other/83-denormal-numbers-the-meta-text.html>), which says
  the paper explains how to eliminate them.
- **Element 1 (software test of the value against a numeric threshold, set to zero):**
  musicdsp.org "Denormalization preventer", created 2006-08-05, zeroes values in a buffer that are
  below a threshold of 1/1,000,000, using integer comparison; its comments discuss adding
  offset or noise as alternatives and cite de Soras:
  <https://www.musicdsp.org/en/latest/Other/233-denormalization-preventer.html>.
  Earlier, a dated bit-pattern variant (zero the float when the IEEE exponent bits are all zero):
  Steve Harris, linux-audio-dev, 2003-02-06, attributing the macro to the music-dsp list:
  <https://ccrma.stanford.edu/mirrors/lalists/lad/2003/02/0071.html>.
- **Elements 1, 2c and 2f (flush in feedback loops of a signal graph and in a delay node):**
  Mozilla bug 1027624 (Karl Tomlinson: "flushing subnormals in these iterations does not cause
  problems in general", feedback loops are where denormals persist) and bug 1027864 "flush
  subnormals in feedback loops" (early patch versions tested each sample against a hard-coded
  1e-9f; a reviewer suggested FLT_MIN; fixed in mozilla40). Both pages show only "12 years ago",
  not a date:
  <https://bugzilla.mozilla.org/show_bug.cgi?id=1027624>,
  <https://bugzilla.mozilla.org/show_bug.cgi?id=1027864>.
- **Element 3 (the alternatives the design rejects; background, not part of the design):**
  hardware FTZ and DAZ modes in x86 SSE (<https://en.wikipedia.org/wiki/Subnormal_number>, which
  dates an Intel reference on FTZ/DAZ to 16 October 2008), and adding a tiny constant of about
  1e-15 with periodic sign flip (Nigel Redmon, 2019-04-19,
  <https://www.earlevel.com/main/2019/04/19/floating-point-denormals/>). The same page names a
  tiny added offset as a mitigation. These are the techniques the design does not use.
- **Elements 2a, 2b, 2d, 2e (state-variable and one-pole filters, level detectors, FDN and plate
  reverb lines, flanger feedback each named as a place to flush):** no dated early source found
  naming these individually. De Soras's paper (above) and the Mozilla bugs cover the general
  case of recursive feedback state. See Open uncertainties.
- **Element 4 (identical output in real-time and offline):** a property of the implementation,
  not a technique; no prior-art search made.

## Candidates

Patents that might cover an element of the design and might still be in force. Status was read from
Google Patents by an agent, not by a human; see "Status rule" under the table.

| # | Patent | Assignee | Priority / filing | Est. term end | Element it may touch | Link | Status |
|---|---|---|---|---|---|---|---|
| 1 | US 9,092,256 B2, "Vector execution unit with prenormalization of denormal values" | International Business Machines Corp | Priority and filing 2012-12-06 (granted 2015-07-28) | 2033-09-20 (Google "adjusted expiration") | Subject matter is denormal handling (hardware prenormalization of denormal operands in a vector unit); no flush element seen in the abstract. Claims not read. Touches element 1 only by topic | <https://patents.google.com/patent/US9092256B2/en> | Expired - Fee Related, per Google Patents (which says its status is an assumption, not a legal conclusion); no dated lapse event shown. Read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |
| 2 | US 9,092,257 B2, "Vector execution unit with prenormalization of denormal values" | International Business Machines Corp | Priority 2012-12-06, filed 2013-03-11 (granted 2015-07-28) | 2033-03-28 (Google "adjusted expiration") | Same as row 1. Claims not read | <https://patents.google.com/patent/US9092257B2/en> | Expired - Fee Related, per Google Patents (assumption, not a legal conclusion); no dated lapse event shown. Read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |
| 3 | US 8,996,600 B1, "Specialized processing block for implementing floating-point multiplier with subnormal operation support" | Altera Corp | Priority and filing 2012-08-03 (granted 2015-03-31) | 2033-08-03 (Google "adjusted expiration") | Subnormal operation support in a programmable-device processing block (hardware); no flush element in the independent claims (read in stage 2, see Claim analysis). Touches element 1 only by topic | <https://patents.google.com/patent/US8996600B1/en> | Treated as in force (page shows "Active"/current, with a 2025-09-12 security-interest event; no fee lapse or expiry shown). Read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |
| 4 | US 8,214,417 B2, "Subnormal number handling in floating point adder without detection of subnormal numbers before exponent subtraction" | Oracle America Inc | Priority and filing 2008-08-14 (granted 2012-07-03) | 2031-05-04 (Google "adjusted expiration") | Subnormal operands in an FPU adder (hardware); no flush element in the independent claims (see Claim analysis). Touches element 1 only by topic | <https://patents.google.com/patent/US8214417B2/en> | Treated as in force (page shows "Active, expires 2031-05-04"; 12th-year maintenance fee paid 2023-12-21). Read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |
| 5 | US 8,898,214 B2, "Method and apparatus to perform floating point operations" | Intel Corp (originally LSI Corp) | Priority and filing 2012-04-23 (granted 2014-11-25) | 2033-04-23 (Google "adjusted expiration") | Subtracting floating-point numbers, per the fetch tool's description of claims 1, 8 and 15. Claim text not read | <https://patents.google.com/patent/US8898214B2/en> | Expired - Fee Related, per Google Patents (assumption, not a legal conclusion); no dated lapse event shown. Read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |
| 6 | US 9,830,129 B2, "High performance floating-point adder with full in-line denormal/subnormal support" | Samsung Electronics Co Ltd | Priority 2013-11-21, filed 2014-01-22 (granted 2017-11-28) | 2034-12-01 (Google "adjusted expiration") | Denormal operands and results in an adder (hardware); no flush element in the independent claims (see Claim analysis). Touches element 1 only by topic | <https://patents.google.com/patent/US9830129B2/en> | Treated as in force (page shows "Active, expires 2034-12-01"; no fee lapse or expiry shown). Read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |
| 7 | US 10,108,398 B2, same title, continuation of row 6 | Samsung Electronics Co Ltd | Priority 2013-11-21, filed 2017-11-10 (granted 2018-10-23) | 2034-01-22 (Google "anticipated expiration") | Same as row 6 | <https://patents.google.com/patent/US10108398B2/en> | Treated as in force (page shows "Active"; no fee lapse or expiry shown). Read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |
| 8 | US 11,010,131 B2, "Floating-point adder circuitry with subnormal support" | Altera Corp (originally Intel Corp) | Priority and filing 2017-09-14 (granted 2021-05-18) | 2039-09-16 (Google "adjusted expiration") | Adder with a narrower output format, and subnormal modes (hardware); no flush element in the independent claims (see Claim analysis). Touches element 1 only by topic | <https://patents.google.com/patent/US11010131B2/en> | Treated as in force (page shows "Active, expires 2039-09-16"; no fee lapse or expiry shown). Read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |
| 9 | US 12,710,924 B2, "Floating-point adder with in-path subnormal handling" | Centreon Corp | Priority and filing 2022-03-08 (granted 2026-08-18) | 2045-06-05 (Google "adjusted expiration") | Two-path adder (hardware); no flush element in the independent claim (see Claim analysis). Touches element 1 only by topic | <https://patents.google.com/patent/US12710924B2/en> | Treated as in force (page shows "Active, expires 2045-06-05"; no fee lapse or expiry shown). Read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |

Status rule: these nine rows were filled by the agent, not by a human, following an instruction
relayed by the coordinating agent that Chris Paro replaced the human check with a rule (the
rule itself was not visible to me). No human checked them. Rows 1, 2 and 5 show "Expired - Fee
Related" on Google Patents although the printed term has not ended; that is a fee lapse
as Google presents it, to be confirmed in USPTO Patent Center if it matters.

Status values: **In force**, **Lapsed (fees)**, **Expired (term)**, **Abandoned**, **Invalidated**,
**Not found**. Record who checked and when, under the table.

Expired by term (filing date + 20 years, plus any printed term adjustment, is in the past), listed
for completeness and needing no check. Dates and "adjusted expiration" are as shown on Google
Patents, which says its legal status is an assumption:

- US 6,732,134 B1, "Handler for floating-point denormalized numbers", Apple Computer, filed
  2000-09-11, granted 2004-05-04, Google lists adjusted expiration 2022-05-10. Software handling
  of denormal operands by scaling to normal values (not by flushing); names audio fade-out as an
  example. Touches element 1 only in subject matter:
  <https://patents.google.com/patent/US6732134B1/en>. Its family member WO2002023326A1 is listed
  on the same page.
- US 7,346,643 B1, "Processor with improved accuracy for multiply-add operations", MIPS
  Technologies, filed 1999-07-30, granted 2008-03-18, Google lists anticipated expiration
  2019-07-30. Hardware FPU handling of denormals (it appears in a flush-to-zero search; the
  claims were not read): <https://patents.google.com/patent/US7346643B1/en>.
- US 8,024,393 B2, same title and inventors, MIPS Technologies, priority 1999-07-30, filed
  2007-12-03, granted 2011-09-20, Google lists adjusted expiration 2022-02-08. Hardware;
  claims not read: <https://patents.google.com/patent/US8024393B2/en>.
- US 4,920,507 A, "Recursive digital filter with less no-signal noise", NEC Corp, filed
  1989-07-31, Google lists anticipated expiration 2009-07-31. Adds an offset to the input of a
  recursive filter to avoid limit cycles (the design injects no offset, element 3):
  <https://patents.google.com/patent/US4920507A/en>.

## Claim analysis

Rows 3, 4, 6, 7, 8 and 9 are treated as in force and analysed below. Rows 1, 2 and 5 are shown as
fee-expired and were not analysed.

| Row | Patent | Verdict | Deciding element, missing from the design |
|---|---|---|---|
| 3 | US 8,996,600 | Does not read | Adder that completes a subnormal operation from functions of exponent data |
| 4 | US 8,214,417 | Does not read | One-bit left shift of a right-shifted mantissa when only one operand is subnormal |
| 6 | US 9,830,129 | Does not read | Clamp circuit limiting a radix shift, and an additional radix shift after a wrong denormal prediction |
| 7 | US 10,108,398 | Does not read | Clamp circuit limiting a radix shift, and a normal-to-denormal correction circuit |
| 8 | US 11,010,131 | Does not read | Claims 1 and 12: adder whose output format has less dynamic range than its inputs. Claim 16: integrated circuit with a multi-mode adder |
| 9 | US 12,710,924 | Does not read | Near-path circuit with two shifters and four mantissa subtractors |

These verdicts cover the planned design, which is software. The design's ordinary additions and
multiplications run on the user's CPU, as any program's do. Whether a given CPU's internal circuits
use one of these patents was not analysed.

### US 8,996,600 B1 (Altera): Does not read

Claim text: columns 8 to 10 of the granted patent, from the USPTO PDF
(<https://image-ppubs.uspto.gov/dirsearch-public/print/downloadPdf/8996600>). The PDF is page images
with no text layer; the quotes below were transcribed by the agent from those images, so treat them
as OCR. Line-break hyphens are removed. The independent claims are 1, 8 and 14; claims 2-7, 9-13 and
15-19 depend on them.

**Claim 1 (circuitry)**

| Element (OCR) | Planned design |
|---|---|
| "Circuitry for operating on floating-point numbers, each of said floating-point numbers having a mantissa and an exponent, said circuitry comprising:" | Not met by the design itself: it is software and supplies no circuitry. It handles f32 and f64 values, which have a mantissa and an exponent, on the user's CPU. |
| "at least one operator having an operator output including mantissa data and exponent data; and" | No such element supplied. The filters' multiplies and adds run on the CPU's own operators. |
| "an adder having said operator output as an input, and including operating units that determine a plurality of functions of said exponent data; wherein:" | No such element. The helper (element 1) compares a magnitude with a fixed threshold; it has no adder with units computing functions of exponent data. |
| "when an operation performed by said operator is a subnormal operation, said adder operates on said operator output to complete said subnormal operation based on said plurality of functions of said exponent data." | **No such element; this decides it.** The helper completes no subnormal operation. It replaces a small finished value with 0.0, and uses no functions of exponent data. |

**Claim 8 (method)**

| Element (OCR) | Planned design |
|---|---|
| "A method of using circuitry of a programmable integrated circuit device to operate on floating-point numbers, each of said floating-point numbers having a mantissa and an exponent, and said circuitry having at least one operator that has an output including mantissa data and exponent data, and having an adder; said method comprising:" | Not met on the patent's usage, where the example of such a device is a programmable logic device (column 1). The design targets x86-64 CPUs. The verdict does not depend on this term. |
| "configuring said adder to operate on said output of said operator, including configuring operating units in said adder to determine a plurality of functions of said exponent data; wherein:" | No such element. The design configures no adder or operating units, and sets no CPU floating-point mode (element 3). |
| "operation of said adder on said output of said operator is configured so that when an operation performed by said operator is a subnormal operation, operation of said adder on said output of said operator completes said subnormal operation based on said plurality of functions of said exponent data." | **No such element**, as for claim 1: the value is replaced with 0.0, and no adder is configured to complete a subnormal operation. |

**Claim 14 (storage medium)**

| Element (OCR) | Planned design |
|---|---|
| "A non-transitory machine readable data storage medium encoded with instructions for performing a method of using circuitry of a programmable integrated circuit device to operate on floating-point numbers, each of said floating-point numbers having a mantissa and an exponent, and said circuitry having at least one operator that has an output including mantissa data and exponent data, and having an adder; said instructions comprising:" | Stored software is a medium with instructions, but not for using a programmable integrated circuit device in the sense of claim 8. The verdict does not depend on this term. |
| "instructions to configure said adder to operate on said output of said operator, including configuring operating units in said adder to determine a plurality of functions of said exponent data; wherein:" | No such element. The design has no instructions that configure an adder's operating units. |
| "operation of said adder on said output of said operator is configured by said instructions so that when an operation performed by said operator is a subnormal operation, operation of said adder on said output of said operator completes said subnormal operation based on said plurality of functions of said exponent data." | **No such element**, as for claims 1 and 8. |

**Verdict: Does not read.** Missing from every independent claim: an adder that completes a
subnormal operation based on a plurality of functions of the operator's exponent data (claim 1), or
the configuring of one (claims 8 and 14). How the user's CPU handles subnormals internally is the
CPU's circuitry, not part of the planned design, and was not analysed.

**Prior art before the priority date (2012-08-03):** the musicdsp.org entries of 2002-01-17,
2002-02-15 and 2006-08-05, and Steve Harris's post of 2003-02-06 (see Prior art). They concern
software flushing, which these claims do not cover, so the verdict does not rest on them. De Soras's
paper (2002) is also earlier, but its date is unverified. The Mozilla bugs are undated in this note
and are not relied on.

### Rows 4, 6, 7, 8 and 9: sources and prior art

Claim text for the five patents below comes from each granted patent's USPTO PDF
(`https://image-ppubs.uspto.gov/dirsearch-public/print/downloadPdf/<number>`). As for US 8,996,600,
the PDFs are page images and the quotes were transcribed by the agent: treat them as OCR. Line-break
hyphens are removed.

**Prior art before the priority dates** (2008-08-14, 2013-11-21, 2017-09-14 and 2022-03-08): the same
dated entries of 2002, 2003 and 2006 listed for US 8,996,600 predate all five. They concern software
flushing, which these claims do not cover, so no verdict rests on them.

### US 8,214,417 B2 (Oracle): Does not read

Independent claims 1 and 10 (columns 9 to 12). The certificate of correction changes only claim 14,
which is dependent.

| Claim | Element (OCR) | Planned design |
|---|---|---|
| 1 | "A floating point unit (FPU) comprising: an adder configured to add a first mantissa and a second mantissa; and" | Not supplied: the design is software and contains no FPU. |
| 1 | "an operand adjust unit coupled to provide at least the first mantissa to the adder, wherein the operand adjust unit is further coupled to receive a first operand and a second operand for a floating point add operation, and wherein the operand adjust unit is configured to right shift at least one mantissa corresponding to one of the first and second operands responsive to a shift count generated from exponent portions of the first and second operands," | No such element. The helper takes one value and shifts no mantissa. |
| 1 | "and wherein the operand adjust unit is configured to detect whether neither, one, or both of the first and second operands are subnormal numbers in parallel with at least the shift count generation," | No such element. The helper compares one magnitude with a threshold above the smallest normal number. |
| 1 | "and wherein the operand adjust unit is configured to left shift by one bit a shifted mantissa resulting from the right shifting to generate the first mantissa, wherein the left shift is responsive to only one of the first and second operands being a subnormal floating point number," | **No such element; this decides it.** The helper returns 0.0 or the value unchanged. |
| 1 | "and wherein the operand adjust unit is configured to generate a first guard bit, a second guard bit, a round bit, and a sticky bit responsive to the right shifting, and wherein the first guard bit is a most significant bit right-shifted out of the shifted mantissa, and wherein the second guard bit is a second most significant bit right-shifted out of the shifted mantissa, and wherein the round bit is a third most significant bit right-shifted out of the mantissa, and the sticky bit is a logical OR of remaining bits right shifted out of the mantissa;" | No such element. |
| 1 | "and wherein the operand adjust unit is configured, responsive to performing the left shift, to generate: the first mantissa including the first guard bit as the least significant bit of the mantissa, a corresponding guard bit equal to the second guard bit, a corresponding round bit equal to the round bit of the shifted mantissa, and a corresponding sticky bit equal to the sticky bit of the shifted mantissa;" | No such element. |
| 1 | "and wherein the operand adjust unit is configured, responsive to not performing the left-shift, to generate: the corresponding guard bit equal to the first guard bit, the corresponding round bit equal to the second guard bit, and the corresponding sticky bit equal to the logical OR of the round bit corresponding to the shifted mantissa and the sticky bit corresponding to the shifted mantissa." | No such element. |
| 10 | "An apparatus comprising: a right shifter coupled to receive a first operand and a second operand of a floating point add operation, the right shifter configured to right shift a mantissa corresponding to one of the first operand and the second operand to generate a shifted mantissa, the right shifter configured to shift by a shift count generated from an exponent of the first operand and an exponent of the second operand," | No such element. |
| 10 | "and wherein the right shifter is configured to generate a first guard bit, a second guard bit, a round bit, and a sticky bit responsive to the right shifting, and wherein the first guard bit is a most significant bit right-shifted out of the shifted mantissa, and wherein the second guard bit is a second most significant bit right-shifted out of the shifted mantissa, and wherein the round bit is a third most significant bit right-shifted out of the mantissa, and the sticky bit is a logical OR of remaining bits right shifted out of the mantissa;" | No such element. |
| 10 | "a subnormal detect unit coupled to receive the first operand and the second operand, and configured to detect whether neither, one, or both of the first operand and the second operand are subnormal floating point numbers; and" | No such element: the helper tests one value against a threshold, not two operands of an addition. |
| 10 | "a left shifter configured to left shift the shifted mantissa by one bit responsive to only one of the first operand and the second operand being subnormal floating point numbers, the left shifter generating a resulting mantissa, and wherein the left shifter is configured, responsive to performing the left shift, to generate: the first mantissa including the first guard bit as the least significant bit of the mantissa, a corresponding guard bit equal to the second guard bit, a corresponding round bit equal to the round bit of the shifted mantissa, and a corresponding sticky bit equal to the sticky bit of the shifted mantissa;" | **No such element; this decides it.** |
| 10 | "and wherein the left shifter is configured, responsive to not performing the left-shift, to generate: the corresponding guard bit equal to the first guard bit, the corresponding round bit equal to the second guard bit, and the corresponding sticky bit equal to the logical OR of the round bit corresponding to the shifted mantissa and the sticky bit corresponding to the shifted mantissa." | No such element. |

**Verdict: Does not read.** Both claims need the one-bit left shift of a right-shifted mantissa when
only one operand is subnormal. The design has no mantissa shifting.

### US 9,830,129 B2 (Samsung): Does not read

Independent claims 1, 10 and 16 (columns 20 to 24).

| Claim | Element (OCR) | Planned design |
|---|---|---|
| 1 | "An apparatus comprising: a floating-point addition unit configured to generate a floating point result by either adding or subtracting two floating point operands together, wherein each floating point operand includes a fraction portion and an exponent portion; and the floating-point addition unit comprising:" | Not supplied: the design is software and contains no addition unit. |
| 1 | "a far path circuit configured to compute a far path result based upon either the addition or the subtraction of the two floating point numbers regardless of whether any of the two floating point operands or the floating point result respectively include a normal number or a denormal number," | No such element. |
| 1 | "a close path circuit configured to compute a close path result based upon the subtraction of the two floating point operands regardless of whether any of the two floating point operands or the floating point result respectively include a normal number or a denormal number," | No such element. |
| 1 | "wherein the close path circuit comprises: a radix point shifting circuit configured to shift a radix point of the close path result," | No such element. |
| 1 | "a clamp circuit configured to detect, based upon a leading zero anticipator, if the close path result includes a denormal number and, if so, limit the radix shifting of the close path result, and" | **No such element; this decides it.** The helper's test uses a magnitude threshold, and its result is 0.0, not a limited shift. |
| 1 | "a normal-to-denormal correction circuit configured to provide an additional radix shift in response to the leading zero anticipator incorrectly predicting a denormal number, and" | **No such element.** |
| 1 | "a final result selector circuit configured to select between the far path result and the close path result based, at least in part, upon an amount of difference in the exponent portions of the two floating point operands." | No such element. |
| 10 | "A method comprising: receiving, by a floating-point addition unit, a first floating point operand and a second floating point operand;" | The helper is not an addition and receives one value. The filters' additions are done by the CPU. |
| 10 | "computing, by a far path circuit of the floating-point addition unit, a far path result based upon either an addition or a subtraction of the first floating point operand and the second floating point operand, regardless of whether at least one of the first floating point operand, the second floating point operand, or the far path result includes a denormal number;" | No such element. |
| 10 | "computing, by a close path circuit of the floating-point addition unit, a close path result based upon a subtraction of the first floating point operand and the second floating point operand regardless of whether at least one of the first floating point operand, the second floating point operand, or the close path result includes a denormal number, wherein computing the close path result includes:" | No such element. |
| 10 | "determining, based upon a leading zero anticipator, if the close path result includes a denormal number, if so, limiting, by a clamp circuit, an amount of radix shifting of the close path result," | **No such element; this decides it.** |
| 10 | "shifting, by a radix point shifting circuit, a radix point of the close path result in accordance with the limited amount;" | No such element. |
| 10 | "after radix shifting of the close path result, providing an additional radix shift in response to the leading zero anticipator incorrectly predicting a denormal number; and" | **No such element.** |
| 10 | "selecting between the far path result and the close path result based, at least in part, upon a difference between an exponent portion of the first floating point operand and an exponent portion of the second floating point operand." | No such element. |
| 16 | "A system comprising: a memory configured to store two floating point operands; and a processor comprising a floating-point addition unit configured to generate a floating point result by either adding or subtracting two floating point operands together, wherein each floating point operands includes a fraction portion and an exponent portion; and the floating-point addition unit comprising:" | Not supplied: the memory and processor are the user's computer. |
| 16 | "a far path circuit configured to compute a far path result based upon either the addition or the subtraction of the two floating point numbers regardless of whether any of the two floating point operands or the floating point result includes a normal number or a denormal number," | No such element. |
| 16 | "a close path circuit configured to compute a close path result based upon the subtraction of the two floating point operands regardless of whether any of the two floating point operands or the floating point result includes a normal number or a denormal number, wherein the close path circuit comprises: a radix point shifting circuit configured to shift a radix point of the close path result," | No such element. |
| 16 | "a clamp circuit configured to detect, based upon a leading zero anticipator, if the close path result includes a denormal number, and, if so, limit the radix shifting of the close path result, and" | **No such element; this decides it.** |
| 16 | "a normal-to-denormal correction circuit configured to, after the radix shift, provide an additional radix shift and adjust an exponent portion of the close path result in response to the leading zero anticipator incorrectly predicting a denormal number, and" | **No such element.** |
| 16 | "a final result selector circuit configured to select between the far path result and the close path result based, at least in part, upon an amount of difference in the exponent portions of the two floating point operands." | No such element. |

**Verdict: Does not read.** Every independent claim needs a clamp circuit that limits a radix shift and
an additional radix shift after a wrong denormal prediction. The design has neither.

### US 10,108,398 B2 (Samsung): Does not read

Independent claims 1, 10 and 16 (columns 20 to 24).

| Claim | Element (OCR) | Planned design |
|---|---|---|
| 1 | "An apparatus comprising: a floating-point addition unit comprising: a far path circuit configured to compute a far path result based upon two floating-point operands," | Not supplied: the design is software and contains no addition unit. |
| 1 | "a close path circuit configured to compute a close path result based upon the two floating-point operands regardless of whether or not one or more of the two floating-point operands and the close path result includes a denormal number, wherein the close path circuit comprises: a radix shifter circuit configured to perform radix shifting of the close path result," | No such element. |
| 1 | "a clamp circuit configured to detect, based upon a leading zero anticipator, if the close path result includes a denormal number and, if so, limit a radix shifting of the close path result, and" | **No such element; this decides it.** |
| 1 | "a normal-to-denormal correction circuit configured to provide an additional radix shift to convert a normal number to a denormal number, if the leading zero anticipator incorrectly predicted a denormal number; and" | **No such element.** The helper never produces a denormal number. |
| 1 | "a final result selector circuit configured to select between the far path result and the close path result." | No such element. |
| 10 | "An apparatus comprising: a floating-point addition unit configured to generate a floating-point result by mathematically combining two floating-point operands together; and the floating-point addition unit comprising:" | Not supplied, as for claim 1. |
| 10 | "a radix shifter circuit configured to shift a radix point of a partial result," | No such element. |
| 10 | "a clamp circuit configured to detect, based upon a leading zero anticipator, if the partial result includes a denormal number and, if so, limit the radix shifting of the partial result, and" | **No such element; this decides it.** |
| 10 | "a normal-to-denormal correction circuit configured to provide an additional radix shift to convert a normal number to a denormal number in response to the leading zero anticipator incorrectly predicting a denormal number." | **No such element.** |
| 16 | "A system comprising: a memory configured to store two floating-point operands; and a processor comprising a floating-point addition unit comprising:" | Not supplied: the memory and processor are the user's computer. |
| 16 | "a close path circuit configured to compute a close path result based upon the two floating-point operands regardless of whether or not one or more of the two floating-point operands and the close path result includes a denormal number, wherein the close path circuit comprises: a radix shifter circuit configured to perform radix shifting of the close path result," | No such element. |
| 16 | "a clamp circuit configured to detect if the close path result includes a denormal number and, if so, limit a radix shifting of the close path result, and" | **No such element; this decides it.** |
| 16 | "a normal-to-denormal correction circuit configured to provide an additional radix shift to convert a normal number to a denormal number, if the clamp circuit incorrectly predicted a denormal number; and" | **No such element.** |
| 16 | "a final result selector circuit configured to select between a far path result and the close path result." | No such element. |

**Verdict: Does not read.** Every independent claim needs the clamp circuit and the
normal-to-denormal correction circuit. The design has neither.

### US 11,010,131 B2 (Altera, originally Intel): Does not read

Independent claims 1, 12 and 16 (columns 18 to 20). Claims 12 and 16 are short and broad, so they are
the ones to check most closely.

| Claim | Element (OCR) | Planned design |
|---|---|---|
| 1 | "An integrated circuit, comprising: a floating-point adder circuit that receives a first floating-point number and a second floating-point number and outputs a corresponding third floating-point number, wherein:" | Not supplied: the design is software and contains no integrated circuit. |
| 1 | "the first floating-point number and the second floating-point number have a first format, and the third floating-point number has a second format that is different than the first format;" | No such element. The helper returns the type it was given. |
| 1 | "the first floating-point number and the second floating-point number have a first dynamic range, and the third floating-point number has a second dynamic range that is less than the first dynamic range; and" | **No such element; this decides it.** |
| 1 | "the floating-point adder circuit includes a first shifter for denormalizing the first floating-point number and a second shifter for denormalizing the second floating-point number such that a normal-range result of the first floating-point number and the second floating-point number is converted to a subnormal range of the third floating-point number." | **No such element.** The helper removes small values; it converts nothing to a subnormal range. |
| 12 | "A method of operating an integrated circuit, the method comprising: with a floating-point adder on the integrated circuit, receiving a first floating-point number and a second floating-point number;" | Met by any program that adds two floating-point numbers on a CPU, so by the filters' additions. Not met by the helper, which adds nothing. |
| 12 | "with the floating-point adder, outputting a corresponding third floating-point number, wherein the first and second floating-point numbers have a first format having a first dynamic range, and wherein the third floating-point number has a second format having a second dynamic range that is less than the first dynamic range." | **No such element; this decides it.** The planned design describes no addition whose output format is narrower than its inputs. Checked in the code as built: see "Check of claim 12 against the code" below. |
| 16 | "An integrated circuit, comprising: a specialized processing block that comprises: a first multiplier configured to generate a first product; a second multiplier configured to generate a second product; and" | **Not supplied; this decides it.** The design is software and contains no integrated circuit or specialized processing block. |
| 16 | "a floating-point adder circuit that receives the first and second products and that generates a corresponding output, wherein the floating-point adder circuit is operable in a plurality of modes to support subnormal numbers." | **No such element.** The design supplies no adder circuit and sets no CPU floating-point mode (element 3). |

**Verdict: Does not read.** Claims 1 and 12 need an adder whose output format has less dynamic range
than its inputs. Claim 16 needs an integrated circuit with a multi-mode adder.

**Check of claim 12 against the code** (by an agent reading the source, 2026-12-03). The verdict
assumed that no addition in the design outputs a narrower format than its inputs. That holds:

- The flush itself adds nothing: it is a comparison and a choice.
- Every addition in the state it is applied to (`Svf`, `OnePole`, `Ballistics`, the reverb, delay and
  flanger loops, the sums at node inputs, clip mixing) takes f32 and gives f32. There is no f64 there.
- Elsewhere in the audio code, some f64 results are stored as f32: the noise generators' output
  (a product), the sampler's fractional position, baked curve values, and tables built ahead of time. In
  each, Rust's `+`, `-` or `*` gives an f64, and `as f32` is a separate conversion after it. The language
  has no addition of two f64 values that gives an f32.
- The code uses no fused multiply-add, processor intrinsics or `unsafe` in these crates. The compiled
  machine code was not inspected.

### US 12,710,924 B2 (Centreon): Does not read

Independent claim 1 only (column 14); claims 2 to 10 depend on it.

| Claim | Element (OCR) | Planned design |
|---|---|---|
| 1 | "An adder circuitry for adding a first operand and a second operand, wherein the first operand comprises a first exponent and a first mantissa, the second operand comprises a second exponent and a second mantissa, and the adder circuitry comprises:" | Not supplied: the design is software and contains no adder circuitry. |
| 1 | "an exponent subtractor, configured to receive the first exponent and the second exponent for computing an exponent difference between the first exponent and the second exponent;" | No such element. |
| 1 | "a near-path logic circuit, coupled to the exponent subtractor for receiving the exponent difference, and configured to receive the first mantissa and the second mantissa for computing a near-path result according to the exponent difference, the first mantissa and the second mantissa;" | No such element. |
| 1 | "a far-path logic circuit, coupled to the exponent subtractor for receiving the exponent difference, and configured to receive the first mantissa and the second mantissa for computing a far-path result according to the exponent difference, the first mantissa and the second mantissa; and" | No such element. |
| 1 | "a selection logic, coupled to the exponent subtractor, the near-path logic circuit and the far-path logic circuit for receiving the exponent difference, the near-path result and the far-path result, and configured to select one of the near-path result and the far-path result as an adder output according to the exponent difference;" | No such element. |
| 1 | "wherein the near-path logic circuit comprises: a first shifter, configured to receive the first mantissa and perform a shifting operation upon the first mantissa to generate a first shifted result; a second shifter, configured to receive the second mantissa and perform the shifting operation upon the second mantissa to generate a second shifted result;" | **No such element; with the four subtractors below, this decides it.** |
| 1 | "a first mantissa subtractor, configured to receive the first mantissa and the second mantissa, and compute a first subtraction result by subtracting the second mantissa from the first mantissa; a second mantissa subtractor, configured to receive the second mantissa and the first mantissa, and compute a second subtraction result by subtracting the first mantissa from the second mantissa;" | **No such element.** |
| 1 | "a third mantissa subtractor, configured to receive the second mantissa and the first shifted result, and compute a third subtraction result by subtracting the first shifted result from the second mantissa; a fourth mantissa subtractor, configured to receive the first mantissa and the second shifted result, and compute a fourth subtraction result by subtracting the second shifted result from the first mantissa; and" | **No such element.** |
| 1 | "a mid-selection logic coupled to the first mantissa subtractor, the second mantissa subtractor, the third mantissa subtractor, and the fourth mantissa subtractor for receiving the first subtraction result, the second subtraction result, the third subtraction result, and the fourth subtraction result, wherein the mid-selection logic selects one of the first subtraction result, the second subtraction result, the third subtraction result, and the fourth subtraction result." | No such element. |

**Verdict: Does not read.** The claim needs a near-path circuit with two shifters and four mantissa
subtractors. The design works on whole values and has no mantissa arithmetic.

## Search log

All web searches were run on 2026-12-03 with the search tool, which does not query the patent
databases directly. "Hits" is the number of results returned (about 10 each).

| Database | Query | Date | Hits | Result |
|---|---|---|---|---|
| Web search (extended) | patent denormal subnormal floating point audio filter feedback flush to zero threshold software | 2026-12-03 | ~10 | US 6,732,134, US 7,346,643, US 8,024,393 found; no audio flush patent |
| Web search | Laurent de Soras "Denormal numbers in floating point signal processing applications" | 2026-12-03 | ~10 | Paper and musicdsp pages located |
| Web search | patents.google.com "denormal" digital audio recursive filter "add" offset anti-denormal noise patent | 2026-12-03 | ~10 | US 4,920,507 (expired), US 5,170,369 (E-mu dynamic IIR audio filter; only a search snippet seen, no dates or claims read, term not checked; snippet does not mention denormals) |
| Web search (extended) | patent "denormal" OR "denormalized" OR "subnormal" audio signal processing digital filter reverb "set to zero" threshold method claims | 2026-12-03 | ~10 | Reverb and noise-reduction patents seen in results do not mention denormals in the snippets; claims not read |
| Web search (extended) | "denormal" patent claim "audio" "floating-point" "magnitude" "less than" threshold "set to zero" recursive filter feedback delay "digital signal" | 2026-12-03 | ~10 | Same hardware patents; no new candidate |
| Web search | patent "denormalized numbers" "reverberator" OR "feedback delay" OR "IIR" avoid performance penalty adding noise offset audio plugin | 2026-12-03 | ~10 | No patent |
| Web search | google patents "subnormal" floating point "digital audio" "flush" state variable filter patent US | 2026-12-03 | ~10 | US 5,170,369, US 7,660,839 (Cirrus Logic, overload recovery, not about denormals, claims not read); no candidate |
| Web search (extended) | patent method preventing denormal numbers in audio effect plug-in processing "denormal" Steinberg OR Ableton OR "Native Instruments" OR Waves OR Avid OR Apple | 2026-12-03 | ~10 | No vendor patent |
| Web search | "denormal" "audio" patent US "feedback loop" "signal graph" OR "node graph" digital audio workstation floating point underflow zero | 2026-12-03 | ~10 | Also surfaced US 5,943,249 (pipelined denormalization of results, hardware, 1999) and US 6,219,684 (underflow handlers rounding, not read); neither examined |
| Google Patents (page fetch) | US6732134B1, US7346643B1, US8024393B2, US4920507A, US9092256B2 | 2026-12-03 | 5 pages | Bibliographic data read; claims of 6,732,134 only paraphrased by the fetch tool; claims of the others not read |
| Google Patents (citation list) | cited-by and similar documents of US 6,732,134 | 2026-12-03 | 5 | US 8,996,600 (Altera), US 9,092,256 and US 9,092,257 (IBM), US 5,943,249, WO2002023326A1. None mentions audio. Hardware. See Open uncertainties |
| USPTO PDF (`image-ppubs.uspto.gov/dirsearch-public/print/downloadPdf/8996600`) | US 8,996,600 B1, claims (stage 2) | 2026-12-03 | 1 document | All 19 claims read from the page images (columns 8-10). Source of the claim text in Claim analysis |
| Google Patents (page fetch) | US8996600B1, claims (stage 2) | 2026-12-03 | 1 page | Claims present, but the fetch tool returned only short quotes and paraphrase. They agree with the USPTO text on the independent claims (1, 8, 14) and the deciding element |
| Web search | US 8996600 claim 1 "Circuitry for operating on floating-point numbers" "said adder operates on said operator output to complete said subnormal operation" (stage 2) | 2026-12-03 | 10 | Also surfaced US 8,214,417, US 8,898,214, US 9,830,129, US 10,108,398, US 11,010,131 and US 12,710,924 (floating-point hardware by title); added as Candidates rows 4-9 |
| Google Patents (page fetch) | US8214417B2, US8898214B2, US9830129B2, US10108398B2, US11010131B2, US12710924B2 (stage 2) | 2026-12-03 | 6 pages | Dates and status read through the fetch tool, for Candidates rows 4-9. Pages were cut off at 100,000 characters for all but US8214417B2 |
| USPTO PDF (`image-ppubs.uspto.gov/dirsearch-public/print/downloadPdf/<number>`) | 8214417, 9830129, 10108398, 11010131, 12710924 (stage 2) | 2026-12-03 | 5 documents | All claims read from the page images. Source of the claim text in Claim analysis. 8898214 was also downloaded but not read, as it is shown as fee-expired |

Refused or failed:
- Google Patents query endpoint (`patents.google.com/xhr/query?...q=denormal audio filter`): refused by
  the permission classifier; not retried or worked around.
- Google Patents search page (`patents.google.com/?q=denormal+audio+filter+feedback`): returned only
  the page heading (the search is script-rendered), no results.
- Espacenet REST search (`txt="denormal" and txt="audio"`): HTTP 403.
- USPTO Patent Public Search (`ppubs.uspto.gov ... q=denormal AND audio`): returned only the page
  title, no results.
- de Soras's own site `ldesoras.free.fr`: TLS certificate mismatch; web.archive.org: fetch not
  permitted; `other001.txt` on musicdsp.org: HTTP 404; the musicdsp.org PDF returned compressed
  binary that the tools could not read.
- Stage 2, for the claims of US 8,996,600: `patents.justia.com` HTTP 403, `freepatentsonline.com`
  HTTP 403, `patentguru.com` HTTP 468; none retried.

## Open uncertainties

- The patent search has not been run on Google Patents, Espacenet or USPTO full text. The claim
  "no candidate found" holds only for the web-search queries above. A human should run, on those
  databases, at least: `denormal OR subnormal OR "flush to zero"` combined with `audio`, `filter`,
  `reverb`, `delay`, and CPC H03H 17 (digital filters), G10K 15/08 (reverberation), G10H, G06F 7/483.
- The text of de Soras's paper was not read directly; its date (2002.01.11) and the described
  methods come from a web-search summary. Open the PDF and confirm the date and which methods
  (replace by 0 after a test, add a constant, etc.) it describes, and whether it names a threshold.
- No dated prior art found for elements 2a, 2b, 2d, 2e individually (filter, level detector, FDN
  and plate reverb, flanger feedback), nor for flushing at per-block granularity. Mozilla bugs lack
  exact dates (page shows only "12 years ago").
- US 8,996,600 (Altera), US 9,092,256 and US 9,092,257 (IBM) are now Candidates rows 1-3. They
  concern hardware that handles denormal operands, not a software flush of audio state. The claims
  of US 8,996,600 were read in stage 2 (see Claim analysis). The IBM claims were not read, so the
  note clears those two only by their fee-expired status, which Google Patents calls an assumption
  and shows without a dated lapse event. A human must decide whether to accept that, confirm it in
  USPTO Patent Center, or ask for their claims to be analysed. US 5,943,249 and US 6,219,684
  likewise not read.
- US 8,898,214 (Candidates row 5) is in the same position as the two IBM patents: cleared only by
  Google Patents' "Expired - Fee Related" status, with no dated lapse event and its claim text not
  read. The same human decision applies.
- The verdict on US 11,010,131 claim 12 rests on no addition in the design giving a narrower format
  than its inputs. An agent checked the source for this (see Claim analysis). It also treats a
  conversion from f64 to f32 after an addition as a separate step, not as the adder's output. A human
  should confirm that reading, as the claim is broad.
- Whether the user's CPU itself uses any of these hardware patents was not analysed. A human should
  confirm that this is outside the check.
- The patents cited on the front pages of rows 3, 4 and 6 to 9 were not followed up. They may include
  more hardware patents on subnormal handling.
- The quotes in Claim analysis were transcribed from page images; check them against the PDFs before
  relying on exact wording.
- Claims of the expired patents were not read in full; they are listed only for completeness.
- Element 4 (identical real-time and offline output) has no prior-art search; I saw no patent
  touching it.
