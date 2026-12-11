//! Шейдеры первого треугольника (WGSL).
//!
//! WGSL — шейдерный язык wgpu. Модуль содержит две программы:
//!
//! * `vs_main` (vertex) — выполняется для каждой вершины: переводит позицию
//!   из мировых координат в клип-пространство GPU умножением на матрицу
//!   камеры и передаёт цвет дальше.
//! * `fs_main` (fragment) — выполняется для каждого пикселя внутри
//!   треугольника: просто возвращает цвет, полученный от вершин
//!   (интерполированный между тремя вершинами).

// Матрица вида-проекции приходит из uniform-буфера. Uniform — это память,
// которую CPU обновляет каждый кадр, а шейдер только читает.
struct CameraUniform {
    view_proj: mat4x4<f32>,
}

@group(0) @binding(0)
var<uniform> camera: CameraUniform;

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec3<f32>,
}

@vertex
fn vs_main(
    @location(0) in_position: vec3<f32>,
    @location(1) in_color: vec3<f32>,
) -> VertexOutput {
    var output: VertexOutput;
    output.position = camera.view_proj * vec4<f32>(in_position, 1.0);
    output.color = in_color;
    return output;
}

@fragment
fn fs_main(output: VertexOutput) -> @location(0) vec4<f32> {
    return vec4<f32>(output.color, 1.0);
}
