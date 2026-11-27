use std::time::Instant;

use vact_core::{build_hierarchy, BoundingBox};
use vact_protocol::diff::{FrameOutput, StateTracker};
use vact_protocol::ipc::IpcMessage;
use vact_protocol::wire::{decode_ipc_binary, encode_ipc_binary};
use vact_protocol::{NodeType, SceneGraph, SceneNode, Viewport};

fn make_boxes(n: usize) -> Vec<BoundingBox> {
    let mut out = Vec::with_capacity(n);
    // 5 panel containers
    for p in 0..5u32 {
        out.push(BoundingBox::new(p + 1, p * 380 + 10, 40, 360, 980));
    }
    for i in 5..n {
        let p = (i % 5) as u32;
        let row = ((i / 5) % 24) as u32;
        let col = ((i / 120) % 2) as u32;
        let x = p * 380 + 20 + col * 165;
        let y = 55 + row * 38;
        out.push(BoundingBox::new((i + 1) as u32, x, y, 150, 28));
    }
    out
}

fn make_graph(seq: u64, n: usize, shift_first_k: usize) -> SceneGraph {
    let mut root = SceneNode::container(0, [0, 0, 1920, 1080]);
    for i in 1..=n {
        let col = (i % 8) as i32;
        let row = (i / 8) as i32;
        let dx = if i <= shift_first_k { 12 } else { 0 };
        let x = 20 + col * 230 + dx;
        let y = 40 + row * 36;
        let mut nd = SceneNode::container(i as u32, [x, y, x + 200, y + 28]);
        nd.node_type = if i % 4 == 0 { NodeType::InputField } else { NodeType::Button };
        nd.label = Some(format!("Control {i}"));
        nd.interactable = Some(true);
        nd.color = Some("slate".into());
        nd.color_hex = Some("#1e293b".into());
        if i <= shift_first_k {
            nd.hovered = Some(true);
        }
        root.children.push(nd);
    }
    SceneGraph::new(
        seq,
        seq * 16_666,
        Viewport::new(1920, 1080, 1.0),
        Some("BenchmarkApp".into()),
        root,
    )
}

fn bench_us<F: FnMut()>(iters: u32, mut f: F) -> (u64, u64, u64) {
    for _ in 0..20 {
        f();
    }
    let mut samples = Vec::with_capacity(iters as usize);
    for _ in 0..iters {
        let t = Instant::now();
        f();
        samples.push(t.elapsed().as_nanos() as u64);
    }
    samples.sort_unstable();
    let mean = samples.iter().sum::<u64>() / samples.len() as u64;
    let p50 = samples[samples.len() / 2];
    let p99 = samples[(samples.len() * 99) / 100];
    (mean, p50, p99)
}

fn main() {
    let boxes = make_boxes(500);
    let (h_mean, h_p50, h_p99) = bench_us(500, || {
        let _ = std::hint::black_box(build_hierarchy(&boxes));
    });
    println!(
        "hierarchy (500 boxes): mean={:.1}us p50={:.1}us p99={:.1}us",
        h_mean as f64 / 1000.0,
        h_p50 as f64 / 1000.0,
        h_p99 as f64 / 1000.0
    );

    let g0 = make_graph(1, 300, 0);
    let g1 = make_graph(2, 300, 10);

    let mut tracker = StateTracker::new();
    let _ = tracker.process_frame(g0.clone());
    let diff_msg = match tracker.process_frame(g1.clone()) {
        FrameOutput::Diff(d) => IpcMessage::Diff(d),
        _ => panic!("expected diff"),
    };

    let (d_mean, d_p50, d_p99) = bench_us(300, || {
        let mut tr = StateTracker::new();
        let _ = tr.process_frame(g0.clone());
        let _ = std::hint::black_box(tr.process_frame(g1.clone()));
    });
    println!(
        "diff (300 nodes, 10 changed): mean={:.1}us p50={:.1}us p99={:.1}us",
        d_mean as f64 / 1000.0,
        d_p50 as f64 / 1000.0,
        d_p99 as f64 / 1000.0
    );

    let snap_msg = IpcMessage::Snapshot(g0);
    let snap_bin = encode_ipc_binary(&snap_msg);
    let snap_json = serde_json::to_vec(&snap_msg).unwrap();
    let diff_bin = encode_ipc_binary(&diff_msg);
    let diff_json = serde_json::to_vec(&diff_msg).unwrap();

    let (sb_e_m, sb_e_50, _) = bench_us(500, || {
        let _ = std::hint::black_box(encode_ipc_binary(&snap_msg));
    });
    let (sb_d_m, sb_d_50, _) = bench_us(500, || {
        let _ = std::hint::black_box(decode_ipc_binary(&snap_bin).unwrap());
    });
    let (db_e_m, db_e_50, _) = bench_us(500, || {
        let _ = std::hint::black_box(encode_ipc_binary(&diff_msg));
    });
    let (db_d_m, db_d_50, _) = bench_us(500, || {
        let _ = std::hint::black_box(decode_ipc_binary(&diff_bin).unwrap());
    });

    println!(
        "snapshot (300 nodes): bin={}B json={}B ({:.1}% smaller) enc={:.1}us(p50 {:.1}us) dec={:.1}us(p50 {:.1}us)",
        snap_bin.len(),
        snap_json.len(),
        (1.0 - snap_bin.len() as f64 / snap_json.len() as f64) * 100.0,
        sb_e_m as f64 / 1000.0,
        sb_e_50 as f64 / 1000.0,
        sb_d_m as f64 / 1000.0,
        sb_d_50 as f64 / 1000.0
    );
    println!(
        "diff (10 mutations):  bin={}B json={}B ({:.1}% smaller) enc={:.1}us(p50 {:.1}us) dec={:.1}us(p50 {:.1}us)",
        diff_bin.len(),
        diff_json.len(),
        (1.0 - diff_bin.len() as f64 / diff_json.len() as f64) * 100.0,
        db_e_m as f64 / 1000.0,
        db_e_50 as f64 / 1000.0,
        db_d_m as f64 / 1000.0,
        db_d_50 as f64 / 1000.0
    );
}
