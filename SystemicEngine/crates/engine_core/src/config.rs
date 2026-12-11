//! Конфигурация движка.
//!
//! Пока это обычная структура с настройками по умолчанию. Загрузку из файла
//! (через serde) добавим позже, когда настроек станет больше и появится
//! формат данных проекта.

use crate::error::{EngineError, Result};

/// Основные настройки движка.
///
/// `Default` даёт разумные значения, а отдельные поля можно переопределить:
///
/// ```
/// use engine_core::EngineConfig;
///
/// let config = EngineConfig {
///     app_name: "My Game".to_string(),
///     ..EngineConfig::default()
/// };
/// assert_eq!(config.app_name, "My Game");
/// assert_eq!(config.log_filter, "info");
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineConfig {
    /// Название приложения: для логов и, позже, заголовка окна.
    pub app_name: String,
    /// Фильтр логов в формате `tracing`, например `"info"` или `"engine_core=debug,warn"`.
    /// Переменная окружения `RUST_LOG`, если задана, имеет приоритет.
    pub log_filter: String,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            app_name: "Systemic RPG Engine".to_string(),
            log_filter: "info".to_string(),
        }
    }
}

impl EngineConfig {
    /// Проверяет, что значения настроек допустимы.
    ///
    /// Возвращает `Ok(())`, если всё в порядке, иначе ошибку с указанием поля.
    pub fn validate(&self) -> Result<()> {
        if self.app_name.trim().is_empty() {
            return Err(EngineError::InvalidConfig {
                field: "app_name",
                reason: "не может быть пустым".to_string(),
            });
        }
        if self.log_filter.trim().is_empty() {
            return Err(EngineError::InvalidConfig {
                field: "log_filter",
                reason: "не может быть пустым".to_string(),
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_has_expected_values() {
        let config = EngineConfig::default();
        assert_eq!(config.app_name, "Systemic RPG Engine");
        assert_eq!(config.log_filter, "info");
    }

    #[test]
    fn fields_can_be_overridden() {
        let config = EngineConfig {
            log_filter: "debug".to_string(),
            ..EngineConfig::default()
        };
        assert_eq!(config.log_filter, "debug");
        assert_eq!(config.app_name, "Systemic RPG Engine");
    }

    #[test]
    fn default_config_is_valid() {
        assert_eq!(EngineConfig::default().validate(), Ok(()));
    }

    #[test]
    fn empty_app_name_is_rejected() {
        let config = EngineConfig {
            app_name: "   ".to_string(),
            ..EngineConfig::default()
        };
        assert!(matches!(
            config.validate(),
            Err(EngineError::InvalidConfig {
                field: "app_name",
                ..
            })
        ));
    }

    #[test]
    fn empty_log_filter_is_rejected() {
        let config = EngineConfig {
            log_filter: String::new(),
            ..EngineConfig::default()
        };
        assert!(matches!(
            config.validate(),
            Err(EngineError::InvalidConfig {
                field: "log_filter",
                ..
            })
        ));
    }
}
