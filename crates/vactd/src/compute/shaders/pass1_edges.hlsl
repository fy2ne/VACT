cbuffer FrameParams : register(b0) {
    uint src_w;
    uint src_h;
    uint half_w;
    uint half_h;
    uint hdr_mode;
    uint frame_seq;
    float edge_thresh;
    uint _pad0;
};

Texture2D<float4> half_feat : register(t0);
Texture2D<float4> half_rgba : register(t1);
RWTexture2D<uint> mask_tex : register(u0);

groupshared float4 s_feat[18][18];
groupshared float s_sat[18][18];

[numthreads(16, 16, 1)]
void cs_edges(uint3 dtid : SV_DispatchThreadID, uint3 gtid : SV_GroupThreadID, uint3 gid : SV_GroupID) {
    int base_x = int(gid.x * 16) - 1;
    int base_y = int(gid.y * 16) - 1;

    uint tid = gtid.y * 16 + gtid.x;
    // 18x18 = 324 samples loaded cooperatively by 256 threads (2 rounds).
    for (uint i = tid; i < 324; i += 256) {
        uint ly = i / 18;
        uint lx = i % 18;
        int sx = clamp(base_x + int(lx), 0, int(half_w) - 1);
        int sy = clamp(base_y + int(ly), 0, int(half_h) - 1);
        s_feat[ly][lx] = half_feat.Load(int3(sx, sy, 0));
        s_sat[ly][lx] = half_rgba.Load(int3(sx, sy, 0)).a;
    }

    GroupMemoryBarrierWithGroupSync();

    if (dtid.x >= half_w || dtid.y >= half_h) {
        return;
    }

    uint cx = gtid.x + 1;
    uint cy = gtid.y + 1;

    float3 tl = s_feat[cy - 1][cx - 1].xyz;
    float3 tc = s_feat[cy - 1][cx].xyz;
    float3 tr = s_feat[cy - 1][cx + 1].xyz;
    float3 ml = s_feat[cy][cx - 1].xyz;
    float3 mc = s_feat[cy][cx].xyz;
    float3 mr = s_feat[cy][cx + 1].xyz;
    float3 bl = s_feat[cy + 1][cx - 1].xyz;
    float3 bc = s_feat[cy + 1][cx].xyz;
    float3 br = s_feat[cy + 1][cx + 1].xyz;

    float3 gx = (-tl + tr) + 2.0 * (-ml + mr) + (-bl + br);
    float3 gy = (-tl - 2.0 * tc - tr) + (bl + 2.0 * bc + br);

    // Weight chroma gradients alongside luma so isoluminant colored buttons produce strong edges.
    float grad_l = sqrt(gx.x * gx.x + gy.x * gy.x) * 0.25;
    float grad_a = sqrt(gx.y * gx.y + gy.y * gy.y) * 0.25;
    float grad_b = sqrt(gx.z * gx.z + gy.z * gy.z) * 0.25;
    float grad = saturate(sqrt(grad_l * grad_l + 0.7 * grad_a * grad_a + 0.7 * grad_b * grad_b));

    float min_l = min(min(tl.x, tc.x), min(min(tr.x, ml.x), min(min(mc.x, mr.x), min(bl.x, min(bc.x, br.x)))));
    float max_l = max(max(tl.x, tc.x), max(max(tr.x, ml.x), max(max(mc.x, mr.x), max(bl.x, max(bc.x, br.x)))));
    float local_contrast = saturate(max_l - min_l);

    float sat_c = s_sat[cy][cx];
    float sat_nbr = max(max(s_sat[cy - 1][cx], s_sat[cy + 1][cx]), max(s_sat[cy][cx - 1], s_sat[cy][cx + 1]));
    float motion = s_feat[cy][cx].w;

    bool is_edge = grad >= edge_thresh;
    bool is_motion = motion >= 0.06;
    bool is_sat_halo = (is_edge || local_contrast >= 0.12) && max(sat_c, sat_nbr) >= 0.42;

    uint flags = (is_edge ? 1u : 0u)
        | (is_motion ? 2u : 0u)
        | (is_sat_halo ? 4u : 0u);

    uint q_grad = uint(saturate(grad) * 255.0 + 0.5) & 0xFFu;
    uint q_contrast = uint(local_contrast * 255.0 + 0.5) & 0xFFu;
    uint q_sat = uint(saturate(max(sat_c, sat_nbr)) * 255.0 + 0.5) & 0xFFu;

    mask_tex[dtid.xy] = flags | (q_grad << 8) | (q_contrast << 16) | (q_sat << 24);
}
