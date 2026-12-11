//! Точка входа редактора.
//!
//! Редактор — «хост» движка: окно (крейт `platform`) сообщает о событиях,
//! а редактор превращает их в вызовы `Engine` и команды рендерера.
//!
//! Поток кадра:
//!
//! ```text
//! окно: RedrawRequested
//!   -> engine.tick()          симуляция одного кадра (даёт delta)
//!   -> pan по зажатым клавишам  ввод -> камера рендерера
//!   -> renderer.render()      отрисовка кадра в окно
//!   -> следующий кадр запрашивает сама платформа
//! ```

use std::collections::HashSet;

use engine_core::{Engine, EngineConfig};
use platform::{LoopControl, PlatformEvent, PlatformKey, PlatformKeyState, WindowConfig};
use renderer::Renderer;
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

    // Состояние редактора, живущее всё время работы окна.
    // Рендерер создаётся, когда платформа сообщит о готовности окна;
    // до этого кадры просто не рисуются.
    let mut renderer: Option<Renderer> = None;
    // Зажатые клавиши: событие «нажата» добавляет, «отпущена» убирает.
    // Держать множество нужно, потому что платформа сообщает *изменения*,
    // а для плавного панорамирования важно состояние «сейчас нажато».
    let mut pressed_keys: HashSet<PlatformKey> = HashSet::new();

    platform::run_window(&window_config, |event| match event {
        PlatformEvent::WindowCreated(window) => match Renderer::new(&window) {
            Ok(created) => {
                info!("Рендерер готов");
                renderer = Some(created);
                LoopControl::Continue
            }
            Err(err) => {
                error!(%err, "Не удалось создать рендерер");
                LoopControl::Exit
            }
        },
        PlatformEvent::RedrawRequested => {
            // Симуляция кадра. Она идёт даже до появления рендерера: движок
            // должен работать без графики (раздел 4.11).
            let frame = match engine.tick() {
                Ok(frame) => frame,
                Err(err) => {
                    error!(%err, "Ошибка кадра, завершаем работу");
                    return LoopControl::Exit;
                }
            };

            let Some(current) = renderer.as_mut() else {
                return LoopControl::Continue;
            };

            // Ввод -> камера. Время кадра берём из симуляции: движение
            // камеры не должно зависеть от частоты кадров.
            apply_camera_input(current, &pressed_keys, frame.delta.as_secs_f32());

            if let Err(err) = current.render() {
                error!(%err, "Ошибка отрисовки, завершаем работу");
                return LoopControl::Exit;
            }
            LoopControl::Continue
        }
        PlatformEvent::CloseRequested => {
            if let Err(err) = engine.request_exit() {
                error!(%err, "Не удалось запросить завершение");
            }
            LoopControl::Exit
        }
        PlatformEvent::Resized { width, height } => {
            debug!(width, height, "Размер окна изменён");
            if let Some(current) = renderer.as_mut() {
                current.resize(width, height);
            }
            LoopControl::Continue
        }
        PlatformEvent::Key { key, state } => {
            match state {
                PlatformKeyState::Pressed => pressed_keys.insert(key),
                PlatformKeyState::Released => pressed_keys.remove(&key),
            };
            LoopControl::Continue
        }
        PlatformEvent::MouseWheel { lines_y } => {
            // Множительный зум: один «щелчок» — 10% масштаба, вверх — ближе.
            if let Some(current) = renderer.as_mut() {
                current.camera.zoom_by(1.1f32.powf(lines_y));
            }
            LoopControl::Continue
        }
        // `PlatformEvent` помечен `non_exhaustive`: в будущем появятся новые события.
        _ => LoopControl::Continue,
    })?;

    engine.shutdown()?;
    Ok(())
}

/// Панорамирует камеру по зажатым клавишам.
///
/// WASD и стрелки — дублёры: `input_y` — «вверх/вниз по экрану»,
/// `input_x` — «вправо/влево по экрану». Направления пересчитывает сама
/// камера (`Camera::pan_screen`), редактору достаточно сложить нажатия.
fn apply_camera_input(renderer: &mut Renderer, pressed: &HashSet<PlatformKey>, delta_seconds: f32) {
    let mut input_x = 0.0;
    let mut input_y = 0.0;

    if pressed.contains(&PlatformKey::W) || pressed.contains(&PlatformKey::ArrowUp) {
        input_y += 1.0;
    }
    if pressed.contains(&PlatformKey::S) || pressed.contains(&PlatformKey::ArrowDown) {
        input_y -= 1.0;
    }
    if pressed.contains(&PlatformKey::D) || pressed.contains(&PlatformKey::ArrowRight) {
        input_x += 1.0;
    }
    if pressed.contains(&PlatformKey::A) || pressed.contains(&PlatformKey::ArrowLeft) {
        input_x -= 1.0;
    }

    if input_x != 0.0 || input_y != 0.0 {
        renderer.camera.pan_screen(input_x, input_y, delta_seconds);
    }
}
