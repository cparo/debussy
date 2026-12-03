//! Input and output with separate callbacks, simulated: whatever either one misses, each recorded
//! sample must lie where the latency measured when reading began puts it. Every call runs inside the
//! real-time guard.
//!
//! The simulated input's sample `i` is `i + 1`, so a sample read tells when it was captured.

use audio_buffers::{CaptureFormat, CaptureReader, CaptureWriter, capture_ring};
use realtime_guard::{GuardAllocator, assert_realtime};

#[global_allocator]
static ALLOCATOR: GuardAllocator = GuardAllocator;

const SECOND: f64 = 1e9;
/// When the simulated output starts, on the host clock.
const START: f64 = 5.0 * SECOND;
/// From a sample leaving the output's buffer to being heard.
const OUTPUT_DELAY: f64 = 3e6;

/// Part of a simulated run, in seconds from the start: from the first up to the second.
type Span = (f64, f64);

#[derive(Clone)]
struct Run {
    rate: u32,
    packet: usize,
    period: usize,
    /// Frames the output holds.
    whole: usize,
    seconds: f64,
    /// When the first input frame is captured.
    input_start: f64,
    /// From the last frame of a packet being captured to the input callback.
    arrival: f64,
    /// Input callbacks due in here run at its end, with nothing lost.
    input_late: Vec<Span>,
    /// Input captured in here is lost, and the next packet says so.
    input_lost: Vec<Span>,
    /// Output callbacks due in here run at its end.
    output_stall: Vec<Span>,
    /// From here on, packets arrive this much later.
    later_from: (f64, f64),
    /// No input comes after this.
    input_end: f64,
    /// The most a callback is late, and a timestamp wrong.
    jitter: f64,
    /// How much faster than the output's clock the input's runs.
    drift: f64,
}

impl Run {
    fn new() -> Self {
        Run {
            rate: 48_000,
            packet: 480,
            period: 480,
            whole: 1056,
            seconds: 3.0,
            input_start: 0.0137,
            arrival: 0.001,
            input_late: Vec::new(),
            input_lost: Vec::new(),
            output_stall: Vec::new(),
            later_from: (f64::INFINITY, 0.0),
            input_end: f64::INFINITY,
            jitter: 0.0,
            drift: 0.0,
        }
    }
}

/// One frame read: when its block's place in the playback is heard, and the sample.
struct Read {
    heard: f64,
    value: f32,
}

struct Outcome {
    reads: Vec<Read>,
    /// Index in `reads` of the first frame after reading began.
    began: usize,
    /// Input plus output latency in frames, as reported when reading began and at the end.
    latency: f64,
    last_latency: f64,
    /// The most frames the input was idle.
    idle: u64,
}

/// The end of the span `time` is in, or `time`.
fn after(spans: &[Span], time: f64) -> f64 {
    let inside = spans.iter().find(|s| (s.0..s.1).contains(&time));
    inside.map_or(time, |s| s.1)
}

/// Numbers from -1 to 1 that are the same in each run.
struct Noise(u64);

impl Noise {
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (self.0 >> 33) as f64 / f64::from(1_u32 << 30) - 1.0
    }
}

struct Packet {
    arrives: f64,
    first: usize,
    captured: f64,
    after_loss: bool,
}

/// Every packet of `run` that arrives, in order.
fn packets(run: &Run, noise: &mut Noise) -> Vec<Packet> {
    let frame = 1.0 / (f64::from(run.rate) * (1.0 + run.drift));
    let mut packets = Vec::new();
    let (mut after_loss, mut last) = (false, 0.0);
    for k in 0.. {
        let first = k * run.packet;
        let captured = run.input_start + first as f64 * frame;
        if captured > run.seconds.min(run.input_end) {
            break;
        }
        if run
            .input_lost
            .iter()
            .any(|s| (s.0..s.1).contains(&captured))
        {
            after_loss = true;
            continue;
        }
        let later = if captured >= run.later_from.0 {
            run.later_from.1
        } else {
            0.0
        };
        let due = captured + run.packet as f64 * frame + run.arrival + later;
        let late = run.jitter * noise.next().abs();
        last = after(&run.input_late, due + late).max(last);
        packets.push(Packet {
            arrives: last,
            first,
            captured: captured + run.jitter / 10.0 * noise.next(),
            after_loss: std::mem::take(&mut after_loss),
        });
    }
    packets
}

fn simulate(run: &Run) -> Outcome {
    let rate = f64::from(run.rate);
    let on_clock = |seconds: f64| (START + seconds * SECOND).round() as u64;
    let (mut writer, mut reader) = capture_ring(CaptureFormat {
        channels: 1,
        sample_rate: run.rate,
        packet_frames: run.packet,
        block_frames: run.period,
    });
    let mut noise = Noise(7);
    let mut packets = packets(run, &mut noise).into_iter().peekable();
    let mut samples = vec![0.0_f32; run.packet];
    let mut block = vec![0.0_f32; run.whole];
    let mut outcome = Outcome {
        reads: Vec::with_capacity((run.seconds * rate) as usize + run.whole),
        began: usize::MAX,
        latency: 0.0,
        last_latency: 0.0,
        idle: 0,
    };
    // When what the output holds will have been played, and the last callback.
    let (mut held_until, mut last) = (0.0_f64, -1.0_f64);
    for tick in 0.. {
        let due = (tick * run.period) as f64 / rate;
        let now = after(&run.output_stall, due + run.jitter * noise.next().abs());
        if due > run.seconds {
            break;
        }
        if now <= last {
            // Its callback was swallowed by a stall.
            continue;
        }
        last = now;
        while let Some(packet) = packets.next_if(|p| p.arrives <= now) {
            for (i, sample) in samples.iter_mut().enumerate() {
                *sample = (packet.first + i + 1) as f32;
            }
            push(&mut writer, &samples, &packet, on_clock(packet.captured));
        }
        let held = ((held_until - now).max(0.0) * rate).round() as usize;
        let frames = run.whole - held.min(run.whole);
        if frames == 0 {
            continue;
        }
        let starts = held_until.max(now);
        let heard = starts + OUTPUT_DELAY / SECOND;
        held_until = starts + frames as f64 / rate;
        let block = &mut block[..frames];
        let latency = callback(
            &mut reader,
            block,
            run.period,
            on_clock(now),
            on_clock(heard),
        );
        if let Some(latency) = latency {
            outcome.last_latency = f64::from(latency) + (heard - now) * rate;
            if outcome.began == usize::MAX {
                outcome.began = outcome.reads.len();
                outcome.latency = outcome.last_latency;
            }
        }
        outcome.idle = outcome.idle.max(reader.idle_frames());
        outcome
            .reads
            .extend(block.iter().enumerate().map(|(i, &value)| Read {
                heard: heard + i as f64 / rate,
                value,
            }));
    }
    outcome
}

fn push(writer: &mut CaptureWriter, samples: &[f32], packet: &Packet, captured: u64) {
    assert_realtime(|| writer.push(samples, 1, captured, packet.after_loss));
}

/// An output callback, which reads in blocks as the engine does.
fn callback(
    reader: &mut CaptureReader,
    out: &mut [f32],
    period: usize,
    now: u64,
    heard: u64,
) -> Option<u32> {
    assert_realtime(|| {
        let latency = reader.begin(out.len(), now, heard);
        out.chunks_mut(period).for_each(|block| reader.read(block));
        latency
    })
}

impl Outcome {
    /// Frames of silence since reading began.
    fn silent(&self) -> usize {
        let reads = self.reads.iter().skip(self.began);
        reads.filter(|r| r.value == 0.0).count()
    }

    /// The furthest any sample of `run` read in `span` lies from where the latency reported when
    /// reading began puts it, in frames: recorded when the musician heard the frame it is placed at.
    fn error_in(&self, run: &Run, span: Span) -> f64 {
        let rate = f64::from(run.rate);
        let input = rate * (1.0 + run.drift);
        let reads = self.reads.iter().skip(self.began);
        reads
            .filter(|r| r.value != 0.0 && (span.0..span.1).contains(&r.heard))
            .map(|r| {
                let captured = run.input_start + (f64::from(r.value) - 1.0) / input;
                ((r.heard - captured) * rate - self.latency).abs()
            })
            .fold(0.0, f64::max)
    }

    fn error(&self, run: &Run) -> f64 {
        self.error_in(run, (0.0, f64::INFINITY))
    }
}

#[test]
fn test_recording_lines_up_for_every_phase_and_size() {
    for rate in [44_100, 48_000, 96_000] {
        for (packet, period) in [
            (480, 480),
            (441, 480),
            (480, 128),
            (128, 480),
            (960, 480),
            (448, 441),
        ] {
            for phase in 0..12 {
                let run = Run {
                    rate,
                    packet,
                    period,
                    whole: period * 2 + 96,
                    input_start: 0.02 + f64::from(phase) * 0.001,
                    seconds: 2.0,
                    ..Run::new()
                };
                let outcome = simulate(&run);
                let what = format!("{rate} Hz, {packet} in, {period} out, phase {phase}");
                assert!(outcome.began < outcome.reads.len() / 5, "{what}");
                assert_eq!(outcome.silent(), 0, "{what}");
                assert!(
                    outcome.error(&run) <= 1.5,
                    "{what}: {}",
                    outcome.error(&run)
                );
                // As late as a packet waiting, one being read, and the ways in and out, at most.
                let most = 3 * packet + 2 * run.whole + rate as usize / 100;
                assert!(outcome.latency < most as f64, "{what}: {}", outcome.latency);
            }
        }
    }
}

#[test]
fn test_a_late_input_start_is_silence_first() {
    let run = Run {
        input_start: 0.7,
        ..Run::new()
    };
    let outcome = simulate(&run);
    assert!(
        outcome.reads[..outcome.began]
            .iter()
            .all(|r| r.value == 0.0)
    );
    assert!(outcome.reads[outcome.began].heard > 0.7);
    assert_eq!(outcome.silent(), 0);
    assert!(outcome.error(&run) <= 1.5);
    // Input that has not come yet is not input that has stopped.
    assert!(outcome.idle <= 480);
}

#[test]
fn test_input_that_comes_late_leaves_silence_and_the_rest_in_place() {
    // A packet late, and then 60 ms of them.
    let run = Run {
        input_late: vec![(0.5, 0.515), (1.0, 1.06), (2.0, 2.06)],
        ..Run::new()
    };
    let outcome = simulate(&run);
    let silent = outcome.silent();
    assert!((1_000..6_000).contains(&silent), "{silent}");
    assert!(outcome.error(&run) <= 1.5);
}

#[test]
fn test_input_the_device_lost_leaves_silence_and_the_rest_in_place() {
    for lost in [0.01, 0.05, 0.2, 0.4] {
        let run = Run {
            input_lost: vec![(1.0, 1.0 + lost)],
            ..Run::new()
        };
        let outcome = simulate(&run);
        let expected = (lost * 48_000.0) as usize;
        let silent = outcome.silent();
        assert!(
            (expected - 480..=expected + 4_800).contains(&silent),
            "{lost} s: {silent}"
        );
        assert!(outcome.error(&run) <= 1.5, "{lost} s");
    }
}

#[test]
fn test_an_output_stall_that_overruns_the_ring_leaves_the_rest_in_place() {
    // Too short for the output to run dry, then dry, then longer than the ring holds.
    for stall in [0.012, 0.05, 0.1, 0.3, 0.45] {
        let run = Run {
            output_stall: vec![(1.0, 1.0 + stall)],
            ..Run::new()
        };
        let outcome = simulate(&run);
        assert!(
            outcome.error(&run) <= 1.5,
            "{stall} s: {}",
            outcome.error(&run)
        );
        let silent = outcome.silent();
        assert!(silent <= 24_000, "{stall} s: {silent}");
        // And it is read again soon after.
        let again = outcome.reads.iter().filter(|r| r.heard > 1.0 + stall + 0.2);
        assert!(again.clone().count() > 0 && again.clone().all(|r| r.value != 0.0));
    }
}

#[test]
fn test_everything_at_once_with_uneven_callbacks_and_timestamps() {
    let run = Run {
        seconds: 6.0,
        // Each timestamp is wrong by up to 0.3 ms.
        jitter: 0.003,
        input_start: 0.15,
        input_late: vec![(1.0, 1.05)],
        input_lost: vec![(2.0, 2.06)],
        output_stall: vec![(3.0, 3.2), (4.0, 4.015)],
        ..Run::new()
    };
    let outcome = simulate(&run);
    // Its own timestamp's error and those of the packets around the gap.
    let error = outcome.error(&run);
    assert!(error <= 4.0 * 0.0003 * 48_000.0, "{error}");
    assert!(outcome.silent() < 20_000, "{}", outcome.silent());
    // Nothing is corrected while nothing is missed, however uneven the timestamps.
    let calm = outcome.error_in(&run, (0.0, 1.0));
    assert!(calm <= 0.0003 * 48_000.0 + 1.5, "{calm}");
}

#[test]
fn test_input_that_stays_later_is_read_again() {
    let run = Run {
        later_from: (1.0, 0.025),
        ..Run::new()
    };
    let outcome = simulate(&run);
    let last = outcome.reads.iter().filter(|r| r.heard > 2.0);
    assert!(last.clone().count() > 0 && last.clone().all(|r| r.value != 0.0));
    // The latency reported then is the new one, and true.
    assert!(outcome.last_latency > outcome.latency + 100.0);
}

#[test]
fn test_clocks_that_drift_cost_a_dropout_now_and_then() {
    // Ten times the drift of two ordinary clocks, for 200 s.
    for drift in [0.0005, -0.0005] {
        let run = Run {
            seconds: 200.0,
            drift,
            ..Run::new()
        };
        let outcome = simulate(&run);
        let silent = outcome.silent() as f64 / outcome.reads.len() as f64;
        assert!(silent < 0.02, "{drift}: {silent}");
        // Not resampled, so it wanders, but no further than the ring lets it.
        let error = outcome.error(&run);
        assert!((100.0..3_500.0).contains(&error), "{drift}: {error}");
    }
}

#[test]
fn test_idle_frames_tell_an_input_that_has_stopped() {
    let run = Run {
        input_end: 1.0,
        ..Run::new()
    };
    let idle = simulate(&run).idle;
    assert!((90_000..=97_000).contains(&idle), "{idle}");
    // One that gives 40 ms at a time is never taken for it.
    let slow = Run {
        packet: 1920,
        ..Run::new()
    };
    assert!(simulate(&slow).idle < 4_800);
}

#[test]
fn test_only_the_channels_asked_for_are_kept() {
    let (mut writer, mut reader) = capture_ring(CaptureFormat {
        channels: 2,
        sample_rate: 48_000,
        packet_frames: 4,
        block_frames: 4,
    });
    let frames: Vec<f32> = (0..8).flat_map(|i| [i as f32, -(i as f32), 99.0]).collect();
    let mut out = [9.0; 8];
    assert_realtime(|| {
        writer.push(&[], 3, 0, false);
        writer.push(&frames[..12], 3, 1_000_000, false);
        writer.push(&frames[12..], 3, 1_083_333, false);
        reader.begin(4, 2_000_000, 3_000_000);
        reader.read(&mut out);
    });
    // The newest four that leave four waiting.
    assert_eq!(out, [0.0, 0.0, 1.0, -1.0, 2.0, -2.0, 3.0, -3.0]);
}

#[test]
fn test_impossible_times_and_sizes_are_survived() {
    let (mut writer, mut reader) = capture_ring(CaptureFormat {
        channels: 0,
        sample_rate: 0,
        packet_frames: 0,
        block_frames: 0,
    });
    let mut out = [0.0; 64];
    for time in [0, u64::MAX, 1, u64::MAX / 2, 0] {
        writer.push(&[1.0; 40], 0, time, true);
        reader.begin(64, time, u64::MAX - time);
        reader.read(&mut out);
    }
    reader.begin(0, 0, 0);
    reader.read(&mut []);
}
