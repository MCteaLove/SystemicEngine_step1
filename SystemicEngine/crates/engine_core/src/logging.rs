//! Логирование движка.
//!
//! Используем `tracing`: макросы `info!`, `warn!`, `error!` и т. д. пишут события,
//! а `tracing-subscriber` решает, куда и в каком виде их выводить.

use tracing_subscriber::EnvFilter;

use crate::config::EngineConfig;

/// Включает вывод логов в консоль.
///
/// Фильтр берётся из переменной окружения `RUST_LOG`, а если она не задана,
/// то из `config.log_filter`. Так уровень можно менять без перекомпиляции.
///
/// Повторный вызов безопасен: если логирование уже включено, ничего не произойдёт.
/// Это важно для тестов, которые запускаются в одном процессе.
pub fn init_logging(config: &EngineConfig) {
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(&config.log_filter));

    // `try_init` возвращает ошибку, если подписчик уже установлен.
    // Здесь это не проблема, поэтому результат намеренно игнорируем.
    let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn init_logging_can_be_called_twice() {
        let config = EngineConfig::default();
        init_logging(&config);
        init_logging(&config);
    }
}
