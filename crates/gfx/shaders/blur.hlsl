// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
// The backdrop's blurred levels: every mip is made from the one above it and then smoothed, so the glass can
// pick any blur with one trilinear look-up.
cbuffer B : register(b0) { float2 texel; float2 dir; float4 area; }   // area: uv offset and scale of the source
Texture2D src : register(t0);
SamplerState smp : register(s0);

struct V { float4 pos : SV_Position; float2 uv : TEXCOORD0; };

V vs(uint id : SV_VertexID)
{
    V o;
    float2 uv = float2((id << 1) & 2, id & 2);
    o.pos = float4(uv * float2(2, -2) + float2(-1, 1), 0, 1);
    o.uv = uv;
    return o;
}

float4 down(V i) : SV_Target
{
    float2 o = texel;
    float3 c = src.SampleLevel(smp, i.uv, 0).rgb * 0.25;
    c += (src.SampleLevel(smp, i.uv + float2(-o.x, -o.y), 0).rgb + src.SampleLevel(smp, i.uv + float2(o.x, -o.y), 0).rgb
        + src.SampleLevel(smp, i.uv + float2(-o.x, o.y), 0).rgb + src.SampleLevel(smp, i.uv + float2(o.x, o.y), 0).rgb) * 0.1875;
    return float4(c, 1);
}

float4 gauss(V i) : SV_Target
{
    static const float w[4] = { 0.2270270, 0.1945946, 0.1216216, 0.0702703 };
    float3 c = src.SampleLevel(smp, i.uv, 0).rgb * 0.227027;
    c += (src.SampleLevel(smp, i.uv + dir * texel * 1.3846154, 0).rgb + src.SampleLevel(smp, i.uv - dir * texel * 1.3846154, 0).rgb) * 0.3162162;
    c += (src.SampleLevel(smp, i.uv + dir * texel * 3.2307692, 0).rgb + src.SampleLevel(smp, i.uv - dir * texel * 3.2307692, 0).rgb) * 0.0702703;
    return float4(c, 1);
}
