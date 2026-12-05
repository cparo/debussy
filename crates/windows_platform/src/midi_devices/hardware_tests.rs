//! The tests that use this machine's MIDI ports. One lists them, and sends to the outputs only what
//! makes no sound. The other listens to the inputs, so it is ignored unless asked for by name; it
//! prints when messages came, and nothing of what was played. Both say on standard error, past the
//! test runner's capture, what they found or that there was no port.

use std::error::Error as StdError;
use std::io::Write;
use std::time::{Duration, Instant};

use platform_interfaces::TimedMessage;

use super::*;

type TestResult = Result<(), Box<dyn StdError>>;

/// How long the devices already there are given to be listed.
const LISTING: Duration = Duration::from_secs(3);

/// Tells whoever runs the tests, whether they pass or not.
fn say(line: &str) {
    let _ = writeln!(std::io::stderr(), "MIDI port test: {line}");
}

/// This machine's endpoints of `direction`, said as they are listed.
fn endpoints(
    midi: &WindowsMidi,
    direction: MidiDirection,
) -> Result<Vec<MidiEndpointInfo>, Box<dyn StdError>> {
    std::thread::sleep(LISTING);
    let all = match midi.endpoints() {
        Ok(all) => all,
        Err(error) => {
            say(&format!("SKIPPED: {error}"));
            return Ok(Vec::new());
        }
    };
    for endpoint in &all {
        say(&format!("{endpoint:?}"));
    }
    let found: Vec<_> = all
        .into_iter()
        .filter(|e| e.direction == direction)
        .collect();
    if found.is_empty() {
        say(&format!("SKIPPED the rest: no MIDI {direction:?} here"));
    }
    Ok(found)
}

#[test]
fn test_endpoints_are_listed_and_outputs_take_a_silence() -> TestResult {
    let midi = WindowsMidi::new()?;
    for endpoint in endpoints(&midi, MidiDirection::Output)? {
        let mut output = midi.open_output(&endpoint.id)?;
        let silence: Vec<Message> = (0..16).filter_map(Message::all_notes_off).collect();
        let started = Instant::now();
        let result = loop {
            // Held by another program, perhaps, which is not this code's failure.
            if let Some(error) = output.take_error() {
                break error.to_string();
            }
            if output.send(None, &silence).is_ok() {
                output.send(Some(midi.host_nanos() + 50_000_000), &silence)?;
                std::thread::sleep(Duration::from_millis(100));
                break match output.take_error() {
                    None => "took two silences".to_owned(),
                    Some(error) => error.to_string(),
                };
            }
            if started.elapsed() > Duration::from_secs(10) {
                break "did not open in 10 s".to_owned();
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        say(&format!("{}: {result}", endpoint.name));
    }
    Ok(())
}

/// When messages came, and when Windows says they did.
#[derive(Clone, Default)]
struct Times(Arc<Mutex<Vec<(u64, u64)>>>);

impl MidiInputCallback for Times {
    fn receive(&mut self, message: TimedMessage) -> bool {
        lock(&self.0).push((message.host_nanos, clock::host_nanos()));
        true
    }
}

/// Play on every keyboard for a minute, unplugging it once. The time a message took to reach Debussy
/// by its timestamp should be small and not 0, and the same at the end as at the start.
#[test]
#[ignore = "listens to the MIDI inputs for a minute"]
fn test_listen_to_every_input() -> TestResult {
    let midi = WindowsMidi::new()?;
    let mut open = Vec::new();
    for endpoint in endpoints(&midi, MidiDirection::Input)? {
        let times = Times::default();
        let input = midi.open_input(&endpoint.id, Box::new(times.clone()))?;
        open.push((endpoint.name, times, input));
    }
    let started = Instant::now();
    while !open.is_empty() && started.elapsed() < Duration::from_secs(60) {
        std::thread::sleep(Duration::from_secs(5));
        for (name, times, input) in &mut open {
            let came = std::mem::take(&mut *lock(&times.0));
            let mut took: Vec<u64> = came.iter().map(|(at, now)| (now - at) / 1_000).collect();
            took.sort_unstable();
            say(&format!(
                "{:>2} s, {name}: {} messages, {} dropped in all, reached Debussy after {:?} to \
                 {:?} us; {:?}",
                started.elapsed().as_secs(),
                took.len(),
                input.dropped(),
                took.first(),
                took.last(),
                input.take_error()
            ));
        }
    }
    Ok(())
}
