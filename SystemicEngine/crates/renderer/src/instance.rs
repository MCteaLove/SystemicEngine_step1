//! Инстансы: описание того, *что* и *где* рисовать этим кадром.
//!
//! Один меш (куб из [`crate::mesh`]) можно нарисовать много раз с разными
//! положением, поворотом, масштабом и цветом — каждый такой показ называется
//! инстансом. GPU делает это одной командой (`draw_indexed` с числом
//! инстансов), поэтому 16 тайлов доски и 3 куба сцены — один вызов отрисовки,
//! а не 19.
//!
//! Инстансы — «одноразовые» данные кадра: их собирает хост (редактор/игра)
//! на основе своего состояния мира и передаёт рендереру. Рендерер не хранит
//! авторитетного состояния (раздел 4.11 дизайн-документа), он только
//! показывает то, что ему передали.

use bytemuck::Pod;
use bytemuck::Zeroable;
use glam::{Mat4, Quat, Vec3};

/// Максимальное число инстансов в одном кадре.
///
/// Верхняя граница нужна, чтобы создать буфер инстансов один раз на весь
/// сеанс и не пересоздавать его при росте сцены. Значение подобрано под
/// демонстрацию мира из чанков: область 2 × 2 чанка — это 4 × 1024 = 4096
/// тайлов, плюс объекты на них — с запасом 8192. Буфер при этом занимает
/// 8192 × 80 байт = 640 КиБ — незаметная сумма для видеопамяти.
///
/// Честная граница масштабирования — не здесь: мир из сотен чанков рисуется
/// не тысячами инстансов, а мешем чанка (один меш вместо тысячи сплющенных
/// кубов) — это оптимизация будущего шага, когда профилирование покажет,
/// что она нужна (раздел 12.3).
pub const MAX_INSTANCES: u32 = 8192;

/// Данные одного показа меша: матрица «объект -> мир» и цвет.
///
/// 80 байт на инстанс: матрица 4×4 (64 байта) + цвет RGBA (16 байт).
///
/// `#[repr(C)]` фиксирует порядок полей; `Pod`/`Zeroable` разрешают
/// превращать массив инстансов в байты для GPU-буфера.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct Instance {
    /// Матрица «объект -> мир» в колоночном порядке (`to_cols_array_2d`):
    /// именно в этом порядке её ждёт WGSL-конструктор `mat4x4<f32>`.
    pub model: [[f32; 4]; 4],
    /// Цвет объекта (альбедо). Четвёртая компонента (альфа) пока не
    /// используется — прозрачность появится вместе с blending-материалами.
    pub color: [f32; 4],
}

impl Instance {
    /// Инстанс: позиция в мире, поворот вокруг вертикальной оси Y,
    /// масштаб по осям и цвет.
    ///
    /// Матрица собирается одной функцией glam:
    /// `model = T * R * S` (перенос, затем поворот, затем масштаб — в порядке
    /// применения к точке справа налево).
    ///
    /// Нюанс освещения: шейдер вращает нормали той же матрицей. Для
    /// **равномерного** масштаба и для осевых нормалей куба (в том числе
    /// при неравномерном масштабе тайлов) это корректно; общий случай
    /// «поворот × неравномерный масштаб» исказил бы нормали наклонных
    /// граней — когда появятся такие меши, понадобится нормальная матрица
    /// (обратная транспонированная 3×3).
    pub fn new(position: Vec3, yaw: f32, scale: Vec3, color: [f32; 3]) -> Self {
        let model =
            Mat4::from_scale_rotation_translation(scale, Quat::from_rotation_y(yaw), position);
        Self {
            model: model.to_cols_array_2d(),
            color: [color[0], color[1], color[2], 1.0],
        }
    }
}

/// Описание буфера инстансов: как GPU читает байты каждого инстанса.
///
/// stride — 80 байт, данные обновляются **на каждый инстанс** (`Instance`
/// шаг), а не на каждую вершину. Матрица передаётся четырьмя `vec4`
/// (колонками, локации 2–5), цвет — пятым `vec4` (локация 6).
pub const INSTANCE_VERTEX_LAYOUT: wgpu::VertexBufferLayout<'static> = wgpu::VertexBufferLayout {
    array_stride: std::mem::size_of::<Instance>() as u64,
    step_mode: wgpu::VertexStepMode::Instance,
    attributes: &[
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x4,
            offset: 0,
            shader_location: 2,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x4,
            offset: 16,
            shader_location: 3,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x4,
            offset: 32,
            shader_location: 4,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x4,
            offset: 48,
            shader_location: 5,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x4,
            offset: 64,
            shader_location: 6,
        },
    ],
};

#[cfg(test)]
mod tests {
    use super::*;

    /// Допуск для сравнения точек.
    const EPS: f32 = 1e-5;

    /// Инстанс — ровно 80 байт без скрытых выравниваний: раскладка
    /// `INSTANCE_VERTEX_LAYOUT` (сумма смещений + 16) обязана совпадать
    /// с фактической памятью структуры.
    #[test]
    fn instance_layout_matches_vertex_layout() {
        assert_eq!(std::mem::size_of::<Instance>(), 80);
        assert_eq!(INSTANCE_VERTEX_LAYOUT.array_stride, 80);

        // Проверка Pod-представления: нулевой инстанс превращается в 80
        // нулевых байтов и обратно.
        let zero = Instance::zeroed();
        let bytes = bytemuck::bytes_of(&zero);
        assert_eq!(bytes.len(), 80);
        assert!(bytes.iter().all(|&b| b == 0));
    }

    /// Матрица инстанса переносит и масштабирует: начало координат объекта
    /// попадает в позицию, вершина (0.5, 0, 0) при масштабе 2 — на 1 вправо.
    #[test]
    fn instance_model_is_translation_times_scale() {
        let instance = Instance::new(
            Vec3::new(1.0, 2.0, 3.0),
            0.0,
            Vec3::splat(2.0),
            [1.0, 0.0, 0.0],
        );
        let model = Mat4::from_cols_array_2d(&instance.model);

        let origin = model.transform_point3(Vec3::ZERO);
        assert!(
            (origin - Vec3::new(1.0, 2.0, 3.0)).length() < EPS,
            "начало координат объекта должно попасть в позицию инстанса: {origin:?}"
        );

        let offset = model.transform_point3(Vec3::new(0.5, 0.0, 0.0));
        assert!(
            (offset - Vec3::new(2.0, 2.0, 3.0)).length() < EPS,
            "точка (0.5, 0, 0) при масштабе 2 должна сместиться на 1 по X: {offset:?}"
        );
    }

    /// Поворот yaw действительно вращает объект вокруг вертикали: при
    /// yaw = 90° ось X объекта уходит в -Z (правая тройка осей, поворот
    /// «по правилу правой руки» вокруг Y).
    #[test]
    fn instance_yaw_rotates_around_vertical_axis() {
        let instance = Instance::new(
            Vec3::ZERO,
            std::f32::consts::FRAC_PI_2,
            Vec3::ONE,
            [0.0, 1.0, 0.0],
        );
        let model = Mat4::from_cols_array_2d(&instance.model);

        let x_axis = model.transform_point3(Vec3::new(1.0, 0.0, 0.0));
        assert!(
            (x_axis - Vec3::new(0.0, 0.0, -1.0)).length() < EPS,
            "ось X при yaw 90° должна перейти в -Z: {x_axis:?}"
        );

        let up = model.transform_point3(Vec3::new(0.0, 1.0, 0.0));
        assert!(
            (up - Vec3::new(0.0, 1.0, 0.0)).length() < EPS,
            "вертикальная ось при повороте вокруг Y не должна сместиться: {up:?}"
        );
    }
}
