//! Логирование движка.
//!
//! Используем `tracing`: макросы `info!`, `warn!`, `error!` и т. д. пишут события,
//! а `tracing-subscriber` решает, куда и в каком виде их выводить.

use tracing_subscriber::EnvFilter;

/// Уровень логов по умолчанию, если не задана переменная окружения `RUST_LOG`.
const DEFAULT_FILTER: &str = "info";

/// Включает вывод логов в консоль.
///
/// Уровень можно менять без перекомпиляции через переменную `RUST_LOG`,
/// например `RUST_LOG=debug` или `RUST_LOG=engine_core=trace,warn`.
///
/// Повторный вызов безопасен: если логирование уже включено, ничего не произойдёт.
/// Это важно для тестов, которые запускаются в одном процессе.
pub fn init_logging() {
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(DEFAULT_FILTER));

    // `try_init` возвращает ошибку, если подписчик уже установлен.
    // Здесь это не проблема, поэтому результат намеренно игнорируем.
    let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn init_logging_can_be_called_twice() {
        init_logging();
        init_logging();
    }
}
