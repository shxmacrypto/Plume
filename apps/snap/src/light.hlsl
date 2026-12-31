// From the linear light of a screen in HDR to the colours of an ordinary picture (see light.rs).
// Compiled once by tests/shaders.py into light.vs.bin and light.ps.bin.
Texture2D<float4> picture : register(t0);
cbuffer Want : register(b0) { float white; float x; float y; float none; };

float4 corners(uint n : SV_VertexID) : SV_Position {
    return float4(n == 2 ? 3 : -1, n == 1 ? 3 : -1, 0, 1);
}

float4 light(float4 at : SV_Position) : SV_Target {
    float3 c = clamp(picture.Load(int3(at.xy + float2(x, y), 0)).rgb, 0, 10000) / white;
    c /= max(1, max(c.r, max(c.g, c.b)));
    float3 low = c * 12.92;
    float3 high = 1.055 * pow(abs(c), 1 / 2.4) - 0.055;
    return float4(c <= 0.0031308 ? low : high, 1);
}
