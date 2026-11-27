use vactd::compute::D3d11Pipeline;

#[test]
fn finds_solid_blocks() {
    let Ok((dev, ctx)) = vactd::capture::standalone_device() else { return };
    let (w, h) = (640u32, 360u32);
    let mut px = vec![245u8; (w * h * 4) as usize];
    for y in 100..180 {
        for x in 200..420 {
            let o = ((y * w + x) * 4) as usize;
            px[o..o + 3].copy_from_slice(&[30, 80, 200]);
        }
    }
    let mut pl = D3d11Pipeline::new(&dev, &ctx, w, h).unwrap();
    let boxes = pl.execute_frame(&px).unwrap();
    assert!(boxes.iter().any(|b| b.x1 <= 210 && b.x2 >= 410 && b.y1 <= 110 && b.y2 >= 170), "{} boxes", boxes.len());
}
