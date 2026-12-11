//! Ошибки платформенного слоя.

use thiserror::Error;
use winit::error::{EventLoopError, OsError};

/// Ошибка платформенного слоя.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum PlatformError {
    /// Не удалось создать или запустить цикл событий.
    #[error("ошибка цикла событий: {0}")]
    EventLoop(#[from] EventLoopError),

    /// Операционная система отказалась создать окно.
    #[error("не удалось создать окно: {0}")]
    WindowCreation(#[from] OsError),
}
