//! Отрисовка кадра: конвейер объектов, буфер глубины, освещение и вывод на
//! поверхность окна.
//!
//! `Renderer` — единственная точка, через которую хост общается с графикой.
//! Он владеет контекстом GPU и ресурсами кадра, а наружу даёт три действия:
//! [`Renderer::new`], [`Renderer::resize`] и [`Renderer::render`].
//!
//! Авторитетное игровое состояние рендерер не хранит (раздел 4.11
//! дизайн-документа): список инстансов приходит параметром в `render()`
//! каждый кадр — его собирает хост из своего состояния мира. Камера живёт
//! в рендерере, потому что описывает именно *показ* мира.
//!
//! С этого шага в кадре есть буфер глубины (перекрывающиеся объекты
//! рисуются корректно, независимо от порядка вызова) и простое освещение
//! (диффузное по Ламберту + окружающее — в `object.wgsl`).

use std::sync::Arc;

use bytemuck::Pod;
use bytemuck::Zeroable;
use tracing::info;
use wgpu::util::DeviceExt;
use winit::window::Window;

use crate::camera::Camera;
use crate::error::RenderError;
use crate::error::Result;
use crate::gpu::GpuContext;
use crate::instance::Instance;
use crate::instance::INSTANCE_VERTEX_LAYOUT;
use crate::instance::MAX_INSTANCES;
use crate::mesh::CUBE_INDICES;
use crate::mesh::CUBE_VERTICES;
use crate::mesh::MESH_VERTEX_LAYOUT;

/// Цвет очистки кадра: тёмно-серо-синий фон.
///
/// Очистка обязательна: кадр рисуется в буфер, оставшийся от предыдущего
/// кадра, и без очистки в не закрашенных областях остался бы мусор.
const CLEAR_COLOR: wgpu::Color = wgpu::Color {
    r: 0.10,
    g: 0.11,
    b: 0.15,
    a: 1.0,
};

/// Формат буфера глубины: 24 бита глубины без стенсила.
///
/// `Depth24Plus` — рекомендованный формат WebGPU: реализация сама решает,
/// хранить ли в оставшихся 8 битах что-то служебное. 24 бит глубины
/// достаточно для сцен без гигантских диапазонов расстояний; если появятся
/// проблемы точности (z-fighting на больших сценах), переход на
/// `Depth32Float` — замена одной константы.
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth24Plus;

/// Направление на источник света в мире: «солнце» светит сверху, справа и
/// чуть спереди относительно камеры по умолчанию.
///
/// Нормализованный вектор `normalize([0.5, 1.0, 0.6])` — именно в
/// нормализованном виде скалярное произведение с нормалью даёт косинус угла.
/// Свет передаётся в шейдер через uniform, поэтому «время суток» можно
/// менять, не трогая шейдеры.
const LIGHT_DIRECTION: [f32; 3] = [0.394_1, 0.788_1, 0.472_9];

/// Окружающее освещение: сколько света получают даже грани, отвёрнутые от
/// источника. Без него отвёрнутые грани были бы чисто чёрными.
const AMBIENT: [f32; 3] = [0.22, 0.22, 0.26];

/// Единые данные кадра: матрица камеры и параметры света.
///
/// 96 байт: матрица 4×4 (64) + два `vec4` (16 + 16). Один буфер вместо
/// двух — одна связка ресурсов и одна запись буфера за кадр.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct Globals {
    /// Матрица вида-проекции камеры (колоночный порядок, как ждёт WGSL).
    view_proj: [[f32; 4]; 4],
    /// Направление на свет, w = 0 (вектор направления).
    light_dir: [f32; 4],
    /// Окружающее освещение, w не используется.
    ambient: [f32; 4],
}

/// Рендерер: контекст GPU, конвейер объектов, буферы кадра и камера.
pub struct Renderer {
    /// Контекст GPU: устройство, очередь команд и поверхность окна.
    gpu: GpuContext,
    /// Конвейер: «рецепт» отрисовки (шейдеры, формат вершин, глубина, отсечение).
    pipeline: wgpu::RenderPipeline,
    /// Вершинный буфер меша (куб): позиции и нормали.
    mesh_vertex_buffer: wgpu::Buffer,
    /// Индексный буфер меша: 36 индексов на 12 треугольников.
    mesh_index_buffer: wgpu::Buffer,
    /// Число индексов меша — верхняя граница для `draw_indexed`.
    mesh_index_count: u32,
    /// Буфер инстансов: заполняется данными кадра в `render()`.
    instance_buffer: wgpu::Buffer,
    /// Uniform-буфер единых данных кадра (матрица + свет).
    globals_buffer: wgpu::Buffer,
    /// Связка «конвейер + globals_buffer»: подключает буфер к шейдеру.
    globals_bind_group: wgpu::BindGroup,
    /// Вид на текстуру глубины. Пересоздаётся при изменении размера окна.
    depth_view: wgpu::TextureView,
    /// Камера. Управляется вводом через `camera_mut()`/поле `camera`.
    pub camera: Camera,
}

impl Renderer {
    /// Инициализирует графику для окна и готовит ресурсы отрисовки.
    pub fn new(window: &Arc<Window>) -> Result<Self> {
        let gpu = GpuContext::new(window)?;
        let device = gpu.device();

        // Шейдеры компилируются в бинарный модуль при запуске; ошибки WGSL
        // (опечатки, неверные типы) всплывают здесь, при первом запуске.
        let shader = device.create_shader_module(wgpu::include_wgsl!("object.wgsl"));

        // Uniform-буфер единых данных кадра: матрица камеры + свет (96 байт).
        // COPY_DST разрешает обновлять буфер из CPU каждый кадр.
        let globals_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Uniform данных кадра"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        // Раскладка бинд-группы: один uniform-буфер, читаемый и в вершинной
        // стадии (матрица), и во фрагментной (свет).
        let globals_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Раскладка uniform-буфера данных кадра"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(
                            std::mem::size_of::<Globals>() as u64
                        ),
                    },
                    count: None,
                }],
            });

        let globals_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Связка uniform-буфера данных кадра"),
            layout: &globals_bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: globals_buffer.as_entire_binding(),
            }],
        });

        // Конвейер: фиксированная конфигурация «что и как рисуем».
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Раскладка конвейера объектов"),
            bind_group_layouts: &[Some(&globals_bind_group_layout)],
            // Байт под immediate-данные (бывшие push constants) не нужно:
            // константы передаются через uniform-буфер данных кадра.
            immediate_size: 0,
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Конвейер объектов"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                // Слот 0 — вершины меша, слот 1 — инстансы. Оба обязательно:
                // их локации (0–1 и 2–6) не пересекаются.
                buffers: &[Some(MESH_VERTEX_LAYOUT), Some(INSTANCE_VERTEX_LAYOUT)],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: gpu.format(),
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                // Отсечение задних граней включено: порядок вершин куба
                // зафиксирован тестами (`mesh::tests`) и совпадает с
                // официальным примером `cube` wgpu (CCW снаружи). Отсечение
                // экономит почти половину работы растеризатора и заодно
                // скрывает «внутренность» объектов.
                cull_mode: Some(wgpu::Face::Back),
                polygon_mode: wgpu::PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
            // Буфер глубины: пиксель с меньшей глубиной (ближе к камере)
            // перекрывает дальний, и запись в буфер включена — поэтому
            // объекты рисуются корректно в любом порядке вызова.
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                // Стенсил не используется: обе стороны — «игнорирующий» режим
                // по умолчанию, маски нулевые.
                stencil: wgpu::StencilState {
                    front: wgpu::StencilFaceState::IGNORE,
                    back: wgpu::StencilFaceState::IGNORE,
                    read_mask: 0,
                    write_mask: 0,
                },
                bias: wgpu::DepthBiasState {
                    constant: 0,
                    slope_scale: 0.0,
                    clamp: 0.0,
                },
            }),
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        // Вершинный и индексный буферы куба создаются сразу с данными.
        let mesh_vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Вершины куба"),
            contents: bytemuck::cast_slice(&CUBE_VERTICES),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let mesh_index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Индексы куба"),
            contents: bytemuck::cast_slice(&CUBE_INDICES),
            usage: wgpu::BufferUsages::INDEX,
        });

        // Буфер инстансов создаётся на максимум сразу и только заполняется
        // данными каждый кадр — пересоздания не требуется.
        let instance_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Инстансы кадра"),
            size: (MAX_INSTANCES as u64) * (std::mem::size_of::<Instance>() as u64),
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        // Текстура глубины под текущий размер поверхности.
        let (width, height) = gpu.size();
        let depth_view = create_depth_view(device, width, height);

        info!("Ресурсы рендерера созданы (глубина {DEPTH_FORMAT:?})");

        Ok(Self {
            gpu,
            pipeline,
            mesh_vertex_buffer,
            mesh_index_buffer,
            mesh_index_count: CUBE_INDICES.len() as u32,
            instance_buffer,
            globals_buffer,
            globals_bind_group,
            depth_view,
            camera: Camera::new(),
        })
    }

    /// Переконфигурирует поверхность и текстуру глубины под новый размер окна.
    pub fn resize(&mut self, width: u32, height: u32) {
        self.gpu.resize(width, height);
        if width > 0 && height > 0 {
            // Текстура глубины обязана совпадать по размеру с кадровым
            // буфером, поэтому пересоздаётся вместе с поверхностью.
            self.depth_view = create_depth_view(self.gpu.device(), width, height);
        }
    }

    /// Точка земли под курсором — «picking»: мировые координаты `(x, z)`
    /// пересечения луча из точки экрана с плоскостью `ground_y`.
    ///
    /// Это тонкая обвязка над [`Camera::ground_point`]: рендерер знает
    /// фактический размер поверхности, камера — только матрицы. Координаты
    /// курсора — физические пиксели, ровно те же, что в событии
    /// `CursorMoved` платформы и в `Resized` — пересчитывать ничего не нужно.
    ///
    /// `None` — окно свёрнуто (поверхность нулевого размера) или луч не
    /// пересекает плоскость (камера вдоль горизонта). Вызывающий код сам
    /// решает, что делать: редактор просто не подсвечивает тайл.
    pub fn screen_to_ground(&self, x_px: f64, y_px: f64, ground_y: f32) -> Option<(f32, f32)> {
        let (width, height) = self.gpu.size();
        if width == 0 || height == 0 {
            return None;
        }
        let (ndc_x, ndc_y) = crate::camera::pixel_to_ndc(x_px, y_px, width, height);
        self.camera
            .ground_point(ndc_x, ndc_y, width as f32 / height as f32, ground_y)
    }

    /// Рисует один кадр: очистка, объекты с освещением и глубиной, показ.
    ///
    /// `instances` — список показов меша на этот кадр. Список собирает хост;
    /// если он длиннее [`MAX_INSTANCES`], лишнее отбрасывается с
    /// предупреждением.
    pub fn render(&mut self, instances: &[Instance]) -> Result<()> {
        let (width, height) = self.gpu.size();
        if width == 0 || height == 0 {
            // Окно свёрнуто: рисовать некуда, кадр пропускается.
            return Ok(());
        }

        let count = instances.len().min(MAX_INSTANCES as usize);
        if count < instances.len() {
            tracing::warn!(
                передано = instances.len(),
                лимит = MAX_INSTANCES,
                "слишком много инстансов, лишние отброшены"
            );
        }

        // Единые данные кадра обновляются каждый кадр: это дешевле и проще,
        // чем отслеживать, когда именно матрица перестала быть актуальной.
        let aspect = width as f32 / height as f32;
        let view_proj = self.camera.view_proj(aspect);
        let globals = Globals {
            view_proj: view_proj.to_cols_array_2d(),
            light_dir: [
                LIGHT_DIRECTION[0],
                LIGHT_DIRECTION[1],
                LIGHT_DIRECTION[2],
                0.0,
            ],
            ambient: [AMBIENT[0], AMBIENT[1], AMBIENT[2], 0.0],
        };
        self.gpu
            .queue()
            .write_buffer(&self.globals_buffer, 0, bytemuck::bytes_of(&globals));

        // Данные инстансов загружаются в буфер только если они есть.
        if count > 0 {
            self.gpu.queue().write_buffer(
                &self.instance_buffer,
                0,
                bytemuck::cast_slice(&instances[..count]),
            );
        }

        // Получаем «текущий кадр» — текстуру поверхности, в которую рисуем.
        // Поверхность обычно держит 2-3 кадра в очереди показа; блокировка
        // могла произойти по разным причинам, и для каждой есть разумное
        // действие. Подробности — в комментариях к вариантам.
        let frame = match self.gpu.surface().get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(texture) => texture,
            wgpu::CurrentSurfaceTexture::Suboptimal(texture) => {
                // Кадр получен, но поверхность «устарела» (например, после
                // изменения размера). Рисуем этот кадр, а поверхность
                // переконфигурируем для следующих.
                self.gpu.reconfigure();
                texture
            }
            wgpu::CurrentSurfaceTexture::Outdated => {
                // Конфигурация больше не подходит (изменился размер окна).
                // Переконфигурируем и рисуем следующий кадр.
                self.gpu.reconfigure();
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Timeout
            | wgpu::CurrentSurfaceTexture::Occluded
            | wgpu::CurrentSurfaceTexture::Validation => {
                // Кадр сейчас не получить (перегрузка GPU, окно перекрыто,
                // ошибка валидации): просто пропускаем, попробуем позже.
                return Ok(());
            }
            wgpu::CurrentSurfaceTexture::Lost => {
                return Err(RenderError::SurfaceLost);
            }
        };

        // wgpu рисует в *вид* текстуры; вид описывает, как интерпретировать
        // данные текстуры (формат, mip-уровни). Дефолтный вид — «вся текстура».
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        // Кодировщик команд: собирает список команд GPU (аналог списка задач).
        let mut encoder =
            self.gpu
                .device()
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("Кодировщик кадра"),
                });

        // Блок `{}` ограничивает время заимствования `view`, `depth_view` и
        // `encoder`: `encoder.finish()` ниже требует, чтобы проход был
        // завершён.
        {
            let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Основной проход"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        // Сначала каждый пиксель заливается CLEAR_COLOR...
                        load: wgpu::LoadOp::Clear(CLEAR_COLOR),
                        // ...а результат прохода сохраняется в текстуру кадра.
                        store: wgpu::StoreOp::Store,
                    },
                })],
                // Глубина очищается до 1.0 («самая дальняя» в диапазоне
                // 0..1) и сохраняется после прохода для следующего кадра.
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    // Стенсил не используется.
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            render_pass.set_pipeline(&self.pipeline);
            render_pass.set_bind_group(0, &self.globals_bind_group, &[]);
            render_pass.set_vertex_buffer(0, self.mesh_vertex_buffer.slice(..));
            render_pass.set_vertex_buffer(1, self.instance_buffer.slice(..));
            render_pass
                .set_index_buffer(self.mesh_index_buffer.slice(..), wgpu::IndexFormat::Uint16);
            // Один вызов рисует все инстансы: GPU сам повторяет меш
            // `count` раз, подставляя данные каждого инстанса.
            render_pass.draw_indexed(0..self.mesh_index_count, 0, 0..count as u32);
        }

        // Отправляем собранные команды на выполнение...
        self.gpu.queue().submit([encoder.finish()]);
        // ...и показываем кадр в окне. Здесь же происходит ожидание
        // вертикальной синхронизации (PresentMode::Fifo).
        self.gpu.queue().present(frame);

        Ok(())
    }
}

/// Создаёт текстуру глубины и вид на неё под заданный размер.
fn create_depth_view(device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Текстура глубины"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: DEPTH_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
        // Вариантность вида при использовании текстуры как привязки (bind)
        // выводится автоматически: текстура глубины используется только как
        // attachment рендер-прохода.
        texture_binding_view_dimension: None,
    });
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::Camera;

    /// Подписанная площадь треугольника в NDC (x вправо, y вверх):
    /// положительная — против часовой стрелки, отрицательная — по часовой.
    fn ndc_signed_area(matrix: glam::Mat4, a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> f32 {
        let p0 = matrix.transform_point3(a.into());
        let p1 = matrix.transform_point3(b.into());
        let p2 = matrix.transform_point3(c.into());
        0.5 * ((p1.x - p0.x) * (p2.y - p0.y) - (p2.x - p0.x) * (p1.y - p0.y))
    }

    /// Конвенция лицевых граней: при камере по умолчанию (изометрия,
    /// yaw 45°) верхняя грань куба (+Y) смотрит на камеру, и её порядок
    /// вершин обязан быть «лицевым» — положительная площадь в NDC. Нижняя
    /// грань (-Y) от камеры отвёрнута и обязана быть «задней» — её отсечёт
    /// `cull_mode: Back`.
    ///
    /// Конвенция сверена с официальным примером `cube` репозитория wgpu
    /// (тег wgpu-v31.0.1): та же связка `FrontFace::Ccw` +
    /// `cull_mode: Back` + проекция `glam::camera::rh::proj::directx`
    /// показывает куб лицевыми гранями наружу при CCW-с-наружи порядке
    /// вершин — именно так собран `mesh::CUBE_VERTICES`.
    #[test]
    fn cube_faces_survive_backface_culling_with_default_camera() {
        let camera = Camera::new();
        let matrix = camera.view_proj(1.0);

        // Грань +Y — вершины 8..11 (третья грань, по 4 вершины на грань).
        let top = ndc_signed_area(
            matrix,
            CUBE_VERTICES[8].position,
            CUBE_VERTICES[9].position,
            CUBE_VERTICES[10].position,
        );
        assert!(
            top > 0.0,
            "верхняя грань (смотрит на камеру) должна быть лицевой \
             (площадь NDC > 0), получено {top}"
        );

        // Грань -Y — вершины 20..23 (шестая грань).
        let bottom = ndc_signed_area(
            matrix,
            CUBE_VERTICES[20].position,
            CUBE_VERTICES[21].position,
            CUBE_VERTICES[22].position,
        );
        assert!(
            bottom < 0.0,
            "нижняя грань (отвёрнута от камеры) должна быть задней \
             (площадь NDC < 0), получено {bottom}"
        );
    }
}
