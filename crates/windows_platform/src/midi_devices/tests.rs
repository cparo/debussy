//! [`WindowsMidi`] over a fake system: the threads, the sharing and the sending are the real ones.

use std::error::Error as StdError;
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use platform_interfaces::TimedMessage;

use super::fake::FakeSystem;
use super::*;
use MidiDirection::{Input, Output};

type TestResult = Result<(), Box<dyn StdError>>;

const MS: u64 = 1_000_000;

/// Polls `done` until it holds or ten seconds pass.
fn wait_until(mut done: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    done()
}

fn id(id: &str) -> MidiEndpointId {
    MidiEndpointId(id.to_owned())
}

fn on(note: u8) -> Result<Message, &'static str> {
    Message::note_on(0, note, 100).ok_or("bad note")
}

fn off(note: u8) -> Result<Message, &'static str> {
    Message::note_off(0, note, 0).ok_or("bad note")
}

/// Sustain off and All Notes Off on every channel, as the app sends to silence a port.
fn silence() -> Vec<Message> {
    (0..16)
        .flat_map(|channel| {
            [
                Message::sustain_off(channel),
                Message::all_notes_off(channel),
            ]
        })
        .flatten()
        .collect()
}

/// Keeps what it receives, and refuses it once `room` have come.
#[derive(Clone)]
struct Collect {
    messages: Arc<Mutex<Vec<TimedMessage>>>,
    room: usize,
}

impl Collect {
    fn new(room: usize) -> Self {
        Collect {
            messages: Arc::default(),
            room,
        }
    }

    fn messages(&self) -> Vec<Message> {
        lock(&self.messages).iter().map(|m| m.message).collect()
    }
}

impl MidiInputCallback for Collect {
    fn receive(&mut self, message: TimedMessage) -> bool {
        let mut messages = lock(&self.messages);
        let room = messages.len() < self.room;
        if room {
            messages.push(message);
        }
        room
    }
}

/// MIDI over a system with endpoints `inputs` and `outputs`, once they are listed.
fn midi(inputs: &[&str], outputs: &[&str]) -> Result<(WindowsMidi, FakeSystem), Box<dyn StdError>> {
    let system = FakeSystem::default();
    for input in inputs {
        system.plug(Input, input);
    }
    for output in outputs {
        system.plug(Output, output);
    }
    let midi = WindowsMidi::over(system.clone())?;
    let all = inputs.len() + outputs.len();
    if wait_until(|| midi.endpoints().is_ok_and(|e| e.len() == all)) {
        Ok((midi, system))
    } else {
        Err("the endpoints were not listed".into())
    }
}

/// An output on `endpoint`, once its port is open.
fn output(
    midi: &WindowsMidi,
    system: &FakeSystem,
    endpoint: &str,
) -> Result<Box<dyn MidiOutput>, Box<dyn StdError>> {
    let output = midi.open_output(&id(endpoint))?;
    if wait_until(|| system.open().contains(&endpoint.to_owned())) && wait_until(|| is_open(midi)) {
        Ok(output)
    } else {
        Err("the port was not opened".into())
    }
}

/// Whether every wanted output has its port.
fn is_open(midi: &WindowsMidi) -> bool {
    let open = midi.core.outlets.open();
    midi.core.outlets.wanted().iter().all(|w| open.contains(w))
}

#[test]
fn test_endpoints_follow_the_system_and_tell_the_listeners() -> TestResult {
    let (midi, system) = midi(&["keys"], &["synth"])?;
    let changes = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&changes);
    midi.on_change(Box::new(move || {
        counter.fetch_add(1, Ordering::AcqRel);
    }));
    let listed = || {
        let mut all = midi.endpoints().unwrap_or_default();
        all.sort_by(|a, b| a.id.0.cmp(&b.id.0));
        all
    };
    assert_eq!(
        listed()[0],
        MidiEndpointInfo {
            id: id("keys"),
            name: "KEYS".to_owned(),
            direction: Input,
            online: true,
        }
    );
    system.plug(Input, "pads");
    assert!(wait_until(|| listed().len() == 3));
    assert!(wait_until(|| changes.load(Ordering::Acquire) == 1));
    system.set_online(Input, "pads", false);
    assert!(wait_until(|| !listed()[1].online));
    system.unplug(Input, "pads");
    assert!(wait_until(|| listed().len() == 2));
    assert!(wait_until(|| changes.load(Ordering::Acquire) == 3));
    // Nothing new, so nobody is told.
    system.set_online(Input, "keys", true);
    system.unplug(Output, "synth");
    assert!(wait_until(|| listed().len() == 1));
    assert!(wait_until(|| changes.load(Ordering::Acquire) == 4));
    Ok(())
}

#[test]
fn test_endpoints_are_found_again_when_windows_stops_following() -> TestResult {
    let (midi, system) = midi(&["keys"], &[])?;
    let collect = Collect::new(10);
    let mut input = midi.open_input(&id("keys"), Box::new(collect))?;
    assert!(wait_until(|| system.times_opened("keys") == 1));
    system.stop_following(Input);
    assert!(wait_until(|| system.times_opened("keys") == 2));
    assert!(matches!(input.take_error(), Some(Error::StreamStopped(_))));
    assert_eq!(midi.endpoints()?.len(), 1);
    assert_eq!(system.doubled(), 0);
    Ok(())
}

#[test]
fn test_endpoints_say_why_they_cannot_be_listed() -> TestResult {
    let midi = WindowsMidi::over(FakeSystem::absent("no such class"))?;
    assert!(wait_until(|| matches!(
        midi.endpoints(),
        Err(Error::Platform(m)) if m.contains("no such class")
    )));
    Ok(())
}

#[test]
fn test_open_refuses_an_endpoint_that_is_not_there() -> TestResult {
    let (midi, _system) = midi(&["keys"], &["synth"])?;
    let collect = || Box::new(Collect::new(1));
    for missing in ["nothing", "synth"] {
        assert!(matches!(
            midi.open_input(&id(missing), collect()),
            Err(Error::MidiEndpointNotFound(m)) if m == missing
        ));
    }
    assert!(matches!(
        midi.open_output(&id("keys")),
        Err(Error::MidiEndpointNotFound(_))
    ));
    Ok(())
}

#[test]
fn test_inputs_on_one_endpoint_share_its_port() -> TestResult {
    let (midi, system) = midi(&["keys"], &[])?;
    let (first, second) = (Collect::new(10), Collect::new(1));
    let one = midi.open_input(&id("keys"), Box::new(first.clone()))?;
    let two = midi.open_input(&id("keys"), Box::new(second.clone()))?;
    assert_eq!(one.endpoint(), &id("keys"));
    assert!(wait_until(|| system.open() == ["keys"]));
    // A message in two parts, a clock, and two more by running status.
    system.receive("keys", 1_000, Some(&[0x90, 60]));
    system.receive("keys", 1_100, Some(&[100, 0xF8, 61, 100]));
    system.receive("keys", 1_200, None);
    assert_eq!(first.messages(), [on(60)?, on(61)?]);
    assert_eq!(lock(&first.messages)[0].host_nanos, 1_100);
    assert_eq!(second.messages(), [on(60)?]);
    // The clock and the unreadable one, and for the second what it had no room for.
    assert_eq!((one.dropped(), two.dropped()), (2, 3));
    // The port stays while one of them does, and its callback goes with each.
    drop(one);
    assert!(wait_until(|| Arc::strong_count(&first.messages) == 1));
    system.receive("keys", 1_300, Some(&[0x90, 62, 100]));
    assert_eq!(two.dropped(), 4);
    assert_eq!(system.open(), ["keys"]);
    drop(two);
    assert!(wait_until(|| system.open().is_empty()));
    assert_eq!((system.times_opened("keys"), system.doubled()), (1, 0));
    Ok(())
}

#[test]
fn test_input_reconnects_after_a_replug() -> TestResult {
    let (midi, system) = midi(&["keys"], &[])?;
    let collect = Collect::new(10);
    let mut input = midi.open_input(&id("keys"), Box::new(collect.clone()))?;
    assert!(wait_until(|| system.open() == ["keys"]));
    assert!(input.take_error().is_none());
    // Half a message, which the new port must not go on with.
    system.receive("keys", 1, Some(&[0x90, 60]));
    system.unplug(Input, "keys");
    let mut error = None;
    assert!(wait_until(|| {
        error = error.take().or_else(|| input.take_error());
        error.is_some()
    }));
    assert!(matches!(error, Some(Error::StreamStopped(_))));
    assert!(input.take_error().is_none());
    assert!(wait_until(|| system.open().is_empty()));
    system.plug(Input, "keys");
    assert!(wait_until(|| system.open() == ["keys"]));
    system.receive("keys", 2, Some(&[100, 0x90, 61, 100]));
    assert_eq!(collect.messages(), [on(61)?]);
    assert_eq!(input.dropped(), 1);
    Ok(())
}

#[test]
fn test_a_port_held_by_another_program_is_reported_once_and_opened_when_free() -> TestResult {
    let (midi, system) = midi(&["keys"], &["synth"])?;
    system.hold("keys", true);
    system.hold("synth", true);
    let collect = Collect::new(10);
    let mut input = midi.open_input(&id("keys"), Box::new(collect.clone()))?;
    let mut output = midi.open_output(&id("synth"))?;
    let (mut from_input, mut from_output) = (None, None);
    assert!(wait_until(|| {
        from_input = from_input.take().or_else(|| input.take_error());
        from_output = from_output.take().or_else(|| output.take_error());
        from_input.is_some() && from_output.is_some()
    }));
    for (error, name) in [(from_input, "KEYS"), (from_output, "SYNTH")] {
        let Some(Error::NotAllowed(message)) = error else {
            return Err(format!("{error:?}").into());
        };
        assert!(message.contains(name) && message.contains("another program"));
    }
    assert!(matches!(
        output.send(None, &[on(60)?]),
        Err(Error::StreamStopped(_))
    ));
    // It goes on trying, without saying so again.
    std::thread::sleep(Duration::from_millis(2_500));
    assert!(input.take_error().is_none() && output.take_error().is_none());
    system.hold("keys", false);
    system.hold("synth", false);
    assert!(wait_until(|| system.open().len() == 2 && is_open(&midi)));
    system.receive("keys", 1, Some(&[0x90, 60, 100]));
    assert_eq!(collect.messages(), [on(60)?]);
    output.send(None, &[on(61)?])?;
    assert!(wait_until(|| system.sent().len() == 1));
    assert_eq!(system.messages("synth"), [on(61)?]);
    Ok(())
}

#[test]
fn test_send_follows_due_times_across_outputs() -> TestResult {
    let (midi, system) = midi(&[], &["a", "b"])?;
    let mut one = output(&midi, &system, "a")?;
    let mut two = output(&midi, &system, "a")?;
    let mut other = output(&midi, &system, "b")?;
    let start = midi.host_nanos() + 50 * MS;
    one.send(Some(start + 20 * MS), &[on(3)?, on(4)?])?;
    two.send(Some(start), &[on(1)?])?;
    other.send(Some(start + 10 * MS), &[on(2)?])?;
    one.send(Some(start + 20 * MS), &[off(3)?])?;
    // Already past, and now.
    two.send(Some(5), &[on(0)?])?;
    two.send(None, &[off(0)?])?;
    assert!(wait_until(|| system.sent().len() == 7));
    assert_eq!(
        system.messages("a"),
        [on(0)?, off(0)?, on(1)?, on(3)?, on(4)?, off(3)?]
    );
    assert_eq!(system.messages("b"), [on(2)?]);
    let sent = system.sent();
    assert!(sent[1].host_nanos < start, "sent at once");
    for (sent, due) in sent[2..].iter().zip([0, 10, 20, 20, 20]) {
        assert!(sent.host_nanos >= start + due * MS, "sent early");
    }
    // Both outputs on `a` had one port.
    assert_eq!((system.times_opened("a"), system.doubled()), (1, 0));
    drop(one);
    two.send(None, &[on(9)?])?;
    assert!(wait_until(|| system.sent().len() == 8));
    drop(two);
    assert!(wait_until(|| system.open() == ["b"]));
    Ok(())
}

/// What the app does on closing an output with notes still to come: see `debussy`'s `midi_out`.
#[test]
fn test_closing_sends_what_waits_before_the_silence_without_starting_notes() -> TestResult {
    let (midi, system) = midi(&[], &["synth"])?;
    let mut closing = output(&midi, &system, "synth")?;
    let mut staying = output(&midi, &system, "synth")?;
    closing.send(None, &[on(60)?])?;
    let later = midi.host_nanos() + 3_600_000 * MS;
    staying.send(Some(later), &[on(99)?])?;
    let bend = Message::pitch_bend(0, 0).ok_or("bad bend")?;
    closing.send(Some(later + 2), &[off(61)?])?;
    closing.send(Some(later), &[on(61)?, bend])?;
    closing.send(Some(later + 1), &[off(60)?])?;
    let silence = silence();
    closing.send(None, &silence)?;
    closing.send(Some(later + 3), &silence)?;
    drop(closing);
    // All of it has been sent by now, and the silence last.
    let mut expected = vec![on(60)?];
    expected.extend(&silence);
    expected.extend([bend, off(60)?, off(61)?]);
    expected.extend(&silence);
    assert_eq!(system.messages("synth"), expected);
    // The other output's message still waits.
    assert!(midi.core.outlets.next_due() == Some(later));
    assert_eq!(system.open(), ["synth"]);
    Ok(())
}

#[test]
fn test_closing_a_stuck_port_does_not_wait_for_ever() -> TestResult {
    let (midi, system) = midi(&[], &["synth"])?;
    let mut output = output(&midi, &system, "synth")?;
    system.slow_down(Duration::from_secs(3));
    output.send(None, &[on(60)?])?;
    let started = Instant::now();
    drop(output);
    assert!(started.elapsed() < Duration::from_millis(2_900));
    Ok(())
}

#[test]
fn test_messages_waiting_for_a_port_that_goes_are_lost_and_it_is_told_once() -> TestResult {
    let (midi, system) = midi(&[], &["synth"])?;
    let mut output = output(&midi, &system, "synth")?;
    output.send(Some(midi.host_nanos() + 300 * MS), &[on(60)?])?;
    system.unplug(Output, "synth");
    assert!(wait_until(|| system.open().is_empty()));
    system.plug(Output, "synth");
    assert!(wait_until(|| system.open() == ["synth"] && is_open(&midi)));
    // Open again, but the note was lost, so the first send says so; the app then silences the port.
    assert!(matches!(
        output.send(None, &[on(61)?]),
        Err(Error::StreamStopped(_))
    ));
    assert!(output.take_error().is_none(), "told twice");
    output.send(None, &[off(62)?])?;
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(system.messages("synth"), [off(62)?]);

    // Told by `take_error` instead, if that comes first.
    system.unplug(Output, "synth");
    assert!(wait_until(|| system.open().is_empty()));
    assert!(wait_until(|| matches!(
        output.take_error(),
        Some(Error::StreamStopped(_))
    )));
    assert!(output.send(None, &[on(1)?]).is_err(), "still away");
    system.plug(Output, "synth");
    let release = [off(63)?];
    assert!(wait_until(|| output.send(None, &release).is_ok()));
    Ok(())
}

#[test]
fn test_a_port_that_fails_to_send_is_opened_again() -> TestResult {
    let (midi, system) = midi(&[], &["synth", "other"])?;
    let mut broken = output(&midi, &system, "synth")?;
    let mut other = output(&midi, &system, "other")?;
    system.break_sends("synth", true);
    let later = midi.host_nanos() + 100 * MS;
    broken.send(Some(later), &[on(61)?])?;
    other.send(Some(later), &[on(62)?])?;
    broken.send(None, &[on(60)?])?;
    assert!(wait_until(|| system.times_opened("synth") == 2));
    system.break_sends("synth", false);
    assert!(wait_until(|| is_open(&midi)));
    assert!(matches!(
        broken.take_error(),
        Some(Error::StreamStopped(m)) if m.contains("it is broken")
    ));
    broken.send(None, &[off(60)?])?;
    assert!(wait_until(|| system.sent().len() == 2));
    assert_eq!(system.messages("synth"), [off(60)?]);
    // The other port lost nothing.
    assert_eq!(system.messages("other"), [on(62)?]);
    assert_eq!(system.doubled(), 0);
    Ok(())
}

#[test]
fn test_send_refuses_notes_when_too_many_wait_but_not_the_silence() -> TestResult {
    let (midi, system) = midi(&[], &["synth"])?;
    let mut output = output(&midi, &system, "synth")?;
    let later = midi.host_nanos() + 3_600_000 * MS;
    let mut queued = 0;
    while output.send(Some(later), &[on(60)?]).is_ok() {
        queued += 1;
    }
    assert_eq!(queued, queue::CAPACITY - queue::RESERVED);
    assert!(matches!(
        output.send(None, &[on(60)?]),
        Err(Error::Platform(m)) if m.contains("too many")
    ));
    output.send(Some(later + 1), &silence())?;
    drop(output);
    assert_eq!(system.messages("synth"), silence());
    Ok(())
}

#[test]
fn test_everything_ends_with_the_last_user() -> TestResult {
    let (midi, system) = midi(&["keys"], &["synth"])?;
    let input = midi.open_input(&id("keys"), Box::new(Collect::new(1)))?;
    let mut output = output(&midi, &system, "synth")?;
    let core = Arc::downgrade(&midi.core);
    let outlets = Arc::downgrade(&midi.core.outlets);
    // What was opened goes on without the devices.
    drop(midi);
    output.send(None, &[on(60)?])?;
    assert!(wait_until(|| system.sent().len() == 1));
    drop(input);
    drop(output);
    assert!(core.upgrade().is_none());
    assert!(wait_until(|| system.open().is_empty()));
    assert!(
        wait_until(|| outlets.upgrade().is_none()),
        "a thread goes on"
    );
    Ok(())
}

/// How late messages are sent, on this machine: said on standard error, past the test runner's
/// capture. Only that none is early is checked, as a busy machine may be late by anything.
#[test]
fn test_send_is_never_early_and_says_how_late() -> TestResult {
    const MESSAGES: u64 = 500;
    let (midi, system) = midi(&[], &["synth"])?;
    let mut output = output(&midi, &system, "synth")?;
    let start = midi.host_nanos() + 20 * MS;
    // 3.1 ms apart, so that they meet any tick of the system at every phase; each
    // queued 12 ms before it is due, as a block of audio does.
    let due = |k: u64| start + k * 3_100_000;
    for k in 0..MESSAGES {
        while midi.host_nanos() + 12 * MS < due(k) {
            std::thread::sleep(Duration::from_millis(1));
        }
        output.send(Some(due(k)), &[on((k % 128) as u8)?])?;
    }
    assert!(wait_until(|| system.sent().len() as u64 == MESSAGES));
    let mut late = Vec::new();
    for (k, sent) in (0..).zip(system.sent()) {
        assert!(sent.host_nanos >= due(k), "message {k} was sent early");
        late.push(sent.host_nanos - due(k));
    }
    late.sort_unstable();
    let at = |share: usize| late[(late.len() - 1) * share / 100] / 1_000;
    let _ = writeln!(
        std::io::stderr(),
        "timed MIDI test: {MESSAGES} messages to a fake port were late by: median {} us, 95 % {} \
         us, 99 % {} us, most {} us; {} of them by more than 1 ms",
        at(50),
        at(95),
        at(99),
        at(100),
        late.iter().filter(|&&l| l > MS).count()
    );
    Ok(())
}
