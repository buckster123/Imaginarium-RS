//! End-to-end integration test for `audio-clap` using a real in-process `clack-plugin`
//! synthesizer (`ForgeTestClapSynth`) implementing `PluginParams` + `PluginState` + audio rendering.

use std::collections::BTreeMap;
use std::ffi::CStr;
use std::fmt::Write as _;
use std::io::{Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};

use audio_clap::{descriptors_from_entry, inspect_entry_params, scan_clap_plugins, ClapSynthHost};
use audio_core::{ControlValue, UniversalSynth};
use clack_extensions::params::{
    ParamDisplayWriter, ParamInfo, ParamInfoFlags, ParamInfoWriter, PluginAudioProcessorParams,
    PluginMainThreadParams, PluginParams,
};
use clack_extensions::state::{PluginState, PluginStateImpl};
use clack_host::entry::PluginEntry;
use clack_plugin::events::spaces::CoreEventSpace;
use clack_plugin::events::Match;
use clack_plugin::prelude::*;
use clack_plugin::stream::{InputStream, OutputStream};
use clack_plugin::utils::Cookie;

const PARAM_CUTOFF_ID: u32 = 1;
const PARAM_GAIN_ID: u32 = 2;

struct AtomicF64(AtomicU64);

impl AtomicF64 {
    fn new(v: f64) -> Self {
        Self(AtomicU64::new(v.to_bits()))
    }
    fn load(&self) -> f64 {
        f64::from_bits(self.0.load(Ordering::Relaxed))
    }
    fn store(&self, v: f64) {
        self.0.store(v.to_bits(), Ordering::Relaxed);
    }
}

struct TestSynthShared {
    cutoff_hz: AtomicF64,
    gain: AtomicF64,
}

impl<'a> PluginShared<'a> for TestSynthShared {}

struct TestSynthMainThread<'a> {
    shared: &'a TestSynthShared,
}

impl<'a> PluginMainThread<'a, TestSynthShared> for TestSynthMainThread<'a> {}

impl PluginMainThreadParams for TestSynthMainThread<'_> {
    fn count(&self) -> u32 {
        2
    }

    fn get_info(&self, param_index: u32, info: &mut ParamInfoWriter) {
        match param_index {
            0 => info.set(&ParamInfo {
                id: ClapId::new(PARAM_CUTOFF_ID),
                flags: ParamInfoFlags::IS_AUTOMATABLE,
                cookie: Cookie::empty(),
                name: b"Filter Cutoff",
                module: b"Filter",
                min_value: 100.0,
                max_value: 12_000.0,
                default_value: 2_400.0,
            }),
            1 => info.set(&ParamInfo {
                id: ClapId::new(PARAM_GAIN_ID),
                flags: ParamInfoFlags::IS_AUTOMATABLE,
                cookie: Cookie::empty(),
                name: b"Output Gain",
                module: b"Amp",
                min_value: 0.0,
                max_value: 1.0,
                default_value: 0.65,
            }),
            _ => {}
        }
    }

    fn get_value(&self, param_id: ClapId) -> Option<f64> {
        match param_id.get() {
            PARAM_CUTOFF_ID => Some(self.shared.cutoff_hz.load()),
            PARAM_GAIN_ID => Some(self.shared.gain.load()),
            _ => None,
        }
    }

    fn value_to_text(
        &self,
        param_id: ClapId,
        value: f64,
        writer: &mut ParamDisplayWriter,
    ) -> core::fmt::Result {
        match param_id.get() {
            PARAM_CUTOFF_ID => write!(writer, "{value:.1} Hz"),
            PARAM_GAIN_ID => write!(writer, "{:.0}%", value * 100.0),
            _ => Err(core::fmt::Error),
        }
    }

    fn text_to_value(&self, _param_id: ClapId, text: &CStr) -> Option<f64> {
        text.to_str().ok()?.trim().parse::<f64>().ok()
    }

    fn flush(
        &self,
        input_parameter_changes: &InputEvents,
        _output_parameter_changes: &mut OutputEvents,
    ) {
        for ev in input_parameter_changes {
            if let Some(CoreEventSpace::ParamValue(pv)) = ev.as_core_event() {
                if let Some(id) = pv.param_id() {
                    match id.get() {
                        PARAM_CUTOFF_ID => {
                            self.shared
                                .cutoff_hz
                                .store(pv.value().clamp(100.0, 12_000.0));
                        }
                        PARAM_GAIN_ID => {
                            self.shared.gain.store(pv.value().clamp(0.0, 1.0));
                        }
                        _ => {}
                    }
                }
            }
        }
    }
}

impl PluginStateImpl for TestSynthMainThread<'_> {
    fn save(&self, output: &mut OutputStream) -> Result<(), PluginError> {
        let mut bytes = [0u8; 16];
        bytes[0..8].copy_from_slice(&self.shared.cutoff_hz.load().to_le_bytes());
        bytes[8..16].copy_from_slice(&self.shared.gain.load().to_le_bytes());
        output
            .write_all(&bytes)
            .map_err(|_| PluginError::Message("state write failed"))
    }

    fn load(&self, input: &mut InputStream) -> Result<(), PluginError> {
        let mut bytes = [0u8; 16];
        input
            .read_exact(&mut bytes)
            .map_err(|_| PluginError::Message("state read failed"))?;
        let cutoff = f64::from_le_bytes(bytes[0..8].try_into().unwrap());
        let gain = f64::from_le_bytes(bytes[8..16].try_into().unwrap());
        self.shared.cutoff_hz.store(cutoff.clamp(100.0, 12_000.0));
        self.shared.gain.store(gain.clamp(0.0, 1.0));
        Ok(())
    }
}

struct TestSynthProcessor<'a> {
    shared: &'a TestSynthShared,
    sample_rate: f64,
    phase: f64,
    freq: f64,
    gate: bool,
    vel: f64,
    lp_state: f64,
}

impl<'a> PluginAudioProcessor<'a, TestSynthShared, TestSynthMainThread<'a>>
    for TestSynthProcessor<'a>
{
    fn activate(
        _host: HostAudioProcessorHandle<'a>,
        _main_thread: &TestSynthMainThread<'a>,
        shared: &'a TestSynthShared,
        audio_config: PluginAudioConfiguration,
    ) -> Result<Self, PluginError> {
        Ok(Self {
            shared,
            sample_rate: audio_config.sample_rate.max(8_000.0),
            phase: 0.0,
            freq: 220.0,
            gate: false,
            vel: 0.0,
            lp_state: 0.0,
        })
    }

    fn process(
        &mut self,
        _process: Process,
        mut audio: Audio,
        events: Events,
    ) -> Result<ProcessStatus, PluginError> {
        for ev in events.input {
            if let Some(core) = ev.as_core_event() {
                match core {
                    CoreEventSpace::NoteOn(n) => {
                        if let Match::Specific(key) = n.key() {
                            self.freq = 440.0 * 2.0f64.powf((f64::from(key) - 69.0) / 12.0);
                            self.vel = n.velocity().clamp(0.0, 1.0);
                            self.gate = true;
                        }
                    }
                    CoreEventSpace::NoteOff(_) => {
                        self.gate = false;
                    }
                    CoreEventSpace::ParamValue(pv) => {
                        if let Some(id) = pv.param_id() {
                            match id.get() {
                                PARAM_CUTOFF_ID => {
                                    self.shared
                                        .cutoff_hz
                                        .store(pv.value().clamp(100.0, 12_000.0));
                                }
                                PARAM_GAIN_ID => {
                                    self.shared.gain.store(pv.value().clamp(0.0, 1.0));
                                }
                                _ => {}
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        let cutoff = self.shared.cutoff_hz.load();
        let gain = self.shared.gain.load();
        let alpha = (2.0 * std::f64::consts::PI * cutoff / self.sample_rate).clamp(0.005, 0.99);

        if let Some(mut port) = audio.output_port(0) {
            if let Ok(mut chs) = port.channels() {
                if let Some(f32_chs) = chs.as_f32_mut() {
                    let mut ch_iter = f32_chs.iter_mut();
                    if let (Some(l_buf), Some(r_buf)) = (ch_iter.next(), ch_iter.next()) {
                        let n = l_buf.len().min(r_buf.len());
                        for i in 0..n {
                            let raw = if self.gate {
                                let saw = 2.0 * self.phase - 1.0;
                                let sine = (2.0 * std::f64::consts::PI * self.phase).sin();
                                self.phase = (self.phase + self.freq / self.sample_rate) % 1.0;
                                (0.65 * saw + 0.35 * sine) * self.vel
                            } else {
                                0.0
                            };
                            self.lp_state += alpha * (raw - self.lp_state);
                            let s = (self.lp_state * gain) as f32;
                            l_buf[i] = s;
                            r_buf[i] = s * 0.95;
                        }
                    }
                }
            }
        }
        Ok(ProcessStatus::Continue)
    }
}

impl PluginAudioProcessorParams for TestSynthProcessor<'_> {
    fn flush(
        &mut self,
        input_parameter_changes: &InputEvents,
        _output_parameter_changes: &mut OutputEvents,
    ) {
        for ev in input_parameter_changes {
            if let Some(CoreEventSpace::ParamValue(pv)) = ev.as_core_event() {
                if let Some(id) = pv.param_id() {
                    match id.get() {
                        PARAM_CUTOFF_ID => {
                            self.shared
                                .cutoff_hz
                                .store(pv.value().clamp(100.0, 12_000.0));
                        }
                        PARAM_GAIN_ID => {
                            self.shared.gain.store(pv.value().clamp(0.0, 1.0));
                        }
                        _ => {}
                    }
                }
            }
        }
    }
}

struct ForgeTestClapSynth;

impl Plugin for ForgeTestClapSynth {
    type AudioProcessor<'a> = TestSynthProcessor<'a>;
    type Shared<'a> = TestSynthShared;
    type MainThread<'a> = TestSynthMainThread<'a>;

    fn declare_extensions(
        builder: &mut PluginExtensions<Self>,
        _shared: Option<&Self::Shared<'_>>,
    ) {
        builder.register::<PluginParams>();
        builder.register::<PluginState>();
    }
}

impl DefaultPluginFactory for ForgeTestClapSynth {
    fn get_descriptor() -> PluginDescriptor {
        use clack_plugin::plugin::features::*;
        PluginDescriptor::new("io.imaginarium.test-clap-synth", "Forge Test CLAP Synth")
            .with_vendor("Imaginarium-RS")
            .with_version("0.1.0")
            .with_description("In-process test CLAP synthesizer for Phase 5 host verification")
            .with_features([INSTRUMENT, SYNTHESIZER, STEREO])
    }

    fn new_shared(_host: HostSharedHandle<'_>) -> Result<Self::Shared<'_>, PluginError> {
        Ok(TestSynthShared {
            cutoff_hz: AtomicF64::new(2_400.0),
            gain: AtomicF64::new(0.65),
        })
    }

    fn new_main_thread<'a>(
        _host: HostMainThreadHandle<'a>,
        shared: &'a Self::Shared<'a>,
    ) -> Result<Self::MainThread<'a>, PluginError> {
        Ok(TestSynthMainThread { shared })
    }
}

type TestClapEntry = SinglePluginEntry<ForgeTestClapSynth>;

fn rms(buf: &[f32]) -> f32 {
    let sq: f64 = buf.iter().map(|&x| f64::from(x) * f64::from(x)).sum();
    (sq / buf.len().max(1) as f64).sqrt() as f32
}

#[test]
fn clap_host_full_lifecycle_introspect_automate_render_and_state_roundtrip() {
    // 1. Load real in-process CLAP plugin entry via clack-host's load_from_clack
    let entry = PluginEntry::load_from_clack::<TestClapEntry>(c"/virtual/forge-test.clap")
        .expect("load_from_clack");

    // 2. Verify descriptor discovery
    let descs = descriptors_from_entry(&entry, "/virtual/forge-test.clap");
    assert_eq!(descs.len(), 1);
    assert_eq!(descs[0].plugin_id, "io.imaginarium.test-clap-synth");
    assert_eq!(descs[0].name, "Forge Test CLAP Synth");

    // 3. Verify JSON parameter schema introspection & auto-generated InstrumentManifest
    let inspected = inspect_entry_params(
        &entry,
        "/virtual/forge-test.clap",
        "io.imaginarium.test-clap-synth",
    )
    .expect("inspect_entry_params");
    assert!(inspected.has_params);
    assert!(inspected.has_state);
    assert_eq!(inspected.params.len(), 2);
    assert_eq!(inspected.params[0].slug, "filter_cutoff");
    assert_eq!(
        inspected.params[0].formatted_default.as_deref(),
        Some("2400.0 Hz")
    );
    assert_eq!(inspected.params[1].slug, "output_gain");
    assert_eq!(inspected.manifest.controls.len(), 2);

    // 4. Instantiate ClapSynthHost (implements UniversalSynth) and render with parameter automation
    let mut host = ClapSynthHost::from_entry(
        entry,
        "/virtual/forge-test.clap",
        "io.imaginarium.test-clap-synth",
        None,
        &BTreeMap::new(),
    )
    .expect("ClapSynthHost::from_entry");

    assert!(host.set_param("output_gain", &ControlValue::Float { value: 0.25 }));
    assert!(host.set_param("filter_cutoff", &ControlValue::Float { value: 800.0 }));
    host.note_on(48, 0.9, 1);

    let mut l_quiet = vec![0.0f32; 512];
    let mut r_quiet = vec![0.0f32; 512];
    host.process_block(48_000, &mut l_quiet, &mut r_quiet);
    let rms_quiet = rms(&l_quiet);
    assert!(
        rms_quiet > 0.01,
        "expected audible CLAP output, got rms={rms_quiet}"
    );
    assert!(l_quiet.iter().all(|s| s.is_finite()));

    // Automate louder gain + brighter cutoff via discovered JSON slugs
    assert!(host.set_param("output_gain", &ControlValue::Float { value: 0.92 }));
    assert!(host.set_param("filter_cutoff", &ControlValue::Float { value: 9_500.0 }));
    let mut l_loud = vec![0.0f32; 512];
    let mut r_loud = vec![0.0f32; 512];
    host.process_block(48_000, &mut l_loud, &mut r_loud);
    let rms_loud = rms(&l_loud);
    assert!(
        rms_loud > rms_quiet * 2.5,
        "expected automated gain+cutoff increase to raise RMS significantly: quiet={rms_quiet}, loud={rms_loud}"
    );
    assert!(host.read_probe("output_rms").unwrap()[0] > 0.05);

    // 5. Save opaque CLAP PluginState to base64 and restore into a fresh host instance
    let saved_b64 = host.save_state_b64().expect("save_state_b64");
    assert!(!saved_b64.is_empty());

    let entry2 = PluginEntry::load_from_clack::<TestClapEntry>(c"/virtual/forge-test.clap")
        .expect("load_from_clack #2");
    let host2 = ClapSynthHost::from_entry(
        entry2,
        "/virtual/forge-test.clap",
        "io.imaginarium.test-clap-synth",
        Some(&saved_b64),
        &BTreeMap::new(),
    )
    .expect("ClapSynthHost restore");

    let restored_cutoff = host2.get_param_value("filter_cutoff").expect("cutoff");
    let restored_gain = host2.get_param_value("output_gain").expect("gain");
    assert!((restored_cutoff - 9_500.0).abs() < 1e-6);
    assert!((restored_gain - 0.92).abs() < 1e-6);
}

#[test]
fn clap_scanner_handles_empty_directory_cleanly() {
    let dir = tempfile::tempdir().expect("tempdir");
    let report = scan_clap_plugins(&[dir.path().to_path_buf()]);
    assert_eq!(report.searched_dirs.len(), 1);
    assert!(report.plugins.is_empty());
    assert!(report.errors.is_empty());
}

#[test]
fn milestone5_vst3_tuid_pagination_search_and_crash_isolated_sandbox_gate() {
    use std::path::Path;
    use std::time::Duration;

    use audio_clap::{
        filter_and_paginate_params, hex_to_tuid, run_sandboxed_worker_cmd, scan_external_plugins,
        tuid_to_hex, ExternalParamInfo, PluginFormat,
    };

    // 1. VST3 TUID 16-byte <-> 32-hex round-trip & format detection
    let raw_tuid = [
        0x12u8 as i8,
        0x34,
        0x56,
        0x78,
        0x9au8 as i8,
        0xbcu8 as i8,
        0xdeu8 as i8,
        0xf0u8 as i8,
        0x01,
        0x23,
        0x45,
        0x67,
        0x89u8 as i8,
        0xabu8 as i8,
        0xcdu8 as i8,
        0xefu8 as i8,
    ];
    let hex = tuid_to_hex(&raw_tuid);
    assert_eq!(hex, "123456789abcdef00123456789abcdef");
    assert_eq!(hex_to_tuid(&hex).unwrap(), raw_tuid);
    assert_eq!(
        PluginFormat::from_path(Path::new("/usr/lib/vst3/Vital.vst3")),
        PluginFormat::Vst3
    );
    assert_eq!(
        PluginFormat::from_path(Path::new("/usr/lib/clap/SurgeXT.clap")),
        PluginFormat::Clap
    );

    // 2. Compact 27B-friendly pagination + pipe-separated search filter across a 1,200-param plugin
    let mut big_params = Vec::with_capacity(1200);
    for i in 0..1200 {
        let name = if i % 100 == 0 {
            format!("Filter {i} Cutoff")
        } else if i % 100 == 1 {
            format!("Reverb {i} Decay")
        } else {
            format!("Oscillator Param {i}")
        };
        big_params.push(ExternalParamInfo {
            id: i.to_string(),
            name,
            module: "Synth".into(),
            min: 0.0,
            max: 1.0,
            default: 0.5,
            current: 0.5,
            is_read_only: false,
        });
    }
    let (total, matched, page) =
        filter_and_paginate_params(big_params, Some("cutoff|reverb"), 5, 10);
    assert_eq!(total, 1200);
    assert_eq!(matched, 24);
    assert_eq!(page.len(), 10);
    assert!(page.iter().all(|p| {
        let low = p.name.to_ascii_lowercase();
        low.contains("cutoff") || low.contains("reverb")
    }));

    // 3. Unified scanner handles empty dir cleanly for both CLAP & VST3
    let dir = tempfile::tempdir().unwrap();
    let rep = scan_external_plugins(&[dir.path().to_path_buf()], None, None);
    assert!(!rep.searched_dirs.is_empty());

    // 4. Crash-isolated subprocess sandbox survival test (SIGSEGV + wall-clock timeout)!
    #[cfg(unix)]
    {
        let crash_res = run_sandboxed_worker_cmd(
            Path::new("/bin/sh"),
            &["-c", "kill -SEGV $$"],
            Duration::from_secs(3),
        );
        assert!(
            crash_res.is_err(),
            "SIGSEGV worker must return error safely"
        );
        let err_msg = crash_res.unwrap_err().to_string();
        assert!(
            err_msg.contains("signal 11")
                || err_msg.contains("crashed")
                || err_msg.contains("exited"),
            "unexpected crash error message: {err_msg}"
        );

        let timeout_res = run_sandboxed_worker_cmd(
            Path::new("/bin/sh"),
            &["-c", "sleep 5"],
            Duration::from_millis(180),
        );
        assert!(timeout_res.is_err(), "hung worker must time out cleanly");
        assert!(timeout_res.unwrap_err().to_string().contains("timed out"));
    }
}
