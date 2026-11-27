use std::time::Instant;

use crate::capture::standalone_device;
use super::D3d11Pipeline;

pub fn run_d3d11_benchmark(iters: u32, w: u32, h: u32) -> Result<(), Box<dyn std::error::Error>> {
    let (dev, ctx) = standalone_device()?;
    let mut pl = D3d11Pipeline::new(&dev, &ctx, w, h)?;

    // blocks on a light grid so ccl has real work to do
    let mut frame = vec![245u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            if (x / 96 + y / 48) % 2 == 0 && x % 96 > 4 && y % 48 > 4 {
                let o = ((y * w + x) * 4) as usize;
                frame[o..o + 3].copy_from_slice(&[40, 90, 200]);
            }
        }
    }

    for _ in 0..10 {
        pl.execute_frame(&frame)?;
    }

    // per-pass GPU timestamp profile (zero-copy VRAM SRV)
    let srv = pl.upload_once_srv(&frame);
    let (mut p0_s, mut p1_s, mut p2_s, mut tot_s, mut cnt) = (0u64, 0u64, 0u64, 0u64, 0u64);
    let mut vram_lat: Vec<u64> = Vec::with_capacity(iters as usize);
    let mut nboxes = 0;
    for i in 0..iters {
        let t = Instant::now();
        let (boxes, tm) = pl.execute_vram_srv_timed(&srv)?;
        vram_lat.push(t.elapsed().as_micros() as u64);
        nboxes = boxes.len();
        if i < 20 {
            if let Some(g) = tm {
                p0_s += g.pass0_us;
                p1_s += g.pass1_us;
                p2_s += g.pass2_us;
                tot_s += g.total_gpu_us;
                cnt += 1;
            }
        }
    }
    vram_lat.sort_unstable();
    let v_mean = vram_lat.iter().sum::<u64>() / vram_lat.len().max(1) as u64;
    let vp = |q: f64| vram_lat[((vram_lat.len() - 1) as f64 * q) as usize];

    if cnt > 0 {
        println!(
            "gpu timestamps ({cnt}-run avg): pass0={}us  pass1={}us  pass2={}us  total_gpu={}us",
            p0_s / cnt, p1_s / cnt, p2_s / cnt, tot_s / cnt
        );
    }
    println!("d3d11 vram-srv {w}x{h} x{iters}: boxes={nboxes}");
    println!("mean {v_mean}us  p50 {}us  p99 {}us  max {}us", vp(0.5), vp(0.99), vram_lat[vram_lat.len() - 1]);

    // full CPU-upload path for comparison
    let mut lat: Vec<u64> = Vec::with_capacity(iters as usize);
    for _ in 0..iters {
        let t = Instant::now();
        nboxes = pl.execute_frame(&frame)?.len();
        lat.push(t.elapsed().as_micros() as u64);
    }
    lat.sort_unstable();
    let mean = lat.iter().sum::<u64>() / lat.len().max(1) as u64;
    let p = |q: f64| lat[((lat.len() - 1) as f64 * q) as usize];
    println!("d3d11 cpu-upload {w}x{h} x{iters}: boxes={nboxes}");
    println!("mean {mean}us  p50 {}us  p99 {}us  max {}us", p(0.5), p(0.99), lat[lat.len() - 1]);
    println!("{}", if vp(0.99) <= 16_666 { "60fps budget ok" } else { "over 60fps budget" });
    Ok(())
}
