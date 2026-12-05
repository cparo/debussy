//! A system buffer of any size reaches the callback in blocks no larger than it asked for, with
//! nothing allocated on the way.

use platform_interfaces::{AudioCallback, BlockInput, Buffers, fill_in_blocks, take_in_blocks};
use realtime_guard::{GuardAllocator, assert_realtime};

#[global_allocator]
static ALLOCATOR: GuardAllocator = GuardAllocator;

/// The most blocks a test makes.
const ROOM: usize = 64;

/// Writes each frame's number to its samples, and notes each block's frames and host time.
struct Counter {
    written: u32,
    blocks: [(usize, u64); ROOM],
    count: usize,
}

impl Counter {
    fn new() -> Self {
        Counter {
            written: 0,
            blocks: [(0, 0); ROOM],
            count: 0,
        }
    }
}

impl AudioCallback for Counter {
    fn process(&mut self, buffers: Buffers<'_>) {
        assert!(buffers.input.is_empty() && buffers.input_channels == 0);
        assert_eq!(
            buffers.output.len(),
            buffers.frames * buffers.output_channels
        );
        for frame in buffers.output.chunks_exact_mut(buffers.output_channels) {
            frame.fill(self.written as f32);
            self.written += 1;
        }
        self.blocks[self.count] = (buffers.frames, buffers.host_nanos);
        self.count += 1;
    }
}

#[test]
fn test_fill_in_blocks_handles_every_size_the_system_may_ask_for() {
    let mut output = vec![-1.0_f32; 4 * 1056];
    for channels in [1, 2, 4] {
        // Less than a block, one, one and a frame, the whole of a shared-mode buffer, none.
        for frames in [1, 479, 480, 481, 960, 1056, 0] {
            let mut counter = Counter::new();
            let buffer = &mut output[..frames * channels];
            assert_realtime(|| {
                fill_in_blocks(&mut counter, None, buffer, channels, 480, 48_000, 1_000);
            });
            assert_eq!(counter.written as usize, frames);
            assert_eq!(counter.count, frames.div_ceil(480));
            let mut start = 0;
            for &(block, nanos) in &counter.blocks[..counter.count] {
                assert!((1..=480).contains(&block));
                assert_eq!(nanos, 1_000 + start * 1_000_000_000 / 48_000);
                start += block as u64;
            }
            for (i, frame) in buffer.chunks_exact(channels).enumerate() {
                assert!(frame.iter().all(|&s| s == i as f32), "frame {i}");
            }
        }
    }
}

#[test]
fn test_fill_in_blocks_silences_part_of_a_frame_and_survives_zeros() {
    let mut output = [9.0_f32; 5];
    let mut counter = Counter::new();
    fill_in_blocks(&mut counter, None, &mut output, 2, 1, 0, u64::MAX);
    assert_eq!(output, [0.0, 0.0, 1.0, 1.0, 0.0]);
    let mut counter = Counter::new();
    fill_in_blocks(&mut counter, None, &mut output, 0, 0, 48_000, 0);
    assert_eq!(counter.count, 5);
}

/// Copies the first input channel to every output channel, and adds up the first samples.
struct Through {
    frames: usize,
    largest: usize,
    sum: f32,
    last_nanos: u64,
}

impl Through {
    fn new() -> Self {
        Through {
            frames: 0,
            largest: 0,
            sum: 0.0,
            last_nanos: 0,
        }
    }
}

impl AudioCallback for Through {
    fn process(&mut self, buffers: Buffers<'_>) {
        assert_eq!(buffers.input.len(), buffers.frames * buffers.input_channels);
        assert_eq!(
            buffers.output.len(),
            buffers.frames * buffers.output_channels
        );
        let input = buffers.input.chunks_exact(buffers.input_channels.max(1));
        let output = buffers
            .output
            .chunks_exact_mut(buffers.output_channels.max(1));
        for (out, frame) in output.zip(input.clone()) {
            out.fill(frame[0]);
        }
        self.sum += input.map(|frame| frame[0]).sum::<f32>();
        self.frames += buffers.frames;
        self.largest = self.largest.max(buffers.frames);
        self.last_nanos = buffers.host_nanos;
    }
}

#[test]
fn test_fill_in_blocks_gives_each_block_its_own_input() {
    let mut output = [-1.0_f32; 2 * 1056];
    let mut room = [0.0_f32; 3 * 480];
    let mut callback = Through::new();
    let mut read_so_far = 0_u16;
    assert_realtime(|| {
        let mut read = |input: &mut [f32]| {
            for frame in input.as_chunks_mut::<3>().0 {
                frame.copy_from_slice(&[f32::from(read_so_far), 7.0, 7.0]);
                read_so_far += 1;
            }
        };
        let input = BlockInput {
            channels: 3,
            room: &mut room,
            read: &mut read,
        };
        fill_in_blocks(&mut callback, Some(input), &mut output, 2, 480, 48_000, 0);
    });
    assert_eq!(
        (read_so_far, callback.frames, callback.largest),
        (1056, 1056, 480)
    );
    for (i, frame) in output.as_chunks::<2>().0.iter().enumerate() {
        assert_eq!(*frame, [i as f32; 2]);
    }
}

#[test]
fn test_fill_in_blocks_keeps_to_the_room_for_input() {
    let mut read = |input: &mut [f32]| input.fill(1.0);
    for (room, largest, sum) in [(10, 5, 64.0), (1, 1, 0.0)] {
        let mut room = vec![0.0_f32; room];
        let mut callback = Through::new();
        let input = BlockInput {
            channels: 2,
            room: &mut room,
            read: &mut read,
        };
        fill_in_blocks(&mut callback, Some(input), &mut [0.0; 64], 1, 64, 48_000, 0);
        assert_eq!((callback.largest, callback.sum), (largest, sum));
    }
}

#[test]
fn test_take_in_blocks_gives_every_frame_once() {
    let input = [1.0_f32; 2 * 1000 + 1];
    let mut callback = Through::new();
    assert_realtime(|| take_in_blocks(&mut callback, &input, 2, 480, 48_000, 5));
    assert_eq!((callback.frames, callback.largest), (1000, 480));
    assert_eq!(callback.sum, 1000.0);
    assert_eq!(callback.last_nanos, 5 + 20_000_000);
    take_in_blocks(&mut callback, &[], 0, 0, 0, 0);
    assert_eq!(callback.frames, 1000);
}
