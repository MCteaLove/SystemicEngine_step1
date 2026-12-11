//! Интеграционный тест: использует только публичный API крейта,
//! так же, как его использует редактор. Проверяет, что нужные типы
//! действительно доступны снаружи через `engine_core::...`.

use std::time::Duration;

use engine_core::{Engine, EngineConfig, EngineError, EngineState};

#[test]
fn host_can_drive_engine_through_public_api() {
    let mut engine = Engine::new(EngineConfig::default()).unwrap();
    engine.start().unwrap();

    let mut last_frame = 0;
    while engine.is_running() {
        let frame = engine.tick_with_delta(Duration::from_millis(16)).unwrap();
        assert_eq!(frame.frame_number, last_frame + 1);
        last_frame = frame.frame_number;

        if last_frame == 5 {
            engine.request_exit().unwrap();
        }
    }

    engine.shutdown().unwrap();
    assert_eq!(engine.state(), EngineState::Stopped);
    assert_eq!(engine.frame_number(), 5);
}

#[test]
fn engine_rejects_invalid_config_through_public_api() {
    let config = EngineConfig {
        log_filter: String::new(),
        ..EngineConfig::default()
    };
    assert!(matches!(
        Engine::new(config),
        Err(EngineError::InvalidConfig {
            field: "log_filter",
            ..
        })
    ));
}
