// Число заметно отличающихся пикселей в каждой плитке 8x8.
// Заметно: после размытия 5x5 разница хотя бы одного канала больше 24/255,
// так что сглаживание букв не считается.
Texture2D<float4> Old : register(t0);
Texture2D<float4> New : register(t1);
RWStructuredBuffer<uint> Tiles : register(u0);
cbuffer Size : register(b0) { uint Width; uint Height; uint Columns; uint Unused; };

[numthreads(8, 8, 1)]
void main(uint3 group : SV_GroupID, uint3 pixel : SV_DispatchThreadID, uint index : SV_GroupIndex)
{
    if (index == 0) Tiles[group.y * Columns + group.x] = 0;
    GroupMemoryBarrier();
    AllMemoryBarrierWithGroupSync();
    if (pixel.x >= Width || pixel.y >= Height) return;
    float3 sum = 0;
    for (int y = -2; y <= 2; y++)
        for (int x = -2; x <= 2; x++)
        {
            int2 at = clamp(int2(pixel.xy) + int2(x, y), int2(0, 0), int2(Width - 1, Height - 1));
            sum += Old[at].rgb - New[at].rgb;
        }
    float3 difference = abs(sum) / 25.0;
    if (max(difference.r, max(difference.g, difference.b)) > 24.0 / 255.0)
        InterlockedAdd(Tiles[group.y * Columns + group.x], 1);
}
