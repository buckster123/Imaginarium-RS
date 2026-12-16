//! Milestone 5 Pure-Rust MIT VST 3.8.0+ COM Host (`vst3 = "0.3.0"` + `libloading`).
//!
//! Zero copyleft (MIT / Apache-2.0 / ISC). Implements:
//! - Standard OS `.vst3` directory scanner (`~/.vst3`, `/usr/lib/vst3`, `/usr/local/lib/vst3`, `$VST3_PATH`)
//! - Linux `.vst3/Contents/<arch>-linux/*.so` bundle resolver + `ModuleEntry`/`GetPluginFactory` loader
//! - Full COM lifecycle: `IPluginFactory`, `IComponent`, `IAudioProcessor`, `IEditController`
//!   (both single-component and split-component architectures!)
//! - `IBStream` memory stream for base64 `state_b64` save/restore
//! - `IEventList` (NoteOn/NoteOff) & `IParameterChanges` / `IParamValueQueue` automation
//! - `UniversalSynth` AND `TrackFx` implementations on `Vst3PluginHost`.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ffi::{c_void, CStr};
use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context, Result};
use audio_core::{
    ControlSpec, ControlValue, InstrumentManifest, TrackFx, UniversalSynth, BLOCK_SIZE,
    CANONICAL_SAMPLE_RATE,
};
use base64::Engine;
use libloading::Library;
use serde::{Deserialize, Serialize};
use vst3::Steinberg::Vst::{
    AudioBusBuffers, AudioBusBuffers__type0, BusDirections_, Event, Event_, Event__type0,
    IAudioProcessor, IAudioProcessorTrait, IComponent, IComponentTrait, IEditController,
    IEditControllerTrait, IEventList, IEventListTrait, IHostApplication, IHostApplicationTrait,
    IParamValueQueue, IParamValueQueueTrait, IParameterChanges, IParameterChangesTrait,
    MediaTypes_, NoteOffEvent, NoteOnEvent, ParamID, ParamValue, ParameterInfo, ParameterInfo_,
    ProcessData, ProcessModes_, ProcessSetup, String128, SymbolicSampleSizes_,
};
use vst3::Steinberg::{
    char8, int32, int64, kInvalidArgument, kNoInterface, kResultFalse, kResultOk, tresult,
    IBStream, IBStreamTrait, IPluginBaseTrait, IPluginFactory, IPluginFactoryTrait, PClassInfo,
    PFactoryInfo, TUID,
};
use vst3::{Class, ComPtr, ComWrapper, Interface};

/// Metadata descriptor for a discovered VST3 Audio Module Class.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Vst3PluginInfo {
    pub path: String,
    /// 32-char lowercase hex string encoding the 16-byte VST3 `TUID`.
    pub id: String,
    pub name: String,
    pub vendor: String,
    pub category: String,
}

/// Introspected VST3 parameter metadata.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Vst3ParamInfo {
    pub id: u32,
    pub name: String,
    pub units: String,
    pub default_value: f64,
    pub current_value: f64,
    pub step_count: i32,
    pub is_read_only: bool,
}

/// Result of introspecting a VST3 plugin's parameters & manifest.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Vst3InspectResult {
    pub path: String,
    pub plugin_id: String,
    pub name: String,
    pub params: Vec<Vst3ParamInfo>,
    pub manifest: InstrumentManifest,
    pub state_b64: Option<String>,
}

/// Default OS search paths for `.vst3` bundles.
pub fn default_vst3_search_paths() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(env_paths) = std::env::var("VST3_PATH") {
        let sep = if cfg!(windows) { ';' } else { ':' };
        for p in env_paths.split(sep).filter(|s| !s.trim().is_empty()) {
            dirs.push(PathBuf::from(p.trim()));
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        dirs.push(PathBuf::from(home).join(".vst3"));
    }
    #[cfg(target_os = "linux")]
    {
        dirs.push(PathBuf::from("/usr/lib/vst3"));
        dirs.push(PathBuf::from("/usr/local/lib/vst3"));
    }
    #[cfg(target_os = "macos")]
    {
        dirs.push(PathBuf::from("/Library/Audio/Plug-Ins/VST3"));
    }
    dirs
}

/// Discover `.vst3` bundles (directories or files ending in `.vst3`) across search paths.
pub fn discover_vst3_bundles(extra_dirs: &[PathBuf]) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut dirs = default_vst3_search_paths();
    dirs.extend(extra_dirs.iter().cloned());
    dirs.sort();
    dirs.dedup();

    let mut bundles = Vec::new();
    for dir in &dirs {
        if !dir.is_dir() {
            continue;
        }
        collect_vst3_recursive(dir, 0, &mut bundles);
    }
    bundles.sort();
    bundles.dedup();
    (dirs, bundles)
}

fn collect_vst3_recursive(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > 4 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("vst3"))
            .unwrap_or(false)
        {
            out.push(p);
        } else if p.is_dir() {
            collect_vst3_recursive(&p, depth + 1, out);
        }
    }
}

/// Resolve the loadable native shared library inside a `.vst3` bundle directory (or direct file).
pub fn resolve_vst3_binary(bundle_path: &Path) -> Result<PathBuf> {
    if bundle_path.is_file() {
        return Ok(bundle_path.to_path_buf());
    }
    if !bundle_path.is_dir() {
        return Err(anyhow!(
            "VST3 path does not exist: {}",
            bundle_path.display()
        ));
    }
    #[cfg(target_os = "linux")]
    {
        let arch = match std::env::consts::ARCH {
            "x86_64" => "x86_64-linux",
            "aarch64" => "aarch64-linux",
            other => other,
        };
        let contents_arch = bundle_path.join("Contents").join(arch);
        if contents_arch.is_dir() {
            if let Ok(rd) = std::fs::read_dir(&contents_arch) {
                for e in rd.flatten() {
                    let p = e.path();
                    if p.extension().and_then(|x| x.to_str()) == Some("so") {
                        return Ok(p);
                    }
                }
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        let macos = bundle_path.join("Contents").join("MacOS");
        if macos.is_dir() {
            if let Ok(rd) = std::fs::read_dir(&macos) {
                for e in rd.flatten() {
                    if e.path().is_file() {
                        return Ok(e.path());
                    }
                }
            }
        }
    }
    Err(anyhow!(
        "no compatible native binary found inside VST3 bundle '{}'",
        bundle_path.display()
    ))
}

/// Format a 16-byte VST3 `TUID` as 32 lowercase hex characters.
pub fn tuid_to_hex(tuid: &TUID) -> String {
    let mut s = String::with_capacity(32);
    for &b in tuid {
        use std::fmt::Write;
        let _ = write!(&mut s, "{:02x}", b as u8);
    }
    s
}

/// Parse a 32-char hex string back into a 16-byte VST3 `TUID`.
pub fn hex_to_tuid(hex: &str) -> Result<TUID> {
    let clean: String = hex.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if clean.len() != 32 {
        return Err(anyhow!(
            "invalid VST3 TUID hex '{hex}' (expected 32 hex chars)"
        ));
    }
    let mut out: TUID = [0; 16];
    for i in 0..16 {
        let byte = u8::from_str_radix(&clean[i * 2..i * 2 + 2], 16)
            .with_context(|| format!("invalid hex byte at {i}"))?;
        out[i] = byte as char8;
    }
    Ok(out)
}

fn c_char8_to_string(buf: &[char8]) -> String {
    let bytes: Vec<u8> = buf
        .iter()
        .take_while(|&&c| c != 0)
        .map(|&c| c as u8)
        .collect();
    String::from_utf8_lossy(&bytes).trim().to_string()
}

fn utf16_to_string(buf: &[u16]) -> String {
    let slice: Vec<u16> = buf.iter().copied().take_while(|&c| c != 0).collect();
    String::from_utf16_lossy(&slice).trim().to_string()
}

fn write_utf16(dst: &mut String128, s: &str) {
    dst.fill(0);
    for (i, ch) in s.encode_utf16().take(dst.len() - 1).enumerate() {
        dst[i] = ch as _;
    }
}

// ---------------------------------------------------------------------------
// COM Host Objects (`IHostApplication`, `IBStream`, `IEventList`, `IParameterChanges`)
// ---------------------------------------------------------------------------

struct HostAppImpl;

impl Class for HostAppImpl {
    type Interfaces = (IHostApplication,);
}

impl IHostApplicationTrait for HostAppImpl {
    unsafe fn getName(&self, name: *mut String128) -> tresult {
        if !name.is_null() {
            write_utf16(&mut *name, "Imaginarium Audio Forge");
        }
        kResultOk
    }

    unsafe fn createInstance(
        &self,
        _cid: *mut TUID,
        _iid: *mut TUID,
        obj: *mut *mut c_void,
    ) -> tresult {
        if !obj.is_null() {
            *obj = std::ptr::null_mut();
        }
        kNoInterface
    }
}

struct MemoryStreamImpl {
    data: RefCell<Vec<u8>>,
    pos: RefCell<usize>,
}

impl MemoryStreamImpl {
    fn new(initial: Vec<u8>) -> Self {
        Self {
            data: RefCell::new(initial),
            pos: RefCell::new(0),
        }
    }

    fn take_bytes(&self) -> Vec<u8> {
        self.data.borrow().clone()
    }
}

impl Class for MemoryStreamImpl {
    type Interfaces = (IBStream,);
}

impl IBStreamTrait for MemoryStreamImpl {
    unsafe fn read(
        &self,
        buffer: *mut c_void,
        num_bytes: int32,
        num_bytes_read: *mut int32,
    ) -> tresult {
        if buffer.is_null() || num_bytes < 0 {
            return kInvalidArgument;
        }
        let data = self.data.borrow();
        let mut pos = self.pos.borrow_mut();
        let avail = data.len().saturating_sub(*pos);
        let to_read = (num_bytes as usize).min(avail);
        if to_read > 0 {
            std::ptr::copy_nonoverlapping(data.as_ptr().add(*pos), buffer as *mut u8, to_read);
            *pos += to_read;
        }
        if !num_bytes_read.is_null() {
            *num_bytes_read = to_read as int32;
        }
        kResultOk
    }

    unsafe fn write(
        &self,
        buffer: *mut c_void,
        num_bytes: int32,
        num_bytes_written: *mut int32,
    ) -> tresult {
        if buffer.is_null() || num_bytes < 0 {
            return kInvalidArgument;
        }
        let mut data = self.data.borrow_mut();
        let mut pos = self.pos.borrow_mut();
        let n = num_bytes as usize;
        let end = *pos + n;
        if end > data.len() {
            data.resize(end, 0);
        }
        if n > 0 {
            std::ptr::copy_nonoverlapping(buffer as *const u8, data.as_mut_ptr().add(*pos), n);
            *pos = end;
        }
        if !num_bytes_written.is_null() {
            *num_bytes_written = n as int32;
        }
        kResultOk
    }

    unsafe fn seek(&self, pos: int64, mode: int32, result: *mut int64) -> tresult {
        let len = self.data.borrow().len() as i64;
        let mut cur = self.pos.borrow_mut();
        let next = match mode {
            0 => pos,               // kIBSeekSet
            1 => *cur as i64 + pos, // kIBSeekCur
            2 => len + pos,         // kIBSeekEnd
            _ => return kInvalidArgument,
        };
        let clamped = next.clamp(0, len) as usize;
        *cur = clamped;
        if !result.is_null() {
            *result = clamped as i64;
        }
        kResultOk
    }

    unsafe fn tell(&self, pos: *mut int64) -> tresult {
        if !pos.is_null() {
            *pos = *self.pos.borrow() as i64;
        }
        kResultOk
    }
}

struct HostEventListImpl {
    events: RefCell<Vec<Event>>,
}

impl HostEventListImpl {
    fn new() -> Self {
        Self {
            events: RefCell::new(Vec::with_capacity(64)),
        }
    }

    fn clear(&self) {
        self.events.borrow_mut().clear();
    }

    fn push_note_on(&self, note: u8, velocity: f32) {
        let ev = Event {
            busIndex: 0,
            sampleOffset: 0,
            ppqPosition: 0.0,
            flags: 0,
            r#type: Event_::EventTypes_::kNoteOnEvent as u16,
            __field0: Event__type0 {
                noteOn: NoteOnEvent {
                    channel: 0,
                    pitch: i16::from(note),
                    tuning: 0.0,
                    velocity: velocity.clamp(0.0, 1.0),
                    length: 0,
                    noteId: i32::from(note),
                },
            },
        };
        self.events.borrow_mut().push(ev);
    }

    fn push_note_off(&self, note: u8) {
        let ev = Event {
            busIndex: 0,
            sampleOffset: 0,
            ppqPosition: 0.0,
            flags: 0,
            r#type: Event_::EventTypes_::kNoteOffEvent as u16,
            __field0: Event__type0 {
                noteOff: NoteOffEvent {
                    channel: 0,
                    pitch: i16::from(note),
                    velocity: 0.0,
                    noteId: i32::from(note),
                    tuning: 0.0,
                },
            },
        };
        self.events.borrow_mut().push(ev);
    }
}

impl Class for HostEventListImpl {
    type Interfaces = (IEventList,);
}

impl IEventListTrait for HostEventListImpl {
    unsafe fn getEventCount(&self) -> int32 {
        self.events.borrow().len() as int32
    }

    unsafe fn getEvent(&self, index: int32, e: *mut Event) -> tresult {
        let evs = self.events.borrow();
        if let Some(ev) = evs.get(index as usize) {
            if !e.is_null() {
                *e = *ev;
                return kResultOk;
            }
        }
        kInvalidArgument
    }

    unsafe fn addEvent(&self, e: *mut Event) -> tresult {
        if e.is_null() {
            return kInvalidArgument;
        }
        self.events.borrow_mut().push(*e);
        kResultOk
    }
}

struct HostParamQueueImpl {
    id: ParamID,
    points: RefCell<Vec<(int32, ParamValue)>>,
}

impl Class for HostParamQueueImpl {
    type Interfaces = (IParamValueQueue,);
}

impl IParamValueQueueTrait for HostParamQueueImpl {
    unsafe fn getParameterId(&self) -> ParamID {
        self.id
    }

    unsafe fn getPointCount(&self) -> int32 {
        self.points.borrow().len() as int32
    }

    unsafe fn getPoint(
        &self,
        index: int32,
        sample_offset: *mut int32,
        value: *mut ParamValue,
    ) -> tresult {
        let pts = self.points.borrow();
        if let Some(&(off, val)) = pts.get(index as usize) {
            if !sample_offset.is_null() {
                *sample_offset = off;
            }
            if !value.is_null() {
                *value = val;
            }
            return kResultOk;
        }
        kInvalidArgument
    }

    unsafe fn addPoint(
        &self,
        sample_offset: int32,
        value: ParamValue,
        index: *mut int32,
    ) -> tresult {
        let mut pts = self.points.borrow_mut();
        let idx = pts.len() as int32;
        pts.push((sample_offset, value));
        if !index.is_null() {
            *index = idx;
        }
        kResultOk
    }
}

struct HostParamChangesImpl {
    queues: RefCell<Vec<ComWrapper<HostParamQueueImpl>>>,
}

impl HostParamChangesImpl {
    fn new() -> Self {
        Self {
            queues: RefCell::new(Vec::new()),
        }
    }

    fn clear(&self) {
        self.queues.borrow_mut().clear();
    }

    fn push_param(&self, id: ParamID, value: ParamValue) {
        let q = ComWrapper::new(HostParamQueueImpl {
            id,
            points: RefCell::new(vec![(0, value.clamp(0.0, 1.0))]),
        });
        self.queues.borrow_mut().push(q);
    }
}

impl Class for HostParamChangesImpl {
    type Interfaces = (IParameterChanges,);
}

impl IParameterChangesTrait for HostParamChangesImpl {
    unsafe fn getParameterCount(&self) -> int32 {
        self.queues.borrow().len() as int32
    }

    unsafe fn getParameterData(&self, index: int32) -> *mut IParamValueQueue {
        let qs = self.queues.borrow();
        qs.get(index as usize)
            .and_then(|q| q.as_com_ref::<IParamValueQueue>())
            .map(|r| r.as_ptr())
            .unwrap_or(std::ptr::null_mut())
    }

    unsafe fn addParameterData(
        &self,
        id: *const ParamID,
        index: *mut int32,
    ) -> *mut IParamValueQueue {
        if id.is_null() {
            return std::ptr::null_mut();
        }
        let pid = *id;
        let mut qs = self.queues.borrow_mut();
        let idx = qs.len() as int32;
        let q = ComWrapper::new(HostParamQueueImpl {
            id: pid,
            points: RefCell::new(Vec::new()),
        });
        let ptr = q
            .as_com_ref::<IParamValueQueue>()
            .map(|r| r.as_ptr())
            .unwrap_or(std::ptr::null_mut());
        qs.push(q);
        if !index.is_null() {
            *index = idx;
        }
        ptr
    }
}

// ---------------------------------------------------------------------------
// Dynamic Library & Factory Wrapper (Safe Drop Order!)
// ---------------------------------------------------------------------------

struct LoadedVst3Module {
    factory: ComPtr<IPluginFactory>,
    #[cfg(target_os = "linux")]
    module_exit: Option<unsafe extern "C" fn() -> bool>,
    _lib: Library,
}

impl LoadedVst3Module {
    fn open(bundle_path: &Path) -> Result<Self> {
        let bin_path = resolve_vst3_binary(bundle_path)?;
        unsafe {
            let lib = Library::new(&bin_path)
                .with_context(|| format!("dlopen VST3 binary '{}'", bin_path.display()))?;

            #[cfg(target_os = "linux")]
            let module_exit = {
                if let Ok(entry) =
                    lib.get::<unsafe extern "C" fn(*mut c_void) -> bool>(b"ModuleEntry\0")
                {
                    let _ = entry(std::ptr::null_mut());
                }
                lib.get::<unsafe extern "C" fn() -> bool>(b"ModuleExit\0")
                    .ok()
                    .map(|sym| *sym)
            };

            let get_factory: libloading::Symbol<unsafe extern "C" fn() -> *mut IPluginFactory> =
                lib.get(b"GetPluginFactory\0").with_context(|| {
                    format!("missing GetPluginFactory in '{}'", bin_path.display())
                })?;
            let raw_factory = get_factory();
            let factory = ComPtr::from_raw(raw_factory)
                .ok_or_else(|| anyhow!("GetPluginFactory returned null"))?;

            Ok(Self {
                factory,
                #[cfg(target_os = "linux")]
                module_exit,
                _lib: lib,
            })
        }
    }
}

impl Drop for LoadedVst3Module {
    fn drop(&mut self) {
        // Note: `self.factory` drops right after `Drop::drop` finishes, BEFORE `_lib` drops,
        // because Rust drops struct fields in declaration order!
        #[cfg(target_os = "linux")]
        if let Some(exit_fn) = self.module_exit {
            unsafe {
                let _ = exit_fn();
            }
        }
    }
}

/// Probe a single `.vst3` bundle and enumerate all Audio Module Class descriptors inside it.
pub fn inspect_vst3_bundle_descriptors(bundle_path: &Path) -> Result<Vec<Vst3PluginInfo>> {
    let module = LoadedVst3Module::open(bundle_path)?;
    let mut out = Vec::new();
    unsafe {
        let mut finfo: PFactoryInfo = std::mem::zeroed();
        let vendor = if module.factory.getFactoryInfo(&mut finfo) == kResultOk {
            c_char8_to_string(&finfo.vendor)
        } else {
            String::new()
        };
        let count = module.factory.countClasses().max(0);
        for i in 0..count {
            let mut cinfo: PClassInfo = std::mem::zeroed();
            if module.factory.getClassInfo(i, &mut cinfo) != kResultOk {
                continue;
            }
            let cat = c_char8_to_string(&cinfo.category);
            if cat != "Audio Module Class" {
                continue;
            }
            out.push(Vst3PluginInfo {
                path: bundle_path.to_string_lossy().into_owned(),
                id: tuid_to_hex(&cinfo.cid),
                name: c_char8_to_string(&cinfo.name),
                vendor: vendor.clone(),
                category: cat,
            });
        }
    }
    Ok(out)
}

/// Introspect a VST3 plugin's parameters & `InstrumentManifest` without keeping it running.
pub fn inspect_vst3_plugin_params(
    bundle_path: &Path,
    plugin_id: &str,
) -> Result<Vst3InspectResult> {
    let host = Vst3PluginHost::from_file(bundle_path, plugin_id, None, &BTreeMap::new())?;
    let state_b64 = host.save_state_b64().ok();
    Ok(Vst3InspectResult {
        path: bundle_path.to_string_lossy().into_owned(),
        plugin_id: plugin_id.to_string(),
        name: host.name.clone(),
        params: host.params.clone(),
        manifest: host.manifest(),
        state_b64,
    })
}

/// Hosted VST3 Instrument / Effect instance implementing `UniversalSynth` and `TrackFx`.
///
/// Field declaration order guarantees COM objects are terminated & released BEFORE `_module` unloads!
pub struct Vst3PluginHost {
    name: String,
    plugin_id: String,
    params: Vec<Vst3ParamInfo>,
    param_id_by_name: BTreeMap<String, u32>,
    in_scratch_l: Vec<f32>,
    in_scratch_r: Vec<f32>,
    out_scratch_l: Vec<f32>,
    out_scratch_r: Vec<f32>,
    events: ComWrapper<HostEventListImpl>,
    param_changes: ComWrapper<HostParamChangesImpl>,
    _host_app: ComWrapper<HostAppImpl>,
    controller: Option<ComPtr<IEditController>>,
    split_controller: bool,
    processor: ComPtr<IAudioProcessor>,
    component: ComPtr<IComponent>,
    _module: LoadedVst3Module,
}

// SAFETY: Vst3PluginHost is owned exclusively by one render thread at a time (audio-core offline renderer).
unsafe impl Send for Vst3PluginHost {}

impl Vst3PluginHost {
    pub fn from_file(
        bundle_path: &Path,
        plugin_id: &str,
        state_b64: Option<&str>,
        initial_params: &BTreeMap<String, f64>,
    ) -> Result<Self> {
        let module = LoadedVst3Module::open(bundle_path)?;
        let target_cid = hex_to_tuid(plugin_id)?;

        // Find display name from class info
        let mut plugin_name = plugin_id.to_string();
        unsafe {
            let count = module.factory.countClasses().max(0);
            for i in 0..count {
                let mut cinfo: PClassInfo = std::mem::zeroed();
                if module.factory.getClassInfo(i, &mut cinfo) == kResultOk
                    && cinfo.cid == target_cid
                {
                    plugin_name = c_char8_to_string(&cinfo.name);
                    break;
                }
            }
        }

        let host_app = ComWrapper::new(HostAppImpl);
        let host_unknown = host_app
            .as_com_ref::<vst3::Steinberg::FUnknown>()
            .ok_or_else(|| anyhow!("failed to obtain FUnknown for HostApp"))?;

        // 1. Create IComponent
        let component: ComPtr<IComponent> = unsafe {
            let mut raw: *mut c_void = std::ptr::null_mut();
            let res = module.factory.createInstance(
                target_cid.as_ptr(),
                IComponent::IID.as_ptr() as *const char8,
                &mut raw,
            );
            if res != kResultOk || raw.is_null() {
                return Err(anyhow!(
                    "VST3 createInstance(IComponent) failed for '{plugin_id}' (code {res})"
                ));
            }
            ComPtr::from_raw(raw as *mut IComponent)
                .ok_or_else(|| anyhow!("null IComponent pointer"))?
        };

        unsafe {
            let res = component.initialize(host_unknown.as_ptr());
            if res != kResultOk {
                return Err(anyhow!("VST3 IComponent::initialize failed ({res})"));
            }
        }

        // 2. Obtain IAudioProcessor
        let processor = component
            .cast::<IAudioProcessor>()
            .ok_or_else(|| anyhow!("VST3 component does not implement IAudioProcessor"))?;

        // 3. Obtain IEditController (single-component OR split-component!)
        let (controller, split_controller) = if let Some(ctrl) = component.cast::<IEditController>()
        {
            (Some(ctrl), false)
        } else {
            let mut ctrl_cid: TUID = [0; 16];
            let got_cid = unsafe { component.getControllerClassId(&mut ctrl_cid) == kResultOk };
            if got_cid && ctrl_cid.iter().any(|&b| b != 0) {
                let ctrl_opt = unsafe {
                    let mut raw: *mut c_void = std::ptr::null_mut();
                    let res = module.factory.createInstance(
                        ctrl_cid.as_ptr(),
                        IEditController::IID.as_ptr() as *const char8,
                        &mut raw,
                    );
                    if res == kResultOk && !raw.is_null() {
                        ComPtr::from_raw(raw as *mut IEditController)
                    } else {
                        None
                    }
                };
                if let Some(ref c) = ctrl_opt {
                    unsafe {
                        let _ = c.initialize(host_unknown.as_ptr());
                    }
                }
                (ctrl_opt, true)
            } else {
                (None, false)
            }
        };

        // 4. Restore optional base64 component state
        if let Some(b64) = state_b64.filter(|s| !s.trim().is_empty()) {
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(b64.trim())
                .context("decode VST3 state_b64")?;
            let stream = ComWrapper::new(MemoryStreamImpl::new(bytes.clone()));
            if let Some(ib) = stream.as_com_ref::<IBStream>() {
                unsafe {
                    let _ = component.setState(ib.as_ptr());
                }
            }
            if let Some(ref ctrl) = controller {
                let stream2 = ComWrapper::new(MemoryStreamImpl::new(bytes));
                if let Some(ib2) = stream2.as_com_ref::<IBStream>() {
                    unsafe {
                        let _ = ctrl.setComponentState(ib2.as_ptr());
                    }
                }
            }
        }

        // 5. Introspect parameters from IEditController
        let mut params = Vec::new();
        let mut param_id_by_name = BTreeMap::new();
        if let Some(ref ctrl) = controller {
            unsafe {
                let count = ctrl.getParameterCount().max(0);
                for idx in 0..count {
                    let mut pinfo: ParameterInfo = std::mem::zeroed();
                    if ctrl.getParameterInfo(idx, &mut pinfo) != kResultOk {
                        continue;
                    }
                    let title = utf16_to_string(&pinfo.title);
                    let units = utf16_to_string(&pinfo.units);
                    let cur = ctrl.getParamNormalized(pinfo.id);
                    let is_ro = (pinfo.flags & ParameterInfo_::ParameterFlags_::kIsReadOnly) != 0;
                    param_id_by_name.insert(pinfo.id.to_string(), pinfo.id);
                    if !title.is_empty() {
                        param_id_by_name.insert(title.to_ascii_lowercase(), pinfo.id);
                    }
                    params.push(Vst3ParamInfo {
                        id: pinfo.id,
                        name: title,
                        units,
                        default_value: pinfo.defaultNormalizedValue,
                        current_value: cur,
                        step_count: pinfo.stepCount,
                        is_read_only: is_ro,
                    });
                }
            }
        }

        // 6. Setup audio processing & activate buses
        unsafe {
            let mut setup = ProcessSetup {
                processMode: ProcessModes_::kOffline as int32,
                symbolicSampleSize: SymbolicSampleSizes_::kSample32 as int32,
                maxSamplesPerBlock: BLOCK_SIZE as int32,
                sampleRate: f64::from(CANONICAL_SAMPLE_RATE),
            };
            let _ = processor.setupProcessing(&mut setup);

            let in_audio = component.getBusCount(
                MediaTypes_::kAudio as int32,
                BusDirections_::kInput as int32,
            );
            for b in 0..in_audio.max(0) {
                let _ = component.activateBus(
                    MediaTypes_::kAudio as int32,
                    BusDirections_::kInput as int32,
                    b,
                    1,
                );
            }
            let out_audio = component.getBusCount(
                MediaTypes_::kAudio as int32,
                BusDirections_::kOutput as int32,
            );
            for b in 0..out_audio.max(0) {
                let _ = component.activateBus(
                    MediaTypes_::kAudio as int32,
                    BusDirections_::kOutput as int32,
                    b,
                    1,
                );
            }
            let in_events = component.getBusCount(
                MediaTypes_::kEvent as int32,
                BusDirections_::kInput as int32,
            );
            for b in 0..in_events.max(0) {
                let _ = component.activateBus(
                    MediaTypes_::kEvent as int32,
                    BusDirections_::kInput as int32,
                    b,
                    1,
                );
            }
            let _ = component.setActive(1);
            let _ = processor.setProcessing(1);
        }

        let mut host = Self {
            name: plugin_name,
            plugin_id: plugin_id.to_string(),
            params,
            param_id_by_name,
            in_scratch_l: vec![0.0; BLOCK_SIZE],
            in_scratch_r: vec![0.0; BLOCK_SIZE],
            out_scratch_l: vec![0.0; BLOCK_SIZE],
            out_scratch_r: vec![0.0; BLOCK_SIZE],
            events: ComWrapper::new(HostEventListImpl::new()),
            param_changes: ComWrapper::new(HostParamChangesImpl::new()),
            _host_app: host_app,
            controller,
            split_controller,
            processor,
            component,
            _module: module,
        };

        for (k, &v) in initial_params {
            let _ = UniversalSynth::set_param(&mut host, k, &ControlValue::Float { value: v });
        }
        Ok(host)
    }

    /// Snapshot VST3 component state as base64 for checkpoint persistence.
    pub fn save_state_b64(&self) -> Result<String> {
        let stream = ComWrapper::new(MemoryStreamImpl::new(Vec::new()));
        let ib = stream
            .as_com_ref::<IBStream>()
            .ok_or_else(|| anyhow!("failed to obtain IBStream"))?;
        let res = unsafe { self.component.getState(ib.as_ptr()) };
        if res != kResultOk && res != kResultFalse {
            return Err(anyhow!("VST3 getState failed ({res})"));
        }
        let bytes = stream.take_bytes();
        Ok(base64::engine::general_purpose::STANDARD.encode(bytes))
    }

    fn resolve_param_id(&self, param_id: &str) -> Option<u32> {
        if let Ok(num) = param_id.trim().parse::<u32>() {
            return Some(num);
        }
        let low = param_id.trim().to_ascii_lowercase();
        self.param_id_by_name.get(&low).copied()
    }

    fn process_chunk_internal(
        &mut self,
        in_l: &[f32],
        in_r: &[f32],
        out_l: &mut [f32],
        out_r: &mut [f32],
    ) {
        let n = in_l.len().min(in_r.len()).min(out_l.len()).min(out_r.len());
        if n == 0 {
            return;
        }
        self.in_scratch_l[..n].copy_from_slice(&in_l[..n]);
        self.in_scratch_r[..n].copy_from_slice(&in_r[..n]);
        self.out_scratch_l[..n].fill(0.0);
        self.out_scratch_r[..n].fill(0.0);

        let mut in_ptrs = [
            self.in_scratch_l.as_mut_ptr(),
            self.in_scratch_r.as_mut_ptr(),
        ];
        let mut out_ptrs = [
            self.out_scratch_l.as_mut_ptr(),
            self.out_scratch_r.as_mut_ptr(),
        ];
        let mut in_bus = AudioBusBuffers {
            numChannels: 2,
            silenceFlags: 0,
            __field0: AudioBusBuffers__type0 {
                channelBuffers32: in_ptrs.as_mut_ptr(),
            },
        };
        let mut out_bus = AudioBusBuffers {
            numChannels: 2,
            silenceFlags: 0,
            __field0: AudioBusBuffers__type0 {
                channelBuffers32: out_ptrs.as_mut_ptr(),
            },
        };

        let in_events_ptr = self
            .events
            .as_com_ref::<IEventList>()
            .map(|r| r.as_ptr())
            .unwrap_or(std::ptr::null_mut());
        let in_params_ptr = self
            .param_changes
            .as_com_ref::<IParameterChanges>()
            .map(|r| r.as_ptr())
            .unwrap_or(std::ptr::null_mut());

        let mut data = ProcessData {
            processMode: ProcessModes_::kOffline as int32,
            symbolicSampleSize: SymbolicSampleSizes_::kSample32 as int32,
            numSamples: n as int32,
            numInputs: 1,
            numOutputs: 1,
            inputs: &mut in_bus,
            outputs: &mut out_bus,
            inputParameterChanges: in_params_ptr,
            outputParameterChanges: std::ptr::null_mut(),
            inputEvents: in_events_ptr,
            outputEvents: std::ptr::null_mut(),
            processContext: std::ptr::null_mut(),
        };

        unsafe {
            let _ = self.processor.process(&mut data);
        }
        self.events.clear();
        self.param_changes.clear();

        for i in 0..n {
            let l = self.out_scratch_l[i];
            let r = self.out_scratch_r[i];
            out_l[i] = if l.is_finite() { l } else { 0.0 };
            out_r[i] = if r.is_finite() { r } else { 0.0 };
        }
    }
}

impl Drop for Vst3PluginHost {
    fn drop(&mut self) {
        unsafe {
            let _ = self.processor.setProcessing(0);
            let _ = self.component.setActive(0);
            if self.split_controller {
                if let Some(ref ctrl) = self.controller {
                    let _ = ctrl.terminate();
                }
            }
            let _ = self.component.terminate();
        }
    }
}

impl UniversalSynth for Vst3PluginHost {
    fn manifest(&self) -> InstrumentManifest {
        InstrumentManifest {
            id: self.plugin_id.clone(),
            display_name: self.name.clone(),
            category: "vst3_plugin".into(),
            max_polyphony: 16,
            controls: self
                .params
                .iter()
                .map(|p| ControlSpec {
                    id: p.id.to_string(),
                    label: p.name.clone(),
                    group: "VST3".into(),
                    default: ControlValue::Float {
                        value: p.default_value,
                    },
                    min: Some(0.0),
                    max: Some(1.0),
                    unit: if p.units.is_empty() {
                        None
                    } else {
                        Some(p.units.clone())
                    },
                    variants: vec![],
                })
                .collect(),
            macros: vec![],
            probes: vec![],
        }
    }

    fn note_on(&mut self, note: u8, velocity: f32, _seed: u64) {
        self.events.push_note_on(note, velocity);
    }

    fn note_off(&mut self, note: u8) {
        self.events.push_note_off(note);
    }

    fn set_param(&mut self, param_id: &str, value: &ControlValue) -> bool {
        let Some(v) = value.as_f64() else {
            return false;
        };
        if !v.is_finite() {
            return false;
        }
        let Some(pid) = self.resolve_param_id(param_id) else {
            return false;
        };
        let norm = v.clamp(0.0, 1.0);
        self.param_changes.push_param(pid, norm);
        if let Some(ref ctrl) = self.controller {
            unsafe {
                let _ = ctrl.setParamNormalized(pid, norm);
            }
        }
        true
    }

    fn process_block(&mut self, _sample_rate: u32, out_l: &mut [f32], out_r: &mut [f32]) {
        let total = out_l.len().min(out_r.len());
        let zeros = [0.0f32; BLOCK_SIZE];
        let mut pos = 0usize;
        while pos < total {
            let chunk = BLOCK_SIZE.min(total - pos);
            self.process_chunk_internal(
                &zeros[..chunk],
                &zeros[..chunk],
                &mut out_l[pos..pos + chunk],
                &mut out_r[pos..pos + chunk],
            );
            pos += chunk;
        }
    }

    fn reset(&mut self) {
        self.events.clear();
        self.param_changes.clear();
    }
}

impl TrackFx for Vst3PluginHost {
    fn process_in_place(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        _sidechain: Option<(&[f32], &[f32])>,
    ) {
        let total = left.len().min(right.len());
        let mut tmp_l = [0.0f32; BLOCK_SIZE];
        let mut tmp_r = [0.0f32; BLOCK_SIZE];
        let mut pos = 0usize;
        while pos < total {
            let chunk = BLOCK_SIZE.min(total - pos);
            tmp_l[..chunk].copy_from_slice(&left[pos..pos + chunk]);
            tmp_r[..chunk].copy_from_slice(&right[pos..pos + chunk]);
            self.process_chunk_internal(
                &tmp_l[..chunk],
                &tmp_r[..chunk],
                &mut left[pos..pos + chunk],
                &mut right[pos..pos + chunk],
            );
            pos += chunk;
        }
    }

    fn set_param(&mut self, param_id: &str, value: f64) -> bool {
        <Self as UniversalSynth>::set_param(self, param_id, &ControlValue::Float { value })
    }
}

/// Silence unused import warning when CStr isn't directly needed on some targets.
#[allow(dead_code)]
fn _cstr_helper(p: *const i8) -> String {
    if p.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(p).to_string_lossy().into_owned() }
}
