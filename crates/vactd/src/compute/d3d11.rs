use std::ffi::CString;
use std::mem;
use std::ptr;
use vact_core::GpuBoxDesc;
use windows::core::{Interface, Result, PCSTR};
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::D3D_SRV_DIMENSION_TEXTURE2D;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R32G32B32A32_FLOAT, DXGI_FORMAT_R32_FLOAT,
    DXGI_FORMAT_R32_UINT, DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC,
};
const MAX_SLOTS: u32 = 1024;
const OUT_UINTS: u32 = 4 + MAX_SLOTS * 16;

#[repr(C)]
struct FrameParams {
    src_w: u32,
    src_h: u32,
    half_w: u32,
    half_h: u32,
    hdr_mode: u32,
    frame_seq: u32,
    edge_thresh: f32,
    max_slots: u32,
}

type Uav = Option<ID3D11UnorderedAccessView>;

struct RwTex {
    uav: ID3D11UnorderedAccessView,
    srv: ID3D11ShaderResourceView,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct GpuPassTimings {
    pub pass0_us: u64,
    pub pass1_us: u64,
    pub pass2_us: u64,
    pub total_gpu_us: u64,
}

pub struct D3d11Pipeline {
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    w: u32,
    h: u32,

    cs_prep: ID3D11ComputeShader,
    cs_edges: ID3D11ComputeShader,
    cs_init: ID3D11ComputeShader,
    cs_merge: ID3D11ComputeShader,
    cs_flatten: ID3D11ComputeShader,
    cs_slots: ID3D11ComputeShader,
    cs_reduce: ID3D11ComputeShader,
    cs_final: ID3D11ComputeShader,

    cbuf: ID3D11Buffer,
    src_tex: ID3D11Texture2D,
    src_srv: ID3D11ShaderResourceView,

    feat: RwTex,
    rgba: RwTex,
    luma: [RwTex; 2],
    luma_flip: usize,
    mask: RwTex,

    labels: ID3D11UnorderedAccessView,
    slot_map: ID3D11UnorderedAccessView,
    box_count: ID3D11UnorderedAccessView,
    box_count_buf: ID3D11Buffer,
    box_accum: ID3D11UnorderedAccessView,
    out_uav: ID3D11UnorderedAccessView,
    out_buf: ID3D11Buffer,

    staging: [ID3D11Buffer; 2],
    seq: u32,
}

impl D3d11Pipeline {
    pub fn new(device: &ID3D11Device, ctx: &ID3D11DeviceContext, w: u32, h: u32) -> Result<Self> {
        let ccl = include_str!("shaders/pass2_ccl.hlsl");
        let (hw, hh) = ((w + 1) / 2, (h + 1) / 2);

        let (src_tex, src_srv) = make_input_texture(device, w, h)?;
        let (labels, _) = make_sbuf(device, hw * hh)?;
        let (slot_map, _) = make_sbuf(device, hw * hh)?;
        let (box_count, box_count_buf) = make_sbuf(device, 1)?;
        let (box_accum, _) = make_sbuf(device, MAX_SLOTS * 16)?;
        let (out_uav, out_buf) = make_sbuf(device, OUT_UINTS)?;

        Ok(Self {
            device: device.clone(),
            ctx: ctx.clone(),
            w,
            h,
            cs_prep: compile_cs(device, include_str!("shaders/pass0_prep.hlsl"), "cs_prep")?,
            cs_edges: compile_cs(device, include_str!("shaders/pass1_edges.hlsl"), "cs_edges")?,
            cs_init: compile_cs(device, ccl, "cs_ccl_init")?,
            cs_merge: compile_cs(device, ccl, "cs_ccl_merge")?,
            cs_flatten: compile_cs(device, ccl, "cs_ccl_flatten")?,
            cs_slots: compile_cs(device, ccl, "cs_assign_slots")?,
            cs_reduce: compile_cs(device, ccl, "cs_reduce_boxes")?,
            cs_final: compile_cs(device, ccl, "cs_finalize_boxes")?,
            cbuf: make_cbuf(device)?,
            src_tex,
            src_srv,
            feat: make_rw_tex(device, hw, hh, DXGI_FORMAT_R32G32B32A32_FLOAT)?,
            rgba: make_rw_tex(device, hw, hh, DXGI_FORMAT_R32G32B32A32_FLOAT)?,
            luma: [
                make_rw_tex(device, hw, hh, DXGI_FORMAT_R32_FLOAT)?,
                make_rw_tex(device, hw, hh, DXGI_FORMAT_R32_FLOAT)?,
            ],
            luma_flip: 0,
            mask: make_rw_tex(device, hw, hh, DXGI_FORMAT_R32_UINT)?,
            labels,
            slot_map,
            box_count,
            box_count_buf,
            box_accum,
            out_uav,
            out_buf,
            staging: [make_staging(device, OUT_UINTS * 4)?, make_staging(device, OUT_UINTS * 4)?],
            seq: 0,
        })
    }

    pub fn execute_frame(&mut self, bgra: &[u8]) -> Result<Vec<GpuBoxDesc>> {
        unsafe {
            upload_bgra(&self.ctx, &self.src_tex, bgra, self.w, self.h);
        }
        let srv = self.src_srv.clone();
        self.dispatch_with_srv(&srv, None).map(|(boxes, _)| boxes)
    }

    pub fn execute_frame_timed(&mut self, bgra: &[u8]) -> Result<(Vec<GpuBoxDesc>, Option<GpuPassTimings>)> {
        unsafe {
            upload_bgra(&self.ctx, &self.src_tex, bgra, self.w, self.h);
        }
        let srv = self.src_srv.clone();
        self.dispatch_with_srv(&srv, Some(true))
    }

    /// Zero-copy execution directly on a VRAM texture already resident on the same ID3D11Device.
    pub fn execute_vram_srv_timed(&mut self, srv: &ID3D11ShaderResourceView) -> Result<(Vec<GpuBoxDesc>, Option<GpuPassTimings>)> {
        self.dispatch_with_srv(srv, Some(true))
    }

    /// Pre-upload once and return the internal SRV for zero-copy VRAM benchmarking.
    pub fn upload_once_srv(&self, bgra: &[u8]) -> ID3D11ShaderResourceView {
        unsafe {
            upload_bgra(&self.ctx, &self.src_tex, bgra, self.w, self.h);
        }
        self.src_srv.clone()
    }

    fn dispatch_with_srv(
        &mut self,
        src_srv: &ID3D11ShaderResourceView,
        record_timestamps: Option<bool>,
    ) -> Result<(Vec<GpuBoxDesc>, Option<GpuPassTimings>)> {
        let (hw, hh) = ((self.w + 1) / 2, (self.h + 1) / 2);
        let (gx, gy) = (hw.div_ceil(16), hh.div_ceil(16));
        self.seq = self.seq.wrapping_add(1);
        let c = &self.ctx;

        let ts = if record_timestamps.unwrap_or(false) {
            make_ts_queries(&self.device).ok()
        } else {
            None
        };

        unsafe {
            if let Some(ref q) = ts {
                c.Begin(&q.disjoint);
                c.End(&q.t0);
            }

            write_cbuf(
                c,
                &self.cbuf,
                &FrameParams {
                    src_w: self.w,
                    src_h: self.h,
                    half_w: hw,
                    half_h: hh,
                    hdr_mode: 0,
                    frame_seq: self.seq,
                    edge_thresh: 0.08,
                    max_slots: MAX_SLOTS,
                },
            );
            c.CSSetConstantBuffers(0, Some(&[Some(self.cbuf.clone())]));

            // header counters; accum slots get re-initialised by cs_assign_slots
            let zeros = [0u32; 4];
            let hdr = D3D11_BOX { left: 0, top: 0, front: 0, right: 16, bottom: 1, back: 1 };
            let one = D3D11_BOX { right: 4, ..hdr };
            c.UpdateSubresource(&self.out_buf, 0, Some(&hdr), zeros.as_ptr() as _, 0, 0);
            c.UpdateSubresource(&self.box_count_buf, 0, Some(&one), zeros.as_ptr() as _, 0, 0);

            // pass 0
            let (cur, prev) = (self.luma_flip, 1 - self.luma_flip);
            bind_uavs(c, &[None, None, None, None, None]);
            c.CSSetShaderResources(0, Some(&[Some(src_srv.clone()), Some(self.luma[prev].srv.clone())]));
            bind_uavs(c, &[Some(self.feat.uav.clone()), Some(self.rgba.uav.clone()), Some(self.luma[cur].uav.clone())]);
            c.CSSetShader(&self.cs_prep, None);
            c.Dispatch(gx, gy, 1);
            self.luma_flip = prev;
            if let Some(ref q) = ts {
                c.End(&q.t1);
            }

            // pass 1
            bind_uavs(c, &[None, None, None]);
            c.CSSetShaderResources(0, Some(&[Some(self.feat.srv.clone()), Some(self.rgba.srv.clone())]));
            bind_uavs(c, &[Some(self.mask.uav.clone())]);
            c.CSSetShader(&self.cs_edges, None);
            c.Dispatch(gx, gy, 1);
            if let Some(ref q) = ts {
                c.End(&q.t2);
            }

            // pass 2
            bind_uavs(c, &[None]);
            c.CSSetShaderResources(
                0,
                Some(&[Some(self.mask.srv.clone()), Some(self.feat.srv.clone()), Some(self.rgba.srv.clone())]),
            );
            bind_uavs(
                c,
                &[
                    Some(self.labels.clone()),
                    Some(self.slot_map.clone()),
                    Some(self.box_count.clone()),
                    Some(self.box_accum.clone()),
                    Some(self.out_uav.clone()),
                ],
            );
            c.CSSetShader(&self.cs_init, None);
            c.Dispatch(gx, gy, 1);
            c.CSSetShader(&self.cs_merge, None);
            c.Dispatch(gx, gy, 1);
            c.CSSetShader(&self.cs_flatten, None);
            c.Dispatch(gx, gy, 1);
            c.CSSetShader(&self.cs_slots, None);
            c.Dispatch((hw * hh).div_ceil(256), 1, 1);
            c.CSSetShader(&self.cs_reduce, None);
            c.Dispatch(gx, gy, 1);
            c.CSSetShader(&self.cs_final, None);
            c.Dispatch(MAX_SLOTS / 128, 1, 1);
            if let Some(ref q) = ts {
                c.End(&q.t3);
                c.End(&q.disjoint);
            }

            bind_uavs(c, &[None, None, None, None, None]);
            c.CSSetShaderResources(0, Some(&[None, None, None]));

            // copy now, read the previous frame's copy so Map never stalls the gpu
            let wr = (self.seq & 1) as usize;
            c.CopyResource(&self.staging[wr].cast::<ID3D11Resource>()?, &self.out_buf.cast::<ID3D11Resource>()?);
            let rd = if self.seq == 1 || ts.is_some() { wr } else { 1 - wr };
            let boxes = read_boxes(c, &self.staging[rd])?;
            let timings = ts.and_then(|q| resolve_ts_queries(c, &q));
            Ok((boxes, timings))
        }
    }

    pub fn resize(&mut self, w: u32, h: u32) -> Result<()> {
        *self = Self::new(&self.device.clone(), &self.ctx.clone(), w, h)?;
        Ok(())
    }
}

unsafe fn bind_uavs(c: &ID3D11DeviceContext, uavs: &[Uav]) {
    c.CSSetUnorderedAccessViews(0, uavs.len() as u32, Some(uavs.as_ptr()), None);
}

unsafe fn read_boxes(c: &ID3D11DeviceContext, staging: &ID3D11Buffer) -> Result<Vec<GpuBoxDesc>> {
    let res: ID3D11Resource = staging.cast()?;
    let mut m = D3D11_MAPPED_SUBRESOURCE::default();
    c.Map(&res, 0, D3D11_MAP_READ, 0, Some(&mut m))?;

    let words = m.pData as *const u32;
    let n = (*words).min(MAX_SLOTS) as usize;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let r = std::slice::from_raw_parts(words.add(4 + i * 16), 16);
        out.push(GpuBoxDesc {
            x1: r[0] as u16,
            y1: (r[0] >> 16) as u16,
            x2: r[1] as u16,
            y2: (r[1] >> 16) as u16,
            pixel_count: r[2],
            perimeter_edge_count: r[3],
            corner_edge_hits: 0,
            interior_luma_var: (r[4] >> 16) as u16,
            fg_bg_contrast: r[5] as u16,
            border_sat_halo: (r[5] >> 16) as u16,
            motion_energy: r[6] as u16,
            dominant_rgba: r[7],
            dhash: r[8] as u64 | (r[9] as u64) << 32,
            flags: r[10],
            _pad: [0; 3],
        });
    }
    c.Unmap(&res, 0);
    Ok(out)
}

unsafe fn upload_bgra(c: &ID3D11DeviceContext, tex: &ID3D11Texture2D, px: &[u8], w: u32, h: u32) {
    let Ok(res) = tex.cast::<ID3D11Resource>() else { return };
    let mut m = D3D11_MAPPED_SUBRESOURCE::default();
    if c.Map(&res, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut m)).is_err() {
        return;
    }
    let row = w as usize * 4;
    let pitch = m.RowPitch as usize;
    for y in 0..h as usize {
        if (y + 1) * row > px.len() {
            break;
        }
        ptr::copy_nonoverlapping(px.as_ptr().add(y * row), (m.pData as *mut u8).add(y * pitch), row);
    }
    c.Unmap(&res, 0);
}

unsafe fn write_cbuf(c: &ID3D11DeviceContext, buf: &ID3D11Buffer, p: &FrameParams) {
    let Ok(res) = buf.cast::<ID3D11Resource>() else { return };
    let mut m = D3D11_MAPPED_SUBRESOURCE::default();
    if c.Map(&res, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut m)).is_ok() {
        ptr::copy_nonoverlapping(p as *const _ as *const u8, m.pData as *mut u8, mem::size_of::<FrameParams>());
        c.Unmap(&res, 0);
    }
}

fn compile_cs(dev: &ID3D11Device, src: &str, entry: &str) -> Result<ID3D11ComputeShader> {
    let entry_c = CString::new(entry).unwrap();
    let mut blob = None;
    let mut errs = None;
    let r = unsafe {
        D3DCompile(
            src.as_ptr() as _,
            src.len(),
            PCSTR::null(),
            None,
            None,
            PCSTR(entry_c.as_ptr() as _),
            PCSTR(b"cs_5_0\0".as_ptr()),
            0,
            0,
            &mut blob,
            Some(&mut errs),
        )
    };
    if let Err(e) = r {
        if let Some(eb) = errs {
            let msg = unsafe {
                std::slice::from_raw_parts(eb.GetBufferPointer() as *const u8, eb.GetBufferSize())
            };
            log::error!("hlsl {entry}: {}", String::from_utf8_lossy(msg));
        }
        return Err(e);
    }
    let blob = blob.unwrap();
    let code = unsafe { std::slice::from_raw_parts(blob.GetBufferPointer() as *const u8, blob.GetBufferSize()) };
    let mut cs = None;
    unsafe { dev.CreateComputeShader(code, None, Some(&mut cs))? };
    Ok(cs.unwrap())
}

fn make_cbuf(dev: &ID3D11Device) -> Result<ID3D11Buffer> {
    let desc = D3D11_BUFFER_DESC {
        ByteWidth: 32,
        Usage: D3D11_USAGE_DYNAMIC,
        BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
        CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
        MiscFlags: 0,
        StructureByteStride: 0,
    };
    let mut b = None;
    unsafe { dev.CreateBuffer(&desc, None, Some(&mut b))? };
    Ok(b.unwrap())
}

fn srv_for(dev: &ID3D11Device, res: &ID3D11Texture2D, fmt: DXGI_FORMAT) -> Result<ID3D11ShaderResourceView> {
    let desc = D3D11_SHADER_RESOURCE_VIEW_DESC {
        Format: fmt,
        ViewDimension: D3D_SRV_DIMENSION_TEXTURE2D,
        Anonymous: D3D11_SHADER_RESOURCE_VIEW_DESC_0 {
            Texture2D: D3D11_TEX2D_SRV { MostDetailedMip: 0, MipLevels: 1 },
        },
    };
    let mut v = None;
    unsafe { dev.CreateShaderResourceView(res, Some(&desc), Some(&mut v))? };
    Ok(v.unwrap())
}

fn make_input_texture(dev: &ID3D11Device, w: u32, h: u32) -> Result<(ID3D11Texture2D, ID3D11ShaderResourceView)> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: w,
        Height: h,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_DYNAMIC,
        BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
        CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
        MiscFlags: 0,
    };
    let mut t = None;
    unsafe { dev.CreateTexture2D(&desc, None, Some(&mut t))? };
    let t = t.unwrap();
    let v = srv_for(dev, &t, DXGI_FORMAT_B8G8R8A8_UNORM)?;
    Ok((t, v))
}

fn make_rw_tex(dev: &ID3D11Device, w: u32, h: u32, fmt: DXGI_FORMAT) -> Result<RwTex> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: w,
        Height: h,
        MipLevels: 1,
        ArraySize: 1,
        Format: fmt,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_UNORDERED_ACCESS.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    let mut t = None;
    unsafe { dev.CreateTexture2D(&desc, None, Some(&mut t))? };
    let t = t.unwrap();

    let udesc = D3D11_UNORDERED_ACCESS_VIEW_DESC {
        Format: fmt,
        ViewDimension: D3D11_UAV_DIMENSION_TEXTURE2D,
        Anonymous: D3D11_UNORDERED_ACCESS_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_UAV { MipSlice: 0 } },
    };
    let mut u = None;
    unsafe { dev.CreateUnorderedAccessView(&t, Some(&udesc), Some(&mut u))? };
    Ok(RwTex { uav: u.unwrap(), srv: srv_for(dev, &t, fmt)? })
}

// structured u32 buffer, matches RWStructuredBuffer<uint> in the shaders
fn make_sbuf(dev: &ID3D11Device, count: u32) -> Result<(ID3D11UnorderedAccessView, ID3D11Buffer)> {
    let desc = D3D11_BUFFER_DESC {
        ByteWidth: count * 4,
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: D3D11_BIND_UNORDERED_ACCESS.0 as u32,
        CPUAccessFlags: 0,
        MiscFlags: D3D11_RESOURCE_MISC_BUFFER_STRUCTURED.0 as u32,
        StructureByteStride: 4,
    };
    let mut b = None;
    unsafe { dev.CreateBuffer(&desc, None, Some(&mut b))? };
    let b = b.unwrap();

    let udesc = D3D11_UNORDERED_ACCESS_VIEW_DESC {
        Format: DXGI_FORMAT_UNKNOWN,
        ViewDimension: D3D11_UAV_DIMENSION_BUFFER,
        Anonymous: D3D11_UNORDERED_ACCESS_VIEW_DESC_0 {
            Buffer: D3D11_BUFFER_UAV { FirstElement: 0, NumElements: count, Flags: 0 },
        },
    };
    let mut u = None;
    unsafe { dev.CreateUnorderedAccessView(&b, Some(&udesc), Some(&mut u))? };
    Ok((u.unwrap(), b))
}

struct TsQueries {
    disjoint: ID3D11Query,
    t0: ID3D11Query,
    t1: ID3D11Query,
    t2: ID3D11Query,
    t3: ID3D11Query,
}

fn make_query(dev: &ID3D11Device, kind: D3D11_QUERY) -> Result<ID3D11Query> {
    let desc = D3D11_QUERY_DESC { Query: kind, MiscFlags: 0 };
    let mut q = None;
    unsafe { dev.CreateQuery(&desc, Some(&mut q))? };
    Ok(q.unwrap())
}

fn make_ts_queries(dev: &ID3D11Device) -> Result<TsQueries> {
    Ok(TsQueries {
        disjoint: make_query(dev, D3D11_QUERY_TIMESTAMP_DISJOINT)?,
        t0: make_query(dev, D3D11_QUERY_TIMESTAMP)?,
        t1: make_query(dev, D3D11_QUERY_TIMESTAMP)?,
        t2: make_query(dev, D3D11_QUERY_TIMESTAMP)?,
        t3: make_query(dev, D3D11_QUERY_TIMESTAMP)?,
    })
}

unsafe fn query_data<T: Default>(c: &ID3D11DeviceContext, q: &ID3D11Query) -> Option<T> {
    let mut out = T::default();
    for _ in 0..2000 {
        let hr = c.GetData(q, Some(&mut out as *mut T as *mut _), mem::size_of::<T>() as u32, 0);
        if hr.is_ok() {
            return Some(out);
        }
        std::thread::yield_now();
    }
    None
}

unsafe fn resolve_ts_queries(c: &ID3D11DeviceContext, q: &TsQueries) -> Option<GpuPassTimings> {
    let dj: D3D11_QUERY_DATA_TIMESTAMP_DISJOINT = query_data(c, &q.disjoint)?;
    if dj.Disjoint.as_bool() || dj.Frequency == 0 {
        return None;
    }
    let t0: u64 = query_data(c, &q.t0)?;
    let t1: u64 = query_data(c, &q.t1)?;
    let t2: u64 = query_data(c, &q.t2)?;
    let t3: u64 = query_data(c, &q.t3)?;
    let to_us = |a: u64, b: u64| b.saturating_sub(a).saturating_mul(1_000_000) / dj.Frequency;
    Some(GpuPassTimings {
        pass0_us: to_us(t0, t1),
        pass1_us: to_us(t1, t2),
        pass2_us: to_us(t2, t3),
        total_gpu_us: to_us(t0, t3),
    })
}

fn make_staging(dev: &ID3D11Device, bytes: u32) -> Result<ID3D11Buffer> {
    let desc = D3D11_BUFFER_DESC {
        ByteWidth: bytes,
        Usage: D3D11_USAGE_STAGING,
        BindFlags: 0,
        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
        MiscFlags: 0,
        StructureByteStride: 0,
    };
    let mut b = None;
    unsafe { dev.CreateBuffer(&desc, None, Some(&mut b))? };
    Ok(b.unwrap())
}
