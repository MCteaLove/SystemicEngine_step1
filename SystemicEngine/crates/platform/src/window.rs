//! Окно и цикл событий.

use std::sync::Arc;

use tracing::{debug, info};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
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

/// Клавиши, интересные движку.
///
/// Платформенный слой переводит системные коды клавиш в свой маленький
/// перечень: остальным крейтам не нужно знать про `winit`, а платформа в любой
/// момент может сменить библиотеку окон, не трогая никого снаружи.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlatformKey {
    /// `W` — «вверх по экрану».
    W,
    /// `A` — «влево по экрану».
    A,
    /// `S` — «вниз по экрану».
    S,
    /// `D` — «вправо по экрану».
    D,
    /// Стрелка вверх.
    ArrowUp,
    /// Стрелка вниз.
    ArrowDown,
    /// Стрелка влево.
    ArrowLeft,
    /// Стрелка вправо.
    ArrowRight,
    /// Цифра `1` — выбор кисти редактирования (трава).
    Digit1,
    /// Цифра `2` — камень.
    Digit2,
    /// Цифра `3` — песок.
    Digit3,
    /// Цифра `4` — вода.
    Digit4,
    /// Цифра `5` — пустота («ластик»).
    Digit5,
}

/// Кнопки мыши, интересные движку.
///
/// Аналог [`PlatformKey`]: маленький платформенный перечень вместо системных
/// кодов, чтобы остальным крейтам не нужно было знать про `winit`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlatformMouseButton {
    /// Левая кнопка — основное действие (рисовать тайл кистью).
    Left,
    /// Правая кнопка — вспомогательное действие (стереть тайл).
    Right,
}

/// Состояние клавиши: нажата или отпущена.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlatformKeyState {
    /// Клавиша нажата.
    Pressed,
    /// Клавиша отпущена.
    Released,
}

/// Событие, о котором платформа сообщает хосту.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum PlatformEvent {
    /// Окно создано и готово к работе. Приходит один раз, самым первым.
    ///
    /// `Arc<Window>` нужен рендереру: поверхность отрисовки `wgpu`
    /// создаётся именно из окна, и это единственная точка, где рендеру
    /// требуется доступ к окну. Использование `Arc` позволяет создавать
    /// копии дескриптора окна безопасно.
    WindowCreated(Arc<Window>),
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
    /// Клавиша из [`PlatformKey`] нажата или отпущена.
    Key {
        /// Какая клавиша.
        key: PlatformKey,
        /// Состояние.
        state: PlatformKeyState,
    },
    /// Курсор мыши переместился внутри окна.
    ///
    /// Координаты — физические пиксели от левого верхнего угла внутренней
    /// области окна, то есть те же единицы, в которых приходит
    /// [`PlatformEvent::Resized`] и измеряется поверхность отрисовки:
    /// пересчёт «курсор -> точка мира» не требует поправок на масштаб.
    CursorMoved {
        /// Координата X курсора, физические пиксели.
        x: f64,
        /// Координата Y курсора, физические пиксели (вниз).
        y: f64,
    },
    /// Кнопка мыши нажата или отпущена.
    MouseButton {
        /// Какая кнопка.
        button: PlatformMouseButton,
        /// Состояние (нажата/отпущена; используется [`PlatformKeyState`],
        /// семантика та же).
        state: PlatformKeyState,
    },
    /// Прокрутка колесом мыши.
    ///
    /// `lines_y` — насколько «щелчков» прокрутили: положительное значение —
    /// вверх (обычно значит «приблизить»), отрицательное — вниз.
    MouseWheel {
        /// Смещение по вертикали в щелчках.
        lines_y: f32,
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

    // `Wait`: цикл спит, пока не придёт событие. Непрерывный темп кадров
    // задаёт не сам цикл, а отрисовка: после каждого кадра мы просим
    // следующий (`request_redraw`), а вертикальная синхронизация поверхности
    // (`PresentMode::Fifo`) подстраивает их под частоту монитора.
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
    window: Option<Arc<Window>>,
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

/// Переводит системный код клавиши в платформенный перечисление.
fn map_key(code: KeyCode) -> Option<PlatformKey> {
    match code {
        KeyCode::KeyW => Some(PlatformKey::W),
        KeyCode::KeyA => Some(PlatformKey::A),
        KeyCode::KeyS => Some(PlatformKey::S),
        KeyCode::KeyD => Some(PlatformKey::D),
        KeyCode::ArrowUp => Some(PlatformKey::ArrowUp),
        KeyCode::ArrowDown => Some(PlatformKey::ArrowDown),
        KeyCode::ArrowLeft => Some(PlatformKey::ArrowLeft),
        KeyCode::ArrowRight => Some(PlatformKey::ArrowRight),
        KeyCode::Digit1 => Some(PlatformKey::Digit1),
        KeyCode::Digit2 => Some(PlatformKey::Digit2),
        KeyCode::Digit3 => Some(PlatformKey::Digit3),
        KeyCode::Digit4 => Some(PlatformKey::Digit4),
        KeyCode::Digit5 => Some(PlatformKey::Digit5),
        _ => None,
    }
}

/// Переводит кнопку мыши в платформенный перечисление.
fn map_mouse_button(button: MouseButton) -> Option<PlatformMouseButton> {
    match button {
        MouseButton::Left => Some(PlatformMouseButton::Left),
        MouseButton::Right => Some(PlatformMouseButton::Right),
        // Средняя кнопка и боковые пока не нужны движку.
        _ => None,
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
                let window = Arc::new(window);

                // Сначала сообщаем хосту: он успеет создать рендерер и
                // поверхность отрисовки, и только затем просим первый кадр.
                self.dispatch(event_loop, PlatformEvent::WindowCreated(window.clone()));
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
                self.dispatch(event_loop, PlatformEvent::RedrawRequested);
                // Рендер идёт в непрерывном режиме: сразу после кадра просим
                // следующий. Темп задаёт вертикальная синхронизация —
                // `frame.present()` блокируется до готовности монитора.
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            WindowEvent::KeyboardInput { event: key, .. } => {
                // Интересуют только физические коды: раскладка не важна, WASD
                // остаётся WASD на любой клавиатуре. Неизвестные клавиши
                // молча игнорируем.
                let PhysicalKey::Code(code) = key.physical_key else {
                    return;
                };
                let Some(platform_key) = map_key(code) else {
                    return;
                };
                let state = match key.state {
                    ElementState::Pressed => PlatformKeyState::Pressed,
                    ElementState::Released => PlatformKeyState::Released,
                };
                self.dispatch(
                    event_loop,
                    PlatformEvent::Key {
                        key: platform_key,
                        state,
                    },
                );
            }
            WindowEvent::CursorMoved { position, .. } => self.dispatch(
                event_loop,
                PlatformEvent::CursorMoved {
                    x: position.x,
                    y: position.y,
                },
            ),
            WindowEvent::MouseInput { button, state, .. } => {
                let Some(platform_button) = map_mouse_button(button) else {
                    return;
                };
                let state = match state {
                    ElementState::Pressed => PlatformKeyState::Pressed,
                    ElementState::Released => PlatformKeyState::Released,
                };
                self.dispatch(
                    event_loop,
                    PlatformEvent::MouseButton {
                        button: platform_button,
                        state,
                    },
                );
            }
            WindowEvent::MouseWheel { delta, .. } => {
                // Приводим оба вида смещения к «щелчкам»: строки — как есть,
                // пиксели делим на 40 (условная высота строки прокрутки).
                let lines_y = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(position) => (position.y / 40.0) as f32,
                };
                self.dispatch(event_loop, PlatformEvent::MouseWheel { lines_y });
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

    #[test]
    fn map_key_translates_movement_keys() {
        assert_eq!(map_key(KeyCode::KeyW), Some(PlatformKey::W));
        assert_eq!(map_key(KeyCode::KeyA), Some(PlatformKey::A));
        assert_eq!(map_key(KeyCode::KeyS), Some(PlatformKey::S));
        assert_eq!(map_key(KeyCode::KeyD), Some(PlatformKey::D));
        assert_eq!(map_key(KeyCode::ArrowUp), Some(PlatformKey::ArrowUp));
        assert_eq!(map_key(KeyCode::ArrowLeft), Some(PlatformKey::ArrowLeft));
    }

    #[test]
    fn map_key_ignores_unknown_keys() {
        assert_eq!(map_key(KeyCode::Escape), None);
        assert_eq!(map_key(KeyCode::KeyZ), None);
    }

    /// Цифры 1–5 — кисти редактирования: обязаны распознаваться, они часть
    /// интерфейса редактора.
    #[test]
    fn map_key_translates_digit_keys() {
        assert_eq!(map_key(KeyCode::Digit1), Some(PlatformKey::Digit1));
        assert_eq!(map_key(KeyCode::Digit2), Some(PlatformKey::Digit2));
        assert_eq!(map_key(KeyCode::Digit3), Some(PlatformKey::Digit3));
        assert_eq!(map_key(KeyCode::Digit4), Some(PlatformKey::Digit4));
        assert_eq!(map_key(KeyCode::Digit5), Some(PlatformKey::Digit5));
    }

    /// Кнопки мыши: левая и правая распознаются, остальные игнорируются.
    #[test]
    fn map_mouse_button_translates_left_and_right() {
        assert_eq!(
            map_mouse_button(MouseButton::Left),
            Some(PlatformMouseButton::Left)
        );
        assert_eq!(
            map_mouse_button(MouseButton::Right),
            Some(PlatformMouseButton::Right)
        );
        assert_eq!(map_mouse_button(MouseButton::Middle), None);
        assert_eq!(map_mouse_button(MouseButton::Other(9)), None);
    }
}
