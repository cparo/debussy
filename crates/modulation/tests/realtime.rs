//! The LFO and curve reads run inside the real-time guard: advancing, reading offsets, changing
//! settings and reading a curve make no allocator call.

use modulation::{Lfo, Shape, sync};
use realtime_guard::{GuardAllocator, assert_realtime};

#[global_allocator]
static ALLOCATOR: GuardAllocator = GuardAllocator;

#[test]
fn test_lfo_runs_without_allocating() {
    let mut lfo = Lfo::new(48_000, 11);
    let total = assert_realtime(|| {
        let mut total = 0.0_f32;
        for shape in [
            Shape::Sine,
            Shape::Triangle,
            Shape::SawUp,
            Shape::SawDown,
            Shape::Square,
            Shape::SampleAndHold,
        ] {
            lfo.set_shape(shape);
            lfo.set_frequency(3.0);
            lfo.set_period_frames(sync::period_frames(
                sync::whole_note(None, 48_000),
                2.0,
                1.0,
            ));
            for _ in 0..4_800 {
                total += lfo.value_at_offset(0.25, 1);
                total += lfo.next_value();
            }
            lfo.reset(0.5);
        }
        total
    });
    assert!(total.is_finite());
}

#[test]
fn test_curve_reads_without_allocating() -> Result<(), modulation::CurveError> {
    use modulation::{Cursor, Curve, Handle, Point};
    let points = (0..64_i64)
        .map(|i| {
            Point::new(i * 1_000, if i % 2 == 0 { 0.1 } else { 0.9 })
                .with_handles(Handle::new(-300.0, 0.0), Handle::new(300.0, 0.0))
        })
        .collect();
    let curve = Curve::new(points)?;
    let total = assert_realtime(|| {
        let mut cursor = Cursor::default();
        let mut total = 0.0_f32;
        for frame in (-1_000..70_000).step_by(32) {
            total += cursor.value_at(&curve, frame);
        }
        total += curve.value_at(31_234);
        total
    });
    assert!(total.is_finite());
    Ok(())
}

#[test]
fn test_curve_player_runs_without_allocating() -> Result<(), modulation::InstrumentCurveError> {
    use modulation::{
        Anchor, AnchorHandle, BakedEnvelope, CurvePlayer, EnvelopeCurve, KeyCurve, KeyTable,
        ValueRange,
    };
    let h = AnchorHandle::new;
    let range = ValueRange::new(-96.0, 0.0);
    let curve = EnvelopeCurve::new(
        vec![
            Anchor::new(0.0, -96.0).with_handles(h(0.0, 0.0), h(0.0, 60.0)),
            Anchor::new(0.01, 0.0),
            Anchor::new(0.2, -12.0),
            Anchor::new(0.5, -96.0).with_handles(h(-0.2, 0.0), h(0.0, 0.0)),
        ],
        Some(2),
        range,
    )?;
    let one_shot = EnvelopeCurve::new(curve.anchors().to_vec(), None, range)?;
    let (held, other) = (BakedEnvelope::new(&curve), BakedEnvelope::new(&one_shot));
    let keys = KeyTable::new(&KeyCurve::new(
        vec![Anchor::new(0.0, -3.0), Anchor::new(127.0, 3.0)],
        ValueRange::new(-3.0, 3.0),
    )?);
    let mut player = CurvePlayer::new();
    let total = assert_realtime(|| {
        player.set_sample_rate(48_000.0);
        player.reset(&held);
        let mut total = 0.0_f32;
        for note in 0..128_u8 {
            player.set_rate_scale(2_f32.powf(keys.value_at(f32::from(note))));
            player.gate_on(&held);
            for i in 0..2_000 {
                if i == 1_000 {
                    player.gate_off(&held);
                }
                // The table is replaced while playing, as a live edit does.
                let table = if i % 300 < 150 { &held } else { &other };
                total += player.next_value(table);
            }
        }
        total
    });
    assert!(total.is_finite());
    Ok(())
}
