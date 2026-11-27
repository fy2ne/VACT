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

Texture2D<float4> src_tex : register(t0);
Texture2D<float> prev_luma : register(t1);

RWTexture2D<float4> half_feat : register(u0);
RWTexture2D<float4> half_rgba : register(u1);
RWTexture2D<float> curr_luma : register(u2);

float3 linear_to_srgb_approx(float3 c) {
    c = max(c, 0.0);
    // scRGB HDR uses >1.0 linear values; Reinhard keeps SDR [0..1] intact and compresses HDR peaks smoothly.
    if (hdr_mode != 0) {
        c = c / (1.0 + c);
    }
    return saturate(c);
}

float3 rgb_to_lab_norm(float3 rgb) {
    float r = rgb.r;
    float g = rgb.g;
    float b = rgb.b;

    float l = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    // Fast opponent color channels normalized around 0.5 for R8G8B8A8_UNORM storage.
    float a = 0.5 + 0.5 * (r - g);
    float b_opp = 0.5 + 0.25 * (r + g - 2.0 * b);
    return float3(saturate(l), saturate(a), saturate(b_opp));
}

[numthreads(16, 16, 1)]
void cs_prep(uint3 dtid : SV_DispatchThreadID) {
    if (dtid.x >= half_w || dtid.y >= half_h) {
        return;
    }

    uint sx0 = min(dtid.x * 2, src_w - 1);
    uint sy0 = min(dtid.y * 2, src_h - 1);
    uint sx1 = min(sx0 + 1, src_w - 1);
    uint sy1 = min(sy0 + 1, src_h - 1);

    float3 c00 = linear_to_srgb_approx(src_tex.Load(int3(sx0, sy0, 0)).rgb);
    float3 c10 = linear_to_srgb_approx(src_tex.Load(int3(sx1, sy0, 0)).rgb);
    float3 c01 = linear_to_srgb_approx(src_tex.Load(int3(sx0, sy1, 0)).rgb);
    float3 c11 = linear_to_srgb_approx(src_tex.Load(int3(sx1, sy1, 0)).rgb);

    float3 avg_rgb = 0.25 * (c00 + c10 + c01 + c11);
    float3 lab = rgb_to_lab_norm(avg_rgb);

    float prev_l = prev_luma.Load(int3(dtid.x, dtid.y, 0));
    float delta_l = (frame_seq <= 1) ? 0.0 : abs(lab.x - prev_l);

    float max_c = max(avg_rgb.r, max(avg_rgb.g, avg_rgb.b));
    float min_c = min(avg_rgb.r, min(avg_rgb.g, avg_rgb.b));
    float sat = (max_c > 0.001) ? ((max_c - min_c) / max_c) : 0.0;

    curr_luma[dtid.xy] = lab.x;
    half_feat[dtid.xy] = float4(lab.x, lab.y, lab.z, saturate(delta_l * 2.0));
    half_rgba[dtid.xy] = float4(avg_rgb.r, avg_rgb.g, avg_rgb.b, saturate(sat));
}
