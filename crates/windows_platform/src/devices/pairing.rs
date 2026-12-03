//! Which input belongs with which output. Windows lists the two sides of an audio interface as
//! devices of their own; Debussy uses one device for both, as the two must share a clock
//! (`docs/architecture/platform.md` "Windows audio input", ADR-0206). Nothing here needs a device.

use platform_interfaces::{DeviceId, DeviceInfo};

/// Between an output's id and its input's in a pair's. No Windows device id has it.
const JOIN: char = '+';

/// What an endpoint is part of. Two endpoints of the same hardware share a clock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Hardware {
    /// The physical box. Everything built into the computer is in one.
    pub(super) container: u128,
    /// The audio adapter in it, by the name Windows gives it, which differs for each.
    pub(super) adapter: String,
}

/// An output or an input as Windows lists it.
#[derive(Debug, Clone)]
pub(super) struct Endpoint {
    /// What it offers on its own.
    pub(super) info: DeviceInfo,
    /// `None` if Windows does not say; it is then never paired.
    pub(super) hardware: Option<Hardware>,
}

impl Endpoint {
    /// Its name without the adapter's, which Windows puts in brackets after it.
    fn short_name(&self) -> &str {
        let name = self.info.name.as_str();
        self.hardware
            .as_ref()
            .and_then(|h| name.strip_suffix(&format!(" ({})", h.adapter)))
            .filter(|short| !short.is_empty())
            .unwrap_or(name)
    }
}

/// The devices to offer: an entry for each output with each input of the same hardware, the outputs
/// and inputs that have no partner, and nothing twice. An entry takes everything but its input
/// channels from its output.
///
/// Of an output's entries, the one with the default input comes first, and then they go by id. Only
/// the first is the default device.
pub(super) fn join(outputs: Vec<Endpoint>, mut inputs: Vec<Endpoint>) -> Vec<DeviceInfo> {
    inputs.sort_by(|a, b| {
        let order = |e: &Endpoint| (!e.info.is_default, e.info.id.0.clone());
        order(a).cmp(&order(b))
    });
    let belong = |output: &Endpoint, input: &Endpoint| {
        output.hardware.is_some() && output.hardware == input.hardware
    };
    let mut devices = Vec::with_capacity(outputs.len() + inputs.len());
    for output in &outputs {
        let partners = inputs.iter().filter(|input| belong(output, input));
        let before = devices.len();
        devices.extend(partners.enumerate().map(|(i, input)| DeviceInfo {
            id: pair_id(&output.info.id, &input.info.id),
            name: format!("{} + {}", output.info.name, input.short_name()),
            input_channels: input.info.input_channels,
            is_default: output.info.is_default && i == 0,
            ..output.info.clone()
        }));
        if devices.len() == before {
            devices.push(output.info.clone());
        }
    }
    inputs.retain(|input| !outputs.iter().any(|output| belong(output, input)));
    devices.extend(inputs.into_iter().map(|input| DeviceInfo {
        // The default device is an output.
        is_default: false,
        ..input.info
    }));
    devices
}

fn pair_id(output: &DeviceId, input: &DeviceId) -> DeviceId {
    DeviceId(format!("{}{JOIN}{}", output.0, input.0))
}

/// The ids of an entry's two sides. An entry with one side has only the first.
pub(super) fn sides(id: &str) -> (&str, Option<&str>) {
    match id.split_once(JOIN) {
        Some((output, input)) => (output, Some(input)),
        None => (id, None),
    }
}

/// The entry of `listed` with the id `saved`, or else the first with the same output: the input of
/// the one saved may have been unplugged since, or plugged in.
pub(super) fn find_saved<'a>(listed: &'a [DeviceInfo], saved: &str) -> Option<&'a DeviceInfo> {
    let output = sides(saved).0;
    listed
        .iter()
        .find(|device| device.id.0 == saved)
        .or_else(|| listed.iter().find(|device| sides(&device.id.0).0 == output))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What Windows gives everything built into the computer.
    const COMPUTER: u128 = 0x0000_0000_0000_0000_FFFF_FFFF_FFFF_FFFF;
    const SCARLETT: u128 = 0x5d1f_2a6e_77aa_5c0e_9b1d_7e0f_1b6a_2c3d;
    const SCARLETT_2: u128 = 0x6e1f_2a6e_77aa_5c0e_9b1d_7e0f_1b6a_2c3d;

    /// An endpoint named `name (adapter)`, as Windows names them.
    fn endpoint(id: &str, name: &str, container: u128, adapter: &str) -> Endpoint {
        Endpoint {
            info: DeviceInfo {
                id: DeviceId(format!("wasapi:{id}")),
                name: format!("{name} ({adapter})"),
                input_channels: 0,
                output_channels: 0,
                sample_rates: vec![],
                native_rate: None,
                buffer_frames: (480, 480),
                is_default: false,
            },
            hardware: Some(Hardware {
                container,
                adapter: adapter.into(),
            }),
        }
    }

    fn output(id: &str, name: &str, container: u128, adapter: &str) -> Endpoint {
        let mut output = endpoint(id, name, container, adapter);
        output.info.output_channels = 2;
        output.info.sample_rates = vec![44_100, 48_000, 96_000];
        output.info.native_rate = Some(48_000);
        output
    }

    /// An input that Windows records at 44.1 kHz.
    fn input(id: &str, name: &str, container: u128, adapter: &str) -> Endpoint {
        let mut input = endpoint(id, name, container, adapter);
        input.info.input_channels = 4;
        input.info.sample_rates = vec![44_100];
        input.info.native_rate = Some(44_100);
        input.info.buffer_frames = (441, 441);
        input
    }

    fn default(mut endpoint: Endpoint) -> Endpoint {
        endpoint.info.is_default = true;
        endpoint
    }

    fn ids(devices: &[DeviceInfo]) -> Vec<&str> {
        devices.iter().map(|d| d.id.0.as_str()).collect()
    }

    #[test]
    fn test_join_makes_one_device_of_an_interface() {
        let devices = join(
            vec![default(output("out", "Speakers", SCARLETT, "Scarlett 2i2"))],
            vec![input("in", "Analogue 1 + 2", SCARLETT, "Scarlett 2i2")],
        );
        assert_eq!(ids(&devices), ["wasapi:out+wasapi:in"]);
        let device = &devices[0];
        assert_eq!(device.name, "Speakers (Scarlett 2i2) + Analogue 1 + 2");
        assert_eq!((device.input_channels, device.output_channels), (4, 2));
        // The playback side's, untouched by the input's one rate.
        assert_eq!(device.sample_rates, [44_100, 48_000, 96_000]);
        assert_eq!(device.native_rate, Some(48_000));
        assert_eq!(device.buffer_frames, (480, 480));
        assert!(device.is_default);
    }

    #[test]
    fn test_join_keeps_hardware_apart_that_is_in_one_computer() {
        // A desktop PC: a monitor's speakers, a sound chip with two inputs, a laptop's own
        // microphones, and a capture card.
        let devices = join(
            vec![
                default(output(
                    "hdmi",
                    "Monitor",
                    COMPUTER,
                    "NVIDIA High Definition Audio",
                )),
                output("speakers", "Speakers", COMPUTER, "Realtek(R) Audio"),
            ],
            vec![
                input("mic", "Microphone", COMPUTER, "Realtek(R) Audio"),
                default(input("line", "Line In", COMPUTER, "Realtek(R) Audio")),
                input(
                    "array",
                    "Microphone Array",
                    COMPUTER,
                    "Intel(R) Smart Sound",
                ),
            ],
        );
        assert_eq!(
            ids(&devices),
            [
                "wasapi:hdmi",
                // The default input's first.
                "wasapi:speakers+wasapi:line",
                "wasapi:speakers+wasapi:mic",
                "wasapi:array",
            ]
        );
        assert_eq!(devices[1].name, "Speakers (Realtek(R) Audio) + Line In");
        // The default output, though it cannot record; never an input, or two entries.
        let defaults: Vec<bool> = devices.iter().map(|d| d.is_default).collect();
        assert_eq!(defaults, [true, false, false, false]);
        let array = &devices[3];
        assert_eq!((array.input_channels, array.output_channels), (4, 0));
        assert_eq!(array.sample_rates, [44_100]);
    }

    #[test]
    fn test_join_gives_an_entry_for_each_output_and_input_of_a_split_interface() {
        let unit =
            |make: fn(&str, &str, u128, &str) -> Endpoint, id: &str| make(id, id, SCARLETT, "18i8");
        let devices = join(
            vec![default(unit(output, "o12")), unit(output, "o34")],
            // In whatever order Windows lists them.
            vec![unit(input, "i34"), unit(input, "i12")],
        );
        assert_eq!(
            ids(&devices),
            [
                "wasapi:o12+wasapi:i12",
                "wasapi:o12+wasapi:i34",
                "wasapi:o34+wasapi:i12",
                "wasapi:o34+wasapi:i34",
            ]
        );
        assert_eq!(devices.iter().filter(|d| d.is_default).count(), 1);
        assert!(devices[0].is_default);
    }

    #[test]
    fn test_join_keeps_two_of_the_same_interface_apart() {
        // Windows numbers the second one's adapter, but the container alone must do.
        let devices = join(
            vec![
                output("a-out", "Speakers", SCARLETT, "Scarlett 2i2"),
                output("b-out", "Speakers", SCARLETT_2, "Scarlett 2i2"),
            ],
            vec![
                input("b-in", "In", SCARLETT_2, "Scarlett 2i2"),
                input("a-in", "In", SCARLETT, "Scarlett 2i2"),
            ],
        );
        assert_eq!(
            ids(&devices),
            ["wasapi:a-out+wasapi:a-in", "wasapi:b-out+wasapi:b-in"]
        );
    }

    #[test]
    fn test_join_never_pairs_what_windows_says_nothing_of() {
        let unknown = |mut endpoint: Endpoint| {
            endpoint.hardware = None;
            endpoint
        };
        let devices = join(
            vec![unknown(output("out", "Out", 1, "x"))],
            vec![unknown(input("in", "In", 1, "x"))],
        );
        assert_eq!(ids(&devices), ["wasapi:out", "wasapi:in"]);
        assert_eq!(devices[1].name, "In (x)");
        assert!(join(vec![], vec![]).is_empty());
    }

    #[test]
    fn test_find_saved_keeps_to_the_output_when_the_input_is_another() {
        let realtek = |make: fn(&str, &str, u128, &str) -> Endpoint, id: &str| {
            make(id, id, COMPUTER, "Realtek")
        };
        let listed = |inputs: &[&str]| {
            join(
                vec![realtek(output, "other"), realtek(output, "out")],
                inputs.iter().map(|id| realtek(input, id)).collect(),
            )
        };
        let find =
            |listed: &[DeviceInfo], saved: &str| find_saved(listed, saved).map(|d| d.id.0.clone());
        let both = listed(&["line", "mic"]);
        for saved in ["wasapi:out+wasapi:mic", "wasapi:out+wasapi:line"] {
            assert_eq!(find(&both, saved).as_deref(), Some(saved));
        }
        // Saved while the output had no input, or before inputs were offered.
        let first = "wasapi:out+wasapi:line";
        assert_eq!(find(&both, "wasapi:out").as_deref(), Some(first));
        // The microphone has been unplugged since, and then the other input too.
        let (line, none) = (listed(&["line"]), listed(&[]));
        let saved = "wasapi:out+wasapi:mic";
        assert_eq!(find(&line, saved).as_deref(), Some(first));
        assert_eq!(find(&none, saved).as_deref(), Some("wasapi:out"));
        assert_eq!(find(&both, "wasapi:gone+wasapi:mic"), None);
        assert_eq!(find(&both, ""), None);
    }

    #[test]
    fn test_sides_undoes_pair_id() {
        let (output, input) = (
            DeviceId("wasapi:{0}.{a}".into()),
            DeviceId("wasapi:{1}".into()),
        );
        let pair = pair_id(&output, &input);
        assert_eq!(sides(&pair.0), (output.0.as_str(), Some(input.0.as_str())));
        assert_eq!(sides(&output.0), (output.0.as_str(), None));
    }
}
