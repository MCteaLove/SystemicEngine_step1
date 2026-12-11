//! Геометрия: вершина меша и куб — первый «настоящий» объект движка.
//!
//! Куб используется и как демонстрация (сцена редактора), и как основа
//! будущих объектов мира: тайл земли — это сплющенный куб, стена —
//! вытянутый куб и т.д. Поэтому данные куба вынесены в отдельный модуль
//! с тестами, а не спрятаны в конвейере.
//!
//! Конвенция порядка вершин зафиксирована тестами и совпадает с официальным
//! примером `cube` из репозитория wgpu: вершины каждой грани идут
//! **против часовой стрелки, если смотреть на грань снаружи**. При
//! `FrontFace::Ccw` и `cull_mode: Some(Face::Back)` такой куб рисуется
//! лицевыми гранями наружу, а задние грани отсекаются GPU «бесплатно» —
//! почти половина треугольников вообще не проходит растеризацию.

use bytemuck::Pod;
use bytemuck::Zeroable;

/// Вершина меша: позиция в пространстве объекта + нормаль грани.
///
/// Цвет вершины здесь не нужен: цвет приходит от инстанса
/// ([`crate::instance::Instance`]), поэтому один меш можно рисовать
/// сколько угодно раз с разными цветами.
///
/// `#[repr(C)]` гарантирует порядок полей в памяти, а `Pod`/`Zeroable`
/// из `bytemuck` разрешают безопасно превращать массив вершин в байты для GPU.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub struct MeshVertex {
    /// Позиция в пространстве объекта (до матрицы инстанса).
    pub position: [f32; 3],
    /// Нормаль грани (единичная, осевая для куба).
    pub normal: [f32; 3],
}

/// Размер куба: вершины лежат в диапазоне [-0.5, 0.5] по каждой оси,
/// поэтому масштаб 1.0 — куб со стороной ровно 1 мировая единица.
const HALF: f32 = 0.5;

/// Нормали шести граней куба, в том же порядке, что и вершины ниже.
/// Каждой грани соответствует блок из 4 вершин: `face * 4 .. face * 4 + 4`.
///
/// Вершины каждой грани перечислены против часовой стрелки при взгляде
/// на грань снаружи — конвенция, зафиксированная в тестах этого модуля.
pub const CUBE_VERTICES: [MeshVertex; 24] = [
    // Грань +X (право). Нормаль (1, 0, 0).
    MeshVertex {
        position: [HALF, -HALF, -HALF],
        normal: [1.0, 0.0, 0.0],
    },
    MeshVertex {
        position: [HALF, HALF, -HALF],
        normal: [1.0, 0.0, 0.0],
    },
    MeshVertex {
        position: [HALF, HALF, HALF],
        normal: [1.0, 0.0, 0.0],
    },
    MeshVertex {
        position: [HALF, -HALF, HALF],
        normal: [1.0, 0.0, 0.0],
    },
    // Грань -X (лево). Нормаль (-1, 0, 0).
    MeshVertex {
        position: [-HALF, -HALF, HALF],
        normal: [-1.0, 0.0, 0.0],
    },
    MeshVertex {
        position: [-HALF, HALF, HALF],
        normal: [-1.0, 0.0, 0.0],
    },
    MeshVertex {
        position: [-HALF, HALF, -HALF],
        normal: [-1.0, 0.0, 0.0],
    },
    MeshVertex {
        position: [-HALF, -HALF, -HALF],
        normal: [-1.0, 0.0, 0.0],
    },
    // Грань +Y (верх). Нормаль (0, 1, 0). В игровой плоскости XZ это «потолок»,
    // но тот же меш сплющивается по Y в тайл — верхняя грань станет полом.
    MeshVertex {
        position: [-HALF, HALF, -HALF],
        normal: [0.0, 1.0, 0.0],
    },
    MeshVertex {
        position: [-HALF, HALF, HALF],
        normal: [0.0, 1.0, 0.0],
    },
    MeshVertex {
        position: [HALF, HALF, HALF],
        normal: [0.0, 1.0, 0.0],
    },
    MeshVertex {
        position: [HALF, HALF, -HALF],
        normal: [0.0, 1.0, 0.0],
    },
    // Грань -Y (низ). Нормаль (0, -1, 0).
    MeshVertex {
        position: [-HALF, -HALF, HALF],
        normal: [0.0, -1.0, 0.0],
    },
    MeshVertex {
        position: [-HALF, -HALF, -HALF],
        normal: [0.0, -1.0, 0.0],
    },
    MeshVertex {
        position: [HALF, -HALF, -HALF],
        normal: [0.0, -1.0, 0.0],
    },
    MeshVertex {
        position: [HALF, -HALF, HALF],
        normal: [0.0, -1.0, 0.0],
    },
    // Грань +Z (ближняя при камере по умолчанию). Нормаль (0, 0, 1).
    MeshVertex {
        position: [-HALF, -HALF, HALF],
        normal: [0.0, 0.0, 1.0],
    },
    MeshVertex {
        position: [HALF, -HALF, HALF],
        normal: [0.0, 0.0, 1.0],
    },
    MeshVertex {
        position: [HALF, HALF, HALF],
        normal: [0.0, 0.0, 1.0],
    },
    MeshVertex {
        position: [-HALF, HALF, HALF],
        normal: [0.0, 0.0, 1.0],
    },
    // Грань -Z (дальняя). Нормаль (0, 0, -1).
    MeshVertex {
        position: [HALF, -HALF, -HALF],
        normal: [0.0, 0.0, -1.0],
    },
    MeshVertex {
        position: [-HALF, -HALF, -HALF],
        normal: [0.0, 0.0, -1.0],
    },
    MeshVertex {
        position: [-HALF, HALF, -HALF],
        normal: [0.0, 0.0, -1.0],
    },
    MeshVertex {
        position: [HALF, HALF, -HALF],
        normal: [0.0, 0.0, -1.0],
    },
];

/// Индексы куба: 6 граней × 2 треугольника × 3 вершины = 36 индексов.
///
/// Для каждой грани берутся её 4 вершины: `base`, `base + 1`, `base + 2`,
/// `base + 3`. Первый треугольник — (base, base+1, base+2), второй —
/// (base+2, base+3, base): общая диагональ (base+2, base), и оба
/// треугольника сохраняют порядок «против часовой снаружи».
///
/// `u16` вместо `u32`: 24 вершины умещаются с огромным запасом, а индексы
/// занимают вдвое меньше памяти. Порог смены на `u32` — 65 536 вершин на меш.
pub const CUBE_INDICES: [u16; 36] = [
    0, 1, 2, 2, 3, 0, // +X
    4, 5, 6, 6, 7, 4, // -X
    8, 9, 10, 10, 11, 8, // +Y
    12, 13, 14, 14, 15, 12, // -Y
    16, 17, 18, 18, 19, 16, // +Z
    20, 21, 22, 22, 23, 20, // -Z
];

/// Описание вершинного буфера меша: как GPU читает байты каждой вершины.
///
/// Одна вершина — 24 байта: три `f32` позиции (смещение 0) и три `f32`
/// нормали (смещение 12). Локации 0 и 1 совпадают с аргументами `vs_main`
/// в `object.wgsl`.
pub const MESH_VERTEX_LAYOUT: wgpu::VertexBufferLayout<'static> = wgpu::VertexBufferLayout {
    array_stride: std::mem::size_of::<MeshVertex>() as u64,
    step_mode: wgpu::VertexStepMode::Vertex,
    attributes: &[
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x3,
            offset: 0,
            shader_location: 0,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x3,
            offset: 12,
            shader_location: 1,
        },
    ],
};

#[cfg(test)]
mod tests {
    use super::*;

    /// Допуск для сравнения чисел с плавающей точкой.
    const EPS: f32 = 1e-6;

    /// В кубе ровно 24 вершины (4 на грань) и 36 индексов (6 граней × 2
    /// треугольника × 3 вершины), и все индексы указывают на существующие
    /// вершины.
    #[test]
    fn cube_has_consistent_counts_and_valid_indices() {
        assert_eq!(CUBE_VERTICES.len(), 24);
        assert_eq!(CUBE_INDICES.len(), 36);
        for &index in &CUBE_INDICES {
            assert!(
                (index as usize) < CUBE_VERTICES.len(),
                "индекс {index} выходит за пределы вершинного буфера"
            );
        }
    }

    /// Все нормали куба единичные и осевые: куб не имеет наклонных граней,
    /// поэтому каждая нормаль — это ±1 по одной оси и нули по остальным.
    #[test]
    fn cube_normals_are_unit_axis_vectors() {
        for vertex in &CUBE_VERTICES {
            let length = (vertex.normal[0] * vertex.normal[0]
                + vertex.normal[1] * vertex.normal[1]
                + vertex.normal[2] * vertex.normal[2])
                .sqrt();
            assert!(
                (length - 1.0).abs() < EPS,
                "нормаль не единичная: {:?}",
                vertex.normal
            );
            let zeros = vertex.normal.iter().filter(|&&c| c.abs() < EPS).count();
            assert_eq!(zeros, 2, "нормаль должна быть осевой: {:?}", vertex.normal);
        }
    }

    /// Порядок вершин каждой из 12 граней-треугольников — против часовой
    /// стрелки при взгляде снаружи: векторное произведение рёбер треугольника
    /// обязано смотреть в ту же сторону, что и нормаль грани.
    ///
    /// Это тест самой конвенции, на которую опирается `cull_mode: Back`
    /// в конвейере: если порядок собьётся, куб «вывернется наизнанку».
    #[test]
    fn cube_triangles_are_counterclockwise_when_viewed_from_outside() {
        for triangle in CUBE_INDICES.as_chunks::<3>().0 {
            let a = &CUBE_VERTICES[triangle[0] as usize];
            let b = &CUBE_VERTICES[triangle[1] as usize];
            let c = &CUBE_VERTICES[triangle[2] as usize];

            let edge_ab = [
                b.position[0] - a.position[0],
                b.position[1] - a.position[1],
                b.position[2] - a.position[2],
            ];
            let edge_ac = [
                c.position[0] - a.position[0],
                c.position[1] - a.position[1],
                c.position[2] - a.position[2],
            ];

            // cross(edge_ab, edge_ac): геометрическая нормаль треугольника
            // при порядке обхода a -> b -> c.
            let cross = [
                edge_ab[1] * edge_ac[2] - edge_ab[2] * edge_ac[1],
                edge_ab[2] * edge_ac[0] - edge_ab[0] * edge_ac[2],
                edge_ab[0] * edge_ac[1] - edge_ab[1] * edge_ac[0],
            ];

            let dot = cross[0] * a.normal[0] + cross[1] * a.normal[1] + cross[2] * a.normal[2];
            assert!(
                dot > 0.0,
                "треугольник {triangle:?} идёт по часовой при взгляде снаружи \
                 (векторное произведение смотрит против нормали)"
            );
        }
    }

    /// Вершины куба лежат в диапазоне [-0.5, 0.5] и все 8 углов куба
    /// действительно присутствуют в данных (без потерянных углов).
    #[test]
    fn cube_spans_unit_bounds_and_has_all_corners() {
        let mut corners = std::collections::HashSet::new();
        for vertex in &CUBE_VERTICES {
            for &axis in &vertex.position {
                assert!(
                    (-HALF - EPS..=HALF + EPS).contains(&axis),
                    "вершина {vertex:?} выходит за границы куба"
                );
            }
            // Угол восстанавливается округлением: -0.5 -> 0, 0.5 -> 1.
            let key = (
                (vertex.position[0] + HALF).round() as u8,
                (vertex.position[1] + HALF).round() as u8,
                (vertex.position[2] + HALF).round() as u8,
            );
            corners.insert(key);
        }
        assert_eq!(
            corners.len(),
            8,
            "в данных куба должны присутствовать все 8 углов"
        );
    }
}
