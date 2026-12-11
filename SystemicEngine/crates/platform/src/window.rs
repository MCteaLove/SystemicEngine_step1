//! Окно и цикл событий.

use tracing::{debug, info};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};

use crate::error::PlatformError;

/// Параметры окна.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowConfig {
    /// Заголовок окна.
    pub title: String,
    /// Ширина внутренней области в логических пикселях.
    pub width: u32,
    /// Высота внутренней области в логических пикселях.
    pub height: u32,
}

impl Default for WindowConfig {
    fn default() -> Self {
        Self {
            title: "Systemic RPG Engine".to_string(),
            width: 1280,
            height: 720,
        }
    }
}

/// Событие, о котором платформа сообщает хосту.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum PlatformEvent {
    /// Окно просит нарисовать кадр.
    RedrawRequested,
    /// Пользователь закрыл окно (крестик, Alt+F4).
    CloseRequested,
    /// Изменился размер внутренней области окна.
    ///
    /// Размер указан в физических пикселях, то есть в тех, из которых состоит
    /// поверхность отрисовки. Он может быть нулевым, когда окно свёрнуто:
    /// графический код должен это учитывать.
    Resized {
        /// Новая ширина в физических пикселях.
        width: u32,
        /// Новая высота в физических пикселях.
        height: u32,
    },
}

/// Ответ хоста: продолжать работу или завершить цикл.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopControl {
    /// Продолжать.
    Continue,
    /// Закрыть окно и выйти из `run_window`.
    Exit,
}

/// Создаёт окно и запускает цикл событий. Возвращается, когда цикл завершён.
///
/// На каждое [`PlatformEvent`] вызывается `handler`, а его ответ
/// ([`LoopControl`]) решает, продолжать ли работу.
///
/// Вызывать нужно из главного потока: этого требуют ОС (особенно macOS).
pub fn run_window<H>(config: &WindowConfig, handler: H) -> Result<(), PlatformError>
where
    H: FnMut(PlatformEvent) -> LoopControl,
{
    let event_loop = EventLoop::new()?;

    // `Wait`: цикл спит, пока не придёт событие. Пока мы ничего не рисуем,
    // постоянная прокрутка цикла только грела бы процессор. Непрерывные кадры
    // появятся вместе с рендером, где презентация кадра даст естественный темп.
    event_loop.set_control_flow(ControlFlow::Wait);

    let mut app = App {
        config: config.clone(),
        handler,
        window: None,
        error: None,
    };
    event_loop.run_app(&mut app)?;

    // Если окно создать не удалось, цикл был остановлен, а ошибка ждёт здесь.
    match app.error.take() {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

/// Состояние приложения для `winit`.
struct App<H> {
    config: WindowConfig,
    handler: H,
    window: Option<Window>,
    error: Option<PlatformError>,
}

impl<H> App<H>
where
    H: FnMut(PlatformEvent) -> LoopControl,
{
    /// Передаёт событие хосту и выполняет его ответ.
    fn dispatch(&mut self, event_loop: &ActiveEventLoop, event: PlatformEvent) {
        if (self.handler)(event) == LoopControl::Exit {
            event_loop.exit();
        }
    }
}

impl<H> ApplicationHandler for App<H>
where
    H: FnMut(PlatformEvent) -> LoopControl,
{
    /// Окно создаётся здесь, а не раньше: `winit` разрешает это только внутри
    /// работающего цикла. `resumed` может прийти повторно (например, на мобильных),
    /// поэтому окно создаём лишь один раз.
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }

        let attributes = Window::default_attributes()
            .with_title(self.config.title.clone())
            .with_inner_size(LogicalSize::new(self.config.width, self.config.height));

        match event_loop.create_window(attributes) {
            Ok(window) => {
                info!(title = %self.config.title, "Окно создано");
                // Просим первый кадр: иначе при `Wait` мы могли бы не дождаться события.
                window.request_redraw();
                self.window = Some(window);
            }
            Err(error) => {
                self.error = Some(error.into());
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => self.dispatch(event_loop, PlatformEvent::CloseRequested),
            WindowEvent::Resized(size) => self.dispatch(
                event_loop,
                PlatformEvent::Resized {
                    width: size.width,
                    height: size.height,
                },
            ),
            WindowEvent::RedrawRequested => {
                self.dispatch(event_loop, PlatformEvent::RedrawRequested)
            }
            other => debug!(?other, "Необработанное событие окна"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_window_config_is_sane() {
        let config = WindowConfig::default();
        assert!(!config.title.is_empty());
        assert!(config.width > 0 && config.height > 0);
    }
}
