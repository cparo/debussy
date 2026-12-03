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
spell out. **They were not part of the check**, and no verdict below covers them.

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
