cbuffer FrameParams : register(b0) {
    uint src_w;
    uint src_h;
    uint half_w;
    uint half_h;
    uint hdr_mode;
    uint frame_seq;
    float edge_thresh;
    uint max_slots;
};

Texture2D<uint> mask_tex : register(t0);
Texture2D<float4> half_feat : register(t1);
Texture2D<float4> half_rgba : register(t2);

RWStructuredBuffer<uint> labels : register(u0);
RWStructuredBuffer<uint> slot_map : register(u1);
RWStructuredBuffer<uint> box_count : register(u2);
RWStructuredBuffer<uint> box_accum : register(u3);
RWStructuredBuffer<uint> out_boxes : register(u4);

// box_accum stride = 16 uints (64 bytes per slot)
// [0] min_x, [1] min_y, [2] max_x, [3] max_y,
// [4] count, [5] edge_hits, [6] motion_hits, [7] halo_hits,
// [8] luma_sum, [9] luma_sq_sum, [10] r_sum, [11] g_sum,
// [12] b_sum, [13] contrast_sum, [14] corner_hits, [15] is_edge_comp

// out_boxes layout:
// index 0..3 = header [valid_count, 0, 0, 0]
// then valid_count * 16 uints matching Rust GpuBoxDesc (64 bytes)

groupshared uint s_lbl[256];
groupshared uint s_edge[256];

[numthreads(16, 16, 1)]
void cs_ccl_init(uint3 dtid : SV_DispatchThreadID, uint3 gtid : SV_GroupThreadID, uint3 gid : SV_GroupID) {
    uint tid = gtid.y * 16 + gtid.x;
    bool in_bounds = dtid.x < half_w && dtid.y < half_h;

    uint e = 0;
    if (in_bounds) {
        e = mask_tex.Load(int3(dtid.xy, 0)) & 1u;
    }
    s_edge[tid] = e;
    s_lbl[tid] = tid;
    GroupMemoryBarrierWithGroupSync();

    // Suppress isolated 1x1 noise specks inside the tile so slots are not wasted.
    if (in_bounds && gtid.x > 0 && gtid.x < 15 && gtid.y > 0 && gtid.y < 15) {
        uint same_cnt = (s_edge[tid - 1] == e ? 1 : 0)
            + (s_edge[tid + 1] == e ? 1 : 0)
            + (s_edge[tid - 16] == e ? 1 : 0)
            + (s_edge[tid + 16] == e ? 1 : 0);
        if (same_cnt == 0) {
            e = 1u - e;
        }
    }
    GroupMemoryBarrierWithGroupSync();
    s_edge[tid] = e;
    GroupMemoryBarrierWithGroupSync();

    {
        for (uint iter = 0; iter < 4; iter++) {
            uint cur = s_lbl[tid];
            if (gtid.x > 0 && s_edge[tid - 1] == e) {
                cur = min(cur, s_lbl[tid - 1]);
            }
            if (gtid.x < 15 && dtid.x + 1 < half_w && s_edge[tid + 1] == e) {
                cur = min(cur, s_lbl[tid + 1]);
            }
            if (gtid.y > 0 && s_edge[tid - 16] == e) {
                cur = min(cur, s_lbl[tid - 16]);
            }
            if (gtid.y < 15 && dtid.y + 1 < half_h && s_edge[tid + 16] == e) {
                cur = min(cur, s_lbl[tid + 16]);
            }
            s_lbl[tid] = cur;
            GroupMemoryBarrierWithGroupSync();

            // Pointer jumping converges 16x16 regions in 4 iterations (8 barriers vs 24).
            s_lbl[tid] = s_lbl[s_lbl[tid]];
            GroupMemoryBarrierWithGroupSync();
        }

        uint root_tid = s_lbl[tid];
        uint rx = gid.x * 16 + (root_tid & 15u);
        uint ry = gid.y * 16 + (root_tid >> 4);
        if (in_bounds) {
            labels[dtid.y * half_w + dtid.x] = ry * half_w + rx;
        }
    }
}

uint find_root(uint idx) {
    uint r = idx;
    [loop]
    for (uint steps = 0; steps < 64; steps++) {
        uint parent = labels[r];
        if (parent == r) {
            return r;
        }
        r = parent;
    }
    return r;
}

void unite_pixels(uint a, uint b) {
    uint r1 = find_root(a);
    uint r2 = find_root(b);
    [loop]
    for (uint steps = 0; steps < 64 && r1 != r2; steps++) {
        uint hi = max(r1, r2);
        uint lo = min(r1, r2);
        uint orig;
        InterlockedMin(labels[hi], lo, orig);
        if (orig == hi) {
            break;
        }
        r1 = find_root(orig);
        r2 = find_root(lo);
    }
}

[numthreads(16, 16, 1)]
void cs_ccl_merge(uint3 dtid : SV_DispatchThreadID, uint3 gtid : SV_GroupThreadID) {
    if (dtid.x >= half_w || dtid.y >= half_h) {
        return;
    }
    uint idx = dtid.y * half_w + dtid.x;
    uint e = mask_tex.Load(int3(dtid.xy, 0)) & 1u;

    if (gtid.x == 15 && dtid.x + 1 < half_w) {
        uint ne = mask_tex.Load(int3(dtid.x + 1, dtid.y, 0)) & 1u;
        if (ne == e) {
            unite_pixels(idx, idx + 1);
        }
    }
    if (gtid.y == 15 && dtid.y + 1 < half_h) {
        uint ne = mask_tex.Load(int3(dtid.x, dtid.y + 1, 0)) & 1u;
        if (ne == e) {
            unite_pixels(idx, idx + half_w);
        }
    }
}

[numthreads(16, 16, 1)]
void cs_ccl_flatten(uint3 dtid : SV_DispatchThreadID) {
    if (dtid.x >= half_w || dtid.y >= half_h) {
        return;
    }
    uint idx = dtid.y * half_w + dtid.x;
    labels[idx] = find_root(idx);
}

[numthreads(256, 1, 1)]
void cs_assign_slots(uint3 dtid : SV_DispatchThreadID) {
    uint total = half_w * half_h;
    uint idx = dtid.x;
    if (idx >= total) {
        return;
    }

    if (labels[idx] == idx) {
        uint slot = 0;
        InterlockedAdd(box_count[0], 1u, slot);
        if (slot < max_slots) {
            slot_map[idx] = slot + 1u;
            uint base = slot * 16u;
            box_accum[base + 0] = 0xFFFFu;
            box_accum[base + 1] = 0xFFFFu;
            box_accum[base + 2] = 0u;
            box_accum[base + 3] = 0u;
            for (uint k = 4; k < 16; k++) {
                box_accum[base + k] = 0u;
            }
            uint gy = idx / half_w;
            uint gx = idx - gy * half_w;
            box_accum[base + 15] = mask_tex.Load(int3(gx, gy, 0)) & 1u;
        } else {
            slot_map[idx] = 0u;
        }
    } else {
        slot_map[idx] = 0u;
    }
}

groupshared uint s_dom_slot;
groupshared uint s_min_x;
groupshared uint s_min_y;
groupshared uint s_max_x;
groupshared uint s_max_y;
groupshared uint s_count;
groupshared uint s_edge_hits;
groupshared uint s_motion_hits;
groupshared uint s_halo_hits;
groupshared uint s_luma_sum;
groupshared uint s_luma_sq;
groupshared uint s_r_sum;
groupshared uint s_g_sum;
groupshared uint s_b_sum;
groupshared uint s_contrast_sum;
groupshared uint s_stat_cnt;

[numthreads(16, 16, 1)]
void cs_reduce_boxes(uint3 dtid : SV_DispatchThreadID, uint3 gtid : SV_GroupThreadID, uint3 gid : SV_GroupID) {
    uint tid = gtid.y * 16 + gtid.x;
    if (tid == 0) {
        uint cx = min(gid.x * 16 + 8, half_w - 1);
        uint cy = min(gid.y * 16 + 8, half_h - 1);
        uint croot = labels[cy * half_w + cx];
        s_dom_slot = slot_map[croot];
        s_min_x = 0xFFFFu;
        s_min_y = 0xFFFFu;
        s_max_x = 0u;
        s_max_y = 0u;
        s_count = 0u;
        s_edge_hits = 0u;
        s_motion_hits = 0u;
        s_halo_hits = 0u;
        s_luma_sum = 0u;
        s_luma_sq = 0u;
        s_r_sum = 0u;
        s_g_sum = 0u;
        s_b_sum = 0u;
        s_contrast_sum = 0u;
        s_stat_cnt = 0u;
    }
    GroupMemoryBarrierWithGroupSync();

    if (dtid.x < half_w && dtid.y < half_h) {
        uint idx = dtid.y * half_w + dtid.x;
        uint root = labels[idx];
        uint sp1 = slot_map[root];
        if (sp1 != 0u) {
            uint m = mask_tex.Load(int3(dtid.xy, 0));
            uint is_edge = m & 1u;
            uint is_mot = (m >> 1) & 1u;
            uint is_halo = (m >> 2) & 1u;
            bool sample_stats = (((dtid.x | dtid.y) & 1u) == 0u);

            uint l_byte = 0u, r_byte = 0u, g_byte = 0u, b_byte = 0u, q_contrast = 0u;
            if (sample_stats) {
                q_contrast = (m >> 16) & 0xFFu;
                float4 feat = half_feat.Load(int3(dtid.xy, 0));
                float4 rgba = half_rgba.Load(int3(dtid.xy, 0));
                l_byte = uint(feat.x * 255.0 + 0.5) & 0xFFu;
                r_byte = uint(rgba.r * 255.0 + 0.5) & 0xFFu;
                g_byte = uint(rgba.g * 255.0 + 0.5) & 0xFFu;
                b_byte = uint(rgba.b * 255.0 + 0.5) & 0xFFu;
            }

            if (sp1 == s_dom_slot) {
                uint dummy;
                if (dtid.x < s_min_x) InterlockedMin(s_min_x, dtid.x, dummy);
                if (dtid.y < s_min_y) InterlockedMin(s_min_y, dtid.y, dummy);
                if (dtid.x > s_max_x) InterlockedMax(s_max_x, dtid.x, dummy);
                if (dtid.y > s_max_y) InterlockedMax(s_max_y, dtid.y, dummy);
                InterlockedAdd(s_count, 1u, dummy);
                if (is_edge != 0u) InterlockedAdd(s_edge_hits, 1u, dummy);
                if (is_mot != 0u) InterlockedAdd(s_motion_hits, 1u, dummy);
                if (is_halo != 0u) InterlockedAdd(s_halo_hits, 1u, dummy);
                if (sample_stats) {
                    InterlockedAdd(s_stat_cnt, 1u, dummy);
                    InterlockedAdd(s_luma_sum, l_byte, dummy);
                    InterlockedAdd(s_luma_sq, l_byte * l_byte, dummy);
                    InterlockedAdd(s_r_sum, r_byte, dummy);
                    InterlockedAdd(s_g_sum, g_byte, dummy);
                    InterlockedAdd(s_b_sum, b_byte, dummy);
                    InterlockedAdd(s_contrast_sum, q_contrast, dummy);
                }
            } else {
                uint base = (sp1 - 1u) * 16u;
                uint dummy;
                if (dtid.x < box_accum[base + 0]) InterlockedMin(box_accum[base + 0], dtid.x, dummy);
                if (dtid.y < box_accum[base + 1]) InterlockedMin(box_accum[base + 1], dtid.y, dummy);
                if (dtid.x > box_accum[base + 2]) InterlockedMax(box_accum[base + 2], dtid.x, dummy);
                if (dtid.y > box_accum[base + 3]) InterlockedMax(box_accum[base + 3], dtid.y, dummy);
                InterlockedAdd(box_accum[base + 4], 1u, dummy);
                if (is_edge != 0u) InterlockedAdd(box_accum[base + 5], 1u, dummy);
                if (is_mot != 0u) InterlockedAdd(box_accum[base + 6], 1u, dummy);
                if (is_halo != 0u) InterlockedAdd(box_accum[base + 7], 1u, dummy);
                if (sample_stats) {
                    InterlockedAdd(box_accum[base + 14], 1u, dummy);
                    InterlockedAdd(box_accum[base + 8], l_byte, dummy);
                    InterlockedAdd(box_accum[base + 9], l_byte * l_byte, dummy);
                    InterlockedAdd(box_accum[base + 10], r_byte, dummy);
                    InterlockedAdd(box_accum[base + 11], g_byte, dummy);
                    InterlockedAdd(box_accum[base + 12], b_byte, dummy);
                    InterlockedAdd(box_accum[base + 13], q_contrast, dummy);
                }
            }
        }
    }

    GroupMemoryBarrierWithGroupSync();

    if (tid == 0 && s_dom_slot != 0u && s_count > 0u) {
        uint base = (s_dom_slot - 1u) * 16u;
        uint dummy;
        if (s_min_x < box_accum[base + 0]) InterlockedMin(box_accum[base + 0], s_min_x, dummy);
        if (s_min_y < box_accum[base + 1]) InterlockedMin(box_accum[base + 1], s_min_y, dummy);
        if (s_max_x > box_accum[base + 2]) InterlockedMax(box_accum[base + 2], s_max_x, dummy);
        if (s_max_y > box_accum[base + 3]) InterlockedMax(box_accum[base + 3], s_max_y, dummy);
        InterlockedAdd(box_accum[base + 4], s_count, dummy);
        if (s_edge_hits > 0u) InterlockedAdd(box_accum[base + 5], s_edge_hits, dummy);
        if (s_motion_hits > 0u) InterlockedAdd(box_accum[base + 6], s_motion_hits, dummy);
        if (s_halo_hits > 0u) InterlockedAdd(box_accum[base + 7], s_halo_hits, dummy);
        if (s_stat_cnt > 0u) {
            InterlockedAdd(box_accum[base + 14], s_stat_cnt, dummy);
            InterlockedAdd(box_accum[base + 8], s_luma_sum, dummy);
            InterlockedAdd(box_accum[base + 9], s_luma_sq, dummy);
            InterlockedAdd(box_accum[base + 10], s_r_sum, dummy);
            InterlockedAdd(box_accum[base + 11], s_g_sum, dummy);
            InterlockedAdd(box_accum[base + 12], s_b_sum, dummy);
            InterlockedAdd(box_accum[base + 13], s_contrast_sum, dummy);
        }
    }
}

void compute_halfres_dhash(uint hx1, uint hy1, uint hx2, uint hy2, out uint lo, out uint hi) {
    float grid[8][9];
    uint rw = max(hx2 - hx1, 1u);
    uint rh = max(hy2 - hy1, 1u);

    for (uint gy = 0; gy < 8; gy++) {
        uint cy1 = hy1 + (gy * rh) / 8;
        uint cy2 = min(hy2, max(cy1 + 1, hy1 + ((gy + 1) * rh) / 8));
        for (uint gx = 0; gx < 9; gx++) {
            uint cx1 = hx1 + (gx * rw) / 9;
            uint cx2 = min(hx2, max(cx1 + 1, hx1 + ((gx + 1) * rw) / 9));

            // Sample 2x2 grid inside each sub-cell to keep finalize shader crisp and fast.
            uint sx_a = min(cx1, half_w - 1);
            uint sx_b = min((cx1 + cx2) / 2, half_w - 1);
            uint sy_a = min(cy1, half_h - 1);
            uint sy_b = min((cy1 + cy2) / 2, half_h - 1);

            float sum = half_feat.Load(int3(sx_a, sy_a, 0)).x
                + half_feat.Load(int3(sx_b, sy_a, 0)).x
                + half_feat.Load(int3(sx_a, sy_b, 0)).x
                + half_feat.Load(int3(sx_b, sy_b, 0)).x;
            grid[gy][gx] = sum * 0.25;
        }
    }

    hi = 0u;
    lo = 0u;
    // MSB-first bit ordering matching Rust vact_core::phash::compute_dhash.
    for (uint r = 0; r < 4; r++) {
        for (uint c = 0; c < 8; c++) {
            uint bit = (grid[r][c] > grid[r][c + 1]) ? 1u : 0u;
            hi = (hi << 1) | bit;
        }
    }
    for (uint r2 = 4; r2 < 8; r2++) {
        for (uint c2 = 0; c2 < 8; c2++) {
            uint bit = (grid[r2][c2] > grid[r2][c2 + 1]) ? 1u : 0u;
            lo = (lo << 1) | bit;
        }
    }
}

[numthreads(128, 1, 1)]
void cs_finalize_boxes(uint3 dtid : SV_DispatchThreadID) {
    uint total_slots = min(box_count[0], max_slots);
    uint slot = dtid.x;
    if (slot >= total_slots) {
        return;
    }

    uint base = slot * 16u;
    uint hx1 = box_accum[base + 0];
    uint hy1 = box_accum[base + 1];
    uint hx2 = box_accum[base + 2] + 1u;
    uint hy2 = box_accum[base + 3] + 1u;
    uint cnt = box_accum[base + 4];
    if (cnt < 4u || hx2 <= hx1 || hy2 <= hy1) {
        return;
    }

    uint hw = hx2 - hx1;
    uint hh = hy2 - hy1;
    uint half_area = hw * hh;
    uint total_half = half_w * half_h;

    uint is_edge_comp = box_accum[base + 15];
    uint mot_hits = box_accum[base + 6];

    // Preserve thin tall oscillating carets (1-2 half-px wide, >=5 half-px tall) even if small area.
    bool is_caret_like = (hw <= 2u && hh >= 5u && hh <= 16u && mot_hits > 0u);

    if (!is_caret_like) {
        if (hw < 2u || hh < 2u || half_area < 9u) {
            return;
        }
        // Reject full-screen background slab (>92%) and sparse window-wide edge meshes.
        if (half_area * 100u > total_half * 92u) {
            return;
        }
        if (is_edge_comp != 0u && half_area * 100u > total_half * 18u && cnt * 100u < half_area * 18u) {
            return;
        }
    }

    uint out_idx = 0;
    InterlockedAdd(out_boxes[0], 1u, out_idx);
    // out_boxes header is 4 uints; capacity holds up to 1024 records.
    if (out_idx >= 1024u) {
        return;
    }

    uint fx1 = min(hx1 * 2u, src_w);
    uint fy1 = min(hy1 * 2u, src_h);
    uint fx2 = min(hx2 * 2u, src_w);
    uint fy2 = min(hy2 * 2u, src_h);

    uint scnt = max(box_accum[base + 14], 1u);
    uint mean_l = box_accum[base + 8] / scnt;
    uint mean_l_sq = box_accum[base + 9] / scnt;
    uint luma_var = (mean_l_sq > mean_l * mean_l) ? (mean_l_sq - mean_l * mean_l) : 0u;
    uint fg_contrast = box_accum[base + 13] / scnt;
    uint halo_ratio = (box_accum[base + 7] * 255u) / max(hw + hh, 1u);
    uint mot_energy = min(65535u, (mot_hits * 255u) / cnt);

    uint avg_r = min(255u, box_accum[base + 10] / scnt);
    uint avg_g = min(255u, box_accum[base + 11] / scnt);
    uint avg_b = min(255u, box_accum[base + 12] / scnt);
    uint dom_rgba = avg_r | (avg_g << 8) | (avg_b << 16) | (255u << 24);

    uint dhash_lo = 0u;
    uint dhash_hi = 0u;
    compute_halfres_dhash(hx1, hy1, hx2, hy2, dhash_lo, dhash_hi);

    uint vflags = 0u;
    if (mot_energy >= 15u) vflags |= (1u << 4);        // ANIMATING
    if (is_caret_like) vflags |= (1u << 6);            // HAS_CARET_OSC
    if (halo_ratio >= 45u) vflags |= (1u << 0) | (1u << 7); // FOCUSED | FOCUS_RING

    uint dst = 4u + out_idx * 16u;
    out_boxes[dst + 0] = (fx1 & 0xFFFFu) | ((fy1 & 0xFFFFu) << 16);
    out_boxes[dst + 1] = (fx2 & 0xFFFFu) | ((fy2 & 0xFFFFu) << 16);
    out_boxes[dst + 2] = cnt * 4u;
    out_boxes[dst + 3] = box_accum[base + 5] * 2u;
    out_boxes[dst + 4] = min(luma_var, 65535u) << 16;
    out_boxes[dst + 5] = (min(fg_contrast, 65535u)) | ((min(halo_ratio, 65535u)) << 16);
    out_boxes[dst + 6] = min(mot_energy, 65535u);
    out_boxes[dst + 7] = dom_rgba;
    out_boxes[dst + 8] = dhash_lo;
    out_boxes[dst + 9] = dhash_hi;
    out_boxes[dst + 10] = vflags;
    out_boxes[dst + 11] = 0u;
    out_boxes[dst + 12] = 0u;
    out_boxes[dst + 13] = 0u;
    out_boxes[dst + 14] = 0u;
    out_boxes[dst + 15] = 0u;
}
