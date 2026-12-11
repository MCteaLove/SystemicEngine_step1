//! Доступ к GPU: экземпляр `wgpu`, поверхность окна и логическое устройство.
//!
//! Инициализация графики — цепочка из четырёх шагов, каждый из которых
//! проверяется отдельно (правило 12.8 дизайн-документа):
//!
//! ```text
//! Instance  ->  Surface  ->  Adapter  ->  (Device, Queue)
//! ```
//!
//! 1. `Instance` — входная точка wgpu: выбирает графические API (Vulkan,
//!    Metal, DX12...), через которые wgpu общается с системой.
//! 2. `Surface` — «полотно» отрисовки, привязанное к конкретному окну.
//! 3. `Adapter` — конкретный видеоадаптер (GPU), который будет рисовать.
//!    Мы просим адаптер, совместимый с нашей поверхностью.
//! 4. `Device` и `Queue` — логическое устройство и очередь команд: через них
//!    создаются все ресурсы (буферы, текстуры, конвейеры) и уходит работа.

use std::sync::Arc;

use tracing::info;
use winit::window::Window;

use crate::error::{RenderError, Result};

/// Готовый к работе контекст GPU.
pub struct GpuContext {
    /// Логическое устройство: через него создаются все ресурсы GPU.
    device: wgpu::Device,
    /// Очередь команд: в неё отправляются списки команд на выполнение.
    queue: wgpu::Queue,
    /// Поверхность: «полотно», связанное с окном.
    ///
    /// Поверхность создана из `Arc<Window>`, поэтому её время жизни `'static`:
    /// wgpu держит копию `Arc` внутри и окно не будет уничтожено раньше
    /// поверхности.
    surface: wgpu::Surface<'static>,
    /// Конфигурация поверхности: формат пикселей, размер, режим показа кадров.
    config: wgpu::SurfaceConfiguration,
}

impl GpuContext {
    /// Выполняет всю цепочку инициализации графики для окна.
    ///
    /// `request_adapter` и `request_device` — асинхронные функции: их удобно
    /// вызывать из `async fn`, но у нас обычный синхронный код в обработчике
    /// окна. `pollster::block_on` просто дожидается результата «на месте».
    /// Для однократной инициализации это нормальная практика.
    pub fn new(window: &Arc<Window>) -> Result<Self> {
        // Шаг 1. Экземпляр wgpu. Вариант `..._from_env` позволяет управлять
        // графикой переменными окружения без перекомпиляции: `WGPU_BACKEND`
        // (например, vulkan/gl), `WGPU_ADAPTER_NAME` и другие — удобно для
        // отладки на разных машинах.
        //
        // Дескриптор создаётся без display handle: подключение к экранному
        // серверу придёт вместе с окном, при создании поверхности. Когда
        // понадобится поддержка Wayland/EGL, сюда стоит передать
        // `EventLoop::owned_display_handle` из платформенного слоя.
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());

        // Шаг 2. Поверхность, привязанная к окну. Пока `window` жива,
        // поверхность работоспособна.
        let surface = instance
            .create_surface(window.clone())
            .map_err(RenderError::SurfaceCreation)?;

        // Шаг 3. Видеоадаптер. `HighPerformance` просит дискретный GPU, если он
        // есть, но это лишь пожелание, а не требование.
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
            // Ограничения адаптера не приводить к стандартным «вёдрам»
            // (limit buckets): берём честные возможности железа.
            apply_limit_buckets: false,
        }))?;

        let adapter_info = adapter.get_info();
        info!(
            name = %adapter_info.name,
            backend = ?adapter_info.backend,
            "Видеоадаптер выбран"
        );

        // Шаг 4. Логическое устройство и очередь команд. Возможности и лимиты
        // по умолчанию: минимальный набор, который есть везде. Расширим, когда
        // появятся конкретные потребности (например, теневые карты).
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                label: Some("Systemic RPG Engine device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
                default_queue: wgpu::QueueDescriptor {
                    label: Some("Systemic RPG Engine queue"),
                },
                // Экспериментальные возможности wgpu выключены: они могут
                // работать нестабильно и меняются между версиями.
                experimental_features: wgpu::ExperimentalFeatures::disabled(),
                memory_hints: wgpu::MemoryHints::default(),
                // Запись трассировки API выключена; для отладки конкретной
                // команды можно включить и разобрать дамп команд в директории.
                trace: wgpu::Trace::Off,
            }))?;

        // Конфигурация поверхности: как Surface превращает кадры в изображение
        // в окне. Сначала спрашиваем у адаптера, что он поддерживает.
        let capabilities = surface.get_capabilities(&adapter);

        // Формат пикселей берём sRGB, если он есть: тогда цвета шейдеров
        // воспринимаются «как есть» (в sRGB), а перевод в линейное
        // пространство GPU выполняет сам.
        let format = capabilities
            .formats
            .iter()
            .rev()
            .find(|format| format.has_srgb_suffix())
            .copied()
            .unwrap_or(capabilities.formats[0]);

        // Размер поверхности — текущий размер окна в физических пикселях.
        // Нулевой размер недопустим (окно могло быть свёрнуто в момент
        // создания), поэтому подстраховываемся единицей.
        let size = window.inner_size();
        let width = size.width.max(1);
        let height = size.height.max(1);

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width,
            height,
            // `Fifo` — вертикальная синхронизация: единственный режим,
            // который гарантированно поддерживается везде. Кадры показываются
            // с частотой монитора, и цикл отрисовки получает естественный темп.
            present_mode: wgpu::PresentMode::Fifo,
            // Стандартный компромисс «задержка против пропускной способности»:
            // до двух кадров может готовиться одновременно.
            desired_maximum_frame_latency: 2,
            alpha_mode: capabilities.alpha_modes[0],
            view_formats: vec![],
            color_space: wgpu::SurfaceColorSpace::Auto,
        };
        surface.configure(&device, &config);

        info!(format = ?config.format, width, height, "Поверхность отрисовки настроена");

        Ok(Self {
            device,
            queue,
            surface,
            config,
        })
    }

    /// Логическое устройство.
    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    /// Очередь команд.
    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    /// Формат пикселей поверхности.
    pub fn format(&self) -> wgpu::TextureFormat {
        self.config.format
    }

    /// Текущий размер поверхности в физических пикселях.
    pub fn size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }

    /// Поверхность (внутреннее использование рендерером).
    pub(crate) fn surface(&self) -> &wgpu::Surface<'static> {
        &self.surface
    }

    /// Переконфигурирует поверхность текущими настройками.
    pub(crate) fn reconfigure(&self) {
        self.surface.configure(&self.device, &self.config);
    }

    /// Вызывается при изменении размера окна: пересоздаёт поверхность
    /// под новый размер.
    ///
    /// Нулевой размер игнорируется: окно свёрнуто, и поверхность с нулевой
    /// шириной или высотой создать нельзя. Кадры при этом не рисуются —
    /// это проверяется в `Renderer::render`.
    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.reconfigure();
    }
}
