# Patent status of timed MIDI sending on Windows (host-side scheduler over WinRT MIDI)

Research note, 2026-12-03. This is not legal advice. It records what primary sources show, so a
reviewer can check it.

## Planned design

Sending MIDI messages to hardware ports at given times on Windows, where the system API (WinRT
MIDI, `MidiOutPort.SendMessage`) only sends immediately.

1. **Due time on the host clock.** The caller gives each message a due time on the host clock (the
   performance counter), derived from the audio callback's timestamp plus the frame offset of the
   note within the block, so external synthesizers sound in time with the audio output.
2. **Ordered queue.** Messages go through a bounded queue to one sender thread, which keeps them in
   due-time order (a sorted queue or binary heap, ties in arrival order).
3. **Timer-driven send.** The thread sleeps on a high-resolution waitable timer until the earliest
   due time, or is woken by an event when a new message arrives or a port closes. It then sends
   every message that is due, immediately, one by one. Late messages are sent at once.
4. **Port close.** Closing a port sends or discards its pending messages first, then sends
   note-offs (all-notes-off) so that no note is left sounding.
5. **Input timestamps.** On input, message timestamps that count from port creation are mapped to
   the host clock by a fixed offset taken when the port opens.

Not in the design: clock synchronisation between devices, MIDI clock/timecode following,
jitter-reduction timestamps over the wire, network or wireless MIDI, and adaptive latency
prediction.

### As built

The design above is what was checked. #243 builds it with these details, which the text above does not
spell out. **They were not part of the first check**, and the verdict in "Claim analysis" does not cover
them. "As-built claim check (M1, M2)", at the end, does.

- **Element 2, the bound:** the queue holds 16,384 messages, of which the last 4,096 places take only
  note-offs, sustain pedal released, and channel mode messages. A send that does not fit is refused whole.
- **Element 5, the limits:** the offset is the host time read when opening has finished, and never changes.
  Each message's mapped time is then compared with the host time at which the program received it. If it is
  later than that, or more than 10 ms earlier, the time of receipt is used instead. A time before the previous
  message's is raised to it. Nothing is averaged, estimated or carried from one message to the next but that.

Within the design, as chosen: on closing, waiting note-ons are discarded and the rest is sent at once
(element 4), and the all-notes-off comes from the application's MIDI output code. A port that fails loses its waiting
messages.

## Summary

| Technique | Verdict | Confidence |
|---|---|---|
| Timed MIDI send via host-side scheduler thread (elements 1-5) | No candidate found that reads on the design. US 8,032,561 and US 10,482,858 lapsed for unpaid fees (claims not analysed). US 12,468,333 is treated as in force and **does not read**: all three independent claims need queues distributed across a plurality of nodes, and consumer groups in a plurality of processes. | Candidate 3's verdict: high, from the full independent claims in the USPTO PDF (see Claim analysis). Search coverage: low, because searches ran through a general web search tool, not the patent databases' own query interfaces (see Search log). No human has checked the statuses or the claims. |
| M1: bounded queue with places kept for messages that silence, and what closing sends (as built) | **No analysed claim reads on it.** US 7,778,168 **does not read**: it needs an input queue that feeds a plurality of output queues, each with a priority; the code has one queue. US 12,468,333 **does not read** on the code as built: no queues across nodes, no plurality of processes, no consumer groups. | Verdicts: high, from the full independent claims in the USPTO PDFs, read by an agent other than the code's author (see As-built claim check). Search coverage: low to moderate. No human has checked the statuses or the claims. |
| M2: input times from one fixed offset, limited by the arrival time, never before the previous message (as built) | **No analysed claim reads on it.** US 10,225,171 **does not read**: no estimated cycle time of a sensor. US 11,657,904 **does not read**, nor does its claim 6: no clinical-trial event log, server timestamps or clock synchronisation. Backstop, taken as lapsed: US 9,942,272 **does not read**, but only because its policies must "determine a starting point for reading" the stream. | In-force verdicts: high. Backstop verdict: moderate, as it rests on that one element for claims 1 and 15; the rest can be argued to be met. Search coverage: low to moderate. No human has checked the statuses or the claims. |

## Prior art

Element 1, due time on the host clock from audio timestamp plus frame offset:
- Microsoft, US 6,353,172 B1 (Fay, Geist), "Music event timing and delivery in a non-realtime
  environment", filed and priority 1999-02-02, granted 2002-03-05: events time-stamped on a common
  time base, with a latency clock reporting the earliest time a new event can be rendered.
  <https://patents.google.com/patent/US6353172>
- R. B. Dannenberg, "Midilib: Portable Midi I/O Library" (PortMidi's predecessor), History section
  "created 23 Oct 00", extended 6 Jan 01: output messages carry timestamps in ms, a message
  timestamped t is output at about t + latency. <https://www.cs.cmu.edu/~rbd/software/midi.htm>
- Audacity MIDI playback offsets MIDI timestamps by the audio stream's output latency (commit
  582e574, "A not-harmful change to MIDI timing for Windows and Mac...", Paul-Licameli; the commit
  page did not show a date, so the date is unknown):
  <https://github.com/audacity/audacity/commit/582e574ab85e73169340df6d8fb606ac4eeb3f63>. Dannenberg's
  write-up of the synchronization tests is dated 2017-09-20:
  <https://www.cs.cmu.edu/~music/audacity-midi>
- Windows MIDI Services (Microsoft): timestamps come from `MidiClock`, which reads the same counter
  as `QueryPerformanceCounter`; a message is scheduled by offsetting a timestamp from
  `MidiClock.Now`. Page undated.
  <https://microsoft.github.io/MIDI/sdk-reference/MidiClock>. Announcement of outgoing scheduling
  by high-resolution timestamp: Windows MIDI Services October 2024 update, 2024-10-21.
  <https://devblogs.microsoft.com/windows-music-dev/windows-midi-services-oct-2024-update>

Element 2, due-time-ordered queue (binary heap):
- J. W. J. Williams, "Algorithm 232: Heapsort", Communications of the ACM 7(6):347-348, 1964, DOI
  10.1145/512274.512284 (the binary heap; citation as given on
  <https://en.wikipedia.org/wiki/Heapsort>; the ACM page itself returned 403 and was not read).
- Ties in arrival order: not found. The CMU Serpent scheduling page (Dannenberg, January 2018) says
  the order of events scheduled for the same time depends on the priority queue implementation and
  should not be relied on. <https://www.cs.cmu.edu/~music/cmp/serpent/doc/scheduling.htm>
  See Open uncertainties.

Element 3, high-resolution waitable timer, send what is due, late messages sent at once:
- `CreateWaitableTimerExW` with `CREATE_WAITABLE_TIMER_HIGH_RESOLUTION`, "supported in Windows 10,
  version 1803, and later" (page ms.date 2018-12-05).
  <https://learn.microsoft.com/en-us/windows/win32/api/synchapi/nf-synchapi-createwaitabletimerexw>
- Sending immediately from the application's own timing thread: Midilib's "simple, untimed" style,
  latency zero, "suited to apps with their own high-priority timing thread" (2000-2001, same page as
  above). <https://www.cs.cmu.edu/~rbd/software/midi.htm>
- Waking the same thread by an event as well as the timer (a multi-handle wait), and sending late
  messages at once: no dated source read. See Open uncertainties.

Element 4, close flushes then silences notes:
- `midiOutReset` (Windows 2000 and later; page ms.date 2018-12-05): "To turn off all notes, a note-off
  message for each note in each channel is sent", and the sustain controller is turned off.
  <https://learn.microsoft.com/en-us/windows/win32/api/mmeapi/nf-mmeapi-midioutreset>
- Audacity tracks the latest scheduled MIDI timestamp and sends note-offs after it to prevent stuck
  notes (2017-09-20). <https://www.cs.cmu.edu/~music/audacity-midi>

Element 5, input timestamps counted from port creation mapped to the host clock by a fixed offset:
- WinRT `IMidiMessage.Timestamp` is "the duration from when the MidiInPort was created to the time
  the message was received" (page ms.date 2017-02-08; API in all Windows 10 builds listed).
  <https://learn.microsoft.com/en-us/uwp/api/windows.devices.midi.imidimessage.timestamp>
- `MidiOutPort.SendMessage` takes no time argument and describes only sending the data to the device
  (page ms.date 2017-02-08).
  <https://learn.microsoft.com/en-us/uwp/api/windows.devices.midi.midioutport.sendmessage>
- Mapping by a fixed offset taken at open: no source found. See Open uncertainties.

## Candidates

Patents that might cover an element of the design and might still be in force. For this note the
developer, Chris Paro, replaced the human status check with a rule: an agent reads each patent's
Google Patents page, records an expiry or fee lapse shown there, and otherwise records "Treated as
in force".

| # | Patent | Assignee | Priority / filing | Est. term end | Element it may touch | Link | Status |
|---|---|---|---|---|---|---|---|
| 1 | US 8,032,561 B1, "System and method for scheduling and arbitrating events in computing and networking" (granted 2011-10-04) | Altera Corp (originally Silicon Access Networks) | priority and filing 2001-08-16 | 2027-05-22 (Google's estimate; Google shows "Expired - Fee Related", so term may be moot) | 2: due-ordered event queue (heap-like "pile", next event at the root). Not MIDI; claims not read | <https://patents.google.com/patent/US8032561B1/en> | **Lapsed (fees)**, effective 2019-10-04; no reinstatement event listed. Read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |
| 2 | US 10,482,858 B2, "Generation and transmission of musical performance data" (granted 2019-11-19) | Roland Corp, Roland VS LLC | priority and filing 2018-01-23 | 2038-01-23 (Google's estimate, no term adjustment seen; Google shows "Expired - Fee Related") | 5 (loosely): timestamping musical events as they arrive and sending the timestamp to a DAW. Device-side timestamps, not a mapping to the host clock; claims not read | <https://patents.google.com/patent/US10482858B2/en> | **Lapsed (fees)**, effective 2023-11-19; no reinstatement event listed. Read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |
| 3 | US 12,468,333 B2, "Distributed in-memory timer queues" (granted 2025-11-11) | Twilio Inc | priority and filing 2023-12-29 | 2044-05-14 (Google's adjusted estimate) | 2 and 3 (loosely): queues of timers consumed as they expire. Distributed shards, not MIDI; see Claim analysis | <https://patents.google.com/patent/US12468333B2/en> | **Treated as in force** (page shows "Active, expires 2044-05-14"). Read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |

Status values: **In force**, **Treated as in force** (Chris Paro's rule, above), **Lapsed (fees)**,
**Expired (term)**, **Abandoned**, **Invalidated**, **Not found**.

Checked by: an agent, from Google Patents, under Chris Paro's rule, 2026-12-03. No human checked the
statuses. Google calls its legal status an assumption, not a legal conclusion.

Expired by term (filing date + 20 years, plus any printed term adjustment, is in the past), listed
for completeness and needing no check. Dates are Google Patents' as read on each page; Google calls
them assumptions, not legal conclusions.

- US 6,353,172 B1, Microsoft, filed 1999-02-02, Google expiry 2019-02-02. Time-stamped music events
  sent ahead with a latency clock (element 1).
  <https://patents.google.com/patent/US6353172>
- US 6,898,729 B2, Nokia, filed 2002-03-19, Google expiry 2023-10-22. MIDI over a lossy link
  (network MIDI, outside the design). <https://patents.google.com/patent/US6898729>
- US 6,067,566, Laboratory Tech Corp (Moline), filed 1996-10-17, priority 1996-09-20, Google
  expiry 2016-09-20. Timestamped MIDI tracks over TCP/IP with receiver delay.
  <https://patents.google.com/patent/US6067566>
- US 6,175,872 B1, Genuity, filed 1997-12-12, Google expiry 2017-12-12. Networked MIDI with a common
  clock and delay compensation. <https://patents.google.com/patent/US6175872>
- US 5,198,603, Roland, filed 1991-10-02, Google expiry 2010-03-30. Pre-read MIDI data buffered in
  the sound unit and played at a set timing. <https://patents.google.com/patent/US5198603>
- US 5,852,251, Industrial Technology Research Institute, filed 1997-06-25, Google expiry
  2017-06-25. Real-time MIDI controller with output buffer. <https://patents.google.com/patent/US5852251>
- US 6,271,454 B1, Yamaha, filed 1999-03-15, Google expiry 2019-03-15, and US 6,479,739 B2, Yamaha,
  filed 2001-04-24, Google expiry 2019-03-22. Integrating driver over several tone-generator
  drivers. <https://patents.google.com/patent/US6271454>, <https://patents.google.com/patent/US6479739>
- US 5,828,881, Chromatic Research, filed 1995-11-09, Google expiry 2015-11-09. Timed message queue
  held until the system clock reaches the stamp, in a real-time audio task system (only
  the expiry and abstract were read from the page; the timed-queue description is from a search
  snippet). <https://patents.google.com/patent/US5828881>
- US 6,058,389, Oracle, filed 1997-10-31, Google expiry 2017-10-31. Delayed messages in a database
  queue with an alarm set to the least time. <https://patents.google.com/patent/US6058389>
- US 9,418,093 B2, Altera, priority 2001-08-16, filed 2011-09-12, Google adjusted expiry 2021-11-27.
  Continuation of the heap-like event scheduler in candidate 1.
  <https://patents.google.com/patent/US9418093>
- US 8,005,939 B2, Audinate, priority 2005-04-22, filed 2010-05-14, Google expiry 2026-04-21 (past
  as of this note). Network media clock synchronisation (outside the design).
  <https://patents.google.com/patent/US8005939B2/en>

## Claim analysis

Candidates 1 and 2 lapsed for unpaid fees, so their claims were not analysed.

### Candidate 3: US 12,468,333 B2 (Twilio)

Source: the USPTO's PDF of the granted patent,
<https://image-ppubs.uspto.gov/dirsearch-public/print/downloadPdf/12468333>, columns 19-22 (PDF pages
25-26), and its certificate of correction dated 2026-06-09 (PDF page 27). An agent read claims 1, 8 and 15
in full on 2026-12-03. The PDF is page images, so the quotes are **OCR** (transcribed from the images).
The certificate only changes "queues," to "queues;" in claim 1 and "sect" to "set" in claim 8; the
quotes are as corrected. Claims 1, 8 and 15 are the only independent claims of 20.

Claim 1 is "A method comprising:" the elements below. Differences in claims 8 and 15 are noted.

| Element of claim 1 (OCR) | Claims 8 and 15 | Planned design |
|---|---|---|
| "distributing a plurality of queues across a plurality of nodes, the plurality of queues including a first queue," | Same | **No such element.** One bounded queue to one sender thread, on one computer (element 2). |
| "the first queue corresponding to timer expirations for a tenant, time bucket, and shard," | 8: same. 15: "current timer expirations" | No such element. The queue has no tenants, time buckets or shards. |
| "wherein a sorted set includes references to unacknowledged timers for a tenant and shard;" | 8: same. 15: "minute references" | No such element. The due-time-ordered queue (element 2) holds messages to send; nothing is acknowledged. |
| "creating a plurality of processes, each of the plurality of processes configured to be a unique consumer of the distributed plurality of queues;" | Same | No such element. One sender thread is the only consumer. |
| "creating a first consumer group and a second consumer group within each of the plurality of processes, the first consumer group corresponding to the first queue, the second consumer group corresponding to the sorted set; and" | Same | **No such element.** There are no consumer groups and no plurality of processes. |
| "using the plurality of processes to consume the first queue with the first consumer group and the second queue with the second consumer group." | Both: "to proportionally consume" | No such element. The sender thread sends what is due (element 3). |

Claim 8 also opens with "one or more computer processors; and one or more memories; a set of
instructions stored in the one or more computer memories", and claim 15 with "A non-transitory
computer-readable storage medium storing a set of instructions". Any program on a computer meets
those parts; they do not change the result.

Verdict: **Does not read**, confirmed from the full text. The deciding missing element, in every
independent claim, is "distributing a plurality of queues across a plurality of nodes"; the plurality of
processes and the consumer groups are also missing.

Prior art in this note that predates the priority date (2023-12-29), for ordered queues and
timer-driven sending in general, not for the distributed arrangement claimed: Williams 1964 (binary
heap), US 6,058,389 (filed 1997-10-31, delayed messages with an alarm set to the least time),
Midilib (2000-2001), and US 8,032,561 (priority 2001-08-16).

## Search log

All searches ran on 2026-12-03 through a general web search tool (results naming Google Patents,
USPTO and Justia pages), then pages were opened with a page fetcher. No query was typed into the
Google Patents, USPTO Patent Center or Espacenet search forms themselves, and no citation list was
walked beyond the "cited by" and "cites" lists printed on the pages listed under Hits.

| Database | Query | Date | Hits | Result |
|---|---|---|---|---|
| Web (extended) | patent scheduling MIDI messages timestamp queue sender thread send at due time operating system immediate | 2026-12-03 | US 8,903,925; US 6,898,729; open-source PRs | US 6,898,729 opened (expired). US 8,903,925 (generic scheduled messaging) not opened |
| Web (standard) | Google Patents MIDI output timestamp scheduler priority queue timer software sequencer hardware port timing | 2026-12-03 | US 6,353,172 | Opened (expired) |
| Web (standard) | WinRT MIDI MidiOutPort SendMessage immediately no timestamp scheduling Windows MIDI Services timestamp | 2026-12-03 | Microsoft docs | Used for prior art (SendMessage, MidiClock) |
| Web (extended) | patent "MIDI" "high resolution timer" send events at scheduled time thread sleeps until next event queue sorted by timestamp | 2026-12-03 | US 8,032,561; US 9,418,093; US 6,067,566 | All opened; 8,032,561 is candidate 1 |
| Web (extended) | patent aligning MIDI output with audio output latency compensation audio callback timestamp host time external hardware synthesizer | 2026-12-03 | US 6,462,264; US 8,301,790; US 2016/0105473; Audacity commit | Patents not opened (broadcast and video sync, not host-side scheduling); Audacity used as prior art |
| Web (standard) | patent MIDI port close all notes off pending events flushed stuck notes prevent software | 2026-12-03 | none | midiOutReset docs used as prior art |
| Web (extended) | patent musical instrument digital interface events time-stamped buffered output driver delivers event to device at timestamp using timer interrupt, "MIDI" scheduling output port | 2026-12-03 | US 5,828,881; US 6,271,454; US 6,479,739; US 5,852,251; US 5,198,603; US 5,471,008 | First five opened (expired). US 5,471,008 not opened |
| Web (standard) | patent converting MIDI input timestamps from device clock to system clock offset when port opened | 2026-12-03 | US 6,757,303 | None opened (title "Technique for communicating time information"); no patent matching element 5 seen |
| Web (standard) | patent software sequencer plays MIDI data synchronized with audio buffer sample position offset within buffer MIDI event sample-accurate send to external device | 2026-12-03 | none | No patents returned |
| Web (extended) | patent application MIDI jitter timing digital audio workstation operating system non-real-time MIDI output scheduled time granted 2010..2020 | 2026-12-03 | US 8,005,939; US 10,607,586; US 10,482,858; US 6,946,595 | 8,005,939 expired; 10,482,858 is candidate 2; 10,607,586 and 6,946,595 set aside (see Open uncertainties) |
| Web (standard) | patents.google.com "MIDI" "timestamp" "output latency" audio stream synchronize MIDI events external instrument claims | 2026-12-03 | US 6,175,872; US 5,450,597 | 6,175,872 opened (expired). 5,450,597 (CD-ROM sub-channel sync) not opened |
| Web (standard) | patents.google.com delayed message queue timer wakes sender thread earliest deadline waitable timer event signal new message arrival | 2026-12-03 | US 6,058,389; US 12,468,333; US 11,388,129; US 10,200,330; US 8,055,782 | 6,058,389 expired; 12,468,333 is candidate 3. The other three (ephemeral messaging, exception delay messages) not opened |
| Web (standard) | Microsoft patent MIDI message scheduler timestamp outbound queue "MIDI" operating system service endpoint scheduling transmit time | 2026-12-03 | US 6,353,172; microsoft/MIDI repo | No new patent |
| Web (standard) | Apple Inc patent MIDI timestamp scheduled send CoreMIDI host time audio unit MIDI output events | 2026-12-03 | Apple docs and mailing lists | No patent returned |
| Web (standard) | patent wireless or USB MIDI interface buffer time-stamped MIDI messages deliver at timestamp reduce jitter software host operating system latency claims 2015..2024 | 2026-12-03 | US 9,601,097; US 10,482,858 | 9,601,097 set aside (wireless, outside the design) |
| Page fetch | patents.google.com pages for each patent named in Candidates and Expired by term | 2026-12-03 | all opened | Claims were not readable on most pages: the fetcher returned only the first 100,000 characters |
| Page fetch (stage 2) | Google Patents pages of candidates 1 and 2, first part and the rest from character 100,000 | 2026-12-03 | both opened | Status and legal events read: LAPS and EXP. events 2019-11-11 (candidate 1) and 2023-12-25 (candidate 2) |
| Page fetch (stage 2) | Google Patents page of candidate 3, first part and the rest from character 100,000 | 2026-12-03 | opened | Status "Active". Claims are in the second part. A request for the full independent claims returned a summary, citing a 125-character quote limit; a request for the two deciding phrases returned short quotes |
| Page fetch (stage 2) | `patents.justia.com/patent/12468333`; `www.freepatentsonline.com/12468333.html` | 2026-12-03 | none | Both refused (HTTP 403); not retried |
| USPTO PDF (stage 2) | `image-ppubs.uspto.gov/dirsearch-public/print/downloadPdf/12468333` | 2026-12-03 | opened | Page images without a text layer. The fetcher could not extract text; the agent read the saved PDF's page images. Claims 1, 8 and 15 read in full, with the certificate of correction. Source of the claim text in Claim analysis |
| USPTO PDF (as-built claim check) | `image-ppubs.uspto.gov/dirsearch-public/print/downloadPdf/` followed by `10225171`, `11657904`, `7778168`, `9942272` and `12468333` | 2026-12-03 | all five opened | Page images without a text layer; the fetcher could not extract text, so the agent read the saved PDFs' page images. All claims of each were read. Source of the claim text in As-built claim check. No status was read again, and no other site was used |

Refused or failed: ACM page for Williams 1964 (HTTP 403); `patents.google.com/patent/US10607586B1/en`
(HTTP 404; the URL without suffix worked); `lists.apple.com` threads 2008/Dec/msg00068,
2003/Dec/msg00008 and 2004/Nov/msg00112 (HTTP 502); Apple developer pages for `MIDISend` and
`MIDIFlushOutput` returned a title only. Espacenet and USPTO Patent Center were not queried.

## Open uncertainties

- Element 5 (fixed offset from port-creation time to host clock, taken at open): no prior-art
  source and no patent found. Not a claim of novelty.
- Element 2, ties in arrival order: no dated source read. Stable ordering by a sequence number is a
  common technique, but none was found in a source for this note.
- Element 3, waking the timer thread by an event as well as the timer, and "late messages sent at
  once": no dated source read.
- Element 1: the frame-offset-plus-callback-timestamp derivation has only the Audacity and Midilib
  sources above, which offset by latency; neither is shown to use a per-block frame offset. The
  Audacity commit date was not visible.
- Apple CoreMIDI scheduling by host-time stamps appeared in search snippets of Apple developer
  pages and mailing lists (2003, 2004, 2008) but the pages could not be opened, so it is not cited
  above as prior art.
- Candidates 1 and 2 are recorded as lapsed from Google Patents alone; USPTO Patent Center was not
  queried, and their claims were not read. A lapsed US patent can sometimes be reinstated on a late
  fee payment. A human must decide whether a fee lapse shown on Google Patents is enough evidence
  under `docs/architecture/patents.md` "Patent policy".
- A human must decide whether this note's limited search coverage (last item below) is enough to
  build on.
- Patents seen and set aside as outside every element: US 10,607,586 B2 (Fernandez, Individual;
  priority 2016-05-05, Google status "Active", est. 2037-05-05; MIDI timecode synchronising two
  DAWs' audio, an excluded area) <https://patents.google.com/patent/US10607586>; US 9,601,097 B2
  (Zivix, wireless MIDI, priority 2014-03-06, Google est. 2035-03-06, "Expired - Fee Related"; an
  excluded area) <https://patents.google.com/patent/US9601097>; US 6,946,595 B2 (Yamaha, ensemble
  timing deviations, Google adjusted expiry 2024-04-01). If the design later gains clock sync,
  timecode, or wireless MIDI, the first two become candidates.
- The coverage of the search is limited: only the patents named above were read; other filings on
  host-side MIDI scheduling (for example by DAW or OS vendors) could exist and not surface through
  a general web search.
- **A human must decide (M2, US 9,942,272):** whether to rely on its fee lapse, shown only on Google
  Patents and about eight months old, together with a backstop verdict that rests on one claim element;
  or to make the change named in "As-built claim check", which removes the question at a cost in timing.
  Whether it was or can still be reinstated, and its foreign counterparts, were not looked up.
- **A human must decide (M1, M2):** whether the search behind the as-built candidates (see "How complete
  this is", below) is enough to build on. The claim check covers the five patents it names and no others.
- **Fixed after the check (M2, code):** a message whose timestamp cannot be read now also counts as the
  previous message, as the description says (see "Code against description" in the claim check, which
  keeps what was found).

## As-built candidates (M1, M2)

Second-stage research, 2026-12-03, on the two additions listed under "As built" above. Not legal
advice. No human has checked any status or claim here. The code read is `queue.rs`, `port_clock.rs`
and `outlets.rs`.

### What the code does (checked against the description)

The code matches the description. Points that matter for matching claims:

- **M1** (`queue.rs` lines 10-14, 66-87; `outlets.rs` lines 121-155, 298-325). One `BinaryHeap` ordered
  by (due, arrival number), shared by all ports: capacity 16,384 entries. `push` takes a whole batch
  and uses the full capacity only if **every** message in it "silences" (note-off, note-on with
  velocity 0, control change 120 and above, or sustain below 64); otherwise only the first 12,288
  places. A batch that does not fit is refused whole and `send` returns an error. Closing takes the
  output's waiting messages and sends all but note-ons with velocity above 0, at once, in due order.
  The all-notes-off itself is not in this code.
- **M2** (`port_clock.rs` lines 25-50). `origin` is the host time when opening finished. A message's
  time is `origin + timestamp`; if that is after the arrival time, or more than 10 ms before it, the
  arrival time is used; the result is then raised to the previous result (`last.max(time)`).

### Prior art

M1, reserved room for a class of messages, and protecting note-offs:

- US 5,079,984 (Victor Company of Japan, "MIDI signal processor"), priority 1989-03-02, granted
  1992-01-14. A note-on buffer for held notes; when full, writing further note-ons is inhibited, and
  note-offs are sent for notes held. This is the earliest MIDI source found that treats note-ons and
  note-offs unequally at a full buffer; there is no reserved share and no timed queue. Claims not read
  (the page text was truncated); the description is quoted from the page.
  <https://patents.google.com/patent/US5079984A/en>
- US 5,828,835 (3Com, "High throughput message passing process using latency and reliability classes"),
  priority 1995-05-10. Per class free-buffer thresholds: a lower class is dropped when free buffers
  fall below its threshold, a higher class only when none remain. Description read, claims not.
  <https://patents.google.com/patent/US5828835A/en>
- US 6,150,599 (Microsoft, "Dynamically halting music event streams and flushing associated command
  queues"), priority 1999-02-02. Halting a stream flushes the queue and plays note-offs so that no note
  is left stuck; claim 1 is about timed commands, the halting is in dependent claims and independent
  claims 15 and 27 (as the page read by the fetcher states). Relevant to the close behaviour of M1, not
  to the reserve. <https://patents.google.com/patent/US6150599A/en>
- US 6,865,634 B2 (Hewlett-Packard, McAllister), priority 2000-04-28, granted 2005-03-08. Claim 1:
  "reserving one or more queue slots for exclusive processing of processor return flow control class
  transactions;" and a threshold above which new blocking transactions are refused. This is the
  closest dated source for a queue with places only a class can take, though in hardware
  shared-memory traffic, not MIDI. <https://patents.google.com/patent/US6865634>
- US 5,371,850 (Storage Technology), priority 1992-04-20. A queue created with "n messages reserved for
  the originating task". <https://patents.google.com/patent/US5371850A/en>
- US 6,067,566 (listed under Expired by term above): its description says note-off and control events
  are always output, per a search snippet; the page was not read for that. Not relied on.
- Not used as prior art: GitHub issues and pull requests in `GNUbase/GNUbase` (#279, opened 2026-10-29,
  and #297) propose evicting an event that is not a note-off to make room for one, and a `sonora-os`
  design note says note-ons are dropped before note-offs. They are dated 2026 or undated, so they
  prove nothing about the date. They show the idea is natural, not that it is old.
- Searches did not find a dated MIDI driver or library that reserves a share of a bounded queue for
  note-offs. The MIDI 1.0 spec's overflow text, as quoted by a search result, leaves overflow to the
  receiver and is about voice stealing; the spec itself was not opened.

Strongest prior art for M1: US 6,865,634 for the reserved-places-for-a-class mechanism (2000) and
US 5,079,984 for the MIDI note-on/note-off asymmetry at a full buffer (1989). No one source has both.

M2, device clock offset, clamping against arrival time, monotonic output:

- Fixed offset taken at start: Windows DDK "Time Stamping MIDI Input". On `MIDM_START` the driver reads
  `timeGetTime` as a reference; each event's timestamp is the system time minus it, "the number of
  milliseconds since MIDI input was started". Page undated (it is in a Win95 DDK mirror).
  <https://techshelps.github.io/MSDN/WIN95DDK/HTML/S2B12.HTM>
- Replacing a future timestamp by now: Android `libhardware` evdev `InputDevice.cpp` (page shows a
  2015 copyright header; commit `e8f060e`, commit date not shown). If an event time is at least 10 s
  after the current time, the clock is read again and, if the event is still later, `event.when = time`.
  <https://android.googlesource.com/platform/hardware/libhardware/+/e8f060e/modules/input/evdev/InputDevice.cpp>
  An earlier Android change by Jeff Brown in `frameworks/base`, "Recover from bad input event
  timestamps from the kernel" (Bug 7291243, merged on `jb-mr1-dev` per the mirror's title), is the same
  guard; the date was not seen (the mirror returned HTTP 429 when opened).
- Accepting a timestamp only within a window of now: Linux `uinput` patch by Biswarup Pal, 2023-04-26:
  a timestamp is passed on only if positive, within 10 s before the current time, and not in the future.
  The page did not show what is used otherwise. <https://lkml.iu.edu/hypermail/linux/kernel/2304.3/03306.html>
- Receipt time in place of hardware time: Chromium input-dev, T. Dresser, 2018-07-24, proposes the
  time input reaches the browser process as the event timestamp.
  <https://groups.google.com/a/chromium.org/g/input-dev/c/1ez9ojul490/m/ZlCahhigAQAJ>
- US 9,942,272 B2 (Microsoft), priority 2015-06-05: a policy giving "a maximum early arrival time" for
  data whose associated time is later than its arrival time (see the lapsed list below).
- PortMidi `pm_win/pmwinmm.c` was read: it passes the driver value through or calls a time procedure,
  with no clamp seen in the input callback. <https://github.com/PortMidi/portmidi/blob/master/pm_win/pmwinmm.c>
  libremidi's timestamping page describes absolute, monotonic and custom modes with no clamp.
  <https://celtera.github.io/libremidi/timestamping.html>
- Never going backwards: no dated MIDI source found for raising a time to the previous message's.
  A search result summary mentions a TCP timestamp clock that never decreases (USPTO 12316659); not
  opened and not relied on.

Strongest prior art for M2: the Windows DDK page for the offset taken at start; the Android evdev guard
for "later than now is replaced by now". No source was found that does the three together, with the
lower limit of 10 ms before arrival, and the raise to the previous message. Not a claim of novelty.

### Candidates treated as in force, closest first

All three are weak. Status for every row: read from Google Patents by agent, under Chris Paro's rule,
2026-12-03. Claim quotes were returned by a page fetcher that summarises and limits quotes; they were
not checked against the USPTO PDFs, and only the parts of claims named were seen.

| # | Patent | Owner | Priority / filing | Est. term end | Claim language that made it a candidate | Element | Link | Status |
|---|---|---|---|---|---|---|---|---|
| 4 | US 10,225,171 B2, "Assigning time stamps to received data packets" (granted 2019-03-05) | Bayerische Motoren Werke AG | priority 2012-12-12, filed 2015-06-11 (PCT 2013-12-04) | 2034-12-04 (Google, adjusted) | Claim 1: "correct the time stamp of the specific data packet based on the arrival time"; smallest difference between arrival time and assigned time stamp across a cyclic sensor's packets. The compare-and-set "if the arrival time is before the timestamp, set the timestamp to the arrival time" is in a dependent claim of the PCT family, per the WO page, not read in the US claims. A different method (anchor from the packet with the smallest difference, sensor with a fixed cycle); no fixed offset, no 10 ms limit, no ordering | M2 | <https://patents.google.com/patent/US10225171B2/en> | Page shows "Active"; fees paid 2022-08-22 and 2026-08-24; no lapse. Treated as in force. Read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |
| 5 | US 11,657,904 B2, "Method and apparatus for adjusting event timestamp relating to clinical trial" (granted 2023-05-23) | Signant Health Oy (originally CRF Box Oy) | priority 2016-06-29, filed 2017-06-20 | 2040-06-04 (Google, adjusted) | Description: "determining a minimum time value for the event timestamp ... based on" a previous event's timestamp, and a maximum from a following event's; the fetcher put min and max in dependent claim 6. Claim 1 (electronic diary event log, server clock sync) does not mention arrival time, previous timestamp or bounds | M2 (the raise to the previous time; weak) | <https://patents.google.com/patent/US11657904B2/en> | Page shows "Active"; no fee-lapse event. Treated as in force. Read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |
| 6 | US 7,778,168 B1, "Queuing system with mechanism to limit blocking of high-priority packets" (granted 2010-08-17) | LSI Corp, now Avago Technologies International Sales | priority and filing 2004-08-02 | 2027-11-05 (Google, adjusted) | Claim 1: "preventing any queue items that have a same corresponding output port" from leaving the input queue when an output queue is full, for items of at or above its priority. It stops items; it reserves no places, and has no note-off or release notion | M1 (weak; priority classes at a full queue) | <https://patents.google.com/patent/US7778168>, <https://patents.google.com/patent/US7778168B1/en> | Page shows "Active"; fees paid 2014, 2018, 2022; no lapse. Treated as in force. Read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |

No candidate in force was found whose claims read on the reserved share for silencing messages (M1)
in a queue of timed messages. Candidate 4's claim 1 does not read on M2 as built: it needs a cyclically
operating sensor's packet group and a smallest-difference anchor.

### Candidates taken as lapsed under the owner's rule

Listed because it is the closest by claim language to M2, and its lapse is recent. Status read from
Google Patents by agent, under Chris Paro's rule, 2026-12-03.

| # | Patent | Owner | Priority / filing | Claim language | Element | Link | Status |
|---|---|---|---|---|---|---|---|
| 7 | US 9,942,272 B2, "Handling out of order events" (granted 2018-04-10) | Microsoft Technology Licensing LLC | priority and filing 2015-06-05 | Claim 1: "an early arrival policy that indicates a maximum early arrival time", with output "starting at an output time that complies with the first policy and the second policy". Description: a unit of data is non-compliant when its associated time exceeds its arrival time by more than the maximum early arrival value; adjusting the time is in dependent claims 10 and 12 | M2 (time later than arrival is replaced) | <https://patents.google.com/patent/US9942272B2/en> | **Lapsed (fees)**: page shows "Expired - Fee Related"; LAPS event 2026-05-18, lapse effective 2026-04-10, FP event 2026-06-09; no reinstatement event listed. Read from Google Patents by agent, under Chris Paro's rule, 2026-12-03 |

The lapse is about eight months old. A late payment can sometimes reinstate a US patent, and a PCT
filing (PCT/US2016/035611) is named on the page; foreign counterparts were not searched. Whether to rely
on the rule for this patent is for a human to decide.

Also seen and set aside: US 11,683,111 B2 (Arista Networks, "Time offset determination without
synchronization", priority 2021-03-24, Google "Active", est. 2041-06-01): claim 1 is a network of
detection nodes with offset logs and does not mention arrival time or clamping.
<https://patents.google.com/patent/US11683111B2/en>. US 7,779,418 B2 (Oracle, publisher flow control,
Google "Active", est. 2029-05-24): claim 1 is about spilling messages to a store and replay and does not
mention priority levels. <https://patents.google.com/patent/US7779418B2/en>. Neither is a candidate.

### Expired by term (added for M1 and M2)

Dates are Google Patents' as read on each page; Google calls them assumptions.

- US 5,079,984, Victor Company of Japan, filed 1990-03-01, Google expiry 2010-03-01. MIDI note-on buffer.
  <https://patents.google.com/patent/US5079984A/en>
- US 5,714,705, Roland, filed 1996-05-23, Google expiry 2016-05-23. Arpeggiator with a buffer of
  note-offs to send. <https://patents.google.com/patent/US5714705A/en>
- US 6,150,599, Microsoft, filed 1999-02-02, Google expiry 2019-02-02. Music stream halt, queue flush,
  note-offs. <https://patents.google.com/patent/US6150599A/en>
- US 6,865,634 B2, Hewlett-Packard, priority 2000-04-28, Google expiry 2020-04-28. Reserved queue slots
  for a transaction class. <https://patents.google.com/patent/US6865634>
- US 5,828,835, 3Com, priority 1995-05-10, Google expiry 2015-05-10. Class thresholds on free buffers.
  <https://patents.google.com/patent/US5828835A/en>
- US 5,371,850, Storage Technology, filed 1992-04-20, Google expiry 2012-04-20. Queue with reserved
  messages. <https://patents.google.com/patent/US5371850A/en>

### Search log (as-built)

All on 2026-12-03, through the same general web search tool and page fetcher as the first search. No
query was typed into Google Patents, USPTO Patent Center or Espacenet search forms, which refused
automated access earlier and were not tried. No citation list was walked beyond what the opened pages
print. No request named the project or its owner.

| Tool | Query or page | Result |
|---|---|---|
| Web (extended) | patent queue reserved capacity for high priority messages, note-off reserved buffer space MIDI overflow | US 5,714,705, 5,270,476, 6,646,195, 5,079,984 surfaced; 5,714,705 and 5,079,984 opened |
| Web (standard) | MIDI driver buffer overflow drop note-on keep note-off prevent stuck notes | Forums and Apple lists; nothing dated that reserves space for note-offs; none opened |
| Web (extended) | patent clamp input event timestamp to arrival time if timestamp later than current time device timestamp offset | US 9,942,272; WO2014090658 / US 10,225,171; US 2016/0337435 and 10,628,240 (not opened) |
| Web (standard) | PortMidi timestamp clamp input timestamp later than current time monotonic MIDI input device timestamp host clock offset | PortMidi, libremidi, Windows DDK page, Audacity |
| Page fetch | US9942272B2 (both halves), WO2014090658A1, US10225171B2, US5079984A | read; see candidates |
| Page fetch | celtera.github.io/libremidi/timestamping.html | no clamp, no date |
| Web (extended) | patent bounded message queue reserve portion of slots for high priority messages only, lower priority messages rejected when queue fills beyond threshold | US 5,828,835, 7,778,168, 6,006,269, EP0734554, US 2006/0149787 |
| Web (standard) | patent MIDI note-off message priority over note-on when output buffer full discard note-on events preserve note-off | no patent; MIDI spec overflow text via snippet |
| Page fetch | US7778168B1, US5828835A, US20060149787A1, US7779418B2 (both halves) | read; 7,779,418 claim 1 does not touch |
| Web (extended) | patent real-time audio thread queue reserved slots for note-off events so that every started note can be terminated, event queue overflow | GitHub issues (undated or 2026), US 7,363,095 (not opened) |
| Web (standard) | ALSA sequencer pool "output_room" room reserved for output events snd_seq_client_pool | `output_room` is a wake-up threshold for writers, not a reserve; no change to the result |
| Page fetch | github.com/PortMidi/portmidi pm_win/pmwinmm.c | no clamp in input callback |
| Web (standard) | MIDI input timestamp "never later than" current time clamp sample-accurate host time drift device clock jitter software library "timestamp" min(now | Apple lists, W3C list, DDK page |
| Page fetch | techshelps.github.io/MSDN/WIN95DDK/HTML/S2B12.HTM | offset read at MIDM_START; undated |
| Page fetch | lists.apple.com/archives/coreaudio-api/2019/Feb/msg00005.html | HTTP 502, not retried |
| Web (standard) | input event timestamp in the future clamp to current time "event time" greater than now clamped Android InputReader OR Chromium OR libinput OR evdev | Android evdev, uinput patch, Chromium thread, Mozilla bug 1318524 (not opened) |
| Web (extended) | patent converting device timestamps to host clock time stamp not later than receive time, limit timestamp to receive time, USB audio or MIDI or sensor, monotonic non-decreasing timestamps claim | Oracle 11,119,531, Microsoft 8,984,168, US 12316659; none opened; not about the technique |
| Page fetch | android.googlesource.com libhardware evdev InputDevice.cpp at e8f060e | guard read; no commit date |
| Page fetch | lkml.iu.edu uinput patch; groups.google.com chromium input-dev thread | read |
| Page fetch | US5714705A | read (first part only) |
| Web (extended) | patent bounded queue admission... and MIDI "stuck note" claims (two queries: "patent musical instrument MIDI "stuck note" OR "hanging note" prevent note-off lost transmit buffer full guarantee note-off transmitted claims"; "patent queue "reserved" entries "release" or "close" or "stop" commands accepted when queue otherwise full, deadlock avoidance reserve slots for completion messages") | US 6,150,599, 5,142,959 (not opened), 6,865,634, 5,371,850, 6,490,630, 9,870,328 (not opened) |
| Page fetch | US6865634, US6150599A, US5371850A, GNUbase issue 279 | read; the GitHub issue is dated 2026-10-29 and does not mention a reserved share |
| Page fetch | gitlab.e.foundation Android commit f33b2b2 | HTTP 429, not retried |
| Web (standard) | "Recover from bad input event timestamps from the kernel" Android commit | mirror titles; no date |
| Web (extended) | patent queue admission control reserved portion of buffer capacity for highest priority class, lower priority classes limited to remaining capacity, message refused entire when not fit, granted 2015..2023 | EP0639014, EP1093259, US 8,503,465, 5,838,663, 6,028,840, 6,324,166, 7,577,161: none opened; telecom admission control, older or unread |
| Web (extended) | patent timestamp adjusting device-reported event time offset reference at connection, if adjusted time later than receive time use receive time, if earlier than previous event time use previous, input events | US 11,657,904, 11,683,111 / 12,278,696, US 2022/0120915, 7,656,751, 7,496,686 |
| Page fetch | US11657904B2 and US11683111B2, both halves | read; see candidates |
| Web (extended) | patent MIDI event buffer overflow priority note-off messages retained, note-on discarded when buffer exceeds threshold, electronic musical instrument or sequencer, granted | US 6,898,729 (already listed expired), 6,067,566, GitHub items |

Refused or failed in this stage: HTTP 502 (Apple list), HTTP 429 (e Foundation mirror). No refusals
from the patent sites.

**How complete this is.** Low to moderate. About 14 web searches and 16 page reads, all through a
general web search tool; no patent database was queried directly (Google Patents' form, USPTO and
Espacenet were not used). Claims were read in part: for most patents only the page text before
character 100,000 or a summary of claim 1 was seen, and dependent claims were mostly not read. Not
done: citation walks from the patents above, foreign counterparts (BMW EP 2932635 is shown as granted;
Microsoft's PCT), CPC-class searches (for example G10H, H04L 47), and searches by DAW and plug-in
vendors (Steinberg, Native Instruments, Ableton, Avid) and by OS vendors on MIDI drivers. "No
candidate found" therefore means none found in the searches above, not that none exists. Elements
not shown to read on any patent in force: M1 as a whole; M2 as a whole.

Open uncertainties for these additions: no dated source was read for the 10 ms lower limit or for
the raise to the previous time; the date of the Android guard and of the Windows DDK page is unknown;
US 9,942,272's lapse is recent and rests on Google Patents alone.

## As-built claim check (M1, M2)

Done on 2026-12-03 by an agent other than the code's author. Not legal advice. No human has checked any
status or claim here. Statuses are those recorded above under the owner's rule; none was read again.

**Claim text.** From the USPTO PDFs of the granted patents (see Search log). They are page images, so every
quote below is **OCR** (transcribed from the images). Every claim of each patent was read; every
independent claim is analysed.

**Code.** `queue.rs`, `outlets.rs` and `port_clock.rs` in `midi-as-built-src/`. To see what is done with
their results, these were read in the repository too: `winrt.rs`, `inlets.rs`, `system.rs` and `mod.rs` of
`midi_devices`, `live.rs` of `midi`, ADR-0211, ADR-0212, and the engine, platform and recording
architecture documents.

| Patent | Against | Status | Verdict | Deciding element |
|---|---|---|---|---|
| US 10,225,171 B2 (BMW) | M2 | Treated as in force | **Does not read** | "an estimated cycle time of the sensor" |
| US 11,657,904 B2 (Signant Health) | M2 | Treated as in force | **Does not read** (claim 6 neither) | "an event log corresponding to event entries of an electronic diary of a participant of a clinical trial" |
| US 7,778,168 B1 (LSI/Avago) | M1 | Treated as in force | **Does not read** | an input queue that "feeds a plurality of output queues", each with a priority |
| US 9,942,272 B2 (Microsoft), **backstop** | M2 | Lapsed (fees), unchanged | **Does not read**, on one element for claims 1 and 15 | "the plurality of policies determine a starting point for reading" the stream |
| US 12,468,333 B2 (Twilio) | M1 and the rest as built | Treated as in force | **Does not read** | "distributing a plurality of queues across a plurality of nodes" |

### Code against description

The code does what "As built" says, with these differences and details. None changes a verdict.

- **M2, a message without a readable timestamp** (`winrt.rs`, `open_input`): it gets its arrival time
  without going through `PortClock`, so `last` is not updated. The next message can then be placed up to
  10 ms before it. "Never before the previous message" holds only among messages with timestamps.
- **M2, "never later than the arrival"** (the comment on `host_nanos`): the raise to `last` comes after the
  comparison, so a time is later than its own arrival if `last` is. Arrival is read before the lock is taken,
  so this needs two handler calls at once, or an arrival that goes back.
- **M1, the reserve** is a limit on the total, not separate places: a batch that is not all silencing is
  refused when all waiting messages, silencing ones included, would pass 12,288. One message that does not
  silence makes its whole batch subject to that.
- **M1, closing:** messages already due are sent first, note-ons among them; only note-ons not yet due are
  discarded. The rest that is sent is everything else, such as pitch bends and sustain pressed, not only
  what silences. If the output's port is not open, its waiting messages are dropped.
- **M1, ending the sender** (`quit`): returns without sending what waits. `mod.rs` says every output has
  been closed by then.

### US 10,225,171 B2 (BMW) against M2

Independent claims: 1 (method), 9 (motor vehicle), 11 (computer product); 12 claims in all. Columns 9-10.

| Element of claim 1 (OCR) | Claims 9 and 11 | M2 as built |
|---|---|---|
| "A method for assigning a time stamp to a specific data packet which, as with a group of received data packets, is received from a cyclically operating sensor, wherein the specific data packet is part of the group of received data packets" | 9: "A motor vehicle, comprising: an electronic controller that executes a program that:". 11: "A computer product comprising a non-transitory computer readable medium having stored thereon program code segments that:" | A MIDI input is not a cyclically operating sensor; messages come when someone plays. Not a motor vehicle. Claim 11's opening is met by any stored program. |
| "determining a time of arrival for each data packet of the group of received data packets;" | Same step | Met: `arrival`, read as each message is received. |
| "assigning a time stamp to each data packet of the group of data packets based on a reference timestamp of a first data packet received prior to the group of data packets and an estimated cycle time of the sensor;" | Same step | **No such element.** The time is `origin` plus the message's own timestamp. `origin` is the host time after opening, not a packet's. No cycle time is estimated or used. |
| "determining a time difference between the determined arrival time and the assigned time stamp for each data packet of the group of data packets;" | Same step | Met for each message alone: `arrival.checked_sub(stamped)`. |
| "determining a smallest time difference from the determined time differences; and" | Same step | No such element. Differences are not kept or compared with each other. |
| "correct the time stamp of the specific data packet based on the arrival time of the data packet for which the smallest time difference was determined." | "correcting the time stamp ..." | No such element. A time outside the limits becomes the same message's arrival time. |

Verdict: **Does not read.** The missing element in all three is the time stamp "based on a reference
timestamp of a first data packet ... and an estimated cycle time of the sensor". It decides even if a
"group" could be one packet, which would make the last two elements easier to argue.

Dependent claim 5 has the comparison that made this a candidate: "checking whether the arrival time for the
data packet of the group of data packets is before the time stamp determined for said data packet" and, if so,
"fixing the time stamp to the arrival time". It needs all of claim 1, and "estimating the cycle time of the
sensor", so it does not read either. This corrects candidate 4's row, where that claim had not been read.

Prior art before its priority date (2012-12-12 on the front page; column 1 prints "Dec. 21, 2012"): its own
background (columns 2-3) describes Huck et al., "Precise Timestamping and Temporal Synchronization in
Multi-Sensor Fusion", IEEE Intelligent Vehicles Symposium, 2011-06-05 to 09, pages 242-247, as resetting the
reference to the arrival time of a packet that arrives before its expected time. The paper was not read. The
Windows DDK page above is for Windows 95 but undated.

### US 11,657,904 B2 (Signant Health) against M2

Independent claims: 1 (method), 15 (server apparatus), 16 (computer program); 16 claims in all. Columns
22-25. The steps of 15 and 16 are those of claim 1 but for small words ("the automatic adjusting" in claim
1 is "the adjusting" in both). Claim 15 adds "a communication interface for transmitting information over a
network" and a memory with program code.

| Element of claim 1 (OCR) | M2 as built |
|---|---|
| "receiving an event log corresponding to event entries of an electronic diary of a participant of a clinical trial, wherein the event log is generated in a client device, and the event log comprising at least two event entries, each of the at least two event entries associated with an event identifier and an event timestamp;" | **No such element.** Single MIDI messages, as they are played. No log, diary, trial or event identifier. |
| "determining a block of event entries within the event log, the block comprising a first event entry and a second event entry at least one of whose event timestamps are verified being correct in view of corresponding service timestamps of a server apparatus, the server apparatus comprising a storage device for storing the event log, wherein the first and the second event entry are arranged chronologically;" | No such element. No server, and no timestamp is verified as correct; each is only compared with its arrival. |
| "maintaining trusted clock information at the server apparatus for providing service timestamps used for verification of event timestamps of the at least two event entries;" | No such element. |
| "generating a tag to at least one event entry for indicating the automatic adjusting of the event timestamp;" | No such element. A replaced time is not marked. |
| "approving the event entry as valid entry for trial data of the clinical trial in response to generation of the tag indicating the automatic adjusting of the event timestamp;" | No such element. |
| "adjusting the event timestamp of at least one of the first and the second event entry based on the timestamp verified being correct;" | No such element: the adjustment uses the message's own arrival or the previous result, neither "verified being correct" as above. |
| "generating a synchronization message for the client device in response to adjusting the event timestamp;" | No such element. Nothing is sent to the device. |
| "executing a synchronization when the client device and the server apparatus are connected to each other for data transfer;" | No such element. |
| "modifying a local clock of the client device based on a time correction value in the synchronization message;" | No such element. No clock is changed, and `origin` never moves. |
| "receiving participant data from the client device or a personal device;" | No such element. |
| "maintaining the event log and the participant data generated by the electronic diary at the server apparatus for clinical trial processing, wherein the participant data being recorded by the personal device without user input." | No such element. |

**Claim 6** depends on claim 2, which depends on claim 1, so it needs everything above and, from claim 2, "a
third event entry whose event timestamp is temporally between the first and second timestamps". It adds:

| Element of claim 6 (OCR) | M2 as built |
|---|---|
| "determining a minimum time value for the event timestamp of the third event based on the event timestamp of the third event and a timestamp of at least one previous event;" | The nearest to M2: the previous message's time is a lower bound (`self.last.max(time)`). |
| "determining a maximum time value for the event timestamp of the third event based on the event timestamp of the third event and a timestamp of at least one following event;" | **No such element.** The upper bound is the message's own arrival. No following message is known or waited for. |
| "defining a time range using the minimum time value and the maximum time value; and adjusting the event timestamp of the third event entry based on the time range." | No such element, as there is no such maximum. |

Verdict: **Does not read**, for claims 1, 15, 16 and 6. The deciding missing element is the event log of a
clinical trial's electronic diary; the server's trusted clock, the tag and the synchronisation of the client's
clock are missing too.

Prior art before its priority date (2016-06-29): for limits on a time against its arrival, US 9,942,272
(filed 2015-06-05) and Huck et al. (2011, as above). Neither is about clinical trials.

### US 7,778,168 B1 (LSI/Avago) against M1

Independent claims: 1 (method), 7 (computer program product), 12 (queuing system); 20 claims in all. Columns
7-8. Claim 7 is "A computer program product in a computer-readable medium, comprising functional descriptive
material that, when executed by a computer, causes the computer to perform actions that include:" the steps
of claim 1, word for word.

| Element of claims 1 and 7 (OCR) | M1 as built |
|---|---|
| "receiving a plurality of queue items at an input queue, wherein the input queue feeds a plurality of output queues that feed one or more output ports," | **No such element.** `Queue` is one heap for all ports, and `run` sends from it straight to the ports. What comes before it is one queue per MIDI output from the audio thread, so several queues feed one, not one several. |
| "wherein each of the plurality of queue items has a corresponding queue item priority and a corresponding output port from the one or more output ports, and wherein each of the plurality of output queues at an output port has a corresponding queue priority;" | Each message has an output. `silences` could be called a priority of two levels, though it decides only admission; the order of sending is by due time. No queue has a priority. |
| "determining whether a particular one of a plurality of output queues contains a number of queue items that meets or exceeds a pre-determined amount; and" | The count is compared with 12,288 or 16,384, but of the only queue. |
| "in response to a determination that the particular one of the plurality of output queues contains a number of queue items that meets or exceeds the pre-determined amount, preventing any queue items that have a same corresponding output port as the particular one of the plurality of output queues and that have a queue item priority greater than or equal to the queue priority of the particular one of the plurality of output queues from exiting the input queue." | No such element. `push` refuses a batch entry and returns an error, whatever port it is for. It holds nothing back in an earlier queue. With silencing as the higher priority it also works the other way: the higher is let in and the lower refused. |

| Element of claim 12 (OCR) | M1 as built |
|---|---|
| "A queuing system comprising: an input queue; and a plurality of output queues," | **No such element:** one queue. |
| "wherein each of the plurality of output queues is associated with a corresponding queue priority and a corresponding output port," | No such element. The one queue serves every port and has no priority. |
| "wherein each of the plurality of output queues receives queue items from a head of the input queue, and" | No such element. |
| "wherein if a particular one of the plurality of output queues contains a number of queue items that meets or exceeds a pre-determined amount, no queue items that have a same corresponding output port as the particular one of the plurality of output queues and that have a queue item priority that is greater than or equal to that of the particular one of the plurality of output queues are allowed to exit the input queue until the particular one of the plurality of output queues contains a number of queue items that is less than the pre-determined amount." | No such element, as for claim 1. |

Verdict: **Does not read.** The missing element in all three is the input queue with a plurality of output
queues, each with its own priority. This does not depend on which messages are called the higher priority.
What closing sends (`take`, `collect`) has no counterpart in any claim. A later design with one queue per port
and per class of message would need a new check.

Prior art before its priority date (2004-08-02): US 5,828,835 (1995, class thresholds on free buffers) and
US 6,865,634 (2000, queue slots reserved for a class), both above.

### Backstop: US 9,942,272 B2 (Microsoft) against M2

**Backstop only.** Its Status stays **Lapsed (fees)**, effective 2026-04-10, under the owner's rule. It is
read here because the lapse is recent and its wording is the closest to M2.

Independent claims: 1 (system), 9 (method), 15 (device); 20 claims in all. Columns 16-19.

| Element of claim 1 (OCR) | M2 as built |
|---|---|
| "at least one processor; and a memory connected to the at least one processor; the at least one processor configured to:" | Met by any computer. |
| "ingest data from at least one data stream, the data comprising a plurality of units of data, each unit of data of the plurality of units of data associated with a first time comprising an associated time and a second time comprising an arrival time, the arrival time comprising a time at which a unit of data of the plurality of units of data arrives at a computing device;" | Met: messages of a port, each with `stamped` and `arrival`. |
| "evaluate a unit of data from the at least one data stream with respect to compliance with at least a first policy and a second policy of a plurality of policies," | Met, if the limits in `host_nanos` are "policies". |
| "wherein the plurality of policies includes an early arrival policy that indicates a maximum early arrival time by which data from the at least one data stream can arrive and be compliant with the early arrival policy," | Arguably met with a maximum of zero: a time after the arrival is not accepted. |
| "a late arrival policy that indicates a maximum late arrival time by which data from the at least one data stream can arrive and be compliant with the late arrival policy," | Met: `MAX_DELIVERY_NANOS`, 10 ms. |
| "and an out-of-order policy that indicates a maximum amount of time by which events in a sub-stream or group of the at least one data stream can arrive out-of-order and be compliant with the out-of-order policy," | Arguably met with a maximum of zero: a time before the previous one is raised to it. The description has such a case: "The maximum permissible time variance for this data is 0" (column 7). |
| "wherein the plurality of policies determine a starting point for reading the at least one data stream to produce output;" | **No such element.** Each message is handled as Windows delivers it, from the first. Nothing chooses where in the stream to begin, and none of the three limits is used for that. See below. |
| "in response to determining that the unit of data is non-compliant with the first policy and/or the second policy, apply a non-compliance action for the unit of data; and" | Met: the time is replaced by `arrival`, or raised to `last`. |
| "in response to determining that the unit of data is compliant with the first policy and the second policy, produce output from the at least one data stream starting at an output time that complies with the first policy and the second policy." | Arguable. A message within the limits is passed on with its time, but no "output time" at which output starts is chosen. |

| Element of claim 9 (OCR), "A method comprising:" | M2 as built |
|---|---|
| "receiving by a processor of a computing device, a first parameter associated with a first policy of a plurality of policies for processing at least one unit of data from at least one data stream of a plurality of data streams;" | **No such element.** The limits are fixed in the code: one constant and two comparisons. No parameter is received. |
| "receiving by the processor of the computing device, a second parameter associated with a second policy of the plurality of policies for processing units of data from the at least one data stream;" | No such element, as above. |
| "evaluating the at least one unit of data for compliance with the first policy and the second policy;" | Met, as in claim 1. |
| "in response to determining that the at least one unit of data is noncompliant with the first policy, applying an action associated with noncompliance with the first policy; and" and the same for the second policy | Met, as in claim 1. |
| "wherein the plurality of policies includes an early arrival policy ..., a late arrival policy ..., and an out-of-order policy ...", in claim 1's words | Arguably met, as in claim 1. |
| "wherein the plurality of policies determine a starting point for reading a data stream to produce output." | **No such element**, as in claim 1. |

Claim 15, "A device, comprising: at least one processor and a memory;", has claim 1's steps in the same
order, with the three policies and "wherein the plurality of policies determine a starting point for reading a
data stream to produce output" moved to the end. It is met and not met as claim 1 is.

Verdict: **Does not read.** The missing element in all three is that the policies "determine a starting point
for reading" the stream. Claim 9 also needs parameters that are received.

How sure this is:

- The description gives the words a definite meaning: a request names a start time R, and the queue is read
  from W, which is R less the maximum early arrival value (column 5; Fig. 2b). M2 has no request, no R and no W.
- The nearest thing in the program is `LiveInput::fill`, which computes `start`, the callback's host time less
  one block. It places messages in the block and is not where reading starts: messages are always
  taken from the head of the queue, and old ones are kept, at frame 0. The block's length sets it, not
  M2's limits, though ADR-0212 chose 10 ms because a block lasts about that long.
- All else in claims 1 and 15 is met or can be argued to be. A reader who took "starting point" to mean any
  effect of the limits on what is output would find them met. That reading is hard to square with the
  description, but a human should know that the verdict rests on it.

**Smallest change that would clearly take M2 outside.** None is needed for this verdict. If the patent were
reinstated, or the margin is thought too small:

- **The sure one:** use the arrival time alone, so that `host_nanos` returns `arrival` and `PortClock` can go.
  Then there is no associated time and none of the three policies. ADR-0212 describes this alternative; the cost
  is that uneven delivery is heard and recorded.
- **Smaller, with a fault:** return `time` in place of `self.last.max(time)`. Without an out-of-order
  policy no independent claim can be met. But a note-off could then be placed before its own
  note-on, when the note-on was moved to its arrival, and putting the order right later in the program might
  bring the policy back. Not recommended.
- **Not enough:** dropping only the 10 ms limit. `LiveInput::fill` puts messages older than a block at frame 0,
  which could be called a late arrival policy itself.

The dependent claims add to these and were not analysed one by one. Claims 10 and 12 adjust the time of late
data, claim 12 to be "minimally compliant"; M2 uses the arrival time. Claims 3, 11 and 17 drop early data; M2
keeps it.

Prior art before its priority date (2015-06-05): Huck et al. (2011, as above) for replacing a time later than
the arrival. No source in this note has the three policies together.

### US 12,468,333 B2 (Twilio) against M1 and the rest as built

Independent claims: 1 (method), 8 (system), 15 (storage medium). Read again in full, with the certificate of
correction of 2026-06-09. The quotes in "Claim analysis" above match the images, and the differences between
the claims are as given there. This table is for the code, where that one was for the planned design.

| Element, in all three claims unless noted (OCR) | Code as built |
|---|---|
| "distributing a plurality of queues across a plurality of nodes, the plurality of queues including a first queue," | **No such element.** One `BinaryHeap` in one program's memory, shared by all ports. The reserve is a limit on its count, not a second queue. |
| "the first queue corresponding to timer expirations for a tenant, time bucket, and shard," (15: "current timer expirations") | No such element. Entries have a due time, an arrival number and an output. Nothing is grouped by time. |
| "wherein a sorted set includes references to unacknowledged timers for a tenant and shard;" (15: "minute references") | No such element. A message leaves the heap before it is sent and is never acknowledged or tried again. The list `take` sorts on closing holds one output's messages, not references to unacknowledged ones. |
| "creating a plurality of processes, each of the plurality of processes configured to be a unique consumer of the distributed plurality of queues;" | No such element. One thread, `midi-send`, takes messages to send. |
| "creating a first consumer group and a second consumer group within each of the plurality of processes, the first consumer group corresponding to the first queue, the second consumer group corresponding to the sorted set; and" | **No such element.** |
| "using the plurality of processes to consume the first queue with the first consumer group and the second queue with the second consumer group." (8 and 15: "to proportionally consume") | No such element. |

M2 has no queue and no timer, so it meets none of these elements.

Verdict: **Does not read**, on M1, M2 or the rest of the code as built. The deciding missing element is
"distributing a plurality of queues across a plurality of nodes"; the plurality of processes and the
consumer groups are missing too. Prior art is as listed in "Claim analysis".

### What this check does not cover

Only the five patents named, and only literal reading: whether a missing element has an equivalent in the code
(the doctrine of equivalents) is a question for a lawyer. Foreign counterparts, continuations and related
applications were not read, among them the two that US 9,942,272 names (Ser. Nos. 14/732,416 and 14/732,374)
and the one that US 10,225,171 names (Ser. No. 14/735,528, also "Assigning Time Stamps to Received Data
Packets"). Their statuses and claims are unknown here.
