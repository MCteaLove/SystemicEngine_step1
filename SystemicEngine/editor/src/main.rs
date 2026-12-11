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
//!   -> build_scene()          состояние мира -> список инстансов
//!   -> renderer.render()      отрисовка кадра в окно
//!   -> следующий кадр запрашивает сама платформа
//! ```
//!
//! Сцена редактора — демонстрация Фазы 2: шахматная доска 4×4 из
//! сплющенных кубов («прототип» будущей сетки мира) и несколько кубов
//! на ней. Один куб вращается от времени кадра движка — проверка, что
//! симуляция (`FrameInfo::delta`) связана с графикой.

use std::collections::HashSet;

use engine_core::{Engine, EngineConfig};
use glam::Vec3;
use platform::{LoopControl, PlatformEvent, PlatformKey, PlatformKeyState, WindowConfig};
use renderer::{Instance, Renderer};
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
    // Накопленное время симуляции (секунды). Двигает анимацию сцены;
    // источник — delta кадра движка, поэтому анимация не зависит от FPS.
    let mut elapsed_seconds: f32 = 0.0;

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
            elapsed_seconds += frame.delta.as_secs_f32();

            // Состояние мира -> список инстансов кадра. Пока мир — это
            // демонстрационная сцена; в Фазе 3 здесь будет сетка чанков.
            let instances = build_scene(elapsed_seconds);

            if let Err(err) = current.render(&instances) {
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

/// Цвета демонстрационной сцены.
///
/// Значения подобраны «на глаз» под тёмный фон и Lambert-освещение;
/// когда появятся материалы/текстуры, сцена станет источником ассетов.
const TILE_LIGHT: [f32; 3] = [0.42, 0.45, 0.52];
const TILE_DARK: [f32; 3] = [0.24, 0.26, 0.32];
const CUBE_RED: [f32; 3] = [0.85, 0.28, 0.24];
const CUBE_GREEN: [f32; 3] = [0.34, 0.72, 0.38];
const CUBE_YELLOW: [f32; 3] = [0.90, 0.72, 0.22];

/// Скорость вращения жёлтого куба, радиан в секунду.
const SPIN_SPEED: f32 = 1.2;

/// Собирает список инстансов демонстрационной сцены.
///
/// Сцена — «прототип» мира Фазы 3:
///
/// * доска 4×4 из сплющенных кубов-тайлов (в шахматном порядке) —
///   прототип сетки мира: в Фазе 3 на её месте появятся чанки;
/// * три куба на доске — прототип объектов и сущностей;
/// * жёлтый куб вращается от времени симуляции — проверка связи
///   «симуляция -> рендер» (delta движка влияет на изображение).
///
/// Каждый вызов создаёт новый список: 19 инстансов — копеечная операция,
/// а рендерер получает простой «снимок» состояния, не имея своего.
fn build_scene(elapsed_seconds: f32) -> Vec<Instance> {
    let mut instances = Vec::with_capacity(19);

    // Доска 4×4: тайл — куб со стороной 1, сплющенный до 0.1 по высоте.
    // Центры тайлов выровнены так, чтобы доска была симметрична
    // относительно начала координат.
    for i in 0..4_u32 {
        for j in 0..4_u32 {
            let color = if (i + j) % 2 == 0 {
                TILE_LIGHT
            } else {
                TILE_DARK
            };
            instances.push(Instance::new(
                Vec3::new(i as f32 - 1.5, 0.0, j as f32 - 1.5),
                0.0,
                Vec3::new(1.0, 0.1, 1.0),
                color,
            ));
        }
    }

    // Большой красный куб в центре: стоит на доске (верх тайла на y = 0.05,
    // куб со стороной 1 — центр на 0.05 + 0.5).
    instances.push(Instance::new(
        Vec3::new(0.0, 0.55, 0.0),
        0.0,
        Vec3::ONE,
        CUBE_RED,
    ));

    // Зелёный куб поменьше — на дальнем тайле.
    instances.push(Instance::new(
        Vec3::new(-1.0, 0.45, -1.0),
        0.0,
        Vec3::splat(0.7),
        CUBE_GREEN,
    ));

    // Жёлтый куб вращается: угол растёт со временем симуляции.
    instances.push(Instance::new(
        Vec3::new(1.0, 0.40, 1.0),
        elapsed_seconds * SPIN_SPEED,
        Vec3::splat(0.6),
        CUBE_YELLOW,
    ));

    instances
}
