// FSR 4 frame generation car fix (crates/foolery-gpu/src/fgcar/post.rs).
//
// FSR 4's generator is AMD's machine-learned model, shipped signed: its passes
// cannot be swapped as FSR 3.1's are. So the generated frame is corrected
// after AMD has written it. Where the car's mark (mask.hlsl's field, this
// frame's mark in x, the previous frame's in y) says a vehicle body is or was,
// or the strip of road it uncovers, or the zone its shadow falls in, the
// generated colour leans toward the real frame's: the colour the generator
// drags across the road is replaced by what the real frame shows there.
//
// The field is at render size; the pictures at output size. Row 0 of the
// field holds the zoom's bits, not a mark, and is skipped.

Texture2D<float2> Field : register(t0);       // render size, RG16F
Texture2D<float4> Real : register(t1);        // the real frame (the generated one's later neighbour)
Texture2D<float4> Generated : register(t2);   // a copy of AMD's generated frame
RWTexture2D<float4> Out : register(u0);       // AMD's generated frame, written back

cbuffer Settings : register(b0)
{
    uint2 OutSize;
    uint2 FieldSize;
    uint2 RealSize;
    float Unit;            // the field's value of a marked body pixel (mask.rs field_unit)
    float BodyStrength;    // 0..1: how far a body or uncovered-road pixel leans to the real frame
    float ZoneStrength;    // 0..1: the same for the strips and the shadow's zone, scaled by their level
    float3 Pad;
}

// Field texels around each output pixel: covers the upscale between them.
static const int Reach = 1;

[numthreads(8, 8, 1)]
void main(uint2 p : SV_DispatchThreadID)
{
    if (any(p >= OutSize))
        return;
    const float2 uv = (float2(p) + 0.5f) / float2(OutSize);
    const int2 last = int2(FieldSize) - 1;
    const int2 q = min(int2(uv * float2(FieldSize)), last);
    float level = 0.0f;
    for (int y = -Reach; y <= Reach; ++y)
    {
        for (int x = -Reach; x <= Reach; ++x)
        {
            const int2 at = clamp(q + int2(x, y), int2(0, 1), last);
            const float2 f = Field.Load(int3(at, 0));
            level = max(level, max(f.x, f.y));
        }
    }
    const float4 generated = Generated.Load(int3(p, 0));
    if (level <= 0.0f || Unit <= 0.0f)
    {
        Out[p] = generated;
        return;
    }
    const float ratio = level / Unit;
    // Bodies (and NPC vehicles) are marked Unit; strips and the shadow's zone below it.
    const float w = ratio >= 0.95f ? BodyStrength : saturate(ratio) * ZoneStrength;
    const int2 r = min(int2(uv * float2(RealSize)), int2(RealSize) - 1);
    const float4 real = Real.Load(int3(r, 0));
    Out[p] = lerp(generated, real, w);
}
