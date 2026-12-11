//! Ошибки движка.
//!
//! Единый тип ошибки `EngineError` и псевдоним `Result<T>`, которыми будут
//! пользоваться функции, способные завершиться неудачей.
//!
//! Библиотека `thiserror` сама пишет скучный код: реализации `Display` и
//! `std::error::Error`. Нам остаётся описать варианты и их сообщения.

use thiserror::Error;

use crate::engine::EngineState;

/// Ошибка движка.
///
/// Варианты добавляются по мере появления подсистем (окно, рендер, ассеты...).
/// `non_exhaustive` позволяет добавлять их, не ломая код, который использует enum.
#[derive(Debug, Error, PartialEq, Eq)]
#[non_exhaustive]
pub enum EngineError {
    /// Значение в конфигурации недопустимо.
    #[error("некорректная конфигурация: поле `{field}`: {reason}")]
    InvalidConfig {
        /// Имя поля конфигурации.
        field: &'static str,
        /// Что именно не так.
        reason: String,
    },

    /// Операция недопустима в текущем состоянии движка.
    #[error("операция `{operation}` недопустима в состоянии {state:?}")]
    InvalidState {
        /// Имя операции, которую пытались выполнить.
        operation: &'static str,
        /// Состояние движка в этот момент.
        state: EngineState,
    },
}

/// Результат операции движка: либо значение `T`, либо [`EngineError`].
pub type Result<T> = std::result::Result<T, EngineError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_message_is_readable() {
        let error = EngineError::InvalidConfig {
            field: "app_name",
            reason: "не может быть пустым".to_string(),
        };
        assert_eq!(
            error.to_string(),
            "некорректная конфигурация: поле `app_name`: не может быть пустым"
        );
    }

    #[test]
    fn invalid_state_message_names_operation_and_state() {
        let error = EngineError::InvalidState {
            operation: "tick",
            state: EngineState::Created,
        };
        assert_eq!(
            error.to_string(),
            "операция `tick` недопустима в состоянии Created"
        );
    }
}
