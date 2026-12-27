// Copyright 2026 ZEIGARN, https://github.com/zeigarn/ZeiLand. PolyForm Noncommercial 1.0.0, never without this name: see LICENSE.
// Liquid glass. A group of rounded shapes that melt into each other is treated as one slab of glass with a curved
// edge: what is behind it is bent by Snell's law along that edge, slightly split into colours, softened, tinted, and
// lit along the rim by one light from the upper left. Outside, the slab casts a soft shadow.
cbuffer G : register(b0)
{
    float2 surface;      // size of the surface, px
    float2 origin;       // where the surface sits in the backdrop, px
    float2 backdrop;     // size of the backdrop, px
    float count;
    float blend;         // how far apart shapes start to melt together, px
    float4 bounds;       // the part of the surface to draw, px: x0 y0 x1 y1
    float4 tint;         // colour and how much of it
    float4 look;         // saturation, brightness, blur level, opacity
    float4 lens;         // width of the curved edge, thickness, dispersion, 1 / refractive index
    float4 rim;          // strength, width, light direction xy
    float4 shadow;       // opacity, softness, offset down, inner shade
    float4 glow;         // pointer light: x y radius strength
    float4 more;         // how much further the tint goes over a ground that fights with it
    float4 shapes[32];   // two each: centre and half size; radius, corner exponent
}
Texture2D behind : register(t0);     // its mips are the blurred levels
SamplerState smp : register(s0);

struct V { float4 pos : SV_Position; float2 p : TEXCOORD0; };

V vs(uint id : SV_VertexID)
{
    V o;
    float2 c = float2(id & 1, id >> 1);
    o.p = lerp(bounds.xy, bounds.zw, c);
    o.pos = float4(o.p / surface * float2(2, -2) + float2(-1, 1), 0, 1);
    return o;
}

float shape(float2 p, float4 box, float4 more)
{
    float2 q = abs(p - box.xy) - box.zw + more.x;
    float2 m = max(q, 0);
    float corner = more.y <= 2.001 ? length(m) : pow(pow(m.x, more.y) + pow(m.y, more.y) + 1e-6, 1 / more.y);
    return min(max(q.x, q.y), 0) + corner - more.x;
}

float slab(float2 p)
{
    float d = shape(p, shapes[0], shapes[1]);
    [loop] for (uint i = 1; i < (uint)count; i++)
    {
        float e = shape(p, shapes[i * 2], shapes[i * 2 + 1]);
        float h = max(blend - abs(d - e), 0) / max(blend, 1e-3);
        d = min(d, e) - h * h * h * blend / 6;
    }
    return d;
}

float3 cubic(float2 uv, float level)
{
    // Smooth magnification of a small mip: a bicubic look-up in four bilinear ones.
    float2 size = max(floor(backdrop / exp2(level)), 1);
    float2 st = uv * size - 0.5, i = floor(st), f = st - i;
    float2 f2 = f * f, f3 = f2 * f;
    float2 w0 = (1 - 3 * f + 3 * f2 - f3) / 6, w1 = (4 - 6 * f2 + 3 * f3) / 6, w2 = (1 + 3 * f + 3 * f2 - 3 * f3) / 6, w3 = f3 / 6;
    float2 g0 = w0 + w1, g1 = w2 + w3;
    float2 a = (i - 0.5 + w1 / g0) / size, b = (i + 1.5 + w3 / g1) / size;
    return g0.y * (g0.x * behind.SampleLevel(smp, float2(a.x, a.y), level).rgb + g1.x * behind.SampleLevel(smp, float2(b.x, a.y), level).rgb)
         + g1.y * (g0.x * behind.SampleLevel(smp, float2(a.x, b.y), level).rgb + g1.x * behind.SampleLevel(smp, float2(b.x, b.y), level).rgb);
}

float3 seen(float2 p, float level)
{
    float2 uv = (p + origin) / backdrop;
    if (level < 0.05) return behind.SampleLevel(smp, uv, 0).rgb;
    float l = floor(level), f = level - l;
    float3 c = cubic(uv, l);
    return f < 0.01 ? c : lerp(c, cubic(uv, l + 1), f);
}

float4 ps(V v) : SV_Target
{
    float2 p = v.p;
    float d = slab(p);
    float opacity = look.w;

    // The shadow, only outside the glass.
    float s = 0;
    if (shadow.x > 0)
    {
        float ds = slab(p - float2(0, shadow.z));
        float x = saturate(1 - (ds + shadow.y * 0.35) / (shadow.y * 1.35));
        s = shadow.x * x * x * (3 - 2 * x);
        // A thin contact line keeps the edge readable on bright pictures.
        s = max(s, shadow.x * 0.55 * saturate(1 - d / 1.5));
    }
    float cover = saturate(0.5 - d);
    if (cover <= 0) return float4(0, 0, 0, s * opacity);

    float2 n = float2(slab(p + float2(0.75, 0)) - slab(p - float2(0.75, 0)), slab(p + float2(0, 0.75)) - slab(p - float2(0, 0.75)));
    n /= max(length(n), 1e-4);

    // The edge of the slab: a convex curve, steep at the rim and flat towards the middle.
    float t = saturate(-d / lens.x);
    float u = 1 - t, u4 = u * u * u * u;
    float height = sqrt(sqrt(max(1 - u4, 1e-4)));
    float slope = min(u * u * u / (height * height * height), 6) * lens.y / lens.x;
    float3 normal = normalize(float3(n * slope, 1));
    float3 bent = refract(float3(0, 0, -1), normal, lens.w);
    float2 shift = bent.xy / max(-bent.z, 0.2) * (lens.y * height + lens.y * 0.25);

    float level = look.z;
    float3 c;
    if (t < 1 && lens.z > 0)
    {
        float split = lens.z * u;
        c.r = seen(p + shift * (1 - split), level).r;
        c.g = seen(p + shift, level).g;
        c.b = seen(p + shift * (1 + split), level).b;
    }
    else c = seen(p + shift, level);

    float grey = dot(c, float3(0.2126, 0.7152, 0.0722));
    // Dark glass on a bright picture turns muddy, light glass on a dark one grey: there the tint takes over, and the
    // colours of the ground go back. Seen from far off, so that no edge of the picture shows in it.
    float around = dot(behind.SampleLevel(smp, (p + origin) / backdrop, min(level + 2.5, more.y)).rgb, float3(0.2126, 0.7152, 0.0722));
    float own = dot(tint.rgb, float3(0.2126, 0.7152, 0.0722));
    float fight = own < 0.5 ? smoothstep(0.28, 0.80, around) : smoothstep(0.62, 0.12, around);
    c = max(lerp(grey.xxx, c, lerp(look.x, 1, fight * saturate(more.x * 1.5))), 0) * look.y;
    c = lerp(c, tint.rgb, tint.a + (1 - tint.a) * more.x * fight);

    // Light: a fine bright line along the rim, strongest where it faces the light and on the side opposite, a soft
    // sheen inside it, a little shade at the bottom. On dark pictures it is what makes the glass visible.
    float facing = dot(n, rim.zw);
    float edge = saturate(1 + d / rim.y);
    float bright = 0.09 + 1.05 * pow(saturate(facing), 1.5) + 0.12 * pow(saturate(-facing), 3);
    const float3 lamp = float3(1, 0.965, 0.90);
    c = lerp(c, lamp, saturate(rim.x * bright * edge * edge));
    c += rim.x * 0.17 * u4 * (0.12 + 0.88 * saturate(facing)) * lamp;
    c -= shadow.w * u4 * saturate(n.y);

    float2 g = (p - glow.xy) / max(glow.z, 1);
    c += glow.w * exp(-dot(g, g) * 2.5);

    float alpha = cover + s * (1 - cover);
    return float4(saturate(c) * cover, alpha) * opacity;
}
