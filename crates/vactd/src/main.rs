mod capture;
pub mod cli;
pub mod compute;
pub mod io_bus;
pub mod ipc;
pub mod ocr;
pub mod overlay;
pub mod safety;
pub mod taskbar;
pub mod os_metadata;
pub mod memory;

use std::{
    env,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

use capture::{DesktopCapture, DXGI_ERROR_ACCESS_LOST, DXGI_ERROR_WAIT_TIMEOUT};
use cli::{parse_args, print_help, probe_status, Command};
use compute::D3d11Pipeline;
use io_bus::IoBus;
use ipc::IpcServer;
use memory::MemoryStore;
use ocr::{OcrEngine, OcrTimings};
use os_metadata::OsMetadataProvider;
use overlay::{DebugOverlay, OverlayTelemetry};
use safety::SafetyMonitor;
use vact_core::{
    boxes_to_bounding_boxes, build_hierarchy, infer_visual_states, print_tree, CaretTracker,
    InferenceContext,
};
use vact_protocol::diff::{FrameOutput, StateTracker};
use vact_protocol::ipc::IpcMessage;
use vact_protocol::scene::{build_scene_graph_v2, print_scene_graph};
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowTextW};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    let args: Vec<String> = env::args().collect();
    let command = parse_args(&args);

    match command {
        Command::Help => {
            print_help();
            return Ok(());
        }
        Command::Error(msg) => {
            eprintln!("error: {msg}\n");
            print_help();
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, msg).into());
        }
        Command::Status { pipe_name } => return probe_status(&pipe_name),
        _ => {}
    }

    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    log::info!("vactd {} core {}", env!("CARGO_PKG_VERSION"), vact_core::VERSION);

    if let Command::Bench { iterations, .. } = command {
        return compute::run_d3d11_benchmark(iterations as u32, 1920, 1080);
    }

    let running = Arc::new(AtomicBool::new(true));
    {
        let r = Arc::clone(&running);
        ctrlc::set_handler(move || {
            io_bus::release_all_modifiers();
            r.store(false, Ordering::SeqCst);
        })?;
    }

    let (is_once, show_overlay, is_json_log) = match command {
        Command::Once { overlay } => (true, overlay, false),
        Command::Start { overlay, json_log, .. } => (false, overlay, json_log),
        _ => (false, false, false),
    };

    let memory_store = match MemoryStore::open_default() {
        Ok(m) => Some(Arc::new(m)),
        Err(e) => {
            log::warn!("memory db: {e}");
            None
        }
    };
    let os_metadata = OsMetadataProvider::new();

    let io_bus = match &memory_store {
        Some(m) => Arc::new(IoBus::with_memory(Arc::clone(m))),
        None => Arc::new(IoBus::new()),
    };
    let _safety = SafetyMonitor::start(Arc::clone(&io_bus), Arc::clone(&running));

    let _overlay = show_overlay.then(|| DebugOverlay::start(Arc::clone(&running)));

    let mut capture = DesktopCapture::new()?;
    log::info!("capture {}x{}", capture.width(), capture.height());

    let (dev, dctx) = match capture.gpu() {
        Some(pair) => pair,
        None => capture::standalone_device()?,
    };
    let mut gpu = D3d11Pipeline::new(&dev, &dctx, capture.width(), capture.height())?;
    let mut gpu_dim = (capture.width(), capture.height());

    let ocr_engine = match OcrEngine::new() {
        Ok(e) => Some(e),
        Err(e) => {
            log::warn!("no ocr: {e}");
            None
        }
    };

    let pipe_name = match &command {
        Command::Start { pipe_name, .. } => pipe_name.clone(),
        _ => r"\\.\pipe\VACT".to_string(),
    };
    let ipc_server = IpcServer::with_config(pipe_name, Some("127.0.0.1:4242"));
    if !is_once {
        ipc_server.start(Arc::clone(&io_bus));
    }

    let mut state_tracker = StateTracker::new();
    let mut carets = CaretTracker::new();
    let epoch = Instant::now();
    let mut frame_count: u64 = 0;
    let mut last_frame = Instant::now();

    let mut fg_hwnd: isize = 0;
    let mut window_title: Option<String> = None;
    let mut apps = taskbar::get_running_apps();
    let mut apps_at = Instant::now();

    let mut last_sig: u64 = 0;
    let mut cached_text: Vec<vact_core::TextRegion> = Vec::new();
    let mut cached_ocr = OcrTimings::default();

    log::info!("perception loop up");

    while running.load(Ordering::SeqCst) {
        match capture.capture_frame() {
            Ok(frame) => {
                // dwm hasn't presented anything yet
                let blank = frame.data.iter().step_by(64).all(|&b| b == 0);
                if blank && frame_count < 10 {
                    thread::sleep(Duration::from_millis(25));
                    continue;
                }
                frame_count += 1;
                let now_us = epoch.elapsed().as_micros() as u64;
                let frame_us = last_frame.elapsed().as_micros().max(1) as u64;
                last_frame = Instant::now();

                if (frame.width, frame.height) != gpu_dim {
                    gpu.resize(frame.width, frame.height)?;
                    gpu_dim = (frame.width, frame.height);
                }

                let t_gpu = Instant::now();
                let gpu_boxes = gpu.execute_frame(&frame.data)?;
                let gpu_us = t_gpu.elapsed().as_micros() as u64;

                let t_hier = Instant::now();
                let boxes = boxes_to_bounding_boxes(&gpu_boxes);
                let hierarchy = build_hierarchy(&boxes);
                let ictx = InferenceContext {
                    cursor: None,
                    mouse_down: false,
                    timestamp_us: now_us,
                    viewport_w: frame.width,
                    viewport_h: frame.height,
                };
                let features = infer_visual_states(&gpu_boxes, &hierarchy, &mut carets, &ictx);
                let hier_us = t_hier.elapsed().as_micros() as u64;

                // ocr is the expensive stage; skip it when the geometry is identical
                let sig = gpu_boxes.iter().fold(0xcbf29ce484222325u64, |h, b| {
                    (h ^ b.dhash ^ ((b.x1 as u64) << 48 | (b.y1 as u64) << 32 | (b.x2 as u64) << 16 | b.y2 as u64))
                        .wrapping_mul(0x100000001b3)
                });
                if sig != last_sig || frame_count == 1 {
                    let (regs, tm) = match &ocr_engine {
                        Some(o) => match o.recognize_full_frame(&frame.data, frame.width, frame.height, &boxes) {
                            Ok(pair) => pair,
                            Err(e) => {
                                log::debug!("full ocr failed: {e}");
                                o.extract_all(&frame.data, frame.width, frame.height, &boxes, 16)
                            }
                        },
                        None => (Vec::new(), OcrTimings::default()),
                    };
                    cached_text = regs;
                    cached_ocr = tm;
                    last_sig = sig;
                }

                let hwnd = unsafe { GetForegroundWindow() };
                if hwnd.0 as isize != fg_hwnd {
                    fg_hwnd = hwnd.0 as isize;
                    window_title = fg_title(hwnd);
                    state_tracker.reset();
                }
                if apps_at.elapsed() > Duration::from_millis(500) {
                    apps = taskbar::get_running_apps();
                    apps_at = Instant::now();
                }

                let t_sg = Instant::now();
                let mut graph = build_scene_graph_v2(
                    &hierarchy,
                    &cached_text,
                    &features,
                    frame.width,
                    frame.height,
                    [0, 0],
                    1.0,
                    frame_count,
                    window_title.clone(),
                );
                taskbar::enrich_scene_graph_with_apps(&mut graph, &apps);
                os_metadata.enrich_scene_graph(&mut graph);
                vact_protocol::scene::enrich_scene_graph_colors(&mut graph, &frame.data, frame.width, frame.height);
                if let Some(mem) = &memory_store {
                    let app = window_title.clone().unwrap_or_else(|| "*".into());
                    memory::enrich_scene_graph_memory(&mut graph, &frame.data, frame.width, frame.height, &app, mem);
                }
                let sg_us = t_sg.elapsed().as_micros() as u64;

                #[cfg(feature = "debug-dump")]
                if is_once {
                    dump::frame(&frame, "debug_frame.png");
                    dump::boxes(&frame, &boxes, "debug_boxes.png");
                }
                if is_once {
                    print_tree(&hierarchy);
                    print_scene_graph(&graph);
                    if let Ok(js) = serde_json::to_string_pretty(&graph) {
                        println!("{js}");
                    }
                }

                let node_count = count_nodes(&graph.root);
                let out = state_tracker.process_frame(graph);

                if let Some(cur) = state_tracker.current_scene() {
                    io_bus.update_scene(cur.clone());
                    ipc_server.update_latest_snapshot(cur.clone());
                }

                let (diff_bytes, muts) = match &out {
                    FrameOutput::Snapshot(g) => {
                        ipc_server.broadcast(IpcMessage::Snapshot(g.clone()));
                        (0, 0)
                    }
                    FrameOutput::Diff(d) => {
                        ipc_server.broadcast(IpcMessage::Diff(d.clone()));
                        (0, d.mutations.len())
                    }
                    FrameOutput::Unchanged { seq, timestamp_us } => {
                        ipc_server.broadcast(IpcMessage::Heartbeat { seq: *seq, timestamp_us: *timestamp_us });
                        (0, 0)
                    }
                };

                let total_us = frame.capture_us + gpu_us + hier_us + cached_ocr.total_us + sg_us;
                let fps = 1_000_000.0 / frame_us as f32;
                let stopped = io_bus.is_emergency_stopped();

                if show_overlay {
                    if let Some(cur) = state_tracker.current_scene() {
                        DebugOverlay::update_scene(cur);
                    }
                    DebugOverlay::update_telemetry(OverlayTelemetry {
                        seq: frame_count,
                        fps,
                        total_us,
                        dxgi_us: frame.capture_us,
                        bil_us: gpu_us,
                        ccl_us: 0,
                        ocr_us: cached_ocr.total_us,
                        sg_us: sg_us + hier_us,
                        node_count,
                        diff_bytes,
                        diff_mutations: muts,
                        active_window: window_title.clone().unwrap_or_default(),
                        safety_status: if stopped { "STOPPED" } else { "ARMED" }.into(),
                        viewport_w: frame.width,
                        viewport_h: frame.height,
                    });
                }

                if is_json_log {
                    println!(
                        r#"{{"frame":{frame_count},"capture_us":{},"gpu_us":{gpu_us},"ocr_us":{},"sg_us":{sg_us},"nodes":{node_count},"mutations":{muts},"total_us":{total_us},"fps":{fps:.1}}}"#,
                        frame.capture_us, cached_ocr.total_us
                    );
                } else if frame_count % 60 == 0 || is_once {
                    log::info!(
                        "#{frame_count} {fps:.0}fps cap={}us gpu={gpu_us}us ocr={}us sg={sg_us}us nodes={node_count} mut={muts}",
                        frame.capture_us, cached_ocr.total_us
                    );
                }

                if is_once {
                    break;
                }
            }

            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => {
                // static screen: keep clients alive without burning a core
                if !is_once {
                    ipc_server.broadcast(IpcMessage::Heartbeat {
                        seq: frame_count,
                        timestamp_us: epoch.elapsed().as_micros() as u64,
                    });
                }
            }

            Err(e) if e.code() == DXGI_ERROR_ACCESS_LOST => {
                log::warn!("access lost, reacquiring");
                thread::sleep(Duration::from_millis(500));
                capture = DesktopCapture::new()?;
                let (d, c) = match capture.gpu() {
                    Some(p) => p,
                    None => capture::standalone_device()?,
                };
                gpu = D3d11Pipeline::new(&d, &c, capture.width(), capture.height())?;
                gpu_dim = (capture.width(), capture.height());
                state_tracker.reset();
            }

            Err(e) => {
                log::error!("capture: {e}");
                return Err(e.into());
            }
        }
    }

    log::info!("stopped after {frame_count} frames");
    Ok(())
}

fn fg_title(hwnd: windows::Win32::Foundation::HWND) -> Option<String> {
    if hwnd.is_invalid() {
        return None;
    }
    let mut buf = [0u16; 512];
    let n = unsafe { GetWindowTextW(hwnd, &mut buf) };
    (n > 0).then(|| String::from_utf16_lossy(&buf[..n as usize]))
}

fn count_nodes(n: &vact_protocol::SceneNode) -> usize {
    1 + n.children.iter().map(count_nodes).sum::<usize>()
}

#[cfg(feature = "debug-dump")]
mod dump {
    use crate::capture::CapturedFrame;
    use vact_core::BoundingBox;

    fn rgba(f: &CapturedFrame) -> Vec<u8> {
        f.data.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], 255]).collect()
    }

    pub fn frame(f: &CapturedFrame, path: &str) {
        if let Some(img) = image::RgbaImage::from_raw(f.width, f.height, rgba(f)) {
            let _ = img.save(path);
        }
    }

    pub fn boxes(f: &CapturedFrame, bs: &[BoundingBox], path: &str) {
        let mut px = rgba(f);
        let (w, h) = (f.width as usize, f.height as usize);
        for b in bs {
            let (x0, y0) = (b.x as usize, b.y as usize);
            let x1 = (b.right() as usize).min(w - 1);
            let y1 = (b.bottom() as usize).min(h - 1);
            for x in x0..=x1 {
                for y in [y0, y1] {
                    px[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&[0, 255, 128, 255]);
                }
            }
            for y in y0..=y1 {
                for x in [x0, x1] {
                    px[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&[0, 255, 128, 255]);
                }
            }
        }
        if let Some(img) = image::RgbaImage::from_raw(f.width, f.height, px) {
            let _ = img.save(path);
        }
    }
}
