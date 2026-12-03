# Patent status of aligning recorded audio with playback across two WASAPI shared-mode streams

Research note, 2026-12-03. This is not legal advice. It records what primary sources show, so a
reviewer can check it.

## Planned design

Aligning recorded audio with playback when a Windows audio interface's input and output are two
separate WASAPI shared-mode streams, on the same hardware clock, whose callbacks run on separate
threads with an unknown phase. Elements:

- **E1.** The input callback pushes samples into a lock-free single-producer single-consumer
  (SPSC) ring. The output callback pops what it needs and processes input and output together.
- **E2.** Each input packet carries a capture timestamp (the performance-counter time of its first
  frame). The input side publishes it, with the running count of frames pushed, through atomics.
- **E3.** At each output callback, the capture time of the first sample popped = that timestamp +
  (frame offset / sample rate). Input latency in frames = (output callback time - capture time of
  the first popped sample) x sample rate. Output latency in frames = (time this buffer will be
  heard - output callback time) x sample rate.
- **E4.** The recorder shifts a finished or running take earlier on the timeline by input latency +
  output latency, a whole number of frames, so it lines up with the tracks the musician heard.
- **E5.** The ring is sized from the real packet and buffer sizes. Under-runs give silence,
  over-runs drop samples.

Not in the design: drift correction between two clocks, adaptive resampling, loopback test signals
or correlation to measure latency, network synchronisation.

## Summary

| Technique | Verdict | Confidence |
|---|---|---|
| Two-stream capture/render alignment by capture timestamp (E1-E5) | **Does not read** on any granted patent treated as in force (rows 4, 5, 7, 8, 9, 10, 11, 12, 14). Rows 1, 3, 6 and 13, and the CN member of row 2, are recorded as lapsed for unpaid fees. The only **Unclear** results are applications that were never granted and are shown as withdrawn, abandoned or ceased (see Family members). | Medium on the claims: the independent claims of all nine patents were read in full from USPTO or EPO PDFs. Low on completeness: Google Patents' search form and Espacenet could not be queried. Statuses are from Google Patents, read by an agent; no person checked them. |
| The same as built: E1-E5 with an origin time, gaps measured against a due time, silence and discarding (B1-B3) | **Does not read** on the same nine granted patents, nor on the published claims of CN116458136A (pending), where only the smoothing step is clearly missing. See **As-built claim check** | Medium on the granted claims, read from the USPTO and EPO PDFs. Lower on CN116458136A: its claims came through a fetch tool, were translated by an agent, and may change. Done by an agent; no person checked it |
| Gap handling and restarting as built (B1-B3), against the eight patents found for it (B-1 to B-8) | **Does not read** on any of the eight. Closest: US10412425B2 (Meta) in wording, which needs video data-units, adjusted start times and multiplexing; US9521057B2 (Amazon) in behaviour, which needs accelerated playback and a return to the nominal buffer size. See **As-built claim check, second round** | Medium on the claims: all independent claims were read from the USPTO and EPO PDFs. Low to medium on completeness, by the search's own account. Done by agents; no person checked it |

The verdicts hold for the design as written and the code as checked. These changes would need a new check:

- Letting the number of frames left waiting shrink again after it has grown, by faster reading or by
  discarding (B-5).
- Recording video with the audio (B-1).
- Smoothing, filtering or averaging the capture timestamps or the times predicted from them (row 9
  and its pending CN member).
- Measuring latency by recording the output back, with a test signal, or by analysing or correlating
  the recorded audio (rows 4, 7, 8, 10, 14).
- Sharing measured latencies between machines or through a server (rows 5, 7).
- Changing the sample rate from the ring's fill level and the thread latency (row 1).

## Prior art

- **E1 (SPSC ring).** Lamport, "Proving the Correctness of Multiprocess Programs", IEEE
  Transactions on Software Engineering SE-3(2), March 1977, pp. 125-143
  ([Microsoft Research page](https://www.microsoft.com/en-us/research/publication/proving-correctness-multiprocess-programs/),
  [PDF](https://microsoft.com/en-us/research/uploads/prod/2016/12/Proving-the-Correctness-of-Multiprocess-Programs.pdf)).
  The date and citation are confirmed. That the paper contains the bounded producer/consumer
  buffer was not confirmed from the page (it shows only mutual exclusion and the bakery
  algorithm); the PDF is scanned and unreadable here. Related: "Single-Producer/Single-Consumer Queues on Shared Cache Multi-Core Systems" has a
  section "Lamport's circular buffer" and a citation key `Lamport77`
  ([arXiv 1012.1824](https://arxiv.org/pdf/1012.1824); authors and year not read from the
  dump). See Open uncertainties.
- **E2 (capture timestamp of the first frame of each packet).**
  - PortAudio proposal 015, dated 2002-10-18: the callback receives "the time at which the first
    sample of the input buffer was received at the ADC input", the output buffer's DAC time, and
    the callback start time; "partially implemented in the v19-devel branch"
    ([proposal](https://portaudio.com/docs/proposals/015-ImproveCallbackTimestampInfo.html)).
    Current field definitions: inputBufferAdcTime, currentTime, outputBufferDacTime
    ([PortAudio docs](https://portaudio.com/docs/v19-doxydocs/structPaStreamCallbackTimeInfo.html)).
    A dated source copy with the struct: portaudio.h, `$Id: portaudio.h 1083 2006-08-23`
    ([Praat sources 4.6.07](https://www.fon.hum.uva.nl/praat/old/src/sources_4607/audio/portaudio.h)).
  - WASAPI: `IAudioCaptureClient::GetBuffer` returns the device position and a performance-counter
    value, "a time stamp for the first audio frame in the data packet", converted to 100 ns units
    as 10,000,000 x t / f; minimum client Windows Vista. The page's own date is 2018-12-05
    (a revision date, not the first publication)
    ([Microsoft Learn](https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nf-audioclient-iaudiocaptureclient-getbuffer)).
  - Publishing the timestamp together with a running pushed-frame count through atomics: no
    public description found. See Open uncertainties.
- **E3 (latency from timestamps).** The same PortAudio proposal and field definitions supply the
  three times (capture time of the first input sample, callback time, time the first output sample
  leaves the DAC) from which input and output latency are differences. No source seen states the
  formula in frames, or derives the capture time of a ring-popped sample from timestamp + offset /
  rate. The arithmetic is elementary, but see Open uncertainties.
- **E4 (shifting the take earlier by the latency).** Audacity 1.3.12 manual, captured 2010-03-25:
  "Audacity will apply the Latency Correction by pushing the newly-recorded track back by the
  Latency Correction amount" (a negative amount moves the track earlier). The amount is entered by
  the user after a loopback click test, so this is prior art for the shift only, not for the
  computed offset
  ([manual copy](https://discmaster.textfiles.com/file/36972/maximum-cd-2010-09.iso/DiscContents/audacity-win-unicode-1.3.12.exe/{app}/help/manual/latency_test.html?html=true)).
  The earliest release of this feature was not found.
- **E5 (sizing; under-run silence, over-run drop).** No dated source gathered. See Open
  uncertainties.

## Candidates

Patents that might cover an element of the design and might still be in force. Status was filled
in by an agent from Google Patents, under the rule stated below the table. "Est. term end" is
filing date + 20 years; where Google Patents shows an adjusted expiry it is given as "Google:
date". Term adjustments printed on the patents: row 1, 98 days; row 4, 135; row 5, 87; row 7, 0
(with a terminal disclaimer); row 8, 447; row 9, 364; row 10, 1138; row 11, 250; row 14, 0.

| # | Patent | Assignee | Priority / filing | Est. term end | Element it may touch | Link | Status |
|---|---|---|---|---|---|---|---|
| 1 | US10013229B2, "Signal synchronization and latency jitter compensation for audio transmission systems" (independent claims 1, 14, 22: detect actual latency between an audio capture thread and an audio playback thread; determine virtually and physically buffered samples; modify sample rate; synchronize input and output) | Intel Corp | 2015-04-30 / 2015-04-30 (US14/700,481), granted 2018-07-03 | 2035-04-30; Google: 2035-08-06 | E3 (latency between capture and playback threads), E5 (buffering); claims also modify sample rate, which the design does not | [Google Patents](https://patents.google.com/patent/US10013229B2/en) | **Lapsed (fees)**: "Expired - Fee Related"; "Lapsed due to failure to pay maintenance fee", effective 2026-07-03; read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |
| 2 | Family of WO2016175920A1: EP16786875.1 and CN201680020077.2 (published as EP3289588A1/A4, never granted, and CN107430503B, granted 2021-11-23) | Intel Corp | 2015-04-30 / PCT filed 2016-03-07 | 2036-03-07 | Same as row 1 | [WO2016175920A1](https://patents.google.com/patent/WO2016175920A1/en) | One status per member (EP, CN, WO): see **Family members** below |
| 3 | US8369251B2, "Timestamp quality assessment for assuring acoustic echo canceller operability" (claim 1: adjust a render or capture audio queue "based at least in part on an offset of respective timestamps of the render stream and the capture stream"; timestamp drift-rate threshold, full or half duplex) | Microsoft Corp / Microsoft Technology Licensing | 2008-06-20 / 2008-06-20 (US12/143,625), granted 2013-02-05 | 2028-06-20; Google: 2031-03-07 | E2, E3 (render and capture timestamps in separate streams) | [Google Patents](https://patents.google.com/patent/US8369251B2/en) | **Lapsed (fees)**: "Expired - Fee Related"; the legal events show a lapse for unpaid maintenance fees on 2025-03-10; read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |
| 4 | US9412390B1, "Automatic estimation of latency for synchronization of recordings in vocal capture applications" (claim 1: estimate round-trip latency through the audio subsystem by feedback recording and analysis; adapt timing of captured vocals to a backing track; claim 1 does not recite a pulse or loopback, dependent claims 4-5 do) | Smule, Inc. | Google: 2010-04-12 and provisional 2013-03-15 / 2014-03-17, granted 2016-08-09 | 2034-03-17; Google: 2034-07-30 | E4 (shift capture to align with backing track); the design measures no round trip by feedback | [Google Patents](https://patents.google.com/patent/US9412390B1/en) | **Treated as in force**: "Active, expires 2034-07-30"; read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |
| 5 | US10284985B1, "Crowd-sourced device latency estimation for synchronization of recordings in vocal capture applications" (independent claims 1 and 10: a server or crowd-sourcing method gathers latencies from some devices and supplies them to others) | Smule, Inc. | Google: 2013-03-15 / 2016-06-09 (US15/178,234), granted 2019-05-07 | 2034-03-17 (parent filing); Google: 2034-06-12 | E4 | [Google Patents](https://patents.google.com/patent/US10284985B1/en) | **Treated as in force**: "Active, expires 2034-06-12"; read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |
| 6 | US11146901B2, same title (independent claim 12: receive audio feature analysis of a first capture, estimate round-trip latency through the first device's audio subsystem, supply it to a second computing device) | Smule, Inc. | Google: 2013-03-15 / 2019-05-06 (US16/403,939), granted 2021-10-12 | 2034-03-17; Google: 2034-03-17 | E4 | [Google Patents](https://patents.google.com/patent/US11146901B2/en) | **Lapsed (fees)**: "Expired - Fee Related"; "Lapsed due to failure to pay maintenance fee", effective 2025-10-12; read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |
| 7 | US11997459B2, same title (independent claims 1 and 12: estimate round-trip latency from audio feature analysis, supply it to a second device) | Smule, Inc. | Google: 2013-03-15 / 2021-10-11, granted 2024-05-28 | 2034-03-17; Google: 2034-03-17 | E4 | [Google Patents](https://patents.google.com/patent/US11997459B2/en) | **Treated as in force**: "Active", anticipated expiration 2034-03-17; read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |
| 8 | US12425684B2, "Synchronizing bluetooth data capture to data playback" (independent claims 1 and 14: align audio captured by a wireless headset with playback using a feedback microphone and cross correlation, then shift and trim) | Bose Corporation | Google: 2020-07-28 / 2021-07-15, granted 2025-09-23 | 2041-07-15; Google: 2042-10-05 | E4 (shift captured audio to line up with playback); description estimates delay by cross-correlation, which the design excludes | [Google Patents](https://patents.google.com/patent/US12425684B2/en) | **Treated as in force**: "Active, expires 2042-10-05"; read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |
| 9 | US12513090B2, "Timestamp smoothing to remove jitter" (claim 1: smooth timestamps of audio packets from input timestamps and packet lengths) | Dolby Laboratories Licensing Corp | 2020-11-17 / 2021-11-17, granted 2025-12-30 | 2041-11-17; Google: 2042-11-16 | E2 (per-packet timestamps); the design does not smooth them | [Google Patents](https://patents.google.com/patent/US12513090B2/en) | **Treated as in force**: "Active, expires 2042-11-16"; read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |
| 10 | US8503669B2 (published as US20090252343A1, "Integrated latency detection and echo cancellation": measure latency between audio source and speaker, delay the echo-canceller reference by it) | Sony Computer Entertainment Inc. (now Sony Interactive Entertainment) | 2008-04-07 / 2008-04-07, granted 2013-08-06 | 2028-04-07; Google: 2031-05-20 | E3 (measuring output latency), weak | [Google Patents](https://patents.google.com/patent/US8503669B2/en), [application page](https://patents.google.com/patent/US20090252343A1/en) | **Treated as in force**: "Active, expires 2031-05-20"; read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |
| 11 | US9386123B2, "Distributed audio playback and recording" (abstract: server records and plays back audio through a buffer, ring-buffer read positions computed from master clock information, with a delay; independent claims 1, 8, 15, 18 and 23 all need network connections and a network-address mapping interface) | Adobe Inc. | 2013-07-23 / 2013-07-23, granted 2016-07-05 | 2033-07-23; Google: 2034-03-30 | E1, E5 (ring buffer for record and playback in a workstation), weak | [Google Patents](https://patents.google.com/patent/US9386123B2/en), [application page](https://patents.google.com/patent/US20150032797) | **Treated as in force**: "Active, expires 2034-03-30"; read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |
| 12 | EP3159776B1, "Arrangement to measure and use latency between an input interface and an output interface of a processing device" (granted claims 1 and 5: an optical sensor on a mouse port captures a moving image on the screen; the stage 1 summary here described the WO application, not the granted claims) | Ecole Nationale de l'Aviation Civile | EP15306665.9 filed 2015-10-19 / PCT filed 2016-10-17; EP granted 2019-11-20 | 2035-10-19 (EP filing date + 20 years; Google: 2035-10-19) | E3 (input-to-output latency on one clock), weak | [EP3159776B1](https://patents.google.com/patent/EP3159776B1/en), [WO2017067874A1](https://patents.google.com/patent/WO2017067874A1/en) | **Treated as in force**: the page's label is "Active", though its events show lapses in every designated state except Hungary, for which no event is shown (DE 2021-05-01, FR 2020-10-31, GB 2020-10-19); read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |
| 13 | US8264934B2, "Multitrack recording using multiple digital electronic devices" (start signals between recorder devices; independent claims 1 and 20) | BBY Solutions, Inc. | 2007-03-16 / 2007-03-16 (US11/724,749), granted 2012-09-11 | 2027-03-16; Google: 2031-02-28 | E4 (aligning a new track with earlier ones), weak | [Google Patents](https://patents.google.com/patent/US8264934B2/en) | **Lapsed (fees)**: "Expired - Fee Related"; "Lapsed due to failure to pay maintenance fee", effective 2020-09-11; read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |
| 14 | US12586606B1, "Audio alignment systems and techniques" (independent claims 1, 11, 20: offset between a backing track and a recording made while it plays, found by correlating feature frames) | Moises Systems, Inc. | 2025-06-18 / 2025-06-18 (US19/242,228), granted 2026-03-24 | 2045-06-18; Google: 2045-06-18 | E4 (aligning a take with the tracks the musician heard) | [Google Patents](https://patents.google.com/patent/US12586606B1/en) | **Treated as in force**: "Active", anticipated expiration 2045-06-18; read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |

Statuses were filled in by an agent, not a person. As relayed by the agent that launched this
step, the developer, Chris Paro, replaced the human status check for this work with a rule: a page
showing the patent expired, or lapsed for unpaid fees, is recorded as such ("Expired - Fee Related"
counts as lapsed even beside a later expiry date); anything else, or an unreadable status, is
**Treated as in force**. No person has checked these statuses. Google Patents calls each status "an
assumption and is not a legal conclusion".

### Family members

Each member's own Google Patents page was opened, except where the table says otherwise. The rule
has no value for an application that was withdrawn, abandoned or ceased without a grant, so those
are also **Treated as in force**, beside what the page shows. They have no granted claims.

| Row | Member | Page shows | Status | Verdict |
|---|---|---|---|---|
| 1, 2 | [CN107430503B](https://patents.google.com/patent/CN107430503B/en) (Intel) | "Expired - Fee Related"; "Termination of patent right due to non-payment of annual fee", 2026-03-13 | **Lapsed (fees)**; read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 | Not needed |
| 1, 2 | [EP3289588A1/A4](https://patents.google.com/patent/EP3289588A4/en) (Intel, EP16786875.1) | "Withdrawn"; application deemed withdrawn, effective 2024-04-03; no B1 listed | **Treated as in force**; read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 | Unclear: no granted claims exist; see Claim analysis |
| 1, 2 | [WO2016175920A1](https://patents.google.com/patent/WO2016175920A1/en) (Intel) | "Ceased" | **Treated as in force**; read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 | Unclear: no granted claims exist; see Claim analysis |
| 9 | [CN116458136A](https://patents.google.com/patent/CN116458136A/en) (Dolby; not found in stage 1) | "Pending"; examination requested 2023-12-08; no grant shown | **Treated as in force**; read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 | Does not read, on the published claims |
| 9 | [WO2022108979A1](https://patents.google.com/patent/WO2022108979A1/en) (Dolby) | "Ceased"; did not enter the European phase | **Treated as in force**; read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 | Unclear: no granted claims exist |
| 10 | [WO2009126410A2](https://patents.google.com/patent/WO2009126410A2/en) (Sony) | "Ceased"; did not enter the European phase | **Treated as in force**; read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 | Unclear: no granted claims exist |
| 12 | [HK1237060A1](https://patents.google.com/patent/HK1237060A1/en) (ENAC) | No status label; the EP page shows HK event code "WD" on 2024-05-17 | **Treated as in force** (status not readable); read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 | Does not read, on the published claims |
| 12 | [US20180307330A1](https://patents.google.com/patent/US20180307330A1/en) (ENAC) | "Abandoned", 2020-10-10 | **Treated as in force**; read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 | Unclear: no granted claims exist |
| 12 | [CN109074183A](https://patents.google.com/patent/CN109074183A/en) (ENAC) | "Withdrawn", 2021-10-08 | **Treated as in force**; read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 | Unclear: no granted claims exist |
| 12 | [WO2017067874A1](https://patents.google.com/patent/WO2017067874A1/en) (ENAC) | "Ceased" | **Treated as in force**; read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 | Unclear: no granted claims exist |
| 13 | [US20130039157A1](https://patents.google.com/patent/US20130039157A1/en) (BBY) | "Abandoned" | **Treated as in force**; read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 | Unclear: no granted claims exist |
| 13 | [WO2008115347A1](https://patents.google.com/patent/WO2008115347A1/en) (BBY) | "Ceased" | **Treated as in force**; read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 | Unclear: no granted claims exist |

Rows 4 to 7 are one Smule family, each with its own row. No other member was seen for rows 3, 8 and
11. Row 14's front page cites a search report for PCT/US2025/034540, whose publication was not
found (see Open uncertainties). A US application published before its own patent is not listed
separately.

Expired by term (filing date + 20 years, plus any printed term adjustment, is in the past), listed
for completeness and needing no check:

- US7120259B1, "Adaptive estimation and compensation of clock drift in acoustic echo cancellers",
  Microsoft, filed 2002-05-31, Google adjusted expiry 2024-11-12. Relevant: it computes capture
  delay and render offset and moves the render read pointer
  ([Google Patents](https://patents.google.com/patent/US7120259)).
- US8037220B2 (published as US20100042238A1), Apple inventors Moore, Stewart and Lengeling,
  priority 2004-06-25, Google adjusted expiry 2024-08-11. Relevant: presentation-latency
  compensation and clock-drift resampling for multiple devices, with ring buffers
  ([Google Patents](https://patents.google.com/patent/US20100042238)).

Seen and set aside (not term expiry, so not "needing no check" by the rule above; the reasons are
from the Google Patents pages):

- US20200133619A1 (Drivetime Inc), shown as abandoned after an unanswered office action
  ([page](https://patents.google.com/patent/US20200133619A1/en)). It also compares output and
  microphone signals, which the design does not.
- US10582461B2 and US10602468B2 (Summit Wireless): wireless sample-clock recovery and
  presentation timestamps, claims concern clock band-limiting, not in the design
  ([page 1](https://patents.google.com/patent/US10582461B2/en),
  [page 2](https://patents.google.com/patent/US10602468B2/en)).
- US11335326B2 (Spotify): text-to-snippet assembly, no capture or latency content seen
  ([page](https://patents.google.com/patent/US11335326B2/en)).
- US12101368B2 (Google): layer capture for media items; no input-to-output latency measurement
  seen ([page](https://patents.google.com/patent/US12101368B2/en)).

## Claim analysis

Covers every row **Treated as in force**. Quotes from US patents were transcribed by the agent from
the page images of the USPTO PDF, which has no text layer: treat them as OCR. Quotes from EP3159776B1
come from the text layer of the EPO PDF. Quotes marked "via fetch tool" were extracted from a Google
Patents page by the fetch tool's model and not seen on the page itself. "None" means the design has
no such element. A patent reads only if every element of some independent claim is met.

### Row 4: US9412390B1 (Smule). Does not read

| Element of claim 1 (method) | Design |
|---|---|
| "using a portable computing device for vocal performance capture, the portable computing device having a touch screen, a microphone interface and a communications interface" | May be met by a touch-screen laptop recording a voice. Not relied on |
| "estimating a round-trip latency through an audio subsystem of the portable computing device using feedback recording and analysis of recorded audio" | **None.** E3 computes latency from timestamps; no output is recorded back and no recorded audio is analysed |
| "based on the estimated round-trip latency ... adjusting operations of the portable computing device to adapt timing, latency, and/or synchronization of the vocal performance captured ... relative to a backing track or vocal accompaniment" | E4 makes such an adjustment, but not from a latency estimated as above |

Claim 11 (device) has the same estimating element, word for word, and fails on it too. **Missing:**
"using feedback recording and analysis of recorded audio". Prior art before the earliest claimed
date (2013-03-15): the Audacity manual (2010-03-25) has a loopback test and the shift; PortAudio
proposal 015 (2002-10-18) has latency from timestamps. The patent names its 2010 and 2012
applications only as related, so the 2010-04-12 date Google shows is not a claimed priority.

### Row 5: US10284985B1 (Smule). Does not read

| Element of claim 1 (system) | Design |
|---|---|
| "a network-resident media content server or service platform" | **None** |
| "a non-transitory memory"; "one or more hardware processors" causing the server to perform the operations | **None**: no server |
| "receiving, for audio signal captures performed at a first subset of a plurality of network-connected computing devices ..., computationally-determined temporal offsets between audio features of the respective audio captures and one or more corresponding audio signals" | **None**: no feature analysis, no other devices |
| "characterizing a round-trip latency through audio systems of devices that match the hardware and software configuration of the first subset" | **None**: E3 is per stream, on the machine itself |
| "supplying the characterized round-trip latency to device instances of the first subset" | **None** |

| Element of claim 10 (method) | Design |
|---|---|
| "crowdsourcing round-trip latency characterizations for a plurality of network-connected computing devices" | **None** |
| "sampling a first number of network-connected computing devices of the first subset ..., wherein the sampling includes audio signal captures and determinations of temporal offset between audio features" | **None** |
| "supplying the characterized round-trip latency to a first network-connected computing device of the first subset" | **None** |

**Missing:** the server, the crowd-sourced devices and the audio-feature offsets. Prior art: as row 4.

### Row 7: US11997459B2 (Smule). Does not read

| Element of claims 1 (device) and 12 (method) | Design |
|---|---|
| Claim 1 only: "one or more processors coupled to at least one non-transitory memory" | Any computer |
| "estimating a round-trip latency through a first audio subsystem of a first computing device based on automatically determined audio feature analysis information of a first audio capture captured by the first computing device" | **None.** E3 uses timestamps, never the content of the audio |
| "supplying the round-trip latency to a second computing device for use in connection with vocal performance captures by the second computing device" | **None.** The latency stays on the machine |

**Missing:** both the audio feature analysis and the supply to a second device. Prior art: as row 4.

### Row 8: US12425684B2 (Bose). Does not read

| Element of claim 1 (system) | Design |
|---|---|
| "transmitting an audio output from a user device to a wireless audio device"; "receiving a captured audio at the user device from the wireless audio device" | Possible if the Windows endpoint is a Bluetooth headset. Not relied on |
| "capturing, using a feedback microphone included in the wireless audio device, a feedback signal" that is a function of the delay, the audio output and the captured audio; "receiving the feedback signal at the user device" | **None** |
| "removing the component associated with the captured audio from the feedback signal to generate an updated feedback signal" | **None** |
| "determining the delay by performing a cross correlation between the updated feedback signal and the audio output transmitted by the user device" | **None**: correlation is excluded from the design |
| "applying the delay to the captured audio to effectively shift the captured audio by the delay" | E4 shifts the take, by a delay found another way |
| "trimming the delayed captured audio according to the audio output"; "synchronizing the trimmed captured audio with the audio output" | E4 lines the take up; the design states no trim |

Claim 14 (method performed by the wireless audio device) has the same feedback-microphone, removing
and cross-correlation elements. **Missing:** the feedback signal and the cross correlation. Prior
art before 2020-07-28: PortAudio (2002) and Audacity (2010), as above.

### Row 9: US12513090B2 (Dolby). Does not read

| Element of claims 1 (method) and 13 (system) | Design |
|---|---|
| "receiving ... a series of input timestamps for audio packets and their respective packet lengths" | E2: a capture timestamp per packet, with a running frame count |
| "estimating ... an initial timestamp based on the series of input timestamps, the packet lengths and a sample time" | **None.** E3 takes one packet's timestamp + frame offset / sample rate; no initial timestamp is estimated from a series |
| "storing each estimated initial timestamp in a rolling history array of length Ns"; "sorting the rolling history array"; "determining a new estimate of the initial timestamp based on the sorted rolling history array" | **None** |
| "calculating a mean and variance of the new estimated initial timestamp"; "determining whether a future predicted timestamp will be stable based on the variance"; stopping, and setting the estimate to the last mean | **None** |
| "calculating ... a predicted timestamp based on the estimated initial timestamp" | **None** |
| "smoothing ... the predicted timestamp" | **None.** Timestamps are used as delivered |

Claim 14 is a medium for the operations of claim 1. **Missing:** the rolling history array, its
statistics and the smoothing. Prior art before 2020-11-17 for per-packet timestamps: PortAudio
(2002), and WASAPI's `GetBuffer` (Microsoft page dated 2018-12-05).

**CN116458136A (pending).** Published claim 1 (Chinese, via fetch tool) is broader: it has no
history array. It receives timestamps and packet lengths, estimates an initial timestamp, computes a
predicted timestamp, then "对所述预测时间戳进行平滑处理" (smooths the predicted timestamp; agent's
translation). The design does not smooth, so it **does not read** on the claims as published. They
may change before any grant.

### Row 10: US8503669B2 (Sony). Does not read

| Element of claim 1 (method) | Design |
|---|---|
| "an echo canceller coupled to the speaker and microphone" | **None** |
| "measuring a frequency dependent latency between the signal from the source of audio output and the speaker, wherein measuring the frequency dependent latency includes applying a broadband white noise calibration signal to the speaker", capturing it with the microphone and comparing the two | **None**: test signals are excluded; E3's latency is one number per stream |
| "determining a frequency dependent delay amount from the frequency dependent latency" | **None** |
| "delaying the reference signal by the frequency dependent delay amount"; "using the delayed reference signal as the reference signal in the echo canceller" | **None** |

Claim 5 (system) needs "an echo canceller" and "a calibration signal generator" that makes "a
broadband white noise calibration signal". Claim 10 (system) needs "echo canceller instructions" and
instructions to "generate a broadband white noise calibration signal". **Missing:** the echo
canceller and the white noise calibration signal. Prior art before 2008-04-07 for latency from
timestamps: PortAudio (2002-10-18; header dated 2006-08-23).

### Row 11: US9386123B2 (Adobe). Does not read

| Element | Claims | Design |
|---|---|---|
| "establishing network connections between a plurality of client audio devices and a server device" (1), or TCP connections (15, 18), or audio received or sent over a network connection (8, 23) | 1, 8, 15, 18, 23 | **None** |
| "generating, at the server device, an audio channel mapping user interface that lists multiple network addresses" and audio channels | 1, 8, 15, 18, 23 | **None** |
| "receiving user input via the audio channel mapping user interface, wherein the user input associates a particular one of the network addresses with a particular one of the audio channels" ("audio data file channels" in 8 and 15) | 1, 8, 15, 18, 23 | **None** |
| Writing audio to a buffer, then "reading the audio data from the buffer after a delay" (1, 23; similar in 8, 15) or "at the determined read position" (18) | 1, 8, 15, 18, 23 | E1, E5: the ring between the input and output callbacks |
| "processing the audio data using a digital audio workstation running on the server device" | 1, 23 | The application is a workstation, but not a server |
| Claim 8: storing the audio in the chosen file channel. Claim 15: a multichannel recording, connection requests, extracting a channel, sending it to a client and playing it there | 8, 15 | Storing a take is ordinary recording; the rest **none** |

**Missing** from all five independent claims: the network connections, and the channel-mapping
interface listing network addresses. Prior art before 2013-07-23 for the ring: Lamport 1977, subject
to the open question on its text.

### Row 12: EP3159776B1 (ENAC). Does not read

| Element of claims 1 (arrangement) and 5 (method) | Design |
|---|---|
| "a generator of a calibrated output" output through the output interface (claim 5: "generating a calibrated output") | **None**: no test signal |
| "a sensor ... configured to capture the calibrated output and send it to a processing unit of the processing device through the input interface" | **None** |
| "wherein the sensor is an optical sensor" | **None** |
| "wherein the input interface is a port of the computer device adapted to receive datasets from computer mice" | **None** |
| "wherein the calibrated output is a two-dimensional periodic image (410b) configured to move on a screen" | **None** |

**Missing:** every element after the preamble. The description itself says an audio arrangement is
"not in correspondence with the invention as claimed" (paragraph 0018).

**HK1237060A1.** Its published claims (via fetch tool) are wider. Claim 1 needs "A generator of a
calibrated output" and a sensor that captures it; claim 10 is "A two-dimensional periodic image";
claim 16 needs a calibration routine "using results of an interaction between a sensor and a
generator of a calibrated output"; claim 19 needs an input "generated by an interaction of a
sensor", which the same application's text completes as "with a generator of a calibrated output"
(EP3159776B1, paragraph 0016). The design has no calibrated output, so it **does not read**.

### Row 14: US12586606B1 (Moises). Does not read

| Element of claims 1 (system), 11 (method) and 20 (media) | Design |
|---|---|
| "after receiving first user input, (i) initiate playback of selected audio content ... and (ii) initiate audio recording ..., the recorded audio content being recorded at least partially during the playback" | Ordinary overdubbing: met |
| "process the selected audio content and the recorded audio content to generate a temporal offset value by correlating feature frames of the selected audio content with feature frames of the recorded audio content" | **None.** E3 and E4 get the offset from timestamps and never examine the audio |
| "extracting first feature frames", "extracting second feature frames", and identifying sets of each | **None** |
| "determining one or more similarity measures for a plurality of pairs of sets of feature frames"; "identifying a respective frame disparity"; "using an aggregate measure of a plurality of the respective frame disparities to define the temporal offset value" | **None** |
| "after receiving second user input, initiate synchronized playback of the selected audio content and the recorded audio content, ... using the temporal offset value" | E4, then playback, but with an offset found another way |

**Missing:** correlating feature frames, and everything that depends on it. Prior art before
2025-06-18 for the rest: Audacity (2010), PortAudio (2002).

### Rows 1 and 2: the Intel family, read as a backstop

The US and CN patents are recorded as lapsed, so no verdict is needed for them. The US claims were
read anyway: this is the closest candidate, and the US lapse is recent (effective 2026-07-03).

| Element of US10013229B2 claims 1, 14 and 22 | Design |
|---|---|
| "detecting an actual latency between an audio capture thread and an audio playback thread determined by using a time measurement that comprises comparing timestamps of the two threads" | Arguable. E3 compares the output callback's time with the device's capture time, not with the capture thread's time |
| "determining a number of virtually buffered audio samples based on the actual latency ... and a sample rate", "free from association with specific individual physical samples stored in a buffer" | Arguable. E3 turns a time difference into frames, but for a specific popped sample |
| "determining a number of physically buffered samples that are located in the buffer" | Arguable: E2's running count of pushed frames |
| "determining a number of overall samples by summing" the two | **None** stated |
| "modifying the sample rate by using the number of overall samples" | **None**: adaptive resampling is excluded |
| "synchronizing an audio input signal and an audio output signal based, at least in part, on the number of virtually buffered audio samples" | Arguable: E4 |

If the US patent were reinstated, it would still **not read**: the design never modifies the sample
rate.

**EP3289588 and WO2016175920A1: Unclear.** Neither is a granted patent. The EP application's own
claims were not read. The WO claims (1, 14, 27, 40; via fetch tool) have no sample-rate element:
they detect "a latency between an audio capture thread and an audio playback thread", determine "a
number of virtually buffered audio samples based on the latency", and synchronise the input and
output signals on that number. The meaning of "virtually buffered audio samples" would decide it,
against E3 (input latency in frames) and E4 (the shift). Keeping E3 on the device's capture
timestamp of the popped sample, and never on the time the input callback ran, keeps the design
furthest from that wording. The granted CN claims were not read either; that patent is lapsed.

## Search log

| Database | Query | Date | Hits | Result |
|---|---|---|---|---|
| Web (extended) | patent aligning recorded audio input with playback output latency compensation timestamp separate input output streams | 2026-12-03 | 8 | Led to US11146901B2, WO2016175920A1 and others |
| Web (extended) | patent determine audio input latency and output latency from capture timestamp performance counter, shift recorded track to align with playback | 2026-12-03 | 9 | Smule family (9412390, 10284985, 11146901, 11997459), US20120203364A1 (not evaluated) |
| Web (standard) | lock-free single-producer single-consumer ring buffer first described Lamport 1977 "Proving the correctness of multiprocess programs" | 2026-12-03 | 10 | Lamport 1977 and arXiv 1012.1824 pages |
| Web (standard) | WASAPI IAudioCaptureClient GetBuffer pu64QPCPosition device position performance counter timestamp documentation | 2026-12-03 | 7 | Microsoft Learn pages |
| Google Patents | Intel "Signal synchronization and latency jitter compensation for audio transmission systems" US patent 14/700,481 granted (web search) | 2026-12-03 | 10 | US10013229; also US9928844, US9521057, US9660887 (adaptive audio stream with latency compensation, network jitter, not read further) |
| Web (extended) | patent digital audio workstation recording latency compensation record offset input latency output latency driver reported, recorded audio placed earlier on timeline | 2026-12-03 | 9 | No patent; forum and guide pages only |
| Web (extended) | patent audio capture timestamp and render timestamp compute capture-to-render latency in frames shared mode audio engine echo cancellation reference signal alignment | 2026-12-03 | 10 | US8369251, US7120259, US12513090; others (US20200358907A1 PTP, GB2603784A, US10560252B2, US10796709B1, WO2012046256A2) seen as titles only, not evaluated |
| Web (extended) | patent lock-free ring buffer audio callback input output threads atomic frame counter timestamp published to consumer | 2026-12-03 | 9 | Only generic US11886343 "Lock-free ring buffer" (title seen, not read) |
| Web (standard) | Google Patents Moises "Audio alignment systems and techniques" US12586606B1 claims | 2026-12-03 | 10 | Claims not obtained; excerpt describes correlation of feature frames |
| Web (standard) | PortAudio V19 release date 2005 stable "PaStreamCallbackTimeInfo" history inputBufferAdcTime outputBufferDacTime | 2026-12-03 | 16 | No origin date |
| Web (extended) | patent "recording" "latency" "output latency" "input latency" offset recorded clip timeline compensation audio interface driver Steinberg OR Avid OR Apple OR Ableton OR Cakewalk | 2026-12-03 | 9 | US20090252343A1, WO2017067874A1 |
| Web (extended) | patent WASAPI capture render streams synchronization separate threads QueryPerformanceCounter audio timestamp latency estimate full duplex | 2026-12-03 | 9 | No on-topic patent; US10582461/US10602468 and US20190116395A1 (A/V on different devices, title only) seen |
| Web (extended) | patent compensating recording latency multitrack overdub "playback latency" "record latency" timestamp offset delay recorded track synchronize with previously recorded tracks | 2026-12-03 | 9 | US20130039157A1 |
| Web (extended) | patent full-duplex audio capture and playback on different threads, drift-free ring buffer, timestamp of first sample of captured buffer, determine latency between microphone and loudspeaker signal | 2026-12-03 | 9 | US20150032797, US20100042238, US12101368B2; US20030174694A1, US20160014373A1, WO1995015047A2 (WO1995015047A2 would be expired by term; title seen only) |
| Web (standard) | Audacity "Latency correction" preference manual recording shifted earlier by latency overdub; Audacity 1.3 release year | 2026-12-03 | 17 | Audacity 1.3.12 manual copy (2010-03-25) |
| Web (standard) | PortAudio "inputBufferAdcTime" "outputBufferDacTime" first appeared V19 portaudio.h 2002 OR 2003 OR 2004 mailing list | 2026-12-03 | 17 | PortAudio proposal 015 (2002-10-18) |
| Page fetch | Google Patents pages for each candidate and expired patent listed above | 2026-12-03 | n/a | Bibliographic data as quoted; claims truncated on several pages |
| Stage 2, status | Google Patents page of each row and family member, linked in the tables | 2026-12-03 | n/a | Statuses and legal events as recorded |
| Stage 2, claims | USPTO PDF, `https://image-ppubs.uspto.gov/dirsearch-public/print/downloadPdf/<number>`, for 9412390, 10284985, 11997459, 12425684, 12513090, 8503669, 9386123, 12586606, 10013229 | 2026-12-03 | 9 | All independent claims read from page images and transcribed |
| Stage 2, claims | [EPO publication server PDF of EP3159776B1](https://data.epo.org/publication-server/rest/v1.0/patents/EP3159776NWB1/document.pdf) | 2026-12-03 | 1 | Claims 1 to 8 read from the text layer |
| Stage 2, claims | Google Patents pages of CN116458136A, HK1237060A1 and WO2016175920A1 | 2026-12-03 | 3 | Short claim quotes, extracted by the fetch tool |
| Web (standard) | Moises Systems "Audio alignment systems and techniques" PCT/US2025/034540 WO publication | 2026-12-03 | 10 | WO publication not found |
| As-built check, claims | USPTO PDFs (same address) for 9412390, 10284985, 11997459, 12425684, 12513090, 8503669, 9386123, 12586606; the EPO PDF of EP3159776B1 | 2026-12-03 | 9 | All independent claims read again, US ones from page images; description of 12513090 read too |
| As-built check, claims | Google Patents page of CN116458136A | 2026-12-03 | 1 | Claim 1 in full, claims 2 to 6, 14 and 15 in part, through the fetch tool; claims 7 to 13 reported only as dependent |

Refused or failed:

- Google Patents search form (`patents.google.com/?q=...`): returned only the heading, no results.
  Patent searching there was therefore done through web search and by opening single patent pages.
- Espacenet REST search: HTTP 403. Espacenet was not otherwise searched. USPTO Patent Center was
  not used.
- Justia page for US10013229: HTTP 403. USPTO PDF for US10013229: scanned images, no text layer.
- Ableton help page "How Latency Works": HTTP 403, so Ableton's behaviour is not cited as prior
  art.
- Lamport 1977 PDF and arXiv 1012.1824 PDF: no readable text from the fetch tool.
- GitHub API commit history for PortAudio's portaudio.h: empty result.
- Google Patents claim text for US12425684B2, US12513090B2 (partial), US10284985B1, US11997459B2
  (to claim 6 only), US9386123B2, US8503669B2: not fully seen in stage 1; pages truncated. Stage 2
  read these from the USPTO PDFs.
- Stage 2: the Google Patents pages for EP3289588B1 and CN116458136B returned HTTP 404, which fits
  no grant. The EP3289588A4 page carries no claims. A first EPO URL for EP3159776B1 returned only a
  heading; the REST URL in the table worked.

## As built

Added on 2026-12-03 by the agent that implemented #240, after the claim analysis, and corrected the same
day on the four points that **As-built claim check** lists. No person has checked this section.

`audio_buffers::capture_ring` follows E1 to E5. It makes explicit how E5's silence and dropped samples
keep the take in place, which the planned design above did not spell out:

- **B0.** In place of E2's timestamp and count, the input side publishes one origin time: the latest
  packet's timestamp less the length of the frames counted before it. A frame's capture time is that plus
  the frames before it.
- **B1.** Each stream's thread works out from one timestamp and the frames that followed it when its
  next frame is due. When the device reports lost input, or the output has run down, the time by which the
  stream resumed after that is the length of the gap. Each stream is compared only with itself. A gap
  under half the usual packet or block, or over one second, counts as none.
- **B2.** For a gap in the input, or input that did not fit in the ring, as much silence is written to it. For a gap in the output, as much
  input is discarded. Input that comes after silence was read in its place is discarded.
- **B3.** If reads keep falling short, or far more waits than at first, reading starts afresh from the
  newest frames that leave a set number waiting. Each time reads keep falling short that number grows by
  the largest packet, up to 4 packets or half the ring. It never shrinks.

None of the changes listed under **Summary** as needing a new check was made. Every granted patent
treated as in force still lacks, in B1 to B3 as in E1 to E5, the elements the claim analysis found
missing:

| Row | Missing |
|---|---|
| 4 | Feedback recording, and analysis of recorded audio |
| 5, 7 | A server or second device, and analysis of audio features |
| 8 | A feedback microphone, and cross-correlation |
| 9 | A history of timestamps, their mean and variance, and smoothing. B1's due time is a prediction from one timestamp, used only to measure a gap. It is never smoothed, so it also stays outside the published claims of CN116458136A |
| 10 | An echo canceller, and a calibration signal |
| 11 | Network connections, and a list of network addresses |
| 12 | A calibrated output, and an optical sensor |
| 14 | Correlating feature frames |

## As-built claim check

Done on 2026-12-03 by an agent other than the one that wrote the code and **As built**. No person has
checked it. It judges the source of `capture_ring` (`CaptureWriter::push`, `CaptureReader::begin`,
`read`, `find_place`, and `missed`), not the description. The output latency and the shift of the take
(E3's second half, E4) are not in that file and are taken from **Planned design**. Statuses are as in
**Candidates**. All independent claims of the nine patents were read again: the US ones from USPTO page
images (treat quotes as OCR), EP3159776B1 from its text layer.

**Result:** no granted claim reads on the code. CN116458136A (pending) does not read as published, but by
one element only, the smoothing.

### Where the code and the description differed

**As built** has since been corrected on these points. They are kept as found.

1. **An origin time is published, not a timestamp and a count (E2, E3).** For each packet, `push` stores
   `origin_nanos` = the packet's timestamp - (frames counted before it / sample rate): "The time frame 0
   was captured, worked back from the last packet's timestamp". `begin` adds (frames taken + frames to
   discard) / sample rate to get a frame's capture time. So the time comes from the latest packet, not
   the one that held the frame. **As built** does not mention this. It matters for row 9.
2. **The gap has limits (B1).** `missed` returns 0 for a gap under half the usual packet or block, or
   over one second. B1 does not say so.
3. **A full ring also gives silence (B2, E5).** Input that does not fit is dropped, and as much silence
   is written later. B2 speaks only of gaps, and E5 only of dropping.
4. **The number left waiting is not fixed (B3).** Each time reads keep falling short, `begin` adds the
   largest packet's length to it. `find_place` limits it to 4 such packets and half the ring. It never
   shrinks. No patent below turns on this.

The rest of B1 to B3 matches the code. No timestamp is averaged or filtered, no frame is resampled, and
the content of the audio is never examined.

### Row 9: US12513090B2 (Dolby). Does not read

| Element of claims 1 (method) and 13 (system); claim 14 is a medium for claim 1 | Code |
|---|---|
| "receiving ... a series of input timestamps for audio packets and their respective packet lengths" | Met: `push` takes each packet's timestamp and samples |
| "estimating ... an initial timestamp based on the series of input timestamps, the packet lengths and a sample time" | **Arguably met, apart from the steps below.** `origin_nanos` has the form of the patent's equation [1], "computes an initial estimate of the first input timestamp": raw timestamp less the summed packet lengths x sample time. The **Claim analysis** entry "None" is right for the plan as written, not for the code |
| "calculating, iteratively, an estimated initial timestamp based on ... an initial time in which a current instability in the series of input timestamps is detected" | Recalculated per packet, but always from frame 0. **No** instability is detected |
| "storing each estimated initial timestamp in a rolling history array of length Ns"; "sorting the rolling history array"; "determining a new estimate ... based on the sorted rolling history array" | **None.** One value, overwritten by each packet |
| "calculating a mean and variance of the new estimated initial timestamp"; "determining whether a future predicted timestamp will be stable based on the variance"; "stopping the iterative calculating"; "setting the estimated initial timestamp to a last value of the mean" | **None** |
| "calculating ... a predicted timestamp based on the estimated initial timestamp" | **Arguably met**, by the capture time in `begin` (origin + frames / rate). B1's due time, `next_nanos`, is the last timestamp + the packet's length; apart from rounding, that equals origin + frames counted / rate |
| "smoothing ... the predicted timestamp" | **None**; see below |

**Missing:** the history array, the sorting, the mean and variance, the stability test and the smoothing.

**Does B1 predict, correct or smooth timestamps?**

- **Predict: arguably yes.** The due time is a predicted timestamp in the ordinary sense.
- **Correct: no.** `missed` subtracts the due time from the actual one and returns a number of frames.
  Neither time is changed, and the next due time starts from the raw timestamp again. What changes is
  the frame count. No clock skew is estimated; the patent's own smoothed output (equation [25]) is the
  predicted timestamp corrected for skew.
- **Smooth: no, in the ordinary sense.** Ignoring a gap under half a packet keeps jitter out of the
  frame count, but produces no smoothed timestamp: jitter in a packet's timestamp passes straight into
  `origin_nanos` and the latency. Rounding the latency to whole frames is not smoothing either.

**What a broad reading would rest on.** The description says the embodiments "estimate a timestamp
(hereinafter al so [sic] referred to as "timestamp smoothing")" (column 3). If estimating were smoothing,
the code would come closer. But the claim lists estimating, predicting and smoothing as separate steps,
and the code does nothing to the predicted timestamp after computing it. The granted claims would still
lack the history array and statistics.

**B1's gap test is in the description.** Equation [14] compares the last timestamp plus its packet's
length with the current timestamp, as `missed` does, to detect a discontinuity. Only dependent claims 6
to 12 concern discontinuities or skew, and they need all of claim 1.

### CN116458136A (Dolby, pending). Does not read, on the published claims

Claims via fetch tool; English is the agent's translation.

| Element of claim 1 | Code |
|---|---|
| "接收音频分组的一系列输入时间戳和所述音频分组相应的分组长度" (receive a series of input timestamps and the packet lengths) | Met |
| "基于所述一系列输入时间戳、所述分组长度和采样时间来估计初始时间戳" (estimate an initial timestamp from them and the sample time) | Arguably met by `origin_nanos` |
| "基于所估计的初始时间戳来计算预测时间戳" (calculate a predicted timestamp from it) | Arguably met by the capture time in `begin`, and by B1's due time |
| "对所述预测时间戳进行平滑处理" (smooth the predicted timestamp) | **None**, for the reasons under row 9 |

Claims 14 (system) and 15 (medium) are for the operations of any of claims 1 to 13. The fetch tool
reports claims 2 to 13 as dependent, so all need the smoothing. **Missing:** the smoothing, and nothing
else with certainty. The margin is therefore thin: averaging or filtering `origin_nanos`, the due time or
the capture time would probably meet every element. Averaging the latency `begin` returns should be
treated the same way until checked.

### The other granted patents

"Closest code" is what the code adds that comes nearest to the claims. Each missing element is in every
independent claim listed.

| Row | Independent claims | Closest code | Missing | Verdict |
|---|---|---|---|---|
| 4, US9412390B1 | 1, 11 | Latency found and used to place the take (E3, E4) | "estimating a round-trip latency ... using feedback recording and analysis of recorded audio". Timestamps and frame counts are not recorded audio | **Does not read** |
| 5, US10284985B1 | 1, 10 | None | Temporal offsets "between audio features" of captures on several networked devices; supplying the latency to other devices. Claim 1 also needs a server | **Does not read** |
| 7, US11997459B2 | 1, 12 | None | "automatically determined audio feature analysis information"; "supplying the round-trip latency to a second computing device" | **Does not read** |
| 8, US12425684B2 | 1, 14 | Discarding late input might be called trimming | A feedback signal captured "using a feedback microphone"; removing the captured audio from it; "performing a cross correlation" | **Does not read** |
| 10, US8503669B2 | 1, 5, 10 | None | An echo canceller (instructions for one in claim 10); a "broadband white noise calibration signal"; a "frequency dependent delay amount" | **Does not read** |
| 11, US9386123B2 | 1, 8, 15, 18, 23 | The frames left waiting meet "reading the audio data from the buffer after a delay"; `find_place` meets claim 18's "determining a read position corresponding to the buffer" | Audio carried over a network connection; "an audio channel mapping user interface that lists multiple network addresses" | **Does not read** |
| 12, EP3159776B1 | 1, 5 | None | A "calibrated output" that is "a two-dimensional periodic image"; an "optical sensor"; a port for "computer mice" | **Does not read** |
| 14, US12586606B1 | 1, 11, 20 | Recording during playback, then playing both in line (E4) | An offset made "by correlating feature frames"; the similarity measures and frame disparities | **Does not read** |

**Prior art in this note.** PortAudio (2002) and WASAPI's `GetBuffer` (page dated 2018-12-05) predate
row 9's priority date, 2020-11-17, for per-packet timestamps. The note has no dated source for working
back an origin time. For measuring a gap against a due time, see the second round below.

## As-built candidates (B1-B3)

Added 2026-12-03 by a research agent, after the **As built** section above. No person has checked
this section. The planned design (E1-E5) was searched earlier and is not repeated here. Judged from
`capture-as-built.rs`, B1-B3 are:

- **B1.** Per stream, the next packet's due time = its timestamp + the frames that followed it; actual
  timestamp minus due time, as frames, is the gap (`missed()`, with a half-packet floor and a
  one-second ceiling). The input is compared with itself and the output with itself.
- **B2.** Lost capture input: the same number of frames of silence is written to the ring
  (`owed`, `write_owed`). Playback dropout: the same number of input frames is discarded (`late`,
  `discard_late`). Input arriving after silence was read in its place: discarded (`late` is also
  raised by short reads).
- **B3.** Reads falling short for 0.1 s in each second, or more frames waiting than
  `frames + cushion + slack`: stop reading, and start again from the newest frames that leave
  `frames + cushion` waiting, the cushion growing by the largest packet after short reads
  (`find_place`, `stop_reading`).

### Prior art for B1-B3

Dates are those a source shows. Where a date was not read from the source, it says so.

**B1 (due time from a timestamp and the frames after it; the difference is the gap)**

- RFC 3550 (RTP), July 2003: the audio timestamp "would be increased by 160 for each such block",
  "regardless of whether the block is transmitted in a packet or dropped as silent", so a gap shows
  as a jump from the previous timestamp plus the samples sent
  ([RFC 3550](https://www.rfc-editor.org/rfc/rfc3550), section 5.1; RFC 1889's date was not read).
- Microsoft's AEC patent application US20070165838A1 (published 2007-07-19, priority 2006-01-13,
  now US8295475B2): quality-measures "a relative sample offset between a rendered signal and a
  captured signal" and, when the offset of successive frames is "larger than a threshold", detects
  a large glitch and adjusts alignment; its description says the timestamp is a function of sample
  number. The patent is lapsed (below), but the publication is prior art for a gap measured from
  sample offsets between two streams
  ([page](https://patents.google.com/patent/US8295475B2/en)). Different from B1: the two streams'
  offsets are compared with each other, not each stream with its own prediction.
- SpectraLink US7626942B2 (filed 2006-11-22, granted 2009-12-01): stores a timestamp, computes the
  next packet's expected timestamp from it and the samples in a frame, and sets the next packet's
  timestamp to that value
  ([page](https://patents.google.com/patent/US7626942B2/en); the sample-adding wording is from a
  web-search summary, claim 1's "modifying the stored timestamp value" is from the page).
- GStreamer `GstAudioStreamAlign`: expected timestamp "from the sample count since the last
  discontinuity", an alignment threshold and a `discont_wait`; "available since 1.14", release date
  not read ([docs](https://gstreamer.freedesktop.org/documentation/audio/gstaudiostreamalign.html)).
- FFmpeg `aresample`/swresample `async`, `min_comp`, `min_hard_comp`: "stretching/squeezing/filling
  or trimming of the data to make it match the timestamps"; the page does not say the fill is
  silence, and gives no date
  ([manual](https://ffmpeg.org/ffmpeg-resampler.html)). A 2013-02 commit title for `-async` was seen
  in a search result only.
- Chromium WASAPI capture, `UpdateGlitchCount()`: counts a device-position jump past the expected
  next position as lost frames (`total_lost_frames_`) but "doesn't insert silence"; commit date not
  read
  ([source](https://chromium.googlesource.com/chromium/src.git/+/94abc2237ae0c9a4cb5f035431c8adfb94324633/media/audio/win/audio_low_latency_input_win.cc)).
- OBS: a commit message says a glitch is suspected when the incoming timestamp differs from the
  expected next one by more than `TS_SMOOTHING_THRESHOLD`; seen only in a web-search summary, the
  commit page was not opened (a mirror of it refused the fetch). A forum reply of 2016-12-30 says
  OBS adjusts incoming audio timestamps to keep audio "seamless"
  ([thread](https://obsproject.com/forum/threads/why-does-the-obs-studio-need-to-adjust-the-timestamp-in-source_output_audio_data.59707)).
- **Strongest for B1:** RFC 3550 (2003) for the arithmetic, US20070165838A1 (2007) for a gap found from
  sample offsets in capture and render, GStreamer for the same on one stream (date unread).
  No source found that takes a gap as actual timestamp minus (previous timestamp + frames), in frames,
  for a capture stream used to fill a ring; this is a gap in the search, not evidence of novelty.

**B2 (silence for lost input; discard input after a playback dropout; discard late input)**

- Audacity 2.2.x dropout detection: a commit message quoted on the Audacity developers' list on
  2018-01-16 reads "When the program detects this, insert zeroes into the recording to keep the
  other good parts synchronized" (the list post is by Peter S., quoting Paul Licameli; the commit
  itself was not opened)
  ([list message](https://sourceforge.net/p/audacity/mailman/message/36192019)). How Audacity detects
  the loss was not confirmed.
- US20070047738A1 / US7120259B1 (Microsoft, filed 2002-05-31): when render data is late, the device
  plays silence and the render hardware position does not advance; the render read pointer is reset
  when it leaves a window. Read from a web-search summary only; the expired family is already in
  **Expired by term** above.
- US20070165838A1, as above: alignment of capture and render adjusted when a glitch is found.
- Speex `jitter.c` (copyright 2002): a late packet is stored only "if it's not hopelessly late"
  ([source](https://android.googlesource.com/platform/external/speex/+/refs/tags/android-4.1.2_r2/libspeex/jitter.c);
  tag date not read). This is discarding late input, for network packets.
- WebRTC `core_audio_input_win.cc` (copyright 2018) only logs `DATA_DISCONTINUITY` and
  `TIMESTAMP_ERROR`; a packet with the `SILENT` flag is zeroed
  ([source](https://webrtc.googlesource.com/src/+/lkgr/modules/audio_device/win/core_audio_input_win.cc)).
- **Strongest for B2:** Audacity (2018-01-16) for silence in place of lost capture input; Speex (2002)
  for discarding late input. **No source found** for discarding capture input to match a playback
  dropout, or for discarding input whose place was already filled with silence.

**B3 (reset to the newest frames that leave a fixed number waiting; larger cushion after short reads)**

- Speex `jitter.c` (copyright 2002): `jitter_buffer_put()` calls `jitter_buffer_reset()` when "the
  consumer has failed the last 20 fetches", and when the buffer is full discards "the oldest packet"
  (source above). A list post of 2005-09-18 says after about 20 missing packets it resets, takes the
  next packet's timestamp as the new current point and waits until enough frames arrive
  ([post](https://lists.xiph.org/pipermail/speex-dev/2005-September/003680.html)).
- Nokia US7170856B1 (priority 1999-08-19, granted 2007-01-30; expired 2019-08-19 per Google): the
  jitter buffer "is flushed to start fresh with new packets" at a high threshold
  ([page](https://patents.google.com/patent/US7170856B1/en); description text, claims unread).
- Nortel US7359324B1 (filed 2004-03-09, granted 2008-04-15): the target fullness is raised or lowered
  from the minimum fullness over an interval, relative to a lower threshold
  ([page](https://patents.google.com/patent/US7359324B1/en), claim 1 as paraphrased by the fetch tool).
  Not a reset, but an adjustable cushion.
- Ericsson US20100296525A1 / US8254376B2 (priority 2008-01-25): adjusts the target delay upward at
  once; the page shows both "Expired - Fee Related"
  ([page](https://patents.google.com/patent/US20100296525A1/en)).
- **Strongest for B3:** Speex (2002 code, 2005 post) and US7170856B1 (1999 priority). **No source found**
  for restarting from "the newest frames that leave a fixed number waiting", or for growing the
  cushion by the largest packet after reads fall short.

### Candidates (B1-B3)

Status wording for every row: "read from Google Patents by agent, under Chris Paro's rule, 2026-12-03".
"Est. term end" is filing date + 20 years; where Google shows an adjusted date it is given as "Google".
Printed term adjustments were not read from the patents. Claim language marked "via fetch tool" was
extracted from a Google Patents page by the fetch tool's model and was not seen on the page itself;
the USPTO PDF of US10412425 has no text layer and was not OCRed. No claim analysis was done: the
rows are listed by the claim language that touches B1-B3, and every one still needs reading. Listed in
order of how close each looks.

| # | Patent | Owner | Priority / filing | Est. term end | Claim language that made me list it | Element | Link | Status |
|---|---|---|---|---|---|---|---|---|
| B-1 | US10412425B2, "Processing gaps in audio and video streams" (published as US20190215542A1) | Meta Platforms (Facebook) | 2018-01-05 / 2018-01-05 | 2038-01-05 (Google: 2038-01-05) | Claim 1 (via fetch tool): "correcting for time gaps between consecutive data-unit pairs in the series of data-unit pairs to define a pre-muxed sequence"; "inserting a silence buffer to substantially fill any time gap". Abstract: compares the end time of one pair with the start time of the next. Claims 13 and 17 repeat it as media and system. Audio-video pairs, before multiplexing | B1 (gap from timestamps), B2 (silence for the gap) | [Google](https://patents.google.com/patent/US10412425B2/en) | **Treated as in force**: "Active"; no fee events listed; read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |
| B-2 | US10796709B1, "Acoustic echo cancellation bypass" | Microsoft Technology Licensing | 2019-05-16 / 2019-05-16 | 2039-05-16 (Google: 2039-05-16) | Claim 1 (via fetch tool): processor to "detect a stall in a sound rendering process performed by the computing device" and, responsive to it, "suppress the acoustic echo cancellation module"; claims 13 and 18 likewise. Render stall against a capture stream | B2 (reacting to a playback dropout), weak: it suppresses echo cancellation, it does not discard input | [Google](https://patents.google.com/patent/US10796709B1/en) | **Treated as in force**: "Active"; read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |
| B-3 | US7769054B2, "Method of conducting a communications session using incorrect timestamps" | SpectraLink Corp (Polycom) | 2006-11-01 / 2006-11-01 | 2026-11-01 (Google: 2028-08-29) | Claims 1, 2, 3, 8 (via fetch tool): determine a packet's timestamp invalid against a synchronization point value and the samples per frame; modify it to "a timestamp value associated with a nearest frame boundary" | B1 (timestamp compared with one predicted from sample counts), weak: it rewrites the timestamp and has no gap | [Google](https://patents.google.com/patent/US7769054B2/en) | **Treated as in force**: "Active, expires 2028-08-29"; read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |
| B-4 | EP3047585B1, "Adaptive jitter buffer" (EP3047585A1; US member US9942119B2 is lapsed, below) | Binauric SE | 2013-09-19 / 2013-09-19 (EP13763112.3), granted 2020-04-29 | 2033-09-19 (Google: 2033-09-19) | First aspect in the summary (not claim text): "adaptive audio sample buffer" with an adaptive resampler and a fill quantity controller that moves the fill level to a target by "adjust[ing] the resampling factor". Claims unread. Description: samples may be removed from the buffer to cut its fill quantity | B3 (fill level, cushion), weak: resampling, which the design never does | [Google](https://patents.google.com/patent/EP3047585B1/en) | **Treated as in force**: "Active", no lapse or fee events listed; read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |
| B-5 | US9521057B2, "Adaptive audio stream with latency compensation" (published as US20160105473A1) | Amazon Technologies (from Biba Systems) | 2014-10-14 / 2014-12-23 | 2034-12-23 (Google: 2035-04-24) | Claim 1 (via fetch tool, summarised): on "a queuing delay event being detected, stopping production of audio playback", enlarge the jitter buffer to a refill level, then "resuming production of audio playback ... at an accelerated playback rate" | B3 (jitter buffer responding to a stall), weak: accelerated playback, not a restart from the newest frames | [Google](https://patents.google.com/patent/US9521057B2/en) | **Treated as in force**: "Active"; no fee payments listed; read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |
| B-6 | US11089386B1, "Accommodating irregular timing information in streamed media data" | Amazon Technologies | 2019-06-28 / 2019-06-28 | 2039-06-28 (Google: 2039-06-28) | Claims not seen. Description (via fetch tool): expected timestamp from the frame rate, adjusted from measured durations; audio resynchronised to video once timestamp deltas settle. A search summary says it processes the frame closest to the next expected timestamp | B1, weak, unread | [Google](https://patents.google.com/patent/US11089386/en) | **Treated as in force**: "Active"; read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |
| B-7 | US10116989B1, "Buffer reduction using frame dropping" | Twitch Interactive | 2016-09-12 / 2016-09-12 | 2036-09-12 (Google: 2036-11-09) | Claims 1, 5, 16 (via fetch tool): reducing video frames in a video frame buffer, "selecting ... a second audio frame to drop"; audio timestamp difference grows by one frame duration per dropped frame | B2 (discarding buffered audio to keep a timeline), weak: video buffer reduction | [Google](https://patents.google.com/patent/US10116989B1/en) | **Treated as in force**: "Active"; read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |
| B-8 | EP3228037B1, "Method and apparatus for removing jitter in audio data transmission" | Telefonaktiebolaget LM Ericsson | 2015-10-01 / 2016-09-15 | 2036-09-15 (Google: 2036-09-15) | Claims not seen. Description: the jitter buffer manager "may insert or discard frames upon buffer underrun or overflow" | B3, weak, unread | [Google](https://patents.google.com/patent/EP3228037B1/en) | **Treated as in force**: the page says "Not-in-force", which is neither expired nor a fee lapse in the rule's words; read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |

Family member, not granted: [WO2015039691A1](https://patents.google.com/patent/WO2015039691A1/en)
(Binauric, "Adaptive jitter buffer", same priority as B-4) shows "Ceased". **Treated as in force**;
read from Google Patents by agent, under Chris Paro's rule, 2026-12-03. It has no granted claims.

Recorded as lapsed or expired, per the rule (page label as shown; no person checked):

| Patent | Owner | Touches | Page shows | Status |
|---|---|---|---|---|
| [US7626942B2](https://patents.google.com/patent/US7626942B2/en) (filed 2006-11-22) | SpectraLink | B1 | "Expired - Fee Related"; expired for unpaid maintenance fees 2022-01-03 | **Lapsed (fees)**; read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |
| [US8295475B2](https://patents.google.com/patent/US8295475B2/en) (filed 2006-01-13) | Microsoft | B1, B2 (claim 1 "relative sample offset between a rendered signal and a captured signal"; "adjusting alignment of the signals") | "Expired - Fee Related", Google date 2030-01-15; no lapse event listed | **Lapsed (fees)**, by the label alone; read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |
| [US8650238B2](https://patents.google.com/patent/US8650238B2/en) (filed 2007-11-28) | Qualcomm | B2 (claim 1: underflow vs. an expected sample count from a second clock; interpolate or discard) | "PATENT EXPIRED FOR FAILURE TO PAY MAINTENANCE FEES" 2018-03-12 | **Lapsed (fees)**; read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |
| [US9942119B2](https://patents.google.com/patent/US9942119B2/en) (Binauric, US member of B-4) | Binauric SE | B3 | "Expired - Fee Related", Google date 2033-10-08; no lapse event listed; claims unread | **Lapsed (fees)**, by the label alone; read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |
| [US7873064B1](https://patents.google.com/patent/US7873064B1/en) (filed 2008-02-12) | Marvell | B3, jitter buffer with loss concealment | "Expired - Fee Related", Google date 2029-01-18; claims unread | **Lapsed (fees)**, by the label alone; read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |
| [US20100296525A1](https://patents.google.com/patent/US20100296525A1/en) / US8254376B2 (priority 2008-01-25) | Ericsson | B3 | "Expired - Fee Related" on both | **Lapsed (fees)**; read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |
| [US6288739B1](https://patents.google.com/patent/US6288739B1/en) (filed 1997-09-05) | Intelect Systems / TeraForce | B2 (a search summary says it inserts silence for missing packets found by timestamps) | "Expired - Fee Related", 2017-09-05 | Expired by term and fees |
| [US7170856B1](https://patents.google.com/patent/US7170856B1/en) (filed 2000-05-12) | Nokia | B3 | "Expired - Lifetime", 2019-08-19 | Expired by term |
| [US7359324B1](https://patents.google.com/patent/US7359324B1/en) (filed 2004-03-09) | Ciena (Nortel) | B3 | "Expired - Lifetime", 2026-04-24 | Expired by term |

Seen and set aside: US12101368B2 (Google; its claims, via fetch tool, concern selecting audio layers
and their volume; the description's "fills in empty data (silence)" and "oldest buffer is discarded in
favor of the latest data" are not claimed as far as seen)
([page](https://patents.google.com/patent/US12101368B2/en)); US10200962B2 (Yamaha; claim 1 writes
silent data for a delay time at the start of output and sets a read position, in a multi-output audio
device; "Active")
([page](https://patents.google.com/patent/US10200962B2/en)). Titles seen only, not opened:
US7286652B1, US12537617, US20130279888A1, US7471337, US8379735B2, US7764713B2, US20080187282A1,
US20120120314A1, US20090135976A1, EP1787290B1, EP2009820B1, US10680657, US9985660.

### Result of this search

The candidates treated as in force, closest first: **B-1 US10412425B2** (Meta), **B-2 US10796709B1**
(Microsoft), **B-3 US7769054B2** (SpectraLink), **B-4 EP3047585B1** (Binauric), **B-5 US9521057B2**
(Amazon), **B-6 US11089386B1** (Amazon), **B-7 US10116989B1** (Twitch), **B-8 EP3228037B1** (Ericsson),
plus the ceased WO2015039691A1. That is eight granted candidates, nine records with the WO. The
order is by claim wording or description read, not by a claim analysis. B-1 is the only one whose
claims (via fetch tool) recite both a gap taken from timestamps and silence inserted for it, and it
is limited to audio-video data-unit pairs before multiplexing. The Windows audio rows 4 to 14 of
**Candidates** above are untouched by this section.

How complete this is: low to medium. Google Patents' search form and Espacenet were not queried, and
no citation list ("cited by", "similar documents") was walked. Searching was by web search and by
opening single pages. Claims were seen as full text for none of B-1 to B-8; they come from the fetch
tool's reading of Google Patents pages or were not seen. A scanned USPTO PDF was not OCRed.

### Search log (B1-B3)

All on 2026-12-03.

| Database | Query | Hits | Result |
|---|---|---|---|
| Web (extended) | patent insert silence into captured audio when timestamp gap detected between packets, audio capture glitch, video synchronization | 9 | US10412425B2, US6288739, US20080187282A1, US7764713B2, US20120120314A1 |
| Web (extended) | patent jitter buffer reset to newest samples leaving fixed number of samples when underrun or buffer overfull, audio capture playback | 9 | WO2015039691A1, EP3047585A1, US20160105473A1, EP3228037B1, US9942119, US7908147 (title only) |
| Web (standard) | WASAPI AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY insert silence glitch capture timestamp gap OBS source code | 18 | Microsoft flag pages; no OBS code |
| Web (extended) | patent full duplex audio echo cancellation capture underrun insert zeros, render underrun discard capture samples to keep alignment | 9 | Generic echo-canceller patents; none on topic |
| Web (extended) | patent capture audio timestamp expected next packet time computed from previous timestamp plus number of samples, difference indicates dropped samples, insert zero samples | 10 | US7626942, US7769054, US7286652B1, US12537617, US10116989, US10860282 |
| Web (standard) | ffmpeg aresample async silence insertion timestamp gap "first_pts" OR "-async" audio sync documentation | 20 | FFmpeg manual and list threads |
| Web (extended) | patent acoustic echo canceller render and capture glitch detection, timestamp discontinuity, inserting silence into capture stream to keep render and capture aligned | 9 | US8295475B2, US20070165838A1, US20070047738A1, US10796709B1 |
| Web (extended) | patent audio recording application detect dropped audio samples from timestamps, fill dropped samples with silence to keep recording in sync with video or backing track | 9 | US10412425B2, US7471337, US8379735B2 |
| Web (extended) | patent playback buffer underrun skip discard corresponding recorded input samples to maintain synchronization between recorded track and playback, digital audio workstation | 10 | US8650238B2, US10200962B2, US20150032797A1, US6393198B1 |
| Web (standard) | GStreamer GstAudioBaseSink alignment-threshold discont-wait "inserting silence" timestamp gap documentation | 15 | Property docs only |
| Web (standard) | OBS Studio libobs obs-source.c audio timestamp jump reset audio timing "TS_SMOOTHING_THRESHOLD" fill gap silence audio buffer | 15 | Commit mirrors and forum thread |
| Web (standard) | Speex jitter buffer jitter.c "jitter_buffer_get" late packets discard buffer reset Jean-Marc Valin 2002 2007 documentation | 20 | jitter.c copies and Speex list threads |
| Web (standard) | WebRTC audio device module windows core audio input glitch DATA_DISCONTINUITY AudioDeviceWindowsCore "glitch" fills silence capture | 15 | WebRTC sources |
| Web (standard) | Audacity recording dropout detection "Detect dropouts" lost samples silence inserted into recorded track PortAudio inputOverflow AudioIO.cpp | 10 | Audacity list posts |
| Web (standard) | Ardour OR JACK OR Pro Tools recording xrun capture overrun silence inserted keep recorded track aligned with timeline, playback underrun discards recorded data | 15 | Forum and bug pages; nothing on topic |
| Web (standard) | Chromium audio_low_latency_input_win.cc AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY glitch "capture timestamp" silence insert delay estimate | 18 | Chromium sources |
| Web (extended) | patent "jitter buffer" flush OR reset when buffer level exceeds threshold, read from most recent samples retaining predetermined number of samples, repeated underruns increase target buffer level | 9 | US7170856B1, US20100296525A1, US7359324B1, EP2009820B1 |
| Web (extended) | patent audio capture device reports data discontinuity lost frames, application inserts equal number of silent frames into capture buffer, timestamp of next packet compared with expected from previous timestamp and frame count | 10 | US11089386, US12101368B2, US20130279888A1, US7873064 family |
| Page fetch | Google Patents pages: US10412425B2, US20190215542A1, US10796709B1, US10116989B1, US7626942B2, US7769054B2, US8295475B2, US8650238B2, US10200962B2, US9942119B2, WO2015039691A1, EP3047585A1, EP3047585B1, US20160105473A1, US9521057B2, US20100296525A1, US7170856B1, US7359324B1, US7873064B1, US12101368B2, US11089386, EP3228037B1, US6288739B1 | 23 | Bibliographic data, status and legal events as recorded; claims as stated per row |
| Page fetch | rfc-editor.org RFC 3550; ffmpeg.org resampler manual; GStreamer GstAudioStreamAlign docs; Speex jitter.c (Android tree); Speex list post 2005-09; Audacity list message 36192019; WebRTC and Chromium capture sources; OBS forum thread | 9 | As cited |

Refused or failed (not worked around):

- Google Patents search form and Espacenet: not tried again, since they refused automated access earlier.
- USPTO PDFs for US10412425 and US9942119: image-only, no readable text; not OCRed.
- Google Patents pages for US10412425B2, US10116989B1, US12101368B2: first 100,000 characters held no claims; a second read at offset 100,000 gave the claims of US10412425B2, US10796709B1 and US12101368B2 as the fetch tool summarised them. US10116989B1's second read gave claim openings only. The US9942119B2, US11089386B2 (404, retried without the suffix), US10860282B2 (404) and US7286652B1 pages: not read for claims, or not found.
- Justia US10860282: HTTP 403. Not read.
- `lists.ffmpeg.org` commit page for the `first_pts` doc commit: bot-protection page (Anubis, access denied).
- `git.tjdev.de` OBS commit mirror: bot-protection challenge.
- `grok.dragonflybsd.org` and `git.minetest.io`: certificate mismatch, so not read.
- `jitter.c` copyright year, `Audacity` commit, OBS `TS_SMOOTHING_THRESHOLD` commit: dates for the first two came from a copy or a list post; the OBS commit date was not obtained.

### Open uncertainties (B1-B3)

- No claim text of B-1 to B-8 was read from a full-text source. Reading B-1 (claims 1, 13, 17), B-2
  (claims 1, 13, 18) and B-3 (claims 1, 2, 3, 8) from the USPTO PDFs is the next step.
- The dates of the GStreamer, FFmpeg, Chromium and OBS prior art were not read; Speex's 2002 is the
  copyright line of a later copy.
- Whether Audacity's dropout detection uses a timestamp gap, or only a PortAudio overflow flag, was
  not confirmed.
- **For a human:** the Status column rests on Google Patents labels alone. US8295475B2, US9942119B2 and
  US7873064B1 are "Expired - Fee Related" with no lapse event on the page.

## As-built claim check, second round

Done on 2026-12-03 by the agent that did the first **As-built claim check**. No person has checked it.
It covers B-1 to B-8 of **As-built candidates (B1-B3)**, which is copied unchanged from the search
agent's note; where that section says claims are unread, this one replaces it. The method is the same:
every independent claim, against the code. Claims of the six US patents were read from USPTO page images
(treat quotes as OCR), and those of the two EP patents from the text layer of the EPO PDFs.

**Result:** none of the eight reads on the code, and none is Unclear, so no code change is needed to
leave a claim. B-1 is closest in wording. B-5 is closest in what the code does.

### B-1: US10412425B2 (Meta). Does not read

Claims 1 (method), 13 (media) and 17 (system) have the same steps.

| Element | Code |
|---|---|
| "accessing a series of data-unit pairs, each data-unit pair including a video data-unit having respective video content and an audio data-unit having respective audio content" | **None.** Packets hold audio only; there is no video and no pair. The input and output streams are not such a pair: both are audio |
| "correcting for time gaps between consecutive data-unit pairs in the series of data-unit pairs to define a pre-muxed sequence of data-unit pairs" | Gaps between consecutive audio packets are handled, but not between pairs, and no pre-muxed sequence is made |
| i) "identifying a first video-ending-time ... and a first audio-ending-time" | Audio half met: `next_nanos` is the end of the last packet. Video half: **none** |
| ii) "identifying a next video-start-time ... and a next audio-start-time" | Audio half met: `captured_nanos`. Video half: **none** |
| iii) "determining a time-difference between, the earlier of the next video-start-time and the next audio-start-time, and the later of the first video-ending-time and first audio-ending-time, to define a time-adjustment value" | `missed` subtracts the audio end from the next audio start. There is no earlier-of or later-of across two media |
| iv) "adjusting the next video-start-time based on the time-adjustment value" | **None** |
| v) "adjusting the next audio-start-time based on the time-adjustment value to define an adjusted next audio-start-time" | **None.** No start time is changed; the frame count is moved on by the gap |
| vi) "inserting a silence buffer to substantially fill any time gap between the first audio-ending-time and the adjusted next audio-start-time" | Silence is inserted (`owed`, `write_owed`), but for the whole measured gap, not for what is left after an adjustment |
| "multiplexing the pre-muxed sequence of data-unit pairs to define a media file" | **None** in this code. Saving a take as audio would not multiplex video and audio pairs |

**Missing:** the video data-units and everything computed from them, the adjusted start times, and the
multiplexing. The method also works the other way round: it closes up the gap common to audio and video,
and fills only the rest with silence. With audio alone it would close the gap and insert nothing; the
code keeps the gap's full length. Recording video with audio would need a new check.

### B-5: US9521057B2 (Amazon). Does not read

Claims 1 (method), 9 (cloud conferencing system) and 15 (device) have the same steps.

| Element | Code |
|---|---|
| "a receive process of an audio client being executed on a user device or an audio conferencing server" (1); "a cloud-based audio conferencing system" (9); "an audio communication over a data network" (15) | **None** for 9 and 15: the packets come from a local device. Claim 1 names no network, so this is not relied on for it |
| "setting a jitter buffer to a nominal size for low latency"; receiving packets and storing them | Arguable: the ring, with the first `cushion` as the nominal size. The ring's own size is fixed, but the description treats buffer size as a measure of latency |
| "producing audio playback using the audio data packets from the jitter buffer at a nominal playback rate" | Arguable: input is read at the output's rate, and is heard only when monitored |
| "monitoring the incoming audio data packets for a queuing delay event"; "in response ... stopping production of audio playback" | Arguable: `short` counts short reads, and `stop_reading` gives silence |
| "increasing the size of the jitter buffer to greater than the nominal size"; "storing audio data packets in the jitter buffer up to a refill level greater than the nominal size" | Arguable: `cushion` grows by the largest packet, and `find_place` waits for that much |
| "in response to ... reaching the refill level, resuming production of audio playback ... at an accelerated playback rate faster than the nominal playback rate" | **None.** Reading resumes at the same rate |
| "in response to the jitter buffer size returning to the nominal size, continuing to receive incoming audio data packets and producing audio playback ... at the nominal playback rate" | **None.** `cushion` never shrinks, so there is no return to the nominal size |

**Missing:** the accelerated playback and the return to the nominal size, both in every independent
claim. One broad reading was considered. Dependent claims 5, 6, 12 and 18 treat discarding silent or quiet
packets as a way to resume "at an accelerated playback rate", so discarding alone might be argued to be
acceleration. `find_place` does discard frames, but once, before reading starts again, and without
looking at their content. Even on that reading the return to the nominal size is missing. Making
`cushion` shrink again after a restart, by faster reading or by discarding, would remove that difference
and needs a new check.

### The other six

Each missing element is in every independent claim listed, unless it says otherwise.

| # | Independent claims | Closest code | Missing | Verdict |
|---|---|---|---|---|
| B-2, US10796709B1 (Microsoft) | 1, 13, 18 | `begin` finds that the output ran dry, which may be "a stall in a sound rendering process" | An "acoustic echo cancellation module" (18: instructions for one), its "reference frame buffer", and suppressing it on a stall. Claims 1 and 13 also need a remote computing device | **Does not read** |
| B-3, US7769054B2 (SpectraLink / Polycom) | 1, 2, 3, 8 | `missed` compares a timestamp with one worked out from frame counts | "modifying the stored timestamp value ... to be a timestamp value associated with a nearest frame boundary": no timestamp is modified. Also "a local area network including a plurality of wireless communication devices", and any "nearest frame boundary value". Ignoring a gap under half a packet leaves the timestamp as it was, and `origin_nanos` uses it raw | **Does not read** |
| B-4, EP3047585B1 (Binauric) | 1; 15 is a device with the buffer of claims 1 to 14 | The ring, and a `cushion` that grows after short reads, as a target fill | "an adaptive resampler" and a controller of its "resampling factor": no frame is resampled. Also an estimator of "an average instantaneous fill quantity", and audio "received via a packet-switched network" | **Does not read** |
| B-6, US11089386B1 (Amazon) | 1, 9, 16 | `missed` compares an audio timestamp with an expected one, against a tolerance | "a video component" with video frames and a video frame rate; "increasing the tolerance when the number of times exceeds a maximum number of resynchronization events" (the half-packet limit is fixed); "adjusting a timestamp of at least one video frame". Claim 9 also needs a provider network | **Does not read** |
| B-7, US10116989B1 (Twitch) | 1, 5, 16 | Discarding input frames (`discard_late`) | A "video frame buffer", dropping a video frame, "a video timestamp difference", and choosing the audio frame to drop by its relationship to that difference | **Does not read** |
| B-8, EP3228037B1 (Ericsson) | 1, 8, 14, 17; 22 is a program for claims 1 to 7 or 8 to 13 | Silence in place of lost input | Frames with "a primary portion and a redundancy portion", the latter "a partial redundant copy of a previous frame"; a "substitution indicator". Silence is not made from a later frame's copy | **Does not read** |

### Prior art these patents add

All three were published before 2020-11-17, the priority date of row 9 and CN116458136A (Dolby), and bear
on B1's gap test, for which the first check had no dated source. They are evidence for a reviewer, not a
finding that any claim is invalid.

- **EP3047585B1**, granted 2020-04-29: paragraphs 0094 to 0096 take the time between two input events,
  subtract the buffer's length / sample rate, and keep the result if above 0; the same for output events.
  That is B1's arithmetic for each stream, but from the times of buffer accesses rather than device
  timestamps, and used to estimate jitter. Its front page gives WO 2015/039691, published 2015-03-26; that
  text was not compared. Paragraph 0110 limits the target fill to half the buffer, as `find_place` does.
- **US10412425B2**, granted 2019-09-10 (application published 2019-07-11, text not compared): an audio
  segment's end is its start time plus its duration, the next start is compared with it, and a remaining
  gap is filled with silence (columns 9 to 11, claim 8).
- **US7769054B2**, granted 2010-08-03 (application published 2008-07-03, text not compared): with 240
  samples a packet, timestamps 4510 and then 4757 mean "missing information between packets equivalent to
  the time it takes to play seven samples" (column 1).

For B3, US9521057B2, granted 2016-12-13, describes stopping, refilling to a higher level and resuming.

### Sources (second round)

| Source | Documents | Date | Result |
|---|---|---|---|
| USPTO PDF, `https://image-ppubs.uspto.gov/dirsearch-public/print/downloadPdf/<number>` | 10412425, 10796709, 7769054, 9521057, 11089386, 10116989 | 2026-12-03 | All claims read from page images |
| EPO publication server, `https://data.epo.org/publication-server/rest/v1.0/patents/<number>NWB1/document.pdf` | EP3047585, EP3228037 | 2026-12-03 | All English claims read from the text layer |

No source refused access. Statuses were not looked up again; they are the search agent's.

## Open uncertainties

- **For a human: family members of B-1 to B-8.** None was searched for in the second round. The front page
  of US10796709B1 cites PCT/US20/028033, that of EP3228037B1 gives WO 2017/055091, and that of
  US10116989B1 cites a related application, 15/262,521. Their claims, and any patents from them, were
  not read. Decide whether they need a check.
- **For a human: EP3228037B1's status.** The page says "Not-in-force", and the rule makes that **Treated as
  in force**. It does not read on the code, so nothing turns on this now.
- **For a human: WO2015039691A1** (Binauric) was never granted, so like the other such applications it is
  **Unclear: no granted claims exist**. Its claims were not read.
- The candidates search rates its own completeness low to medium. Patents it did not find, and those it
  saw only as titles, have no verdict.
- **For a human: how near CN116458136A is.** As built, only the smoothing step clearly separates the code
  from its published claim 1. Decide whether that margin is acceptable while the application is pending,
  and whether to have its claims checked again if it is granted.
- **For a human: later Dolby claims.** The family's description covers detecting a discontinuity from a
  predicted timestamp, which is near B1. Amended claims, or a continuation or divisional, could be
  directed at that. None was searched for. Dated sources for a similar gap test before 2020-11-17 are in
  **As-built claim check, second round**, "Prior art these patents add".
- **As built** leaves out the origin time and calls the number left waiting fixed. Decide whether to
  correct it; this check left it as written.

- E1: whether Lamport 1977 contains the bounded circular buffer as an SPSC queue. Needs the
  paper's text.
- E2: no public source found for publishing a packet timestamp together with a running
  pushed-frame count through atomics. Likewise E3's derivation of the capture time of a popped
  sample from timestamp + frame offset / rate, and E5's ring sizing from packet and buffer sizes
  with under-run silence and over-run drop. These are prior-art gaps, not evidence of novelty.
- WASAPI timestamp semantics: the Microsoft page gives a revision date, 2018-12-05; the first
  public date for `GetBuffer`'s timestamps is not found (minimum client Windows Vista).
- **For a human: the status source.** Every status comes from Google Patents, read by an agent under
  the rule in **Candidates**. Decide whether that is enough evidence for the ADR, or whether the
  lapses should be confirmed in USPTO Patent Center.
- **For a human: recent lapses.** A US patent that lapsed for unpaid fees can sometimes be
  reinstated on petition (agent's general knowledge, not checked for this note). Row 1 lapsed on
  2026-07-03 and row 6 on 2025-10-12. Row 1's claims were read and would not read on the design. The
  claims of rows 3, 6 and 13 were not read in full.
- **For a human: applications that were never granted.** The rule's wording makes them "Treated as
  in force" and so Unclear. The pages show them withdrawn, abandoned or ceased. Decide whether they
  can be dismissed on that basis. The Intel EP and WO members are the only ones whose published
  claims, as far as read, come near the design (E3, E4).
- CN116458136A (Dolby) is pending, and its claims could change before a grant.
- The WO publication of PCT/US2025/034540 (cited on row 14's front page) was not found, so its
  claims and any national applications from it were not checked.
- US20120203364A1 and US6556560B1 and others named only as search-result titles were not
  evaluated.
