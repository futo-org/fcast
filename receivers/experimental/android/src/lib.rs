use jni::objects::JByteBuffer;
use parking_lot::Mutex;
use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    path::Path,
    sync::LazyLock,
};

use rcore::{
    message::Mdns,
    slint,
    tracing::{error, warn},
};

use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

// The activity's JNI up-calls (network callback, NSD name) start firing
// before android_main runs, so the sender must exist from the first touch
// and early events wait in the channel until rcore::run drains them.
#[allow(clippy::type_complexity)]
static EVENT_CHANNEL: LazyLock<(
    UnboundedSender<rcore::message::Message>,
    Mutex<Option<UnboundedReceiver<rcore::message::Message>>>,
)> = LazyLock::new(|| {
    let (tx, rx) = unbounded_channel();
    (tx, Mutex::new(Some(rx)))
});

/// Once per process, whichever comes first of the core start and a UI.
fn init_logging(settings: &rcore::Settings) {
    log_panics::init();
    // Info unless configured: every debug! line is a logcat write.
    let level = match settings.log_level() {
        Some(level) => log_filter(level),
        None => log::LevelFilter::Info,
    };
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(level)
            .with_filter(
                android_logger::FilterBuilder::new()
                    .filter_level(level)
                    .filter_module("tracing_gstreamer::callsite", log::LevelFilter::Off)
                    .build(),
            ),
    );
}

/// The wgpu backend dodvg renders on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Renderer {
    Vulkan,
    Gles,
}

/// The renderer probe, in the files dir: `pending <version>` from the choice
/// of Vulkan until its first frame, then `ok <version>`, or `gles <version>`
/// once a launch died on it.
const RENDERER_PROBE: &str = "renderer-probe";

/// The installed build's versionCode, from Java at the core's start. The probe
/// is keyed by it: the crate version changes only when someone bumps it, so a
/// record keyed by that outlived every update built at the same version.
static VERSION_CODE: std::sync::OnceLock<i64> = std::sync::OnceLock::new();

/// What a probe record is keyed by. The crate version only until Java has
/// said which build this is.
fn probe_version() -> String {
    match VERSION_CODE.get() {
        Some(code) => code.to_string(),
        None => env!("CARGO_PKG_VERSION").to_owned(),
    }
}

/// Vulkan when a usable adapter enumerates, unless an earlier launch died on
/// it before a graphics context's first frame. A buggy driver fails anywhere
/// from instance creation to the first submit, as an error or a SIGSEGV, and
/// the one test that catches both is the run itself: the probe file reads
/// `pending` from before the adapter check until the first frame lands, and
/// again from each later context's setup (a resume builds a fresh device)
/// until that one draws. `pending` found at launch means a context never
/// painted and GLES is used from then on. Per installed build, so a death of
/// another cause in that window costs Vulkan until the next update, not
/// forever. `debug.fcast.renderer` (gles or vulkan) overrides it all.
fn choose_renderer(files_dir: Option<&Path>) -> Renderer {
    // A Vulkan attempt that failed in this process left its probe behind, and
    // the GLES frames of this launch would record Vulkan as working.
    rcore::android_clear_render_probe();
    match renderer_prop().as_deref() {
        Some("gles") => return Renderer::Gles,
        Some("vulkan") => return Renderer::Vulkan,
        _ => {}
    }
    let Some(probe) = files_dir.map(|dir| dir.join(RENDERER_PROBE)) else {
        return match vulkan_adapter() {
            rcore::VulkanAdapter::Usable => Renderer::Vulkan,
            rcore::VulkanAdapter::Missing | rcore::VulkanAdapter::Denied(_) => Renderer::Gles,
        };
    };
    let record = std::fs::read_to_string(&probe).unwrap_or_default();
    let record = record.trim();
    let (state, version) = record.split_once(' ').unwrap_or((record, ""));
    match state {
        "gles" if version == probe_version() => return Renderer::Gles,
        "pending" => {
            warn!(
                "a Vulkan context of the last run died before its first frame, rendering with GLES"
            );
            write_probe(&probe, "gles");
            return Renderer::Gles;
        }
        _ => {}
    }
    // Open before the adapter check: a driver that dies inside instance creation or
    // enumeration took the process with no record behind, and every launch died the
    // same way.
    write_probe(&probe, "pending");
    match vulkan_adapter() {
        rcore::VulkanAdapter::Usable => {}
        rcore::VulkanAdapter::Missing => {
            // No Vulkan to blame, and nothing to carry over.
            let _ = std::fs::remove_file(&probe);
            return Renderer::Gles;
        }
        rcore::VulkanAdapter::Denied(name) => {
            warn!(adapter = %name, "Vulkan driver is on the deny list, rendering with GLES");
            let _ = std::fs::remove_file(&probe);
            return Renderer::Gles;
        }
    }
    let armed = probe.clone();
    rcore::android_set_render_probe(rcore::RenderProbe {
        arm: Box::new(move || write_probe(&armed, "pending")),
        settle: Box::new(move || write_probe(&probe, "ok")),
    });
    Renderer::Vulkan
}

/// A UI that returned without a frame did not die on Vulkan, so the probe it
/// left open is closed, or the next launch would read a crash into it.
fn close_renderer_probe(files_dir: Option<&Path>) {
    if let Some(dir) = files_dir
        && renderer_probe_pending(Some(dir))
    {
        write_probe(&dir.join(RENDERER_PROBE), "ok");
    }
}

/// Whether this launch's Vulkan probe is still open: the UI failed before
/// any frame, so the failure is the renderer's.
fn renderer_probe_pending(files_dir: Option<&Path>) -> bool {
    files_dir
        .and_then(|dir| std::fs::read_to_string(dir.join(RENDERER_PROBE)).ok())
        .is_some_and(|record| record.trim().starts_with("pending"))
}

fn write_probe(probe: &Path, state: &str) {
    if let Err(err) = std::fs::write(probe, format!("{state} {}\n", probe_version())) {
        error!(?err, state, "renderer probe not written");
    }
}

/// dodvg renders on wgpu, Vulkan unless the GL backend is asked for by name.
/// A box without a Vulkan driver (many GLES 3 ones) gets GL, or the first
/// frame fails and the app closes on launch. Requiring GLES itself is refused
/// by the android backend, only the wgpu API may be named.
fn select_renderer(renderer: Renderer) {
    let selector = rcore::slint::BackendSelector::new();
    let selector = match renderer {
        Renderer::Vulkan => selector,
        Renderer::Gles => {
            warn!("rendering with GLES");
            let mut settings = slint::wgpu_30::WGPUSettings::default();
            settings.backends = wgpu::Backends::GL;
            selector.require_wgpu_30(slint::wgpu_30::WGPUConfiguration::Automatic(settings))
        }
    };
    selector.select().unwrap();
}

/// `adb shell setprop debug.fcast.renderer gles` takes the GLES path on a
/// device with Vulkan, to test the fallback the boxes without it get, and
/// `vulkan` retries Vulkan where the probe gave it up.
fn renderer_prop() -> Option<String> {
    let mut value = [0u8; 92];
    let len = unsafe {
        libc::__system_property_get(c"debug.fcast.renderer".as_ptr(), value.as_mut_ptr().cast())
    };
    let value = value.get(..usize::try_from(len).ok()?)?;
    (!value.is_empty()).then(|| String::from_utf8_lossy(value).into_owned())
}

fn vulkan_adapter() -> rcore::VulkanAdapter {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::VULKAN,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let mut enumerate = std::pin::pin!(instance.enumerate_adapters(wgpu::Backends::VULKAN));
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    match enumerate.as_mut().poll(&mut cx) {
        std::task::Poll::Ready(adapters) => {
            let summaries: Vec<_> = adapters
                .iter()
                .map(|adapter| {
                    let info = adapter.get_info();
                    rcore::AdapterSummary {
                        vendor: info.vendor,
                        hardware: info.device_type != wgpu::DeviceType::Cpu,
                        name: info.name,
                    }
                })
                .collect();
            rcore::classify_vulkan_adapters(&summaries)
        }
        // native enumeration is synchronous, keep the default if that changes
        std::task::Poll::Pending => rcore::VulkanAdapter::Usable,
    }
}

#[unsafe(no_mangle)]
fn android_main(app: slint::android::AndroidApp) {
    // The activity's files dir, where the drawer's settings persist.
    let files_dir = app.internal_data_path();
    let settings = rcore::Settings::load(files_dir.as_deref());
    init_logging(&settings);

    slint::android::init(app.clone()).unwrap();

    let renderer = choose_renderer(files_dir.as_deref());
    select_renderer(renderer);

    // Only the first activity in a process starts the core, later ones
    // attach a new UI to it (each android_main gets a fresh thread, so slint's
    // thread-local platform is fresh too).
    let event_rx = EVENT_CHANNEL.1.lock().take();

    let keep_core = match rcore::run(app, event_rx, settings) {
        Ok(keep) => {
            if renderer == Renderer::Vulkan {
                close_renderer_probe(files_dir.as_deref());
            }
            keep
        }
        Err(err) => {
            error!(?err, "receiver UI failed");
            if renderer == Renderer::Vulkan && renderer_probe_pending(files_dir.as_deref()) {
                // No frame came out of Vulkan: the next activity renders
                // with GLES. The process stays up for the relaunch, the new
                // UI attaches to the running core.
                warn!("the UI failed on Vulkan before its first frame, relaunching with GLES");
                if let Some(dir) = files_dir.as_deref() {
                    write_probe(&dir.join(RENDERER_PROBE), "gles");
                }
                rcore::android_jni::call("relaunchUi", "()V", &[]);
                return;
            }
            // only the UI failed, the receiver behind it is settled as for
            // a UI that left
            rcore::android_settle_core()
        }
    };
    // With no service to keep it, the process ends with its activity, as
    // before: the next launch gets an honest cold start under the splash.
    if !keep_core {
        if rcore::android_core_failed() {
            // Not an exit on purpose. The sticky service stays, so the
            // system restarts the receiver as it does when the core dies
            // with no UI up.
            error!("the receiver core died, exiting for the service to restart it");
            unsafe { libc::_exit(1) }
        }
        // a running sticky service would bring the process straight back
        rcore::android_jni::call("stopServiceForExit", "()V", &[]);
        end_process();
    }
}

/// ReceiverCore's VM and class for the core's calls into Java, from a Java
/// thread whose class loader sees the app's classes.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn Java_org_fcast_rsreceiver_android_ReceiverCore_nativeCoreInit<'local>(
    mut env: jni::JNIEnv<'local>,
    class: jni::objects::JClass<'local>,
    app: jni::objects::JObject<'local>,
) {
    if let Err(err) = rcore::android_jni::init(&mut env, &class) {
        let _ = env.exception_clear();
        error!(?err, "ReceiverCore init failed, the core cannot call into Java");
    }
    // The core (gst's androidmedia, among others) needs the JavaVM and a
    // context before any activity exists. android-activity sets the same
    // pair again later, which the forked ndk-context accepts.
    let (Ok(vm), Ok(app)) = (env.get_java_vm(), env.new_global_ref(&app)) else {
        let _ = env.exception_clear();
        error!("no JavaVM or app context for ndk-context");
        return;
    };
    let raw = app.as_obj().as_raw();
    // the global ref stays for the life of the process, as android-activity's
    std::mem::forget(app);
    unsafe { ndk_context::initialize_android_context(vm.get_java_vm_pointer().cast(), raw.cast()) };
}

/// Starts the receiver core without a UI, from ReceiverCore on the Java main
/// thread: before the first activity's native thread, or from the service
/// alone after a boot.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn Java_org_fcast_rsreceiver_android_ReceiverCore_nativeCoreStart<'local>(
    mut env: jni::JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
    files_dir: jni::objects::JString<'local>,
    version_code: jni::sys::jlong,
) {
    // The renderer probe keys its records by this. -1 is Java saying it could not read
    // its own package, then the crate version stands in.
    if version_code >= 0 {
        let _ = VERSION_CODE.set(version_code);
    }
    let Ok(files_dir) = env.get_string(&files_dir) else {
        let _ = env.exception_clear();
        return;
    };
    let files_dir = std::path::PathBuf::from(files_dir.to_string_lossy().into_owned());
    let settings = rcore::Settings::load(Some(files_dir.as_path()));
    init_logging(&settings);
    if let Some(event_rx) = EVENT_CHANNEL.1.lock().take() {
        rcore::android_start_core(event_rx, settings);
    }
}

/// The start-on-boot answer: 1 on, 0 off, -1 never asked.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn Java_org_fcast_rsreceiver_android_ReceiverCore_nativeStartOnBoot<'local>(
    mut env: jni::JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
    files_dir: jni::objects::JString<'local>,
) -> jni::sys::jint {
    let Ok(files_dir) = env.get_string(&files_dir) else {
        let _ = env.exception_clear();
        return -1;
    };
    let files_dir = std::path::PathBuf::from(files_dir.to_string_lossy().into_owned());
    match rcore::android_start_on_boot(&files_dir) {
        Some(true) => 1,
        Some(false) => 0,
        None => -1,
    }
}

/// The first-launch answer. Saved and applied by the core, as a drawer edit.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn Java_org_fcast_rsreceiver_android_ReceiverCore_nativeSetStartOnBoot<'local>(
    _env: jni::JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
    on: jni::sys::jboolean,
) {
    let _ = EVENT_CHANNEL.0.send(rcore::message::Message::SetConfigBool {
        key: "interface.start_on_boot".to_owned(),
        value: on != 0,
    });
}

/// The last owner (the service) left with no activity: end the receiver.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn Java_org_fcast_rsreceiver_android_ReceiverCore_nativeShutdown<'local>(
    _env: jni::JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
) {
    rcore::android_shutdown();
    end_process();
}

/// `_exit`, not `exit`: the quit waits a bounded 2 s for a teardown that can
/// take longer, and `exit`'s static destructors would run under MediaCodec
/// threads still releasing, a crash on the way out.
fn end_process() -> ! {
    unsafe { libc::_exit(0) }
}

fn log_filter(level: rcore::tracing::level_filters::LevelFilter) -> log::LevelFilter {
    use rcore::tracing::Level;
    match level.into_level() {
        None => log::LevelFilter::Off,
        Some(Level::ERROR) => log::LevelFilter::Error,
        Some(Level::WARN) => log::LevelFilter::Warn,
        Some(Level::INFO) => log::LevelFilter::Info,
        Some(Level::DEBUG) => log::LevelFilter::Debug,
        Some(Level::TRACE) => log::LevelFilter::Trace,
    }
}

/// The FCast name to register as `{fcast}`, a null array when the call
/// failed. Read from the config
/// before the receiver is up.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn Java_org_fcast_rsreceiver_android_ReceiverCore_nativeServiceNames<'local>(
    mut env: jni::JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
    files_dir: jni::objects::JString,
    hostname: jni::objects::JString,
) -> jni::sys::jobjectArray {
    // no unwraps in extern "C": a panic here aborts the process. One at a
    // time, a JNI call made with the first's exception pending is undefined.
    let Ok(files_dir) = env.get_string(&files_dir) else {
        return null_names(&env);
    };
    let Ok(hostname) = env.get_string(&hostname) else {
        return null_names(&env);
    };
    let files_dir = std::path::PathBuf::from(files_dir.to_string_lossy().into_owned());
    let fcast = rcore::android_fcast_name(&files_dir, &hostname.to_string_lossy());

    let Ok(names) = env.new_object_array(1, "java/lang/String", jni::objects::JObject::null())
    else {
        return null_names(&env);
    };
    let Ok(name) = env.new_string(fcast) else {
        return null_names(&env);
    };
    if env.set_object_array_element(&names, 0, name).is_err() {
        return null_names(&env);
    }
    names.into_raw()
}

/// The failure return of `nativeServiceNames`. A failed JNI call leaves its
/// exception pending, which would throw out of onCreate instead of reaching
/// the activity's null fallback.
fn null_names(env: &jni::JNIEnv) -> jni::sys::jobjectArray {
    let _ = env.exception_clear();
    std::ptr::null_mut()
}

/// The fcast TXT records for the NSD registration. Returns false while the
/// receiver has not minted its TLS identity yet, the activity retries.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn Java_org_fcast_rsreceiver_android_ReceiverCore_getFCastTxtAttribs<'local>(
    mut env: jni::JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
    attrs: jni::objects::JObject,
) -> jni::sys::jboolean {
    let Some(records) = rcore::fcast_txt_records() else {
        return 0;
    };
    let Ok(attrs) = env.get_map(&attrs) else {
        return 0;
    };
    for (k, v) in records {
        let (Ok(k), Ok(v)) = (env.new_string(k), env.new_string(v)) else {
            return 0;
        };
        if attrs.put(&mut env, &k, &v).is_err() {
            return 0;
        }
    }
    1
}

#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn Java_org_fcast_rsreceiver_android_ReceiverCore_setMdnsDeviceName<'local>(
    mut env: jni::JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
    name: jni::objects::JString,
) {
    let Ok(device_name) = env.get_string(&name) else {
        return;
    };

    let event = Mdns::NameSet(device_name.to_string_lossy().to_string());
    let _ = EVENT_CHANNEL.0.send(rcore::message::Message::Mdns(event));
}

/// Transport commands from the MediaSession and the notification Stop
/// action: 0 stop, 1 pause, 2 resume.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn Java_org_fcast_rsreceiver_android_ReceiverCore_nativeMediaCommand<'local>(
    _env: jni::JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
    code: jni::sys::jint,
) {
    let op = match code {
        0 => rcore::fcast::Operation::Stop,
        1 => rcore::fcast::Operation::Pause,
        2 => rcore::fcast::Operation::Resume,
        other => {
            error!(other, "unknown media command code");
            return;
        }
    };
    let _ = EVENT_CHANNEL.0.send(rcore::message::Message::Op {
        origin: rcore::application::PacketOrigin::Gui,
        op,
    });
}

/// The soft keyboard came up or went away. The activity watches the window
/// insets animation for it; slint's backend consumes the same insets for
/// layout and tells the app nothing.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn Java_org_fcast_rsreceiver_android_MainActivity_nativeSoftKeyboardVisible<'local>(
    _env: jni::JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
    visible: jni::sys::jboolean,
) {
    let _ = EVENT_CHANNEL
        .0
        .send(rcore::message::Message::SoftKeyboardVisible(visible != 0));
}

/// Absolute seek from the session (lock screen scrubber, BT remote).
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn Java_org_fcast_rsreceiver_android_ReceiverCore_nativeMediaSeek<'local>(
    _env: jni::JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
    seconds: jni::sys::jdouble,
) {
    if !seconds.is_finite() || seconds < 0.0 {
        return;
    }
    let _ = EVENT_CHANNEL.0.send(rcore::message::Message::Op {
        origin: rcore::application::PacketOrigin::Gui,
        op: rcore::fcast::Operation::Seek(rcore::gst::ClockTime::from_nseconds(
            (seconds * 1_000_000_000.0) as u64,
        )),
    });
}

/// Audio focus and routing events. Codes match MainActivity: 0 permanent
/// loss, 1 transient loss (ducking folded in), 2 gain, 3 becoming noisy.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn Java_org_fcast_rsreceiver_android_ReceiverCore_nativeAudioEvent<'local>(
    _env: jni::JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
    code: jni::sys::jint,
) {
    use rcore::message::AndroidAudio;
    let event = match code {
        0 => AndroidAudio::Loss,
        1 => AndroidAudio::TransientLoss,
        2 => AndroidAudio::Gain,
        3 => AndroidAudio::BecomingNoisy,
        other => {
            error!(other, "unknown audio event code");
            return;
        }
    };
    let _ = EVENT_CHANNEL
        .0
        .send(rcore::message::Message::AndroidAudio(event));
}

/// Activity start/stop. The video surface dies with the activity, the
/// player must let go of it first and re-adopt a fresh one on return.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn Java_org_fcast_rsreceiver_android_MainActivity_nativeAppVisibility<'local>(
    _env: jni::JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
    visible: jni::sys::jboolean,
) {
    rcore::android_app_visibility(visible != 0);
    use rcore::message::AndroidWindow;
    let event = if visible != 0 {
        AndroidWindow::Shown
    } else {
        AndroidWindow::Hidden
    };
    let _ = EVENT_CHANNEL
        .0
        .send(rcore::message::Message::AndroidWindow(event));
}

/// An ended cast will send the task to the back. The core keeps the ended
/// item on screen until onStop instead of showing the idle screen on the way out.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn Java_org_fcast_rsreceiver_android_ReceiverCore_nativeLeavingForEndedCast<'local>(
    _env: jni::JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
) {
    let _ = EVENT_CHANNEL.0.send(rcore::message::Message::AndroidWindow(
        rcore::message::AndroidWindow::Leaving,
    ));
}

/// The committed fcast listen port, 0 while the listeners are not bound yet.
/// The activity polls this alongside the TXT records before advertising.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn Java_org_fcast_rsreceiver_android_ReceiverCore_getFCastPort<'local>(
    _env: jni::JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
) -> jni::sys::jint {
    rcore::fcast_committed_port().map_or(0, i32::from)
}

/// The full current address set, replacing whatever was known. The activity
/// sweeps interfaces on every network change, so removals need no per-network
/// bookkeeping on either side.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn Java_org_fcast_rsreceiver_android_ReceiverCore_nativeSetAddresses<'local>(
    mut env: jni::JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
    addrs: jni::objects::JObject,
) {
    let addrs = match jni::objects::JList::from_env(&mut env, &addrs) {
        Ok(addrs) => addrs,
        Err(err) => {
            error!(?err, "Failed to get address list from env");
            return;
        }
    };
    let n_addrs = match addrs.size(&mut env) {
        Ok(n) => n,
        Err(err) => {
            error!(?err, "Failed to get JList size");
            return;
        }
    };
    let mut ips = Vec::with_capacity(n_addrs as usize);
    for i in 0..n_addrs {
        let Ok(Some(addr)) = addrs.get(&mut env, i) else {
            continue;
        };
        let buffer = unsafe { JByteBuffer::from_raw(*addr) };

        let buffer_cap = match env.get_direct_buffer_capacity(&buffer) {
            Ok(cap) => cap,
            Err(err) => {
                error!(?err, "Failed to get capacity of the byte buffer");
                continue;
            }
        };

        let buffer_ptr = match env.get_direct_buffer_address(&buffer) {
            Ok(ptr) if ptr.is_null() => {
                error!("Null address for the byte buffer");
                continue;
            }
            Ok(ptr) => ptr,
            Err(err) => {
                error!(?err, "Failed to get buffer address");
                continue;
            }
        };

        let buffer_slice: &[u8] = unsafe { std::slice::from_raw_parts(buffer_ptr, buffer_cap) };

        let addr = match buffer_slice.len() {
            4 => {
                let mut addr_slice = [0; 4];
                for i in 0..addr_slice.len() {
                    addr_slice[i] = buffer_slice[i];
                }
                IpAddr::V4(Ipv4Addr::from_octets(addr_slice))
            }
            16 => {
                let mut addr_slice = [0; 16];
                for i in 0..addr_slice.len() {
                    addr_slice[i] = buffer_slice[i];
                }
                IpAddr::V6(Ipv6Addr::from(addr_slice))
            }
            len => {
                error!(len, "Invalid address buffer length");
                continue;
            }
        };
        ips.push(addr);
    }

    if let Err(err) = EVENT_CHANNEL
        .0
        .send(rcore::message::Message::Mdns(Mdns::SetIps(ips)))
    {
        error!(?err, "Failed to send mDNS event");
    }
}

/// PackageInstaller refused the update, or the user cancelled it.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn Java_org_fcast_rsreceiver_android_Updater_nativeInstallFailed<'local>(
    mut env: jni::JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
    message: jni::objects::JString<'local>,
) {
    let message = env
        .get_string(&message)
        .map(String::from)
        .unwrap_or_default();
    let _ = EVENT_CHANNEL
        .0
        .send(rcore::message::Message::AppUpdate(
            rcore::message::AppUpdate::InstallFailed(message),
        ));
}

/// The display is switching modes and shows nothing for about `millis`.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn Java_org_fcast_rsreceiver_android_MainActivity_nativeDisplaySettling<'local>(
    _env: jni::JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
    millis: jni::sys::jint,
) {
    rcore::android_display_settling(millis.max(0) as u32);
}

/// The overlay grant, pushed by the activity on every window focus gain.
#[allow(non_snake_case)]
#[unsafe(no_mangle)]
pub extern "C" fn Java_org_fcast_rsreceiver_android_MainActivity_nativeOverlayState<'local>(
    _env: jni::JNIEnv<'local>,
    _class: jni::objects::JClass<'local>,
    granted: jni::sys::jboolean,
    can_open_settings: jni::sys::jboolean,
) {
    rcore::android_overlay_state(granted != 0, can_open_settings != 0);
}
