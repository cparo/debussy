//! A system buffer of any size reaches the callback in blocks no larger than it asked for, with
//! nothing allocated on the way.

use platform_interfaces::{AudioCallback, Buffers, fill_in_blocks};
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
                fill_in_blocks(&mut counter, buffer, channels, 480, 48_000, 1_000);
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
    fill_in_blocks(&mut counter, &mut output, 2, 1, 0, u64::MAX);
    assert_eq!(output, [0.0, 0.0, 1.0, 1.0, 0.0]);
    let mut counter = Counter::new();
    fill_in_blocks(&mut counter, &mut output, 0, 0, 48_000, 0);
    assert_eq!(counter.count, 5);
}
