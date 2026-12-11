//! Точка входа редактора.
//!
//! Редактор — «хост» движка: окно (из крейта `platform`) сообщает о событиях,
//! а редактор превращает их в вызовы `Engine`.

use engine_core::{Engine, EngineConfig};
use platform::{LoopControl, PlatformEvent, WindowConfig};
use tracing::{debug, error, info};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let config = EngineConfig {
        app_name: "Systemic RPG Engine Editor".to_string(),
        ..EngineConfig::default()
    };

    engine_core::init_logging(&config);

    let window_config = WindowConfig {
        title: config.app_name.clone(),
        ..WindowConfig::default()
    };

    let mut engine = Engine::new(config)?;
    info!(version = engine_core::engine_version(), "Редактор создан");
    engine.start()?;

    platform::run_window(&window_config, |event| match event {
        PlatformEvent::RedrawRequested => match engine.tick() {
            Ok(_frame) => LoopControl::Continue,
            Err(err) => {
                error!(%err, "Ошибка кадра, завершаем работу");
                LoopControl::Exit
            }
        },
        PlatformEvent::CloseRequested => {
            if let Err(err) = engine.request_exit() {
                error!(%err, "Не удалось запросить завершение");
            }
            LoopControl::Exit
        }
        PlatformEvent::Resized { width, height } => {
            debug!(width, height, "Размер окна изменён");
            LoopControl::Continue
        }
        // `PlatformEvent` помечен `non_exhaustive`: в будущем появятся новые события.
        _ => LoopControl::Continue,
    })?;

    engine.shutdown()?;
    Ok(())
}
