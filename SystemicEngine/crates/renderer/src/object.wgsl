//! Шейдеры объектов (WGSL): кубы с инстансингом и диффузным освещением.
//!
//! Модуль содержит две программы:
//!
//! * `vs_main` (vertex) — выполняется для каждой вершины каждого инстанса:
//!   собирает матрицу инстанса из четырёх колонок-атрибутов, переносит
//!   вершину в мир, затем в клип-пространство GPU, и вращает нормаль
//!   вместе с объектом.
//! * `fs_main` (fragment) — выполняется для каждого пикселя: считает
//!   освещение по Ламберту (диффузное + окружающее) и возвращает итоговый
//!   цвет.

// Единый uniform-буфер кадра. Uniform — память, которую CPU обновляет
// каждый кадр, а шейдер только читает.
struct Globals {
    // Матрица вида-проекции камеры.
    view_proj: mat4x4<f32>,
    // Направление НА источник света (из поверхности к свету), в мире.
    // В четвёртой компоненте лежит ноль: вектор направления, не точка.
    light_dir: vec4<f32>,
    // Окружающее освещение (минимальная подсветка «в тени»).
    ambient: vec4<f32>,
}

@group(0) @binding(0)
var<uniform> globals: Globals;

// Вход вершины. Локации 0–1 приходят из вершинного буфера меша
// (MESH_VERTEX_LAYOUT), локации 2–6 — из буфера инстансов
// (INSTANCE_VERTEX_LAYOUT) и одинаковы для всех вершин одного объекта.
struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) model_col0: vec4<f32>,
    @location(3) model_col1: vec4<f32>,
    @location(4) model_col2: vec4<f32>,
    @location(5) model_col3: vec4<f32>,
    @location(6) color: vec4<f32>,
}

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    // Нормаль в мировом пространстве (для освещения во фрагменте).
    @location(0) world_normal: vec3<f32>,
    // Цвет объекта (альбедо), полученный от инстанса.
    @location(1) albedo: vec3<f32>,
}

@vertex
fn vs_main(input: VertexInput) -> VertexOutput {
    // WGSL-конструктор mat4x4 принимает колонки, а инстанс хранит матрицу
    // именно в колоночном порядке — собираем напрямую.
    let model = mat4x4<f32>(
        input.model_col0,
        input.model_col1,
        input.model_col2,
        input.model_col3,
    );

    var output: VertexOutput;
    let world_position = model * vec4<f32>(input.position, 1.0);
    output.position = globals.view_proj * world_position;

    // Нормаль вращается и масштабируется вместе с объектом (w = 0: это
    // направление, а не точка). Для осевых нормалей куба и равномерного
    // масштаба результат после normalize() корректен; общий случай
    // «поворот × неравномерный масштаб» потребует нормальной матрицы.
    output.world_normal = normalize((model * vec4<f32>(input.normal, 0.0)).xyz);
    output.albedo = input.color.rgb;
    return output;
}

@fragment
fn fs_main(input: VertexOutput) -> @location(0) vec4<f32> {
    let normal = normalize(input.world_normal);

    // Диффузное освещение по Ламберту: яркость пропорциональна косинусу
    // угла между нормалью и направлением на источник. Грани, отвёрнутые
    // от света, получают ноль — их подсвечивает только окружающий свет.
    let diffuse = max(dot(normal, globals.light_dir.xyz), 0.0);
    let lit = globals.ambient.rgb + vec3<f32>(diffuse);

    return vec4<f32>(input.albedo * lit, 1.0);
}
