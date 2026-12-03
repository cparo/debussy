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

The verdict holds for the design as written. These changes would need a new check:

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
| "receiving, for audio signal captures performed at a first subset of a plurality of network-connected computing devices ..., computationally-determined temporal offsets between audio features of the respective audio captures and one or more corporesponding [sic] audio signals" | **None**: no feature analysis, no other devices |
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

Added on 2026-12-03 by the agent that implemented #240, after the claim analysis. No person has
checked this section.

`audio_buffers::capture_ring` follows E1 to E5. It makes explicit how E5's silence and dropped samples
keep the take in place, which the planned design above did not spell out:

- **B1.** Each stream's thread works out from one timestamp and the frames that followed it when its
  next frame is due. When the device reports lost input, or the output has run down, the time by which the
  stream resumed after that is the length of the gap. Each stream is compared only with itself.
- **B2.** For a gap in the input, as much silence is written to the ring. For a gap in the output, as much
  input is discarded. Input that comes after silence was read in its place is discarded.
- **B3.** If reads keep falling short, or far more waits than at first, reading starts afresh from the
  newest frames that leave a fixed number waiting.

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

## Open uncertainties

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
