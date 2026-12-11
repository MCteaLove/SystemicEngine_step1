//! Жизненный цикл движка.
//!
//! `Engine` пассивен: он не владеет главным циклом. Цикл ведёт хост
//! (окно `winit` в редакторе, обычный `while` в тестах или консольной утилите),
//! а хост по своему расписанию вызывает [`Engine::tick`].
//!
//! Состояния и допустимые переходы:
//!
//! ```text
//! Created --start--> Running --request_exit--> Stopping --shutdown--> Stopped
//!                       |                                                 ^
//!                       +-------------------shutdown----------------------+
//! ```

use std::time::{Duration, Instant};

use tracing::{debug, info};

use crate::config::EngineConfig;
use crate::error::{EngineError, Result};

/// Состояние движка.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineState {
    /// Движок создан, но ещё не запущен.
    Created,
    /// Движок работает, можно вызывать `tick`.
    Running,
    /// Запрошено завершение: текущий кадр доработает, новые кадры не запускаются.
    Stopping,
    /// Движок остановлен. Дальнейшее использование невозможно.
    Stopped,
}

/// Сведения об одном кадре.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameInfo {
    /// Номер кадра. Первый кадр имеет номер 1.
    pub frame_number: u64,
    /// Время, прошедшее с предыдущего кадра (для первого кадра: с момента запуска).
    pub delta: Duration,
}

/// Движок: хранит конфигурацию, состояние и счётчик кадров.
#[derive(Debug)]
pub struct Engine {
    config: EngineConfig,
    state: EngineState,
    frame_number: u64,
    last_tick: Option<Instant>,
}

impl Engine {
    /// Создаёт движок. Конфигурация проверяется сразу: с неверной конфигурацией
    /// движок создать нельзя.
    pub fn new(config: EngineConfig) -> Result<Self> {
        config.validate()?;
        Ok(Self {
            config,
            state: EngineState::Created,
            frame_number: 0,
            last_tick: None,
        })
    }

    /// Текущая конфигурация.
    pub fn config(&self) -> &EngineConfig {
        &self.config
    }

    /// Текущее состояние.
    pub fn state(&self) -> EngineState {
        self.state
    }

    /// Номер последнего выполненного кадра (0, если кадров ещё не было).
    pub fn frame_number(&self) -> u64 {
        self.frame_number
    }

    /// `true`, пока движок принимает кадры. Удобно для условия цикла хоста.
    pub fn is_running(&self) -> bool {
        self.state == EngineState::Running
    }

    /// Запускает движок: `Created` -> `Running`.
    pub fn start(&mut self) -> Result<()> {
        self.expect_state("start", &[EngineState::Created])?;
        self.state = EngineState::Running;
        self.last_tick = Some(Instant::now());
        info!(app = %self.config.app_name, "Движок запущен");
        Ok(())
    }

    /// Выполняет один кадр, измеряя время с предыдущего.
    pub fn tick(&mut self) -> Result<FrameInfo> {
        self.expect_state("tick", &[EngineState::Running])?;
        let now = Instant::now();
        let delta = self
            .last_tick
            .map(|last| now.duration_since(last))
            .unwrap_or(Duration::ZERO);
        self.last_tick = Some(now);
        self.advance(delta)
    }

    /// Выполняет один кадр с заданным временем кадра.
    ///
    /// Нужен для тестов и, позже, для воспроизводимой симуляции: время приходит
    /// снаружи, а не из системных часов.
    pub fn tick_with_delta(&mut self, delta: Duration) -> Result<FrameInfo> {
        self.expect_state("tick_with_delta", &[EngineState::Running])?;
        self.advance(delta)
    }

    /// Просит движок завершиться: `Running` -> `Stopping`.
    /// Повторный вызов в состоянии `Stopping` безвреден.
    pub fn request_exit(&mut self) -> Result<()> {
        self.expect_state(
            "request_exit",
            &[EngineState::Running, EngineState::Stopping],
        )?;
        if self.state == EngineState::Running {
            self.state = EngineState::Stopping;
            info!("Запрошено завершение движка");
        }
        Ok(())
    }

    /// Останавливает движок: `Running`/`Stopping` -> `Stopped`.
    pub fn shutdown(&mut self) -> Result<()> {
        self.expect_state("shutdown", &[EngineState::Running, EngineState::Stopping])?;
        self.state = EngineState::Stopped;
        info!(frames = self.frame_number, "Движок остановлен");
        Ok(())
    }

    fn advance(&mut self, delta: Duration) -> Result<FrameInfo> {
        self.frame_number += 1;
        debug!(frame = self.frame_number, ?delta, "Кадр");
        Ok(FrameInfo {
            frame_number: self.frame_number,
            delta,
        })
    }

    /// Проверяет, что движок в одном из допустимых состояний, иначе возвращает ошибку.
    fn expect_state(&self, operation: &'static str, allowed: &[EngineState]) -> Result<()> {
        if allowed.contains(&self.state) {
            Ok(())
        } else {
            Err(EngineError::InvalidState {
                operation,
                state: self.state,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new_engine() -> Engine {
        Engine::new(EngineConfig::default()).unwrap()
    }

    fn running_engine() -> Engine {
        let mut engine = new_engine();
        engine.start().unwrap();
        engine
    }

    #[test]
    fn new_engine_is_in_created_state() {
        let engine = new_engine();
        assert_eq!(engine.state(), EngineState::Created);
        assert_eq!(engine.frame_number(), 0);
        assert!(!engine.is_running());
    }

    #[test]
    fn invalid_config_prevents_creation() {
        let config = EngineConfig {
            app_name: String::new(),
            ..EngineConfig::default()
        };
        assert!(matches!(
            Engine::new(config),
            Err(EngineError::InvalidConfig { .. })
        ));
    }

    #[test]
    fn start_moves_engine_to_running() {
        let engine = running_engine();
        assert_eq!(engine.state(), EngineState::Running);
        assert!(engine.is_running());
    }

    #[test]
    fn start_twice_is_an_error() {
        let mut engine = running_engine();
        assert_eq!(
            engine.start(),
            Err(EngineError::InvalidState {
                operation: "start",
                state: EngineState::Running
            })
        );
    }

    #[test]
    fn tick_before_start_is_an_error() {
        let mut engine = new_engine();
        assert!(matches!(
            engine.tick(),
            Err(EngineError::InvalidState {
                operation: "tick",
                ..
            })
        ));
    }

    #[test]
    fn ticks_increase_frame_number() {
        let mut engine = running_engine();
        assert_eq!(engine.tick().unwrap().frame_number, 1);
        assert_eq!(engine.tick().unwrap().frame_number, 2);
        assert_eq!(engine.frame_number(), 2);
    }

    #[test]
    fn tick_with_delta_reports_given_delta() {
        let mut engine = running_engine();
        let frame = engine.tick_with_delta(Duration::from_millis(16)).unwrap();
        assert_eq!(frame.delta, Duration::from_millis(16));
    }

    #[test]
    fn request_exit_stops_new_frames() {
        let mut engine = running_engine();
        engine.request_exit().unwrap();
        assert_eq!(engine.state(), EngineState::Stopping);
        assert!(!engine.is_running());
        assert!(engine.tick().is_err());
    }

    #[test]
    fn request_exit_twice_is_harmless() {
        let mut engine = running_engine();
        engine.request_exit().unwrap();
        assert_eq!(engine.request_exit(), Ok(()));
    }

    #[test]
    fn full_lifecycle_works() {
        let mut engine = new_engine();
        engine.start().unwrap();
        engine.tick().unwrap();
        engine.request_exit().unwrap();
        engine.shutdown().unwrap();
        assert_eq!(engine.state(), EngineState::Stopped);
    }

    #[test]
    fn shutdown_without_start_is_an_error() {
        let mut engine = new_engine();
        assert!(matches!(
            engine.shutdown(),
            Err(EngineError::InvalidState {
                operation: "shutdown",
                ..
            })
        ));
    }

    #[test]
    fn stopped_engine_cannot_be_used() {
        let mut engine = running_engine();
        engine.shutdown().unwrap();
        assert!(engine.start().is_err());
        assert!(engine.tick().is_err());
        assert!(engine.shutdown().is_err());
    }

    #[test]
    fn tick_with_delta_before_start_is_an_error() {
        let mut engine = new_engine();
        assert!(matches!(
            engine.tick_with_delta(Duration::from_millis(16)),
            Err(EngineError::InvalidState {
                operation: "tick_with_delta",
                ..
            })
        ));
    }

    #[test]
    fn engine_keeps_its_config() {
        let config = EngineConfig {
            app_name: "Test App".to_string(),
            ..EngineConfig::default()
        };
        let engine = Engine::new(config.clone()).unwrap();
        assert_eq!(engine.config(), &config);
    }

    #[test]
    fn real_tick_measures_time_since_previous_frame() {
        let mut engine = running_engine();
        std::thread::sleep(Duration::from_millis(5));
        let frame = engine.tick().unwrap();
        assert!(frame.delta >= Duration::from_millis(5));
    }
}
