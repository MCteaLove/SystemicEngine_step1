//! Отрисовка кадра: конвейер, треугольник и вывод на поверхность окна.
//!
//! `Renderer` — единственная точка, через которую редактор общается с
//! графикой. Он владеет контекстом GPU и ресурсами кадра, а наружу даёт
//! три действия: [`Renderer::new`], [`Renderer::resize`] и [`Renderer::render`].
//!
//! Авторитетное игровое состояние рендерер не хранит (раздел 4.11
//! дизайн-документа): треугольник здесь — демонстрационная геометрия Фазы 2.
//! Камера живёт в рендерере, потому что описывает именно *показ* мира.

use std::sync::Arc;

use bytemuck::Pod;
use bytemuck::Zeroable;
use glam::Mat4;
use tracing::info;
use wgpu::util::DeviceExt;
use winit::window::Window;

use crate::camera::Camera;
use crate::error::RenderError;
use crate::error::Result;
use crate::gpu::GpuContext;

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

/// Вершина треугольника: позиция в мире + цвет.
///
/// `#[repr(C)]` гарантирует порядок полей в памяти, а `Pod`/`Zeroable` из
/// `bytemuck` разрешают безопасно превращать массив вершин в байты для GPU.
#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct Vertex {
    position: [f32; 3],
    color: [f32; 3],
}

/// Треугольник на «полу» — в плоскости XZ (Y = 0), как требует игровая
/// плоскость движка (раздел 2.2).
///
/// На экране он выглядит сплющенным — это не ошибка, а доказательство, что
/// изометрическая камера работает: плоскость XZ видна под углом ~35°.
/// Порядок вершин — против часовой стрелки, если смотреть сверху (+Y).
const TRIANGLE_VERTICES: [Vertex; 3] = [
    Vertex {
        position: [0.0, 0.0, 1.2],
        color: [0.91, 0.35, 0.30],
    },
    Vertex {
        position: [1.0, 0.0, -1.0],
        color: [0.30, 0.86, 0.45],
    },
    Vertex {
        position: [-1.0, 0.0, -1.0],
        color: [0.35, 0.55, 0.95],
    },
];

/// Описание вершинного буфера: как GPU должен читать байты каждой вершины.
///
/// Одна вершина — 24 байта: три `f32` позиции (смещение 0) и три `f32` цвета
/// (смещение 12). Эти имена `@location(0)` и `@location(1)` совпадают с
/// аргументами `vs_main` в `triangle.wgsl`.
const VERTEX_LAYOUT: wgpu::VertexBufferLayout<'static> = wgpu::VertexBufferLayout {
    array_stride: std::mem::size_of::<Vertex>() as u64,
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

/// Рендерер: контекст GPU, конвейер треугольника и камера.
pub struct Renderer {
    /// Контекст GPU: устройство, очередь команд и поверхность окна.
    gpu: GpuContext,
    /// Конвейер: «рецепт» отрисовки (шейдеры, формат вершин, состояние примитивов).
    pipeline: wgpu::RenderPipeline,
    /// Буфер с тремя вершинами треугольника.
    vertex_buffer: wgpu::Buffer,
    /// Uniform-буфер с матрицей вида-проекции камеры.
    camera_buffer: wgpu::Buffer,
    /// Связка «конвейер + camera_buffer»: подключает буфер к шейдеру.
    camera_bind_group: wgpu::BindGroup,
    /// Камера. Управляется вводом через `camera_mut()`.
    pub camera: Camera,
}

impl Renderer {
    /// Инициализирует графику для окна и готовит ресурсы треугольника.
    pub fn new(window: &Arc<Window>) -> Result<Self> {
        let gpu = GpuContext::new(window)?;
        let device = gpu.device();

        // Шейдеры компилируются в бинарный модуль при запуске; ошибки WGSL
        // (опечатки, неверные типы) всплывают здесь, при первом запуске.
        let shader = device.create_shader_module(wgpu::include_wgsl!("triangle.wgsl"));

        // Uniform-буфер камеры: 64 байта под матрицу 4x4 f32.
        // COPY_DST разрешает обновлять буфер из CPU каждый кадр.
        let camera_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Uniform матрицы камеры"),
            size: std::mem::size_of::<Mat4>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        // Раскладка бинд-группы описывает, к чему шейдер обращается через
        // @group(0) @binding(0): один uniform-буфер в стадии вершины.
        let camera_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Раскладка uniform-буфера камеры"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(std::mem::size_of::<Mat4>() as u64),
                    },
                    count: None,
                }],
            });

        let camera_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Связка uniform-буфера камеры"),
            layout: &camera_bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: camera_buffer.as_entire_binding(),
            }],
        });

        // Конвейер: фиксированная конфигурация «что и как рисуем».
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Раскладка конвейера треугольника"),
            bind_group_layouts: &[Some(&camera_bind_group_layout)],
            // Байт под immediate-данные (бывшие push constants) не нужно:
            // константы передаются через uniform-буфер камеры.
            immediate_size: 0,
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Конвейер треугольника"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(VERTEX_LAYOUT)],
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
                // Отсечение задних граней выключено: главный риск первого
                // треугольника — не увидеть его из-за порядка вершин. Когда
                // появятся настоящие меши, включим `CullMode::Back` и будем
                // следить за порядком вершин сознательно.
                cull_mode: None,
                polygon_mode: wgpu::PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
            // Буфер глубины не нужен, пока рисуется один непересекающийся
            // треугольник. Появятся перекрывающиеся объекты — добавим.
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        // Вершинный буфер создаётся сразу с данными из TRIANGLE_VERTICES.
        let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Вершины треугольника"),
            contents: bytemuck::cast_slice(&TRIANGLE_VERTICES),
            usage: wgpu::BufferUsages::VERTEX,
        });

        info!("Ресурсы рендерера созданы");

        Ok(Self {
            gpu,
            pipeline,
            vertex_buffer,
            camera_buffer,
            camera_bind_group,
            camera: Camera::new(),
        })
    }

    /// Переконфигурирует поверхность под новый размер окна.
    pub fn resize(&mut self, width: u32, height: u32) {
        self.gpu.resize(width, height);
    }

    /// Рисует один кадр: очистка цветом фона и треугольник камерой.
    pub fn render(&mut self) -> Result<()> {
        let (width, height) = self.gpu.size();
        if width == 0 || height == 0 {
            // Окно свёрнуто: рисовать некуда, кадр пропускается.
            return Ok(());
        }

        // Матрица камеры обновляется каждый кадр: это дешевле и проще, чем
        // отслеживать, когда именно она перестала быть актуальной.
        let aspect = width as f32 / height as f32;
        let view_proj = self.camera.view_proj(aspect);
        self.gpu
            .queue()
            .write_buffer(&self.camera_buffer, 0, bytemuck::bytes_of(&view_proj));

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

        // Блок `{}` ограничивает время заимствования `view` и `encoder`:
        // `encoder.finish()` ниже требует, чтобы проход был завершён.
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
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            render_pass.set_pipeline(&self.pipeline);
            render_pass.set_bind_group(0, &self.camera_bind_group, &[]);
            render_pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
            render_pass.draw(0..TRIANGLE_VERTICES.len() as u32, 0..1);
        }

        // Отправляем собранные команды на выполнение...
        self.gpu.queue().submit([encoder.finish()]);
        // ...и показываем кадр в окне. Здесь же происходит ожидание
        // вертикальной синхронизации (PresentMode::Fifo).
        self.gpu.queue().present(frame);

        Ok(())
    }
}
