//! Ядро Systemic RPG Engine.
//!
//! Пока это только заготовка: здесь появятся логирование, конфигурация,
//! обработка ошибок и жизненный цикл движка (Фаза 1 roadmap).

pub mod config;
pub mod engine;
pub mod error;
pub mod logging;

pub use config::EngineConfig;
pub use engine::{Engine, EngineState, FrameInfo};
pub use error::{EngineError, Result};
pub use logging::init_logging;

/// Возвращает версию движка, взятую из Cargo.toml.
///
/// `env!("CARGO_PKG_VERSION")` читается компилятором во время сборки,
/// поэтому версия всегда совпадает с той, что записана в манифесте.
pub fn engine_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_is_not_empty() {
        assert!(!engine_version().is_empty());
    }
}
