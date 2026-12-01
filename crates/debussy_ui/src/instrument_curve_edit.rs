//! Anchor edits on an instrument's drawn curve, as its curve editor's gestures make them
//! (`docs/architecture/node-dialogs.md` "Curve editor", ADR-0182). Each edit returns the new
//! curve, or `None` when it would not be a valid curve of its [`CurveSpec`], so a gesture that
//! would break the curve is refused and the shape stays as it was. The rules follow the
//! automation lanes' ([`crate::curve_edit`]) over a real-valued x: seconds for an envelope, note
//! number for a keyboard curve.

use instruments::{CurveRole, CurveSpec, InstrumentCurve};
use modulation::{Anchor, AnchorHandle, MAX_ENVELOPE_SECONDS, MAX_NOTE};

use crate::curve_edit::Side;

/// The fraction of the gap to a neighbour that a new anchor's handle reaches, and that a
/// neighbour's facing handle is clamped to when a new anchor would otherwise break the curve.
const HANDLE_REACH: f64 = 1.0 / 3.0;

/// The x a curve of `spec` may take: 0 to [`MAX_ENVELOPE_SECONDS`] for an envelope, 0 to
/// [`MAX_NOTE`] for a keyboard curve.
pub(crate) fn x_limit(spec: &CurveSpec) -> f64 {
    match spec.role {
        CurveRole::Envelope => MAX_ENVELOPE_SECONDS,
        CurveRole::Key => MAX_NOTE,
    }
}

/// `curve` if it is a valid curve of `spec`.
fn valid(spec: &CurveSpec, curve: InstrumentCurve) -> Option<InstrumentCurve> {
    spec.check(&curve).is_ok().then_some(curve)
}

/// `handle` scaled towards its anchor, keeping its direction, so it reaches at most `reach`
/// along x.
fn clamp_reach(handle: AnchorHandle, reach: f64) -> AnchorHandle {
    let along = handle.dx.abs();
    if along <= reach || along == 0.0 {
        return handle;
    }
    let k = reach / along;
    AnchorHandle::new(handle.dx * k, (f64::from(handle.dy) * k) as f32)
}

/// Clamps the handles facing each other across the segment from anchor `i` to anchor `i + 1`
/// to a third of its gap each, which always gives a valid segment between valid anchors.
fn clamp_segment(anchors: &mut [Anchor], i: usize) {
    let (Some(start), Some(end)) = (anchors.get(i), anchors.get(i + 1)) else {
        return;
    };
    let reach = (end.x - start.x) * HANDLE_REACH;
    anchors[i].out_handle = clamp_reach(anchors[i].out_handle, reach);
    anchors[i + 1].in_handle = clamp_reach(anchors[i + 1].in_handle, reach);
}

/// `curve` with a new anchor at `x` (clamped to the spec's x) and `value` (clamped to its
/// range) inserted in x order, and the new anchor's index. Its handles are horizontal and reach
/// a third of the gap to each neighbour, or lie on the anchor where it has none; the sustain
/// anchor stays the same anchor. If the neighbours' facing handles would then break the curve,
/// they are clamped to a third of their new gaps. `None` if an anchor is already at `x`, or the
/// curve has as many anchors as it may.
pub(crate) fn add(
    spec: &CurveSpec,
    curve: &InstrumentCurve,
    x: f64,
    value: f32,
) -> Option<(InstrumentCurve, usize)> {
    if !(x.is_finite() && value.is_finite()) {
        return None;
    }
    let x = x.clamp(0.0, x_limit(spec));
    let anchors = &curve.anchors;
    let index = anchors.partition_point(|a| a.x < x);
    if anchors.get(index).is_some_and(|a| a.x == x) {
        return None;
    }
    let in_handle = match index.checked_sub(1).and_then(|i| anchors.get(i)) {
        Some(before) => AnchorHandle::new(-(x - before.x) * HANDLE_REACH, 0.0),
        None => AnchorHandle::default(),
    };
    let out_handle = match anchors.get(index) {
        Some(after) => AnchorHandle::new((after.x - x) * HANDLE_REACH, 0.0),
        None => AnchorHandle::default(),
    };
    let value = spec.range.clamp(f64::from(value)) as f32;
    let mut next = curve.clone();
    next.anchors.insert(
        index,
        Anchor::new(x, value).with_handles(in_handle, out_handle),
    );
    next.sustain = curve.sustain.map(|s| if s >= index { s + 1 } else { s });
    if spec.check(&next).is_err() {
        if index > 0 {
            clamp_segment(&mut next.anchors, index - 1);
        }
        clamp_segment(&mut next.anchors, index);
    }
    valid(spec, next).map(|next| (next, index))
}

/// `curve` with anchor `i` moved to `x` and `value`, each clamped to the spec's, its handles
/// moving with it; an envelope's first anchor stays at 0 seconds. If the handles facing across
/// either of its segments would then break the curve, they are clamped to a third of the
/// segment's gap. `None` if `i` is out of range or the move still breaks the curve, such as by
/// passing a neighbour.
pub(crate) fn move_anchor(
    spec: &CurveSpec,
    curve: &InstrumentCurve,
    i: usize,
    x: f64,
    value: f32,
) -> Option<InstrumentCurve> {
    if i >= curve.anchors.len() || !(x.is_finite() && value.is_finite()) {
        return None;
    }
    let mut next = curve.clone();
    let anchor = &mut next.anchors[i];
    anchor.x = if spec.role == CurveRole::Envelope && i == 0 {
        0.0
    } else {
        x.clamp(0.0, x_limit(spec))
    };
    anchor.value = spec.range.clamp(f64::from(value)) as f32;
    if spec.check(&next).is_err() {
        if i > 0 {
            clamp_segment(&mut next.anchors, i - 1);
        }
        clamp_segment(&mut next.anchors, i);
    }
    valid(spec, next)
}

/// `curve` with anchor `i`'s `side` handle set to offset (`dx`, `dy`). When `linked`, the
/// opposite handle turns to point the opposite way and keeps its length on screen, where `scale`
/// is the editor's pixels per unit of x and of value at the anchor, as
/// [`crate::curve_edit::move_handle`] does. A handle reaching past the neighbour on its side is
/// shortened, keeping its direction, to reach no further. `None` if `i` is out of range or the
/// result breaks the curve, such as a handle pointing backwards along x.
pub(crate) fn move_handle(
    spec: &CurveSpec,
    curve: &InstrumentCurve,
    i: usize,
    side: Side,
    (dx, dy): (f64, f32),
    linked: bool,
    scale: (f64, f64),
) -> Option<InstrumentCurve> {
    let count = curve.anchors.len();
    if i >= count || !(dx.is_finite() && dy.is_finite()) {
        return None;
    }
    let mut next = curve.clone();
    let moved = AnchorHandle::new(dx, dy);
    let opposite_used = match side {
        Side::In => i + 1 < count,
        Side::Out => i > 0,
    };
    let anchor = &mut next.anchors[i];
    let (handle, opposite) = match side {
        Side::In => (&mut anchor.in_handle, &mut anchor.out_handle),
        Side::Out => (&mut anchor.out_handle, &mut anchor.in_handle),
    };
    // How far each side's segment reaches along x.
    let x = curve.anchors[i].x;
    let before = i.checked_sub(1).map_or(0.0, |j| x - curve.anchors[j].x);
    let after = curve.anchors.get(i + 1).map_or(0.0, |a| a.x - x);
    let (reach, opposite_reach) = match side {
        Side::In => (before, after),
        Side::Out => (after, before),
    };
    *handle = clamp_reach(moved, reach);
    if linked && opposite_used {
        let (sx, sy) = scale;
        let length = |h: AnchorHandle| (h.dx * sx).hypot(f64::from(h.dy) * sy);
        let (moved_length, kept_length) = (length(moved), length(*opposite));
        if moved_length > 0.0 && kept_length > 0.0 {
            let k = kept_length / moved_length;
            let turned = AnchorHandle::new(-dx * k, (-f64::from(dy) * k) as f32);
            *opposite = clamp_reach(turned, opposite_reach);
        }
    }
    valid(spec, next)
}

/// `curve` without anchor `i`; the sustain anchor stays the same anchor, or is cleared if it is
/// the one removed. If the handles that now face each other would break the curve, they are
/// clamped to a third of the new gap. `None` if `i` is out of range, is the only anchor, or is
/// an envelope's first anchor, which holds its start.
pub(crate) fn remove(
    spec: &CurveSpec,
    curve: &InstrumentCurve,
    i: usize,
) -> Option<InstrumentCurve> {
    let count = curve.anchors.len();
    if i >= count || count == 1 || (spec.role == CurveRole::Envelope && i == 0) {
        return None;
    }
    let mut next = curve.clone();
    next.anchors.remove(i);
    next.sustain = match curve.sustain {
        Some(s) if s == i => None,
        Some(s) if s > i => Some(s - 1),
        other => other,
    };
    if spec.check(&next).is_err() && i > 0 {
        clamp_segment(&mut next.anchors, i - 1);
    }
    valid(spec, next)
}

/// The curve parameter at which the segment from `start` to `end` reaches `x`, found by
/// bisection; `x` lies between the anchors and the segment is a function of x.
fn parameter_at(start: &Anchor, end: &Anchor, x: f64) -> f64 {
    let xs = [
        start.x,
        start.x + start.out_handle.dx,
        end.x + end.in_handle.dx,
        end.x,
    ];
    let (mut low, mut high) = (0.0_f64, 1.0_f64);
    // 52 halvings narrow the parameter to an f64's precision near 1.
    for _ in 0..52 {
        let mid = 0.5 * (low + high);
        let s = 1.0 - mid;
        let at = s * s * s * xs[0]
            + 3.0 * s * s * mid * xs[1]
            + 3.0 * s * mid * mid * xs[2]
            + mid * mid * mid * xs[3];
        if at < x {
            low = mid;
        } else {
            high = mid;
        }
    }
    0.5 * (low + high)
}

/// `curve` with a new anchor at `x` that keeps its shape, and the new anchor's index: inside a
/// segment the segment is split there (de Casteljau), so the curve draws and plays as before;
/// before the first anchor or past the last, the anchor is added as [`add`] adds one, at the
/// value the curve holds there. `None` if an anchor is already at `x` or none may be added.
pub(crate) fn split(
    spec: &CurveSpec,
    curve: &InstrumentCurve,
    x: f64,
) -> Option<(InstrumentCurve, usize)> {
    if !x.is_finite() {
        return None;
    }
    let x = x.clamp(0.0, x_limit(spec));
    let anchors = &curve.anchors;
    let index = anchors.partition_point(|a| a.x < x);
    if anchors.get(index).is_some_and(|a| a.x == x) {
        return None;
    }
    let (Some(start), Some(end)) = (
        index.checked_sub(1).and_then(|i| anchors.get(i)),
        anchors.get(index),
    ) else {
        let held = match index {
            0 => anchors.first(),
            _ => anchors.last(),
        }?;
        return add(spec, curve, x, held.value);
    };
    let t = parameter_at(start, end, x);
    let lerp =
        |a: (f64, f64), b: (f64, f64), t: f64| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
    let p0 = (start.x, f64::from(start.value));
    let p1 = (
        start.x + start.out_handle.dx,
        f64::from(start.value + start.out_handle.dy),
    );
    let p2 = (
        end.x + end.in_handle.dx,
        f64::from(end.value + end.in_handle.dy),
    );
    let p3 = (end.x, f64::from(end.value));
    let (q0, q1, q2) = (lerp(p0, p1, t), lerp(p1, p2, t), lerp(p2, p3, t));
    let (r0, r1) = (lerp(q0, q1, t), lerp(q1, q2, t));
    let s = lerp(r0, r1, t);
    let value = spec.range.clamp(s.1) as f32;
    let handle =
        |to: (f64, f64), from: (f64, f64)| AnchorHandle::new(to.0 - from.0, (to.1 - from.1) as f32);
    let at = (x, f64::from(value));
    let mut next = curve.clone();
    next.anchors[index - 1].out_handle = handle(q0, p0);
    next.anchors[index].in_handle = handle(q2, p3);
    next.anchors.insert(
        index,
        Anchor::new(x, value).with_handles(handle(r0, at), handle(r1, at)),
    );
    next.sustain = curve.sustain.map(|s| if s >= index { s + 1 } else { s });
    if spec.check(&next).is_err() {
        clamp_segment(&mut next.anchors, index - 1);
        clamp_segment(&mut next.anchors, index);
    }
    valid(spec, next).map(|next| (next, index))
}

/// `curve` holding at `x`: at the anchor whose x lies in `near` (the x within the editor's snap
/// distance of `x`), the nearest to `x` if several do; else at a new anchor [`split`] adds at
/// `x`. `None` for a keyboard curve, which has no sustain, or if no anchor may be added.
pub(crate) fn hold_at(
    spec: &CurveSpec,
    curve: &InstrumentCurve,
    x: f64,
    near: (f64, f64),
) -> Option<InstrumentCurve> {
    if spec.role != CurveRole::Envelope || !x.is_finite() {
        return None;
    }
    let snapped = curve
        .anchors
        .iter()
        .enumerate()
        .filter(|(_, a)| near.0 <= a.x && a.x <= near.1)
        .min_by(|(_, a), (_, b)| (a.x - x).abs().total_cmp(&(b.x - x).abs()))
        .map(|(i, _)| i);
    let (mut next, i) = match snapped {
        Some(i) => (curve.clone(), i),
        None => {
            let clamped = x.clamp(0.0, x_limit(spec));
            match curve.anchors.iter().position(|a| a.x == clamped) {
                Some(i) => (curve.clone(), i),
                None => split(spec, curve, clamped)?,
            }
        }
    };
    next.sustain = Some(i);
    valid(spec, next)
}

/// `curve` holding nowhere (one-shot), its anchors kept.
pub(crate) fn release_hold(curve: &InstrumentCurve) -> InstrumentCurve {
    InstrumentCurve {
        sustain: None,
        ..curve.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    /// The synth's amplitude envelope spec.
    fn amp() -> Result<CurveSpec, Box<dyn std::error::Error>> {
        instruments::curve_specs("synth")
            .and_then(|specs| specs.into_iter().find(|s| s.name == "amp envelope"))
            .ok_or_else(|| "no amp envelope".into())
    }

    /// The FM Synth's first keyboard level curve spec.
    fn key() -> Result<CurveSpec, Box<dyn std::error::Error>> {
        instruments::curve_specs("fm")
            .and_then(|specs| specs.into_iter().find(|s| s.name == "op 1 key level"))
            .ok_or_else(|| "no key level".into())
    }

    /// Attack to 0 dB at 0.1 s, hold there, release to silence at 1 s.
    fn envelope() -> InstrumentCurve {
        InstrumentCurve::lines(&[(0.0, -96.0), (0.1, 0.0), (1.0, -96.0)], Some(1))
    }

    #[test]
    fn test_add_inserts_in_order_and_keeps_the_sustain_anchor() -> TestResult {
        let spec = amp()?;
        let (curve, index) = add(&spec, &envelope(), 0.05, -12.0).ok_or("refused")?;
        assert_eq!(index, 1);
        assert_eq!(curve.anchors[1].x, 0.05);
        assert_eq!(curve.sustain, Some(2));
        assert_eq!(curve.anchors[1].in_handle.dy, 0.0);
        assert!((curve.anchors[1].out_handle.dx - 0.05 / 3.0).abs() < 1e-12);
        // After the sustain anchor, the sustain stays put; a value out of range is clamped.
        let (curve, index) = add(&spec, &envelope(), 0.5, 20.0).ok_or("refused")?;
        assert_eq!((index, curve.sustain), (2, Some(1)));
        assert_eq!(curve.anchors[2].value, 0.0);
        Ok(())
    }

    #[test]
    fn test_add_on_an_existing_x_or_past_the_limit_count_is_refused() -> TestResult {
        let spec = amp()?;
        assert_eq!(add(&spec, &envelope(), 0.1, -6.0), None);
        assert_eq!(add(&spec, &envelope(), f64::NAN, -6.0), None);
        let mut curve = envelope();
        let mut x = 1.5;
        while let Some((next, _)) = add(&spec, &curve, x, -50.0) {
            curve = next;
            x += 0.5;
        }
        assert_eq!(curve.anchors.len(), modulation::MAX_ANCHORS);
        Ok(())
    }

    #[test]
    fn test_add_clamps_overlapping_neighbours() -> TestResult {
        let spec = amp()?;
        // The first anchor's out-handle reaches a third of 0.1 s; a new anchor at 0.01 s leaves
        // it a third of 0.01 s.
        let (curve, _) = add(&spec, &envelope(), 0.01, -40.0).ok_or("refused")?;
        assert!((curve.anchors[0].out_handle.dx - 0.01 / 3.0).abs() < 1e-12);
        assert!(spec.check(&curve).is_ok());
        Ok(())
    }

    #[test]
    fn test_move_anchor_keeps_an_envelopes_start_and_refuses_passing() -> TestResult {
        let spec = amp()?;
        let moved = move_anchor(&spec, &envelope(), 0, 0.3, -20.0).ok_or("refused")?;
        assert_eq!((moved.anchors[0].x, moved.anchors[0].value), (0.0, -20.0));
        let moved = move_anchor(&spec, &envelope(), 1, 0.2, -200.0).ok_or("refused")?;
        assert_eq!((moved.anchors[1].x, moved.anchors[1].value), (0.2, -96.0));
        assert_eq!(move_anchor(&spec, &envelope(), 1, 2.0, 0.0), None);
        assert_eq!(move_anchor(&spec, &envelope(), 3, 0.5, 0.0), None);
        // A keyboard curve's first anchor moves freely within the notes.
        let spec = key()?;
        let moved = move_anchor(&spec, &spec.default, 0, 300.0, 6.0);
        assert_eq!(moved, None, "past the last anchor at 127");
        let moved = move_anchor(&spec, &spec.default, 0, 36.0, 6.0).ok_or("refused")?;
        assert_eq!(moved.anchors[0].x, 36.0);
        Ok(())
    }

    #[test]
    fn test_move_handle_linked_turns_the_other_and_backwards_is_refused() -> TestResult {
        let spec = amp()?;
        // 1000 px per second and 2 px per dB: the turned in-handle stays after the first anchor.
        let scale = (1000.0, 2.0);
        let moved = move_handle(&spec, &envelope(), 1, Side::Out, (0.2, -10.0), true, scale)
            .ok_or("refused")?;
        let (out, inn) = (moved.anchors[1].out_handle, moved.anchors[1].in_handle);
        let screen = |h: AnchorHandle| (h.dx * scale.0, f64::from(h.dy) * scale.1);
        let ((ox, oy), (ix, iy)) = (screen(out), screen(inn));
        assert!((ox * iy - oy * ix).abs() < 1e-3);
        assert!(ox * ix + oy * iy < 0.0);
        let unlinked = move_handle(&spec, &envelope(), 1, Side::Out, (0.2, -10.0), false, scale)
            .ok_or("refused")?;
        assert_eq!(
            unlinked.anchors[1].in_handle,
            envelope().anchors[1].in_handle
        );
        assert_eq!(
            move_handle(&spec, &envelope(), 1, Side::Out, (-0.1, 0.0), false, scale),
            None
        );
        Ok(())
    }

    #[test]
    fn test_drags_past_a_neighbour_shorten_handles_rather_than_refuse() -> TestResult {
        let spec = amp()?;
        // The sustain anchor's out-handle dragged to 2 s, past the last anchor at 1 s, reaches
        // it and no further, keeping its direction.
        let moved = move_handle(
            &spec,
            &envelope(),
            1,
            Side::Out,
            (1.9, -19.0),
            false,
            (1.0, 1.0),
        )
        .ok_or("refused")?;
        let out = moved.anchors[1].out_handle;
        assert!((out.dx - 0.9).abs() < 1e-12 && (out.dy - -9.0).abs() < 1e-4);
        // An anchor dragged close to its neighbour clamps the handles facing across.
        let long = move_handle(
            &spec,
            &envelope(),
            1,
            Side::Out,
            (0.8, 0.0),
            false,
            (1.0, 1.0),
        )
        .ok_or("refused")?;
        let moved = move_anchor(&spec, &long, 2, 0.2, -96.0).ok_or("refused")?;
        assert!(moved.anchors[1].out_handle.dx <= 0.1 / 3.0 + 1e-12);
        Ok(())
    }

    #[test]
    fn test_remove_keeps_the_start_and_the_sustain_anchor() -> TestResult {
        let spec = amp()?;
        assert_eq!(remove(&spec, &envelope(), 0), None);
        let removed = remove(&spec, &envelope(), 1).ok_or("refused")?;
        assert_eq!((removed.anchors.len(), removed.sustain), (2, None));
        let (four, _) = add(&spec, &envelope(), 0.05, -12.0).ok_or("refused")?;
        let removed = remove(&spec, &four, 1).ok_or("refused")?;
        assert_eq!(removed.sustain, Some(1));
        let one = InstrumentCurve::lines(&[(0.0, -6.0)], None);
        assert_eq!(remove(&spec, &one, 0), None);
        Ok(())
    }

    #[test]
    fn test_split_keeps_the_shape_and_the_sustain_anchor() -> TestResult {
        let spec = amp()?;
        let curve = spec.default.clone();
        let (next, index) = split(&spec, &curve, 0.1).ok_or("refused")?;
        assert_eq!(next.anchors[index].x, 0.1);
        assert_eq!(next.sustain, curve.sustain.map(|s| s + 1));
        let shape = |c: &InstrumentCurve| {
            modulation::EnvelopeCurve::new(c.anchors.clone(), c.sustain, spec.range)
        };
        let (before, after) = (shape(&curve)?, shape(&next)?);
        for k in 0..=200 {
            let x = f64::from(k) * 0.005;
            assert!((before.value_at(x) - after.value_at(x)).abs() < 1e-3, "{x}");
        }
        // Past the last anchor the curve holds the last value; an existing x is refused.
        let (next, index) = split(&spec, &envelope(), 2.0).ok_or("refused")?;
        assert_eq!((index, next.anchors[index].value), (3, -96.0));
        assert_eq!(split(&spec, &envelope(), 0.1), None);
        Ok(())
    }

    #[test]
    fn test_hold_at_snaps_to_a_near_anchor_or_adds_one() -> TestResult {
        let spec = amp()?;
        let snapped = hold_at(&spec, &envelope(), 0.95, (0.9, 1.05)).ok_or("refused")?;
        assert_eq!((snapped.anchors.len(), snapped.sustain), (3, Some(2)));
        let added = hold_at(&spec, &envelope(), 0.5, (0.45, 0.55)).ok_or("refused")?;
        assert_eq!((added.anchors.len(), added.sustain), (4, Some(2)));
        assert_eq!(added.anchors[2].x, 0.5);
        // The nearest of two anchors in reach wins.
        let both = hold_at(&spec, &envelope(), 0.09, (0.0, 1.0)).ok_or("refused")?;
        assert_eq!(both.sustain, Some(1));
        let released = release_hold(&added);
        assert_eq!((released.anchors.len(), released.sustain), (4, None));
        let key = key()?;
        assert_eq!(hold_at(&key, &key.default, 60.0, (59.0, 61.0)), None);
        Ok(())
    }
}
