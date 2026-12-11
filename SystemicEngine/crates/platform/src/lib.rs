//! Платформенный слой Systemic RPG Engine.
//!
//! Скрывает `winit` от остальных крейтов: снаружи видны только
//! [`WindowConfig`], [`PlatformEvent`], [`LoopControl`] и функция [`run_window`].
//! Если когда-нибудь понадобится сменить оконную библиотеку, изменения
//! останутся внутри этого крейта.
//!
//! Крейт ничего не знает про `engine_core`: хост (редактор) сам связывает
//! события окна с движком.

mod error;
mod window;

pub use error::PlatformError;
pub use window::{run_window, LoopControl, PlatformEvent, WindowConfig};
