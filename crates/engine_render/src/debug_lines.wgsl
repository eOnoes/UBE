struct Camera { view_projection: mat4x4<f32>, }
@group(0) @binding(0) var<uniform> camera: Camera;
struct Output { @builtin(position) position: vec4<f32>, @location(0) color: vec4<f32>, }
@vertex fn vs_main(@location(0) point: vec3<f32>, @location(1) color: vec4<f32>) -> Output {
    var out: Output;
    out.position = camera.view_projection * vec4<f32>(point, 1.0);
    out.color = color;
    return out;
}
@fragment fn fs_main(input: Output) -> @location(0) vec4<f32> { return input.color; }
