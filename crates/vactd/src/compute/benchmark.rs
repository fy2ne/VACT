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

    let mut lat: Vec<u64> = Vec::with_capacity(iters as usize);
    let mut nboxes = 0;
    for _ in 0..iters {
        let t = Instant::now();
        nboxes = pl.execute_frame(&frame)?.len();
        lat.push(t.elapsed().as_micros() as u64);
    }
    lat.sort_unstable();

    let mean = lat.iter().sum::<u64>() / lat.len().max(1) as u64;
    let p = |q: f64| lat[((lat.len() - 1) as f64 * q) as usize];
    println!("d3d11 {w}x{h} x{iters}: boxes={nboxes}");
    println!("mean {mean}us  p50 {}us  p99 {}us  max {}us", p(0.5), p(0.99), lat[lat.len() - 1]);
    println!("{}", if p(0.99) <= 16_666 { "60fps budget ok" } else { "over 60fps budget" });
    Ok(())
}
