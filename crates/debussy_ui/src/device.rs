//! Recovering from a lost audio device: the engine is rebuilt from the project and its
//! real-time side handed to the device layer (`docs/architecture/user-interface.md` "Files and
//! devices", ADR-0081). And saying when the system converts the project's rate for the device in use
//! (ADR-0202).

use audio_engine::Engine;
use engine_bridge::Bridge;

use crate::app::App;

/// A sample rate for display, such as `44.1 kHz`.
pub(crate) fn kilohertz(rate: u32) -> String {
    format!("{} kHz", f64::from(rate) / 1000.0)
}

impl App {
    /// What to say if the system converts the project's audio for the device in use.
    pub(crate) fn conversion_notice(&self) -> Option<String> {
        let device = self.current_device()?;
        Some(format!(
            "{} runs at {}: the system converts this project's {} for it.",
            device.name,
            kilohertz(device.converts_to?),
            kilohertz(self.sample_rate())
        ))
    }

    /// Rebuilds the engine after its device was lost, keeping the playhead, mono listening, the
    /// click, the armed tracks and a recording pass in progress, and runs it on the device with `device`'s
    /// id, or with `None` on the remembered device if present, else the default output.
    pub(crate) fn recover_audio(&mut self, device: Option<&str>) {
        let config = *self.bridge.graph().config();
        let samples = self.bridge.samples().same_directory();
        let rebuilt = Bridge::new(self.session.state(), config, samples)
            .map_err(|e| e.to_string())
            .and_then(|(bridge, runner)| {
                let output = bridge.output().ok_or("the project has no output")?;
                let (engine, processor) =
                    Engine::new(runner, output, config.sample_rate).map_err(|e| e.to_string())?;
                Ok((bridge, engine, processor))
            });
        let (bridge, engine, processor) = match rebuilt {
            Ok(rebuilt) => rebuilt,
            Err(message) => {
                self.status = Some(format!("The audio engine could not be rebuilt: {message}"));
                return;
            }
        };
        self.keep_take_info();
        engine.set_mono(self.engine.mono());
        engine.set_click_on(self.engine.click_on());
        engine.set_click_level(self.click.preferences.level_db);
        let playhead = self.engine.playhead();
        self.bridge = bridge;
        self.engine = engine;
        self.click.resend();
        self.sync_click();
        // The lost processor held the track feeds; play loads new ones.
        self.loaded = None;
        let result = self.engine.locate(playhead, self.services.streams());
        self.report(result.map_err(|e| e.to_string()));
        if let Err(message) = self.services.adopt_engine(processor, device) {
            self.status = Some(message);
        }
        // The lost processor held the MIDI inputs and outputs too.
        self.forget_midi_inputs();
        self.forget_midi_outs();
        if !self.arming.is_empty() {
            self.sync_arming();
        }
        self.refresh_devices();
        self.inputs = self.services.input_channels();
    }
}
