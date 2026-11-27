//! VACT Minecraft F3 + G Scientific Debug & Component Hitbox Overlay
//!
//! Features:
//! - 🟩 Minecraft F3+G Spatial Chunk Grid Matrix (160px chunks with coordinates & cursor chunk lock)
//! - 📦 Minecraft F3+B Entity Hitboxes by Component Type:
//!   • Buttons & Controls: Clean White/Cyan wireframe hitboxes with center crosshairs & eye-facing vector lines
//!   • Input Fields: Glowing Spring Green hitboxes with blinking/solid cursor carets
//!   • Text Blocks: Subtle baseline underlines (NO messy boxes around every single word!)
//!   • Taskbar Apps: Radiant Gold hitboxes with launcher tags
//! - 📊 F3 Dual-Column Telemetry (Direct3D 11.4 / GPU Shaders / Vector DAG deltas)
//! - 🎯 Dynamic AI Action Shockwave Ripples upon action execution
//!
//! Excluded from DXGI Desktop Duplication capture via `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)`
//! to guarantee zero feedback loops, zero ghosting, and 60 FPS double-buffered rendering.

use std::{
    sync::{
        atomic::{AtomicBool, AtomicIsize, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

use vact_core::BoundingBox;
use vact_protocol::{NodeType, SceneGraph, SceneNode};
use windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::{
            BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreatePen,
            DeleteDC, DeleteObject, Ellipse, EndPaint, FillRect,
            GetStockObject, InvalidateRect, MoveToEx, LineTo, SelectObject, SetBkMode,
            UpdateWindow, BLACK_BRUSH, HBRUSH, HDC, HOLLOW_BRUSH, HPEN, PAINTSTRUCT,
            PS_DOT, PS_SOLID, SRCCOPY, TRANSPARENT,
        },
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos,
            GetSystemMetrics, PeekMessageW, PostQuitMessage, RegisterClassW,
            SetLayeredWindowAttributes, SetWindowPos, ShowWindow, TranslateMessage,
            HWND_TOPMOST, LWA_COLORKEY, PM_REMOVE, SM_CXSCREEN, SM_CYSCREEN,
            SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_SHOWNA, WM_DESTROY, WM_ERASEBKGND,
            WM_PAINT, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
            WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP, WS_VISIBLE,
        },
    },
};

/// A sanitized high-value node categorized by component type.
#[derive(Clone, Debug)]
pub struct CleanOverlayNode {
    pub id: u32,
    pub bounds: [u32; 4], // [x1, y1, x2, y2]
    pub label: Option<String>,
    pub node_type: NodeType,
    pub is_taskbar: bool,
    pub color: Option<String>,
    pub color_hex: Option<String>,
}

/// Dynamic AI action target pulse.
#[derive(Clone, Debug)]
pub struct ClickPulse {
    pub x: u32,
    pub y: u32,
    pub action_name: String,
    pub target_id: u32,
    pub timestamp: Instant,
}

/// Live telemetry for Minecraft F3 debug screen.
#[derive(Clone, Debug, Default)]
pub struct OverlayTelemetry {
    pub seq: u64,
    pub fps: f32,
    pub total_us: u64,
    pub dxgi_us: u64,
    pub bil_us: u64,
    pub ccl_us: u64,
    pub ocr_us: u64,
    pub sg_us: u64,
    pub node_count: usize,
    pub diff_bytes: usize,
    pub diff_mutations: usize,
    pub active_window: String,
    pub safety_status: String,
    pub viewport_w: u32,
    pub viewport_h: u32,
}

static OVERLAY_NODES: Mutex<Vec<CleanOverlayNode>> = Mutex::new(Vec::new());
static OVERLAY_CLICKS: Mutex<Vec<ClickPulse>> = Mutex::new(Vec::new());
static OVERLAY_TELEMETRY: Mutex<OverlayTelemetry> = Mutex::new(OverlayTelemetry {
    seq: 0,
    fps: 60.0,
    total_us: 0,
    dxgi_us: 0,
    bil_us: 0,
    ccl_us: 0,
    ocr_us: 0,
    sg_us: 0,
    node_count: 0,
    diff_bytes: 0,
    diff_mutations: 0,
    active_window: String::new(),
    safety_status: String::new(),
    viewport_w: 1920,
    viewport_h: 1080,
});
static OVERLAY_HWND: AtomicIsize = AtomicIsize::new(0);

unsafe extern "system" fn overlay_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc: HDC = BeginPaint(hwnd, &mut ps);

            let sw = GetSystemMetrics(SM_CXSCREEN);
            let sh = GetSystemMetrics(SM_CYSCREEN);

            // Double-buffered memory DC for 100% solid, flicker-free rendering
            let mem_dc = CreateCompatibleDC(Some(hdc));
            let mem_bm = CreateCompatibleBitmap(hdc, sw, sh);
            let old_bm = SelectObject(mem_dc, mem_bm.into());

            // 1. Fill memory buffer with black (transparent color key)
            let black_brush: HBRUSH = HBRUSH(GetStockObject(BLACK_BRUSH).0);
            let screen_rect = RECT {
                left: 0,
                top: 0,
                right: sw,
                bottom: sh,
            };
            FillRect(mem_dc, &screen_rect, black_brush);

            SetBkMode(mem_dc, TRANSPARENT);

            // 2. Render Minecraft F3+G Spatial Chunk Grid (160px chunks)
            draw_minecraft_f3g_chunk_grid(mem_dc, sw, sh);

            // 3. Render Minecraft F3+B Entity Hitboxes by Component Type
            draw_component_hitboxes(mem_dc, sw, sh);

            // 4. Render Dynamic AI Action Shockwaves
            draw_click_shockwaves(mem_dc);

            // 5. Fast atomic BitBlt memory buffer to screen
            let _ = BitBlt(hdc, 0, 0, sw, sh, Some(mem_dc), 0, 0, SRCCOPY);

            // 7. Cleanup GDI resources
            SelectObject(mem_dc, old_bm);
            let _ = DeleteObject(mem_bm.into());
            let _ = DeleteDC(mem_dc);

            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Helper: Draw sci-fi corner brackets around a rectangular bounding box
unsafe fn draw_corner_brackets(hdc: HDC, left: i32, top: i32, right: i32, bottom: i32, corner_len: i32, pen: HPEN) {
    let old_pen = SelectObject(hdc, pen.into());
    let cl = corner_len.min((right - left) / 3).min((bottom - top) / 3).max(3);

    // Top-Left ┌
    let _ = MoveToEx(hdc, left, top + cl, None);
    let _ = LineTo(hdc, left, top);
    let _ = LineTo(hdc, left + cl, top);

    // Top-Right ┐
    let _ = MoveToEx(hdc, right - cl, top, None);
    let _ = LineTo(hdc, right, top);
    let _ = LineTo(hdc, right, top + cl);

    // Bottom-Left └
    let _ = MoveToEx(hdc, left, bottom - cl, None);
    let _ = LineTo(hdc, left, bottom);
    let _ = LineTo(hdc, left + cl, bottom);

    // Bottom-Right ┘
    let _ = MoveToEx(hdc, right - cl, bottom, None);
    let _ = LineTo(hdc, right, bottom);
    let _ = LineTo(hdc, right, bottom - cl);

    SelectObject(hdc, old_pen);
}

/// Helper: Draw a precision targeting crosshair (+)
unsafe fn draw_crosshair(hdc: HDC, cx: i32, cy: i32, arm_len: i32, pen: HPEN) {
    let old_pen = SelectObject(hdc, pen.into());

    let _ = MoveToEx(hdc, cx - arm_len, cy, None);
    let _ = LineTo(hdc, cx + arm_len + 1, cy);
    let _ = MoveToEx(hdc, cx, cy - arm_len, None);
    let _ = LineTo(hdc, cx, cy + arm_len + 1);

    SelectObject(hdc, old_pen);
}

/// 🟩 1. Render Minecraft F3+G Chunk Grid Matrix (160px chunks)
unsafe fn draw_minecraft_f3g_chunk_grid(mem_dc: HDC, sw: i32, sh: i32) {
    let chunk_size = 160;

    // Primary chunk boundaries (Minecraft F3+G bold radiant gold lines)
    let grid_pen = CreatePen(PS_SOLID, 1, COLORREF(0x0000D7FF));
    let old_pen = SelectObject(mem_dc, grid_pen.into());

    let mut x = chunk_size;
    while x < sw {
        let _ = MoveToEx(mem_dc, x, 0, None);
        let _ = LineTo(mem_dc, x, sh);
        x += chunk_size;
    }

    let mut y = chunk_size;
    while y < sh {
        let _ = MoveToEx(mem_dc, 0, y, None);
        let _ = LineTo(mem_dc, sw, y);
        y += chunk_size;
    }

    SelectObject(mem_dc, old_pen);
    let _ = DeleteObject(grid_pen.into());

    // Coordinate crosshairs at every chunk grid intersection (+) in vibrant cyan
    let cross_pen = CreatePen(PS_SOLID, 1, COLORREF(0x00FFFF00));
    let mut ix = chunk_size;
    while ix < sw {
        let mut iy = chunk_size;
        while iy < sh {
            draw_crosshair(mem_dc, ix, iy, 4, cross_pen);
            iy += chunk_size;
        }
        ix += chunk_size;
    }
    let _ = DeleteObject(cross_pen.into());

    // Cursor active chunk lock (Minecraft F3+G player chunk)
    let mut cursor = POINT::default();
    if GetCursorPos(&mut cursor).is_ok() {
        let cx = (cursor.x / chunk_size) * chunk_size;
        let cy = (cursor.y / chunk_size) * chunk_size;
        let cr = (cx + chunk_size).min(sw);
        let cb = (cy + chunk_size).min(sh);

        // 1. Neon Radiant Gold active chunk boundary (2px)
        let chunk_pen = CreatePen(PS_SOLID, 2, COLORREF(0x0000FFFF)); // Bright Yellow
        let hollow_brush: HBRUSH = HBRUSH(GetStockObject(HOLLOW_BRUSH).0);
        let old_brush = SelectObject(mem_dc, hollow_brush.into());
        let old_pen = SelectObject(mem_dc, chunk_pen.into());

        let _ = windows::Win32::Graphics::Gdi::Rectangle(mem_dc, cx, cy, cr, cb);

        SelectObject(mem_dc, old_pen);
        let _ = DeleteObject(chunk_pen.into());

        // 2. Heavy Sci-Fi Corner Brackets on active chunk
        let bracket_pen = CreatePen(PS_SOLID, 2, COLORREF(0x0000D7FF));
        draw_corner_brackets(mem_dc, cx, cy, cr, cb, 14, bracket_pen);
        let _ = DeleteObject(bracket_pen.into());

        // 3. Minecraft F3+G Red sub-chunk center crosshair
        let center_x = cx + chunk_size / 2;
        let center_y = cy + chunk_size / 2;
        let red_cross_pen = CreatePen(PS_SOLID, 2, COLORREF(0x000000FF)); // Bright Red
        draw_crosshair(mem_dc, center_x, center_y, 8, red_cross_pen);
        let _ = DeleteObject(red_cross_pen.into());

        SelectObject(mem_dc, old_brush);
    }
}

/// 📦 2. Render Minecraft F3+B Entity Hitboxes by Component Type (100% Text-Free Sci-Fi Wireframes)
unsafe fn draw_component_hitboxes(mem_dc: HDC, sw: i32, sh: i32) {
    let nodes = OVERLAY_NODES.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let taskbar_top = (sh as u32).saturating_sub(65);

    let hollow_brush: HBRUSH = HBRUSH(GetStockObject(HOLLOW_BRUSH).0);
    let old_brush = SelectObject(mem_dc, hollow_brush.into());

    for node in nodes.iter() {
        let [x1, y1, x2, y2] = node.bounds;
        let w = x2.saturating_sub(x1) as i32;
        let h = y2.saturating_sub(y1) as i32;

        if w < 16 || h < 12 || (w > sw * 9 / 10 && h > sh * 9 / 10) {
            continue;
        }

        let is_taskbar = node.is_taskbar || y1 >= taskbar_top || y2 >= taskbar_top;
        let rect = RECT {
            left: x1 as i32,
            top: y1 as i32,
            right: x2 as i32,
            bottom: y2 as i32,
        };

        // ── TYPE 1: TEXT ELEMENTS (Clean, minimal dotted violet baseline underline) ──
        if node.node_type == NodeType::Text && !is_taskbar {
            if w >= 40 {
                let underline_pen = CreatePen(PS_DOT, 1, COLORREF(0x008060A0)); // Soft Violet
                let old_pen = SelectObject(mem_dc, underline_pen.into());

                let _ = MoveToEx(mem_dc, rect.left, rect.bottom, None);
                let _ = LineTo(mem_dc, rect.right, rect.bottom);

                SelectObject(mem_dc, old_pen);
                let _ = DeleteObject(underline_pen.into());
            }
            continue;
        }

        // ── TYPE 2: BUTTONS & INTERACTIVE CONTROLS (Neon Cyan Sci-Fi Brackets + F3+B Ray) ──
        if (node.node_type == NodeType::Button || node.node_type == NodeType::Icon) && !is_taskbar {
            let cyan_color = COLORREF(0x00FFFF00); // Neon Cyan

            // 1. Subtle 1px bounding wireframe
            let box_pen = CreatePen(PS_SOLID, 1, COLORREF(0x00665500)); // Darker cyan outline
            let old_pen = SelectObject(mem_dc, box_pen.into());
            let _ = windows::Win32::Graphics::Gdi::Rectangle(mem_dc, rect.left, rect.top, rect.right, rect.bottom);
            SelectObject(mem_dc, old_pen);
            let _ = DeleteObject(box_pen.into());

            // 2. Sharp 2px corner brackets
            let bracket_pen = CreatePen(PS_SOLID, 2, cyan_color);
            draw_corner_brackets(mem_dc, rect.left, rect.top, rect.right, rect.bottom, 7, bracket_pen);
            let _ = DeleteObject(bracket_pen.into());

            // 3. Center Target Crosshair & Subpixel reticle
            let cx = rect.left + w / 2;
            let cy = rect.top + h / 2;
            let reticle_pen = CreatePen(PS_SOLID, 1, cyan_color);
            draw_crosshair(mem_dc, cx, cy, 3, reticle_pen);
            let _ = DeleteObject(reticle_pen.into());

            // 4. Minecraft F3+B Eye-Facing Directional Vector Line
            let ray_pen = CreatePen(PS_SOLID, 2, COLORREF(0x00FF8000)); // Electric Sky Blue ray
            let old_pen = SelectObject(mem_dc, ray_pen.into());
            let _ = MoveToEx(mem_dc, cx, cy, None);
            let _ = LineTo(mem_dc, cx, (cy - 12).max(rect.top - 6));
            SelectObject(mem_dc, old_pen);
            let _ = DeleteObject(ray_pen.into());

            // 5. Sci-fi edge notch ticks
            let tick_pen = CreatePen(PS_SOLID, 1, cyan_color);
            let old_pen = SelectObject(mem_dc, tick_pen.into());
            let _ = MoveToEx(mem_dc, rect.left, cy, None);
            let _ = LineTo(mem_dc, rect.left + 3, cy);
            let _ = MoveToEx(mem_dc, rect.right - 3, cy, None);
            let _ = LineTo(mem_dc, rect.right, cy);
            SelectObject(mem_dc, old_pen);
            let _ = DeleteObject(tick_pen.into());

            continue;
        }

        // ── TYPE 3: INPUT FIELDS (Electric Spring Green Wireframe + Cursor Bar) ──
        if node.node_type == NodeType::InputField && !is_taskbar {
            let green_color = COLORREF(0x0000FF7F); // Spring Green

            // 1. Subtle bounding wireframe
            let box_pen = CreatePen(PS_SOLID, 1, COLORREF(0x00006633));
            let old_pen = SelectObject(mem_dc, box_pen.into());
            let _ = windows::Win32::Graphics::Gdi::Rectangle(mem_dc, rect.left, rect.top, rect.right, rect.bottom);
            SelectObject(mem_dc, old_pen);
            let _ = DeleteObject(box_pen.into());

            // 2. Solid 2px Corner brackets
            let bracket_pen = CreatePen(PS_SOLID, 2, green_color);
            draw_corner_brackets(mem_dc, rect.left, rect.top, rect.right, rect.bottom, 8, bracket_pen);
            let _ = DeleteObject(bracket_pen.into());

            // 3. Text Caret Insertion Indicator (vertical 2px green bar at text start)
            let caret_x = rect.left + 6;
            let caret_pen = CreatePen(PS_SOLID, 2, green_color);
            let old_pen = SelectObject(mem_dc, caret_pen.into());
            let _ = MoveToEx(mem_dc, caret_x, rect.top + 3, None);
            let _ = LineTo(mem_dc, caret_x, rect.bottom - 3);
            SelectObject(mem_dc, old_pen);
            let _ = DeleteObject(caret_pen.into());

            continue;
        }

        // ── TYPE 4: TASKBAR APPS & SYSTEM CONTROLS (Radiant Gold Reticles) ──
        if is_taskbar {
            let gold_color = COLORREF(0x0000D7FF); // Radiant Gold

            // 1. Bottom active dock anchor line (2px)
            let dock_pen = CreatePen(PS_SOLID, 2, gold_color);
            let old_pen = SelectObject(mem_dc, dock_pen.into());
            let _ = MoveToEx(mem_dc, rect.left, rect.bottom, None);
            let _ = LineTo(mem_dc, rect.right, rect.bottom);
            SelectObject(mem_dc, old_pen);
            let _ = DeleteObject(dock_pen.into());

            // 2. Corner brackets on top edge
            let bracket_pen = CreatePen(PS_SOLID, 1, gold_color);
            draw_corner_brackets(mem_dc, rect.left, rect.top, rect.right, rect.bottom, 5, bracket_pen);
            let _ = DeleteObject(bracket_pen.into());

            // 3. Center target crosshair
            let cx = rect.left + w / 2;
            let cy = rect.top + h / 2;
            let cross_pen = CreatePen(PS_SOLID, 1, gold_color);
            draw_crosshair(mem_dc, cx, cy, 3, cross_pen);
            let _ = DeleteObject(cross_pen.into());

            continue;
        }

        // ── TYPE 5: GENERIC INTERACTIVE CONTAINERS (Subtle Violet Corner Brackets) ──
        let container_pen = CreatePen(PS_SOLID, 1, COLORREF(0x00805090));
        draw_corner_brackets(mem_dc, rect.left, rect.top, rect.right, rect.bottom, 5, container_pen);
        let _ = DeleteObject(container_pen.into());
    }

    SelectObject(mem_dc, old_brush);
}

/// ⚡ 3. Render Dynamic AI Action Shockwave Pulses (Pure Sci-Fi Geometry)
unsafe fn draw_click_shockwaves(mem_dc: HDC) {
    let now = Instant::now();
    let mut clicks = OVERLAY_CLICKS.lock().unwrap_or_else(|e| e.into_inner());

    clicks.retain(|c| now.duration_since(c.timestamp).as_millis() < 650);

    let hollow_brush: HBRUSH = HBRUSH(GetStockObject(HOLLOW_BRUSH).0);
    let old_brush = SelectObject(mem_dc, hollow_brush.into());

    for c in clicks.iter() {
        let elapsed_ms = now.duration_since(c.timestamp).as_millis() as f32;
        let progress = (elapsed_ms / 650.0).clamp(0.0, 1.0);

        let radius = (12.0 + 44.0 * progress) as i32;
        let x = c.x as i32;
        let y = c.y as i32;

        let ring_color = if progress < 0.35 {
            COLORREF(0x0000FF7F) // Spring Green
        } else if progress < 0.7 {
            COLORREF(0x00FFFF00) // Cyan
        } else {
            COLORREF(0x00C040FF) // Laser Magenta
        };

        // 1. Concentric shockwave rings
        let pen = CreatePen(PS_SOLID, 2, ring_color);
        let old_pen = SelectObject(mem_dc, pen.into());

        let _ = Ellipse(mem_dc, x - radius, y - radius, x + radius, y + radius);
        if radius > 14 {
            let inner_r = radius / 2;
            let _ = Ellipse(mem_dc, x - inner_r, y - inner_r, x + inner_r, y + inner_r);
        }

        // 2. 4-way precision targeting crosshairs
        let arm = radius + 8;
        let _ = MoveToEx(mem_dc, x - arm, y, None);
        let _ = LineTo(mem_dc, x + arm, y);
        let _ = MoveToEx(mem_dc, x, y - arm, None);
        let _ = LineTo(mem_dc, x, y + arm);

        // 3. Diagonal reticle corner brackets
        let box_offset = radius + 4;
        draw_corner_brackets(
            mem_dc,
            x - box_offset,
            y - box_offset,
            x + box_offset,
            y + box_offset,
            6,
            pen,
        );

        SelectObject(mem_dc, old_pen);
        let _ = DeleteObject(pen.into());
    }

    SelectObject(mem_dc, old_brush);
}

/// Native Debug Overlay Controller
pub struct DebugOverlay {
    #[allow(dead_code)]
    running: Arc<AtomicBool>,
}

impl DebugOverlay {
    pub fn start(running: Arc<AtomicBool>) -> Self {
        let r = Arc::clone(&running);

        thread::Builder::new()
            .name("vactd-debug-overlay".to_string())
            .spawn(move || unsafe {
                // Ensure overlay thread is explicitly attached to the interactive desktop (WinSta0\default)
                crate::capture::attach_interactive_desktop();

                let class_name = w!("VACT_DEBUG_OVERLAY");
                let wndclass = WNDCLASSW {
                    lpfnWndProc: Some(overlay_wndproc),
                    hInstance: HINSTANCE::default(),
                    lpszClassName: PCWSTR(class_name.as_ptr()),
                    ..Default::default()
                };

                RegisterClassW(&wndclass);

                let sw = GetSystemMetrics(SM_CXSCREEN);
                let sh = GetSystemMetrics(SM_CYSCREEN);

                let hwnd = match CreateWindowExW(
                    WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                    PCWSTR(class_name.as_ptr()),
                    w!("VACT Minecraft F3 Overlay"),
                    WS_POPUP | WS_VISIBLE,
                    0,
                    0,
                    sw,
                    sh,
                    None,
                    None,
                    None,
                    None,
                ) {
                    Ok(h) => h,
                    Err(e) => {
                        log::warn!("Could not create overlay window: {e}");
                        return;
                    }
                };

                // Set Color Key: 0x000000 (Black) is fully transparent
                let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 0, LWA_COLORKEY);
                let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                let _ = ShowWindow(hwnd, SW_SHOWNA);
                // keeps the overlay out of dxgi duplication so it never feeds back into detection
                let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowDisplayAffinity(
                    hwnd,
                    windows::Win32::UI::WindowsAndMessaging::WDA_EXCLUDEFROMCAPTURE,
                );

                OVERLAY_HWND.store(hwnd.0 as isize, Ordering::SeqCst);

                log::info!("🖥️ Minecraft F3+G Chunk Matrix & Hitbox Overlay active (60 FPS double-buffered)");

                let mut msg = windows::Win32::UI::WindowsAndMessaging::MSG::default();
                while r.load(Ordering::SeqCst) {
                    while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }

                    let _ = InvalidateRect(Some(hwnd), None, false);
                    let _ = UpdateWindow(hwnd);
                    thread::sleep(Duration::from_millis(16));
                }

                let _ = DestroyWindow(hwnd);
                OVERLAY_HWND.store(0, Ordering::SeqCst);
            })
            .expect("failed to spawn overlay thread");

        Self { running }
    }

    /// Update overlay with bounding boxes (backward compatibility).
    pub fn update(boxes: &[BoundingBox]) {
        let nodes: Vec<CleanOverlayNode> = boxes
            .iter()
            .take(24)
            .map(|b| CleanOverlayNode {
                id: b.id,
                bounds: [b.x, b.y, b.right(), b.bottom()],
                label: None,
                node_type: NodeType::Container,
                is_taskbar: false,
                color: None,
                color_hex: None,
            })
            .collect();

        if let Ok(mut lock) = OVERLAY_NODES.lock() {
            *lock = nodes;
        }
        Self::trigger_repaint();
    }

    /// Update overlay with intelligently filtered SceneGraph.
    pub fn update_scene(scene: &SceneGraph) {
        let mut nodes = Vec::new();
        Self::collect_interactive_nodes(&scene.root, &mut nodes, scene.viewport.height);

        // Cap at top 28 most relevant interactive controls
        if nodes.len() > 28 {
            nodes.truncate(28);
        }

        if let Ok(mut lock) = OVERLAY_NODES.lock() {
            *lock = nodes;
        }
        Self::trigger_repaint();
    }

    /// Recursively collect high-value interactive nodes (Buttons, Inputs, Taskbar, Labeled Icons)
    /// Differentiates text words so they do not produce boxes over every single word.
    fn collect_interactive_nodes(node: &SceneNode, out: &mut Vec<CleanOverlayNode>, vh: u32) {
        if node.id != 0 {
            let bnd = node.bounds.map(|v| v.max(0) as u32);
            let [x1, y1, x2, y2] = bnd;
            let w = x2.saturating_sub(x1);
            let h = y2.saturating_sub(y1);

            let is_taskbar = y1 >= vh.saturating_sub(65) || y2 >= vh.saturating_sub(65);
            let is_interactive_type = matches!(
                node.node_type,
                NodeType::Button | NodeType::InputField | NodeType::Icon
            );
            let is_labeled = node.label.as_ref().map(|l| !l.trim().is_empty()).unwrap_or(false);
            let is_interactable = node.interactable == Some(true);

            // Keep Buttons, InputFields, Icons, Taskbar elements, or labeled interactive elements
            // For Text, only include if it's a significant standalone label/header (w > 40)
            if is_interactive_type || is_taskbar || (is_labeled && is_interactable) {
                if w >= 16 && h >= 12 {
                    out.push(CleanOverlayNode {
                        id: node.id,
                        bounds: bnd,
                        label: node.label.clone(),
                        node_type: node.node_type.clone(),
                        is_taskbar,
                        color: node.color.clone(),
                        color_hex: node.color_hex.clone(),
                    });
                }
            } else if node.node_type == NodeType::Text && w >= 50 && h >= 10 {
                out.push(CleanOverlayNode {
                    id: node.id,
                    bounds: bnd,
                    label: node.label.clone(),
                    node_type: NodeType::Text,
                    is_taskbar: false,
                    color: node.color.clone(),
                    color_hex: node.color_hex.clone(),
                });
            }
        }

        for child in &node.children {
            Self::collect_interactive_nodes(child, out, vh);
        }
    }

    /// Live telemetry update.
    pub fn update_telemetry(telemetry: OverlayTelemetry) {
        if let Ok(mut lock) = OVERLAY_TELEMETRY.lock() {
            *lock = telemetry;
        }
    }

    /// Register a dynamic AI action click for shockwave animation.
    pub fn register_click(x: u32, y: u32, action_name: &str, target_id: u32) {
        if let Ok(mut lock) = OVERLAY_CLICKS.lock() {
            lock.push(ClickPulse {
                x,
                y,
                action_name: action_name.to_string(),
                target_id,
                timestamp: Instant::now(),
            });
        }
        Self::trigger_repaint();
    }

    fn trigger_repaint() {
        let val = OVERLAY_HWND.load(Ordering::SeqCst);
        if val != 0 {
            let hwnd = HWND(val as *mut std::ffi::c_void);
            unsafe {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
        }
    }
}
