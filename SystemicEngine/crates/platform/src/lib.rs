//! Платформенный слой Systemic RPG Engine.
//!
//! Скрывает `winit` от остальных крейтов: снаружи видны только
//! [`WindowConfig`], [`PlatformEvent`], [`LoopControl`], платформенные
//! перечисления клавиш и функция [`run_window`]. Единственное осознанное
//! исключение — `Arc<Window>` в [`PlatformEvent::WindowCreated`]: поверхность
//! отрисовки `wgpu` создаётся из окна, и рендерер должен получить к нему
//! доступ. Если когда-нибудь понадобится сменить оконную библиотеку,
//! изменения в основном останутся внутри этого крейта.
//!
//! Крейт ничего не знает про `engine_core` и `renderer`: хост (редактор)
//! сам связывает события окна с движком и рендерером.

mod error;
mod window;

pub use error::PlatformError;
pub use window::{
    run_window, LoopControl, PlatformEvent, PlatformKey, PlatformKeyState, PlatformMouseButton,
    WindowConfig,
};
