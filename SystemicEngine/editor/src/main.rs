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
//!   -> сборка кадра           мир + объекты + подсветка -> инстансы
//!   -> renderer.render()      отрисовка кадра в окно
//!   -> следующий кадр запрашивает сама платформа
//! ```
//!
//! Сцена редактора — мир из крейта `world`: 2 × 2 чанка по 32 × 32 тайла.
//! Каждый кадр мир превращается в список инстансов (тайлы — кеш, объекты
//! и подсветка — каждый кадр); жёлтый куб вращается от времени симуляции.
//!
//! Редактирование мира — первый настоящий инструмент редактора:
//!
//! ```text
//! курсор (пиксели) -> точка земли (picking) -> тайл сетки
//! цифры 1–5: выбор кисти (трава/камень/песок/вода/пустота)
//! ЛКМ: покрасить тайл кистью;  ПКМ: стереть тайл
//! ```
//!
//! Тайл под курсором подсвечивается рамкой цвета кисти — минимальный
//! интерфейс без панелей и текста.

use std::collections::HashSet;

use engine_core::{Engine, EngineConfig};
use glam::Vec3;
use platform::{
    LoopControl, PlatformEvent, PlatformKey, PlatformKeyState, PlatformMouseButton, WindowConfig,
};
use renderer::{Instance, Renderer};
use tracing::{debug, error, info};
use world::{TileKind, TilePos, World};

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

    // Мир редактора: строится один раз до запуска окна и с этого шага
    // *редактируется* мышью — мир больше не «только для чтения».
    let mut world = build_world();
    info!(chunks = world.loaded_chunk_count(), "Мир создан");

    // Тайлы мира -> инстансы. Кеш: мир меняется только по клику мыши,
    // поэтому между кликами список пересчитывать не нужно; при изменении
    // тайла кеш пересобирается целиком (доли миллисекунды). Когда появятся
    // сотни чанков, пересборка станет по-чанковой — по признаку «изменён».
    let mut tile_instances = build_tile_instances(&world);
    info!(
        instances = tile_instances.len(),
        "Тайлы мира собраны в инстансы"
    );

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
    // Позиция курсора в физических пикселях окна. None — мышь ещё не
    // двигалась над окном; пересчёт «тайл под курсором» выполняется каждый
    // кадр, потому что камера может двигаться под неподвижной мышью.
    let mut cursor_px: Option<(f64, f64)> = None;
    // Текущая кисть редактирования: покрытие, которое кладёт ЛКМ.
    let mut brush = TileKind::Stone;
    // Список инстансов кадра: ёмкость выделяется один раз, каждый кадр
    // только очищается и заполняется — без нового выделения памяти.
    let mut frame_instances: Vec<Instance> =
        Vec::with_capacity(tile_instances.len() + DEMO_CUBES.len() + 1);

    platform::run_window(&window_config, |event| match event {
        PlatformEvent::WindowCreated(window) => match Renderer::new(&window) {
            Ok(mut created) => {
                // Мир занимает квадрат [0..64) × [0..64) в мировых координатах;
                // камера стартует, глядя в его центр, а не в начало координат.
                created.camera.target = Vec3::new(WORLD_CENTER, 0.0, WORLD_CENTER);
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

            // Состояние мира -> список инстансов кадра: статические тайлы
            // (кеш) плюс подвижные объекты (каждый кадр).
            frame_instances.clear();
            frame_instances.extend_from_slice(&tile_instances);
            append_demo_objects(&world, elapsed_seconds, &mut frame_instances);

            // Подсветка тайла под курсором. Только над загруженными чанками:
            // мир за их пределами для редактора не существует.
            if let Some(tile) = tile_under_cursor(current, cursor_px) {
                if world.get_tile(tile).is_some() {
                    append_tile_highlight(&world, tile, brush, &mut frame_instances);
                }
            }

            if let Err(err) = current.render(&frame_instances) {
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
                PlatformKeyState::Pressed => {
                    pressed_keys.insert(key);
                }
                PlatformKeyState::Released => {
                    pressed_keys.remove(&key);
                }
            }
            // Цифры 1–5 выбирают кисть (покрытие тайла для ЛКМ). Смысл имеет
            // только нажатие: отпускание цифры кисть не меняет.
            if state == PlatformKeyState::Pressed {
                let selected = match key {
                    PlatformKey::Digit1 => Some(TileKind::Grass),
                    PlatformKey::Digit2 => Some(TileKind::Stone),
                    PlatformKey::Digit3 => Some(TileKind::Sand),
                    PlatformKey::Digit4 => Some(TileKind::Water),
                    PlatformKey::Digit5 => Some(TileKind::Empty),
                    _ => None,
                };
                if let Some(kind) = selected {
                    brush = kind;
                    info!(кисть = ?kind, "Выбрана кисть");
                }
            }
            LoopControl::Continue
        }
        PlatformEvent::CursorMoved { x, y } => {
            // Просто запоминаем позицию: «тайл под курсором» вычисляется в
            // кадре, а не здесь — так подсветка следует и за движением камеры.
            cursor_px = Some((x, y));
            LoopControl::Continue
        }
        PlatformEvent::MouseButton { button, state } => {
            // Рисуем только по нажатию: отпускание кнопки — не действие.
            if state == PlatformKeyState::Pressed {
                if let Some(current) = renderer.as_ref() {
                    if let Some(tile) = tile_under_cursor(current, cursor_px) {
                        // ЛКМ — кисть, ПКМ — «ластик». Тайл вне загруженных
                        // чанков мир обработает сам: set_tile создаёт чанк
                        // (раздел «запись создаёт чанк» крейта world).
                        let kind = match button {
                            PlatformMouseButton::Left => brush,
                            PlatformMouseButton::Right => TileKind::Empty,
                        };
                        world.set_tile(tile, kind);
                        info!(кисть = ?kind, тайл = ?tile, "Тайл изменён");

                        // Кеш тайлов устарел — пересобираем целиком: ~4 тысячи
                        // инстансов, только по клику, доли миллисекунды.
                        tile_instances = build_tile_instances(&world);
                    }
                }
            }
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

/// Сторона мира демонстрационной сцены в тайлах: 2 × 2 чанка по 32.
const WORLD_SIZE_TILES: i32 = world::CHUNK_SIZE * 2;

/// Мировая координата центра мира: камера стартует, глядя в эту точку.
const WORLD_CENTER: f32 = WORLD_SIZE_TILES as f32 / 2.0;

/// Тип покрытия тайла по мировым координатам — «генератор» демо-мира.
///
/// Чистая функция от координат: мир одинаков при каждом запуске, генераторы
/// случайных чисел (и зависимости от них) не нужны. Когда появится настоящая
/// генерация мира и ассеты, на место этой функции встанут данные.
fn terrain_at(x: i32, z: i32) -> TileKind {
    // Река течёт вдоль оси Z: полоса x = 30..34 пересекает границу чанков
    // x = 32. Если бы тайлы хранились в локальных координатах чанка,
    // русло «сломалось» бы на границе — в мировых координатах оно непрерывно.
    match x {
        29 | 34 => TileKind::Sand,
        30..=33 => TileKind::Water,
        _ if is_stone_scatter(x, z) => TileKind::Stone,
        _ => TileKind::Grass,
    }
}

/// Детерминированная «россыпь» камней: целочисленный хэш координат,
/// камнем становится примерно каждая 29-я клетка.
fn is_stone_scatter(x: i32, z: i32) -> bool {
    let hash = (x as u32).wrapping_mul(0x9E37_79B1) ^ (z as u32).wrapping_mul(0x85EB_CA77);
    hash.is_multiple_of(29)
}

/// Собирает демонстрационный мир: 2 × 2 чанка (64 × 64 тайла).
///
/// Чанки создаются самой закраской — [`World::paint`] сам загружает чанк
/// под каждым тайлом. Границы чанков в коде генерации не упоминаются ни
/// разу: территория описывается только мировыми координатами.
fn build_world() -> World {
    let mut world = World::new();
    world.paint(
        TilePos::new(0, 0),
        WORLD_SIZE_TILES as u32,
        WORLD_SIZE_TILES as u32,
        |pos| terrain_at(pos.x, pos.z),
    );
    world
}

/// Цвета покрытий мира (альбедо).
///
/// Значения подобраны «на глаз» под тёмный фон и Lambert-освещение;
/// когда появятся материалы/текстуры, их источником станет мир/ассеты.
const GRASS_LIGHT: [f32; 3] = [0.34, 0.52, 0.28];
const GRASS_DARK: [f32; 3] = [0.28, 0.44, 0.24];
const STONE_COLOR: [f32; 3] = [0.50, 0.50, 0.54];
const SAND_COLOR: [f32; 3] = [0.75, 0.67, 0.44];
const WATER_COLOR: [f32; 3] = [0.24, 0.42, 0.66];

/// Толщина сплющенного куба-тайла для каждого покрытия.
///
/// Вода утоплена ниже земли, песок чуть ниже травы: рельеф читается
/// даже без теней и текстур.
const TILE_HEIGHT_GRASS: f32 = 0.10;
const TILE_HEIGHT_STONE: f32 = 0.12;
const TILE_HEIGHT_SAND: f32 = 0.08;
const TILE_HEIGHT_WATER: f32 = 0.05;

/// Высота picking'а: плоскость, которой «касается» луч из курсора.
///
/// Конвенция — верх стандартной земли (травы): при наклонном взгляде луч
/// пересекает разные плоскости в разных точках (тест `ground_height_shifts_
/// the_hit_point` показывает сдвиг), поэтому высота picking'а — часть
/// конвенции, а не деталь. Толщины других покрытий отличаются на доли
/// клетки — погрешность мала; честный picking по мешам тайлов появится
/// вместе с настоящими мешами.
const GROUND_PICK_HEIGHT: f32 = TILE_HEIGHT_GRASS / 2.0;

/// Толщина тайла по его типу покрытия.
fn tile_height(kind: TileKind) -> f32 {
    match kind {
        TileKind::Water => TILE_HEIGHT_WATER,
        TileKind::Sand => TILE_HEIGHT_SAND,
        TileKind::Stone => TILE_HEIGHT_STONE,
        // Пустые клетки не рисуются; высота нужна только как запасная.
        TileKind::Grass | TileKind::Empty => TILE_HEIGHT_GRASS,
    }
}

/// Высота верхней поверхности тайла: тайл — куб, центрированный на нуле,
/// поэтому верх поднят на половину толщины.
fn tile_surface_height(kind: TileKind) -> f32 {
    tile_height(kind) / 2.0
}

/// Цвет тайла по его типу и мировым координатам.
///
/// Шахматный оттенок травы вычисляется из **мировых** координат тайла,
/// поэтому узор продолжается через границы чанков без разрыва: чанки —
/// единицы хранения, и на картинке они не видны.
fn tile_color(tile: TilePos, kind: TileKind) -> [f32; 3] {
    match kind {
        TileKind::Grass => {
            let even = (tile.x + tile.z).rem_euclid(2) == 0;
            if even {
                GRASS_LIGHT
            } else {
                GRASS_DARK
            }
        }
        TileKind::Stone => STONE_COLOR,
        TileKind::Sand => SAND_COLOR,
        TileKind::Water => WATER_COLOR,
        // Пустые клетки пропускаются до вызова; вариант нужен для полноты.
        TileKind::Empty => GRASS_DARK,
    }
}

/// Превращает загруженные чанки мира в список инстансов кадра.
///
/// Один тайл — один инстанс: сплющенный куб со стороной 1 в центре клетки.
/// Пустые клетки пропускаются: земли нет — и показывать нечего (пол мира
/// не обязателен). Порядок обхода чанков не определён (`HashMap`), но
/// рендеру порядок инстансов безразличен.
fn build_tile_instances(world: &World) -> Vec<Instance> {
    let mut instances = Vec::new();

    for (chunk_pos, chunk) in world.chunks() {
        for (local, kind) in chunk.tiles() {
            if kind == TileKind::Empty {
                continue;
            }
            let tile = chunk_pos.tile(local);
            let (world_x, world_z) = tile.world_center();
            instances.push(Instance::new(
                Vec3::new(world_x, 0.0, world_z),
                0.0,
                Vec3::new(1.0, tile_height(kind), 1.0),
                tile_color(tile, kind),
            ));
        }
    }

    instances
}

/// Тайл под курсором: пиксели -> точка земли -> координаты тайла сетки.
///
/// Пиксели приходят из события `CursorMoved` платформы; пересчёт в точку
/// земли делает рендерер (`Renderer::screen_to_ground`), в тайл —
/// `TilePos::from_world` из крейта `world`. `None` — курсор ещё не
/// двигался над окном, окно свёрнуто или луч не пересёк плоскость земли.
fn tile_under_cursor(renderer: &Renderer, cursor: Option<(f64, f64)>) -> Option<TilePos> {
    let (x_px, y_px) = cursor?;
    let (x, z) = renderer.screen_to_ground(x_px, y_px, GROUND_PICK_HEIGHT)?;
    Some(TilePos::from_world(x, z))
}

/// Подсветка тайла под курсором: параметры плиты-рамки.
///
/// Плита чуть больше тайла (104%) и поднята на несколько миллиметров над
/// поверхностью: читается как рамка вокруг клетки. Прозрачность не
/// используется (blending ещё не появился) — плита рисуется выше
/// поверхности, и буфер глубины сам показывает её поверх земли и под
/// кубами объектов.
const HIGHLIGHT_THICKNESS: f32 = 0.02;
const HIGHLIGHT_LIFT: f32 = 0.005;
const HIGHLIGHT_SIZE: f32 = 1.04;

/// Цвет кисти — он же цвет подсветки: рамка показывает, что окажется на
/// тайле по ЛКМ, без панелей и текста. Цвета — светлые версии покрытий.
fn brush_color(kind: TileKind) -> [f32; 3] {
    match kind {
        TileKind::Grass => [0.55, 0.80, 0.45],
        TileKind::Stone => [0.78, 0.78, 0.82],
        TileKind::Sand => [0.92, 0.85, 0.60],
        TileKind::Water => [0.45, 0.65, 0.90],
        // «Ластик»: тёмная рамка — тайл станет пустотой.
        TileKind::Empty => [0.30, 0.30, 0.36],
    }
}

/// Добавляет к кадру подсветку тайла под курсором.
///
/// Опора подсветки — верхняя поверхность тайла под курсором (у воды ниже,
/// у камня выше), поэтому рамка «лежит» на любом покрытии.
fn append_tile_highlight(
    world: &World,
    tile: TilePos,
    brush: TileKind,
    instances: &mut Vec<Instance>,
) {
    let surface = world
        .get_tile(tile)
        .map(tile_surface_height)
        .unwrap_or(GROUND_PICK_HEIGHT);
    let (x, z) = tile.world_center();
    // Центр плиты: низ на поверхности плюс подъём, чтобы рамка не «слипалась»
    // с землёй (без зазора буфер глубины давал бы мерцание на стыке).
    let y = surface + HIGHLIGHT_LIFT + HIGHLIGHT_THICKNESS / 2.0;
    instances.push(Instance::new(
        Vec3::new(x, y, z),
        0.0,
        Vec3::new(HIGHLIGHT_SIZE, HIGHLIGHT_THICKNESS, HIGHLIGHT_SIZE),
        brush_color(brush),
    ));
}

/// Демонстрационные объекты на мире: тайл, сторона куба, вращается ли, цвет.
const DEMO_CUBES: &[(i32, i32, f32, bool, [f32; 3])] = &[
    (26, 24, 1.0, false, [0.85, 0.28, 0.24]), // красный
    (28, 26, 0.7, false, [0.34, 0.72, 0.38]), // зелёный
    (24, 28, 0.6, true, [0.90, 0.72, 0.22]),  // жёлтый — вращается
];

/// Скорость вращения жёлтого куба, радиан в секунду.
const SPIN_SPEED: f32 = 1.2;

/// Добавляет к кадру демонстрационные объекты мира.
///
/// Объекты стоят **на земле**: высота опоры вычисляется из типа тайла под
/// ними (`World::get_tile`) — пример того, как разные системы читают один
/// и тот же мир, а не хранят свои копии координат. Если чанк под объектом
/// не загружен, куб рисуется от нулевой высоты — заметный сигнал в
/// отладке, а не паника.
fn append_demo_objects(world: &World, elapsed_seconds: f32, instances: &mut Vec<Instance>) {
    for &(tile_x, tile_z, side, spins, color) in DEMO_CUBES {
        let tile = TilePos::new(tile_x, tile_z);
        let (x, z) = tile.world_center();
        let base_y = world.get_tile(tile).map(tile_surface_height).unwrap_or(0.0);
        // Вращение — от времени симуляции, как и раньше: картинка реагирует
        // на `FrameInfo::delta`, а не на реальный FPS.
        let yaw = if spins {
            elapsed_seconds * SPIN_SPEED
        } else {
            0.0
        };
        instances.push(Instance::new(
            Vec3::new(x, base_y + side / 2.0, z),
            yaw,
            Vec3::splat(side),
            color,
        ));
    }
}
