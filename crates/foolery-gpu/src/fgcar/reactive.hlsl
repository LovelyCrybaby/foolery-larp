// Motion-validated vehicle reactive mask for temporal upscalers (FSR 4, FSR 3.1, XeSS).
//
// PASS 0 (MARK): snapshots this frame's vehicle stencil mask (`stencil & StencilBits != 0`).
// PASS 1 (BUILD): combines the title's optional reactive mask with a targeted boost on:
//   1. Vehicle pixels whose motion vectors miss the previous frame's vehicle silhouette
//      (broken/zero MVs on NPC meshes, wheels, glass, or disoccluded vehicle edges).
//   2. Background/road pixels whose reprojected history (`p + mvPx`) was covered by a
//      vehicle in the previous frame (`curr_veh == 0 && prev_at_mv != 0`).
//   3. Moving vehicle silhouettes & their immediate under-chassis contact-shadow band,
//      while keeping the nearly still player car interior at zero boost for crisp TAA.

Texture2D<uint2> Stencil : register(t0);
Texture2D<float2> Motion : register(t1);
Texture2D<uint> MarkBefore : register(t2);
Texture2D<float4> TitleReactive : register(t3);

RWTexture2D<uint> Mark : register(u0);
RWTexture2D<float> OutReactive : register(u1);

cbuffer Settings : register(b0)
{
    uint2 RenderSize;
    uint2 PrevRenderSize;
    uint2 VectorsSize;
    uint2 TitleReactiveSize;
    float2 MotionScale;
    uint StencilBits;
    uint BeforeValid;
    uint HasTitleReactive;
};

bool VehicleStencil(int2 p)
{
    return (Stencil.Load(int3(p, 0)).g & StencilBits) != 0u;
}

float2 MotionRenderPx(int2 p)
{
    const float2 toVectors = float2(VectorsSize) / float2(RenderSize);
    const uint2 v = min(uint2((float2(p) + 0.5f) * toVectors), VectorsSize - 1u);
    return Motion.Load(int3(v, 0)).xy * MotionScale / toVectors;
}

bool PrevVehicleAt(int2 q)
{
    const int2 c = clamp(q, int2(0, 0), int2(PrevRenderSize) - 1);
    return MarkBefore.Load(int3(c, 0)) != 0u;
}

bool PrevVehicle3x3(int2 q)
{
    const int2 hi = int2(PrevRenderSize) - 1;
    [unroll]
    for (int y = -1; y <= 1; ++y)
    {
        [unroll]
        for (int x = -1; x <= 1; ++x)
        {
            const int2 c = clamp(q + int2(x, y), int2(0, 0), hi);
            if (MarkBefore.Load(int3(c, 0)) != 0u)
                return true;
        }
    }
    return false;
}

#if PASS == 0

[numthreads(8, 8, 1)]
void main(uint2 p : SV_DispatchThreadID)
{
    if (any(p >= RenderSize))
        return;
    Mark[p] = VehicleStencil(int2(p)) ? 1u : 0u;
}

#elif PASS == 1

[numthreads(8, 8, 1)]
void main(uint2 p : SV_DispatchThreadID)
{
    if (any(p >= RenderSize))
        return;

    const int2 ip = int2(p);
    const int2 hi = int2(RenderSize) - 1;

    float baseReactive = 0.0f;
    if (HasTitleReactive != 0u)
    {
        const float2 toTitle = float2(TitleReactiveSize) / float2(RenderSize);
        const uint2 tr = min(uint2((float2(p) + 0.5f) * toTitle), TitleReactiveSize - 1u);
        baseReactive = TitleReactive.Load(int3(tr, 0)).r;
    }

    const bool currVeh = Mark[p] != 0u;
    const float2 mvPx = MotionRenderPx(ip);
    const float speedPx = length(mvPx);

    bool anyVeh2 = currVeh;
    bool interior = currVeh;
    static const int2 Cross[8] = {
        int2(-1, 0), int2(1, 0), int2(0, -1), int2(0, 1),
        int2(-2, 0), int2(2, 0), int2(0, -2), int2(0, 2)
    };
    [unroll]
    for (int i = 0; i < 8; ++i)
    {
        const int2 q = clamp(ip + Cross[i], int2(0, 0), hi);
        const bool v = Mark[q] != 0u;
        anyVeh2 = anyVeh2 || v;
        interior = interior && v;
    }

    bool prevHere = false;
    bool prevExact = false;
    bool prevAny = false;
    if (BeforeValid != 0u)
    {
        const float2 toPrev = float2(PrevRenderSize) / float2(RenderSize);
        const int2 qHere = clamp(int2((float2(p) + 0.5f) * toPrev), int2(0, 0), int2(PrevRenderSize) - 1);
        const int2 qMv = clamp(int2(round((float2(p) + 0.5f + mvPx) * toPrev)), int2(0, 0), int2(PrevRenderSize) - 1);
        prevHere = PrevVehicleAt(qHere);
        prevExact = PrevVehicleAt(qMv);
        prevAny = PrevVehicle3x3(qMv);
    }

    float boost = 0.0f;
    if (BeforeValid != 0u)
    {
        if (currVeh && !prevAny)
        {
            // Vehicle pixel whose motion vector misses the prior frame's silhouette
            // (broken/zero MVs on NPC meshes/wheels or freshly uncovered car surfaces).
            boost = max(boost, 0.90f);
        }
        else if (!currVeh && prevExact)
        {
            // Road/background pixel whose temporal history comes from last frame's car.
            boost = max(boost, 0.90f);
        }
        else if (!currVeh && prevAny)
        {
            boost = max(boost, 0.65f);
        }
    }

    if (currVeh)
    {
        // Moving NPC traffic (including broken-MV cars that shifted on screen despite <2px MV).
        const bool shiftedNoMv = (BeforeValid != 0u) && !prevHere && (speedPx < 2.0f);
        if (speedPx > 2.5f || shiftedNoMv)
        {
            if (!interior)
            {
                boost = max(boost, 0.78f);
            }
            else if (shiftedNoMv)
            {
                boost = max(boost, 0.70f);
            }
            else
            {
                boost = max(boost, lerp(0.28f, 0.52f, saturate((speedPx - 2.5f) / 14.0f)));
            }
        }
    }
    else
    {
        // Immediate silhouette halo around moving vehicles.
        if (anyVeh2 && speedPx > 2.5f)
            boost = max(boost, 0.55f);

        // Under-chassis contact shadow strip right beneath a moving vehicle (up to 6 px below).
        [unroll]
        for (int k = 1; k <= 6; ++k)
        {
            const int2 above = int2(ip.x, max(ip.y - k, 0));
            if (ip.y >= k && Mark[above] != 0u)
            {
                const float aboveSpeed = length(MotionRenderPx(above));
                const bool roadMoving = speedPx > 6.0f;
                if (aboveSpeed > 2.5f || roadMoving)
                {
                    const float fade = 1.0f - float(k - 1) / 6.0f;
                    boost = max(boost, 0.60f * fade);
                }
                break;
            }
        }
    }

    OutReactive[p] = saturate(max(baseReactive, boost));
}

#endif
