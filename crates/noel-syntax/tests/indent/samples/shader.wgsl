struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
}

const SCALE: f32 = 1.0;

@vertex
fn vs_main(
    in: VertexInput,
) -> @builtin(position) vec4<f32> {
    let p = vec4<f32>(
        in.position * SCALE,
        1.0,
    );
    if p.w > 0.0 {
        return p;
    } else {
        return vec4<f32>(0.0);
    }
}
