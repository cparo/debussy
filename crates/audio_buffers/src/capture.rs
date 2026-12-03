//! [`capture_ring`]: input from a device's capture thread, read on its playback thread so that what is
//! recorded stays lined up with what is played (`docs/architecture/platform.md` "Windows audio
//! input", ADR-0208). For systems whose input and output are separate streams of one device,
//! with separate callbacks of any size and phase.
//!
//! The writer and the reader both count frames, and each counts those it never had: the writer puts
//! silence where input was lost, and the reader discards input that comes after its place has been
//! filled with silence, or that belongs to a pause in the playback. So the time from a frame's capture
//! to the playback of the block it is read for stays what it was when reading began, whatever either
//! side misses.
//!
//! The time is taken from the device's timestamps. They are never averaged, and no frame is
//! resampled. The two streams must share a clock: if they do not, they are started afresh each time
//! they have drifted too far apart.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU64, AtomicUsize, Ordering};

use crate::ring::SampleRing;

const NANOS: u128 = 1_000_000_000;

/// How many packets and blocks together the ring has room for. It sets how long a stall of the
/// reader's the ring bridges, and not how late the input is.
const ROOM: usize = 8;

/// The most packets of input kept waiting for late ones.
const MAX_CUSHION: usize = 4;

/// Written where input is missing.
static SILENCE: [f32; 256] = [0.0; 256];

/// The streams [`capture_ring`] joins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaptureFormat {
    /// Input channels to carry.
    pub channels: usize,
    /// Frames per second of both streams.
    pub sample_rate: u32,
    /// Frames the input usually gives at a time.
    pub packet_frames: usize,
    /// Frames the output usually asks for at a time.
    pub block_frames: usize,
}

#[derive(Debug)]
struct Shared {
    ring: SampleRing,
    /// The time frame 0 was captured, worked back from the last packet's timestamp. One value, so
    /// that the reader never pairs one packet's time with another's count.
    origin_nanos: AtomicI64,
    /// Packets that have come.
    packets: AtomicU64,
    /// Frames of the largest.
    largest: AtomicUsize,
}

/// A capture ring for `format`: the end for the input's thread and the end for the output's. Allocates;
/// nothing either end does afterwards allocates, locks or waits.
pub fn capture_ring(format: CaptureFormat) -> (CaptureWriter, CaptureReader) {
    let format = CaptureFormat {
        channels: format.channels.max(1),
        sample_rate: format.sample_rate.max(1),
        packet_frames: format.packet_frames.max(1),
        block_frames: format.block_frames.max(1),
    };
    let frames = ROOM * (format.packet_frames + format.block_frames);
    let shared = Arc::new(Shared {
        ring: SampleRing::new(frames * format.channels),
        origin_nanos: AtomicI64::new(0),
        packets: AtomicU64::new(0),
        largest: AtomicUsize::new(0),
    });
    let writer = CaptureWriter {
        shared: Arc::clone(&shared),
        format,
        position: 0,
        owed: 0,
        next_nanos: None,
    };
    let reader = CaptureReader {
        shared,
        format,
        reading: false,
        position: 0,
        late: 0,
        cushion: format.packet_frames,
        whole: 0,
        next_playback: None,
        packets_seen: 0,
        fresh: false,
        idle: 0,
        window: 0,
        short: 0,
    };
    (writer, reader)
}

/// How long `frames` last, in nanoseconds.
fn nanos(frames: u64, rate: u32) -> u64 {
    u64::try_from(u128::from(frames) * NANOS / u128::from(rate)).unwrap_or(u64::MAX)
}

/// `nanos` as a whole number of frames, rounded.
fn frames(nanos: u64, rate: u32) -> u64 {
    let scaled = (u128::from(nanos) * u128::from(rate) + NANOS / 2) / NANOS;
    u64::try_from(scaled).unwrap_or(u64::MAX)
}

/// The frames a stream missed, given when its next one was due and when it came. Less than half of
/// `usual`, the frames it handles at a time, is the timestamps' own error. More than a second is a
/// wrong timestamp: a stream that has been quiet for so long has been given up.
fn missed(due: u64, came: u64, rate: u32, usual: usize) -> u64 {
    let missed = frames(came.saturating_sub(due), rate);
    if missed * 2 < usual as u64 || missed > u64::from(rate) {
        0
    } else {
        missed
    }
}

/// The input thread's end.
#[derive(Debug)]
pub struct CaptureWriter {
    shared: Arc<Shared>,
    format: CaptureFormat,
    /// Frames captured so far, lost ones included.
    position: u64,
    /// Frames of silence to write, for input that was lost or did not fit, before anything else.
    owed: u64,
    /// When the next packet's first frame is due.
    next_nanos: Option<u64>,
}

impl CaptureWriter {
    /// Adds a packet of `channels` interleaved channels, the first of which are kept. Its first
    /// frame was captured at `captured_nanos`. `after_loss` says that the device lost input just
    /// before it, for which silence is put in.
    pub fn push(
        &mut self,
        samples: &[f32],
        channels: usize,
        captured_nanos: u64,
        after_loss: bool,
    ) {
        let CaptureFormat {
            channels: kept,
            sample_rate: rate,
            packet_frames,
            ..
        } = self.format;
        let channels = channels.max(1);
        let count = samples.len() / channels;
        if count == 0 {
            return;
        }
        if after_loss && let Some(due) = self.next_nanos {
            let lost = missed(due, captured_nanos, rate, packet_frames);
            self.owed += lost;
            self.position += lost;
        }
        let captured = i64::try_from(captured_nanos).unwrap_or(i64::MAX);
        let offset = i64::try_from(nanos(self.position, rate)).unwrap_or(i64::MAX);
        // Before the samples, so that the reader has a time for each it sees.
        self.shared
            .origin_nanos
            .store(captured.saturating_sub(offset), Ordering::Release);
        self.shared.largest.fetch_max(count, Ordering::Relaxed);
        self.position += count as u64;
        self.next_nanos = Some(captured_nanos.saturating_add(nanos(count as u64, rate)));

        self.write_owed();
        let fit = if self.owed > 0 {
            0
        } else {
            count.min(self.shared.ring.room() / kept)
        };
        if channels == kept {
            self.shared.ring.push(&samples[..fit * kept]);
        } else {
            for frame in samples.chunks_exact(channels).take(fit) {
                for channel in 0..kept {
                    let sample = frame.get(channel).copied().unwrap_or(0.0);
                    self.shared.ring.push(&[sample]);
                }
            }
        }
        self.owed += (count - fit) as u64;
        self.shared.packets.fetch_add(1, Ordering::Release);
    }

    /// Writes as much of the silence owed as fits.
    fn write_owed(&mut self) {
        let kept = self.format.channels;
        let room = (self.shared.ring.room() / kept) as u64;
        let now = self.owed.min(room);
        self.owed -= now;
        let mut samples = now as usize * kept;
        while samples > 0 {
            let n = samples.min(SILENCE.len());
            self.shared.ring.push(&SILENCE[..n]);
            samples -= n;
        }
    }
}

/// The output thread's end. In each callback, call [`CaptureReader::begin`] once and then
/// [`CaptureReader::read`] for all the frames begun.
#[derive(Debug)]
pub struct CaptureReader {
    shared: Arc<Shared>,
    format: CaptureFormat,
    /// Whether the place to read from has been chosen. Until then input is silence.
    reading: bool,
    /// Frames taken from the ring, read or discarded.
    position: u64,
    /// Frames still to come whose place has passed, to be discarded.
    late: u64,
    /// Frames left waiting when reading begins, against packets that come late. It only grows: making
    /// it shrink again needs a new patent check (`docs/research/input-output-alignment-patents.md`).
    cushion: usize,
    /// The most frames asked for at once: all the output holds, as at first when it is empty.
    whole: usize,
    /// When the playback given so far ends.
    next_playback: Option<u64>,
    /// Packets that had come by the last callback.
    packets_seen: u64,
    /// Whether one has come since the callback before.
    fresh: bool,
    /// Frames asked for since a packet last came.
    idle: u64,
    /// Frames asked for in the current second.
    window: u64,
    /// Frames of it in reads that fell short while input was coming.
    short: u64,
}

impl CaptureReader {
    /// Starts a callback that plays `frames`, begun at `callback_nanos` and heard from
    /// `playback_nanos`. Returns the frames from the capture of the first one that
    /// [`CaptureReader::read`] will give to `callback_nanos`: the input latency. `None` while no input
    /// is being read.
    pub fn begin(
        &mut self,
        frames: usize,
        callback_nanos: u64,
        playback_nanos: u64,
    ) -> Option<u32> {
        let rate = self.format.sample_rate;
        self.count_packets(frames);
        // With less than a block left to play, the output may have run dry, and then was silent until
        // now. The input went on, so as much of it has no playback to line up with.
        if self.reading
            && frames + self.format.block_frames > self.whole
            && let Some(due) = self.next_playback
        {
            self.late += missed(due, playback_nanos, rate, self.format.block_frames);
        }
        self.whole = self.whole.max(frames);
        self.next_playback = Some(playback_nanos.saturating_add(nanos(frames as u64, rate)));

        self.window += frames as u64;
        if self.short * 10 >= u64::from(rate) {
            // Input keeps coming, but later than when reading began. Keep more of it waiting.
            self.stop_reading();
            self.cushion += self.largest_packet();
        } else if self.window >= u64::from(rate) {
            (self.window, self.short) = (0, 0);
        }
        self.discard_late();
        self.find_place(frames);
        self.reading.then(|| {
            let offset = i64::try_from(nanos(self.position + self.late, rate)).unwrap_or(i64::MAX);
            let origin = self.shared.origin_nanos.load(Ordering::Acquire);
            let captured = u64::try_from(origin.saturating_add(offset)).unwrap_or(0);
            let latency = self::frames(callback_nanos.saturating_sub(captured), rate);
            u32::try_from(latency).unwrap_or(u32::MAX)
        })
    }

    /// Fills `out`, interleaved, with the next input, and silence for what is missing.
    pub fn read(&mut self, out: &mut [f32]) {
        if !self.reading {
            out.fill(0.0);
            return;
        }
        self.discard_late();
        let channels = self.format.channels;
        let wanted = out.len() / channels;
        let got = wanted.min(self.waiting());
        let (filled, rest) = out.split_at_mut(got * channels);
        self.shared.ring.pop(filled);
        rest.fill(0.0);
        self.position += got as u64;
        self.late += (wanted - got) as u64;
        if got < wanted && self.fresh {
            self.short += wanted as u64;
        }
    }

    /// Frames played since input last came; 0 before it first has. Counted in the output's frames, so
    /// a program or machine that was stopped as a whole does not add to it.
    pub fn idle_frames(&self) -> u64 {
        self.idle
    }

    fn count_packets(&mut self, frames: usize) {
        let packets = self.shared.packets.load(Ordering::Acquire);
        self.fresh = packets != self.packets_seen;
        self.packets_seen = packets;
        if self.fresh || packets == 0 {
            self.idle = 0;
        } else {
            self.idle += frames as u64;
        }
    }

    /// Whole frames in the ring.
    fn waiting(&self) -> usize {
        self.shared.ring.len() / self.format.channels
    }

    fn largest_packet(&self) -> usize {
        self.format
            .packet_frames
            .max(self.shared.largest.load(Ordering::Relaxed))
    }

    /// Discards up to `count` waiting frames, returning how many.
    fn discard(&mut self, count: usize) -> usize {
        let count = count.min(self.waiting());
        self.shared.ring.skip(count * self.format.channels);
        self.position += count as u64;
        count
    }

    fn discard_late(&mut self) {
        let late = usize::try_from(self.late).unwrap_or(usize::MAX);
        self.late -= self.discard(late) as u64;
    }

    fn stop_reading(&mut self) {
        self.reading = false;
        (self.late, self.window, self.short) = (0, 0, 0);
    }

    /// Chooses where to read from, once there is input for `frames` and the cushion: the newest that
    /// leaves the cushion. Does so again if far more waits than that, which only streams on different
    /// clocks, or a stall whose length no timestamp gave, can bring about.
    fn find_place(&mut self, frames: usize) {
        let capacity = ROOM * (self.format.packet_frames + self.format.block_frames);
        let cushion = self
            .cushion
            .max(self.largest_packet())
            .min(MAX_CUSHION * self.largest_packet())
            .min(capacity / 2);
        let wanted = frames + cushion;
        let slack = 2 * (self.largest_packet() + self.format.block_frames);
        let waiting = self.waiting();
        if self.reading && waiting > wanted + slack {
            self.stop_reading();
        }
        if !self.reading && waiting >= wanted {
            self.discard(waiting - wanted);
            self.reading = true;
        }
    }
}
