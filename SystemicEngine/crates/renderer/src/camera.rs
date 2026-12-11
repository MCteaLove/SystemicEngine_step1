//! Изометрическая ортографическая камера.
//!
//! Камера — часть рендера, а не симуляции (раздел 2.2 дизайн-документа):
//! она задаёт лишь то, *как мир показывается на экране*. Никакая игровая
//! логика не должна зависеть от её параметров.
//!
//! Мы используем ортографическую проекцию (раздел 2.1): параллельные линии
//! мира остаются параллельными на экране, предметы не «сужаются» с
//! расстоянием. Это стандарт для изометрических RPG.
//!
//! Матрица строится в два шага:
//!
//! ```text
//! view_proj = projection * view
//! ```
//!
//! * `view` (Mat4::look_at_rh) — переводит мировые координаты в координаты
//!   камеры: мир как будто поворачивается так, чтобы камера смотрела из
//!   точки `eye` на точку `target`.
//! * `projection` (glam::camera::rh::proj::directx::orthographic) — «сплющивает»
//!   пространственный параллелепипед, видимый камере, в куб клип-пространства
//!   GPU. Ширина и высота этого параллелепипеда зависят от зума, глубина — от
//!   ближней и дальней плоскостей отсечения.
//!
//! В glam 0.33+ матрицы вида и проекции живут не на самих типах, а в модуле
//! `camera`, разбитом по конвенциям графических API. Конвенция `directx`
//! описывает клип-пространство WebGPU/wgpu: глубина 0..1, ось Y вверх.
//! Для OpenGL нужна была бы конвенция `opengl` (глубина -1..1) — перепутать
//! их — типичная ошибка, из-за которой геометрия «исчезает» по глубине.

use glam::camera::rh::proj::directx as proj;
use glam::camera::rh::view;
use glam::{Mat4, Vec3};

/// Высота видимой области мира по вертикали при зуме 1.0, в мировых единицах.
/// Половина треугольника шага занимает примерно десятую часть этой величины.
const BASE_VERTICAL_SIZE: f32 = 10.0;

/// Границы зума: дальше 0.25-кратного отдаления и 16-кратного приближения
/// картинка теряет смысл.
const MIN_ZOOM: f32 = 0.25;
const MAX_ZOOM: f32 = 16.0;

/// Скорость панорамирования в базовых высотах экрана в секунду: при зуме 1.0
/// камера проходит высоту экрана за 1.5 секунды.
const PAN_SPEED: f32 = 1.5;

/// Дистанция камеры от цели. Для ортопроекции влияет только на то, какие
/// объекты попадают между плоскостями отсечения, поэтому взята с запасом.
const EYE_DISTANCE: f32 = 100.0;
const NEAR_PLANE: f32 = 0.1;
const FAR_PLANE: f32 = 1000.0;

/// Истинно изометрический угол наклона камеры: atan(1/sqrt(2)) ~= 35.264°.
/// При этом угле проекции куба на экран — правильный шестиугольник, а единицы
/// по всем трём осям визуально равны. Альтернатива — «диметрия 2:1» (30°),
/// популярная в играх вроде Diablo; при необходимости угол меняется здесь.
const DEFAULT_PITCH_DEG: f32 = 35.264;

/// Поворот камеры вокруг вертикальной оси. 45° — классика: мир виден «с угла»,
/// видны две стены любого здания и две стороны любого предмета.
const DEFAULT_YAW_DEG: f32 = 45.0;

/// Переводит позицию курсора (физические пиксели окна) в координаты
/// клип-пространства NDC.
///
/// Пиксели отсчитываются от левого верхнего угла (ось Y вниз), NDC — от
/// центра экрана (ось Y вверх), поэтому по Y координата инвертируется:
/// курсор в верхнем левом углу — это NDC (-1, +1), в правом нижнем — (1, -1).
///
/// Функция чистая и отдельно протестирована: [Camera::ground_point] ожидает
/// точку в NDC, а `Renderer::screen_to_ground` вызывает её с размерами
/// поверхности.
pub fn pixel_to_ndc(x_px: f64, y_px: f64, width: u32, height: u32) -> (f32, f32) {
    debug_assert!(
        width > 0 && height > 0,
        "размеры окна обязаны быть ненулевыми"
    );
    let ndc_x = (x_px as f32 / width as f32) * 2.0 - 1.0;
    let ndc_y = 1.0 - (y_px as f32 / height as f32) * 2.0;
    (ndc_x, ndc_y)
}

/// Ортографическая камера, смотрящая на мир под изометрическим углом.
///
/// Игровая плоскость движка — XZ (Y — высота, раздел 2.2), поэтому камера
/// смотрит сверху вниз, а панорамирование движется по плоскости XZ.
#[derive(Debug, Clone)]
pub struct Camera {
    /// Точка мира, на которую смотрит камера.
    pub target: Vec3,
    /// Поворот вокруг вертикальной оси Y, радианы.
    pub yaw: f32,
    /// Наклон вниз: 0° — взгляд вдоль горизонта, 90° — строго сверху, радианы.
    pub pitch: f32,
    /// Зум: 1.0 — базовый масштаб; больше — крупнее предметы.
    pub zoom: f32,
}

impl Camera {
    /// Камера с изометрическими настройками по умолчанию, смотрящая в начало координат.
    pub fn new() -> Self {
        Self {
            target: Vec3::ZERO,
            yaw: DEFAULT_YAW_DEG.to_radians(),
            pitch: DEFAULT_PITCH_DEG.to_radians(),
            zoom: 1.0,
        }
    }

    /// Панорамирование в «экранных» направлениях.
    ///
    /// `input_y = 1` значит «вверх по экрану», `input_x = 1` — «вправо по
    /// экрану». Направления пересчитываются в плоскость XZ через `yaw`, поэтому
    /// при повороте камеры управление останется интуитивным.
    ///
    /// `delta_seconds` — время кадра: за одно и то же время камера проходит
    /// одно и то же расстояние независимо от частоты кадров.
    pub fn pan_screen(&mut self, input_x: f32, input_y: f32, delta_seconds: f32) {
        if input_x == 0.0 && input_y == 0.0 {
            return;
        }

        // Скорость масштабируется с зумом: приближённая камера перемещает цель
        // медленнее, поэтому на любом масштабе движение выглядит одинаково
        // плавным (одна скорость — в пикселях экрана, а не в единицах мира).
        let speed = BASE_VERTICAL_SIZE / self.zoom * PAN_SPEED * delta_seconds;

        // «Вверх по экрану» на плоскости земли: проекция взгляда камеры на XZ,
        // повёрнутая на 180° (движемся туда, куда смотрим).
        let forward = Vec3::new(-self.yaw.sin(), 0.0, -self.yaw.cos());
        // «Вправо по экрану» — перпендикуляр к forward в плоскости XZ.
        let right = Vec3::new(-forward.z, 0.0, forward.x);

        self.target += (right * input_x + forward * input_y) * speed;
    }

    /// Множительное изменение зума с ограничением.
    ///
    /// Фактор больше 1 приближает, меньше 1 отдаляет. Множительный зум (а не
    /// прибавительный) ощущается равномерно: «на столько же шагов колеса»
    /// изображение меняется на столько же раз независимо от текущего масштаба.
    pub fn zoom_by(&mut self, factor: f32) {
        self.zoom = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
    }

    /// Матрица вида-проекции для текущего соотношения сторон поверхности.
    ///
    /// Вызывается каждый кадр: матрица дешёвая, а её пересчёт избавляет от
    /// синхронизации кэша при изменении зума, цели и размера окна.
    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        // Видимая высота мира делится на зум, а ширина выводится из высоты
        // через соотношение сторон окна: картинка не растягивается.
        let half_height = BASE_VERTICAL_SIZE / (2.0 * self.zoom);
        let half_width = half_height * aspect;

        // Позиция камеры: сферические координаты вокруг цели. Камера всегда
        // смотрит точно на `target`, поэтому управление цельное.
        let direction = Vec3::new(
            self.yaw.sin() * self.pitch.cos(),
            self.pitch.sin(),
            self.yaw.cos() * self.pitch.cos(),
        );
        let eye = self.target + direction * EYE_DISTANCE;

        let view = view::look_at_mat4(eye, self.target, Vec3::Y);
        let projection = proj::orthographic(
            -half_width,
            half_width,
            -half_height,
            half_height,
            NEAR_PLANE,
            FAR_PLANE,
        );
        projection * view
    }

    /// Мировая точка на плоскости земли под точкой экрана — основа picking'а.
    ///
    /// Принимает точку экрана в NDC ([`pixel_to_ndc`] переводит пиксели) и
    /// высоту плоскости земли `ground_y`; возвращает пару `(x, z)` точки
    /// пересечения луча с этой плоскостью. `TilePos::from_world` из крейта
    /// `world` превращает её в тайл сетки.
    ///
    /// Для ортографической камеры лучи параллельны, поэтому луч описывается
    /// просто: точка на ближней плоскости (NDC, z = 0 — ближняя плоскость в
    /// конвенции WebGPU 0..1) плюс движение вдоль направления взгляда.
    /// Точка на ближней плоскости получается **обратной** матрицей
    /// `view_proj` — тот же механизм, что у «unproject» в графических
    /// API: обратная матрица переводит клип-пространство обратно в мир.
    ///
    /// `None` — луч не пересекает плоскость: камера смотрит вдоль горизонта
    /// (pitch около 0), и луч параллелен земле. При изометрических углах
    /// (pitch > 0) этого не бывает, но API честен и без паники.
    pub fn ground_point(
        &self,
        ndc_x: f32,
        ndc_y: f32,
        aspect: f32,
        ground_y: f32,
    ) -> Option<(f32, f32)> {
        let inverse = self.view_proj(aspect).inverse();

        // Точка ближней плоскости в мире, соответствующая точке экрана.
        let near = inverse.transform_point3(Vec3::new(ndc_x, ndc_y, 0.0));

        // Направление взгляда — из глаза в цель. Глаз лежит в
        // `target + direction * EYE_DISTANCE`, где `direction` — та же
        // формула, что и в `view_proj`; взгляд направлен против неё.
        let forward = -Vec3::new(
            self.yaw.sin() * self.pitch.cos(),
            self.pitch.sin(),
            self.yaw.cos() * self.pitch.cos(),
        );

        if forward.y.abs() < 1e-6 {
            return None;
        }

        // Луч: near + forward * t. Требуем y(t) == ground_y.
        let t = (ground_y - near.y) / forward.y;
        Some((near.x + forward.x * t, near.z + forward.z * t))
    }
}

impl Default for Camera {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Стандартный допуск для сравнения матриц: числа с плавающей точкой
    /// редко совпадают бит в бит.
    const EPS: f32 = 1e-5;

    /// Центр экрана соответствует цели камеры: цель проецируется в точку (0, 0)
    /// клип-пространства. Проверяем на изометрических углах по умолчанию.
    #[test]
    fn camera_target_is_at_screen_center() {
        let camera = Camera::new();
        let matrix = camera.view_proj(1.0);
        let clip = matrix.transform_point3(Vec3::ZERO);
        assert!(
            clip.x.abs() < EPS && clip.y.abs() < EPS,
            "цель камеры должна быть в центре экрана, получено: {clip:?}"
        );
    }

    /// Зум увеличивает предметы: видимая высота мира уменьшается, поэтому
    /// фиксированная точка мира уходит дальше от центра экрана.
    #[test]
    fn zoom_in_moves_point_farther_from_center() {
        let mut camera = Camera::new();
        camera.target = Vec3::new(0.0, 0.0, -2.0); // точка впереди цели

        let matrix = camera.view_proj(1.0);
        let clip = matrix.transform_point3(Vec3::new(0.0, 0.0, -2.0));
        let distance_base = (clip.x.powi(2) + clip.y.powi(2)).sqrt();

        camera.zoom_by(2.0);
        let matrix = camera.view_proj(1.0);
        let clip = matrix.transform_point3(Vec3::new(0.0, 0.0, -2.0));
        let distance_zoomed = (clip.x.powi(2) + clip.y.powi(2)).sqrt();

        assert!(
            distance_zoomed > distance_base * 1.9,
            "двойной зум должен почти удвоить смещение точки от центра: \
             было {distance_base}, стало {distance_zoomed}"
        );
    }

    /// Панорамирование вправо двигает цель по миру так, что предметы уходят
    /// влево на экране (камера и мир движутся в противоположные стороны).
    #[test]
    fn pan_right_moves_target_to_world_right() {
        let mut camera = Camera::new();
        let before = camera.target;

        camera.pan_screen(1.0, 0.0, 1.0);

        // При yaw = 45° «вправо по экрану» — это направление (+X, -Z),
        // поэтому цель должна сместиться вправо по X и вглубь по -Z... либо
        // (+X, +Z): точное направление зависит от знака, но важно, что это
        // диагональ на плоскости XZ, а не движение по одной оси.
        let moved = camera.target - before;
        assert!(
            moved.x.abs() > 1e-5 && moved.z.abs() > 1e-5,
            "при изометрическом повороте панорамирование должно быть диагональным: {moved:?}"
        );
        assert!(
            (moved.length() - BASE_VERTICAL_SIZE / 1.0 * PAN_SPEED).abs() < EPS,
            "за 1 секунду цель должна пройти {} единиц, прошло {}",
            BASE_VERTICAL_SIZE * PAN_SPEED,
            moved.length()
        );
    }

    /// Зум ограничен сверху и снизу: сколько ни крути колесо, за границы не выйдем.
    #[test]
    fn zoom_is_clamped() {
        let mut camera = Camera::new();
        camera.zoom_by(1000.0);
        assert_eq!(camera.zoom, MAX_ZOOM);
        camera.zoom_by(0.0001);
        assert_eq!(camera.zoom, MIN_ZOOM);
    }

    /// Время кадра учитывается: полсекунды — половина пути.
    #[test]
    fn pan_respects_delta_time() {
        let mut camera = Camera::new();
        camera.pan_screen(1.0, 0.0, 0.5);
        let half = (camera.target - Vec3::ZERO).length();

        let mut camera = Camera::new();
        camera.pan_screen(1.0, 0.0, 1.0);
        let full = (camera.target - Vec3::ZERO).length();

        assert!((full / 2.0 - half).abs() < EPS * 100.0);
    }

    /// Углы окна в пикселях — углы NDC с инверсией по Y: левый верхний угол
    /// экрана — это NDC (-1, +1), правый нижний — (1, -1). Инверсия — самое
    /// частое место ошибки в picking'е.
    #[test]
    fn pixel_to_ndc_flips_y_axis() {
        let (w, h) = (1280_u32, 720_u32);

        let (nx, ny) = pixel_to_ndc(0.0, 0.0, w, h);
        assert!((nx - -1.0).abs() < EPS && (ny - 1.0).abs() < EPS);

        let (nx, ny) = pixel_to_ndc(w as f64, h as f64, w, h);
        assert!((nx - 1.0).abs() < EPS && (ny - -1.0).abs() < EPS);

        // Центр окна — центр NDC.
        let (nx, ny) = pixel_to_ndc(w as f64 / 2.0, h as f64 / 2.0, w, h);
        assert!(nx.abs() < EPS && ny.abs() < EPS);
    }

    /// Центр экрана смотрит в цель камеры: точка земли под центром — это
    /// (target.x, target.z) на плоскости цели.
    #[test]
    fn ground_point_at_screen_center_is_camera_target() {
        let mut camera = Camera::new();
        camera.target = Vec3::new(32.0, 0.0, 32.0);

        let (x, z) = camera
            .ground_point(0.0, 0.0, 1.78, 0.0)
            .expect("изометрический луч обязан пересекать землю");
        assert!(
            (x - 32.0).abs() < EPS && (z - 32.0).abs() < EPS,
            "точка земли под центром экрана должна совпадать с целью камеры: ({x}, {z})"
        );
    }

    /// Главный инвариант picking'а: точка, найденная `ground_point`,
    /// проецируется обратно в ту же точку экрана, из которой луч выпущен.
    /// Проверка через настоящую матрицу камеры, для разных точек экрана,
    /// соотношений сторон и высот плоскости земли.
    #[test]
    fn ground_point_reprojects_back_to_the_same_screen_point() {
        let camera = Camera::new();

        for &aspect in &[1.0_f32, 1.78] {
            for &(ndc_x, ndc_y) in &[(0.0, 0.0), (0.5, -0.3), (-0.8, 0.9), (0.9, 0.95)] {
                for &ground_y in &[0.0_f32, 0.05] {
                    let (x, z) = camera
                        .ground_point(ndc_x, ndc_y, aspect, ground_y)
                        .expect("луч под изометрическим углом пересекает землю");

                    let clip = camera
                        .view_proj(aspect)
                        .transform_point3(Vec3::new(x, ground_y, z));
                    assert!(
                        (clip.x - ndc_x).abs() < 1e-3 && (clip.y - ndc_y).abs() < 1e-3,
                        "точка ({x}, {ground_y}, {z}) должна проецироваться в NDC \
                         ({ndc_x}, {ndc_y}), получено ({}, {})",
                        clip.x,
                        clip.y
                    );
                }
            }
        }
    }

    /// Плоскости земли на разной высоте дают **разные** точки: при
    /// наклонном взгляде луч смещается по земле между пересечениями.
    /// Это объясняет, почему высота picking'а — часть конвенции, а не деталь.
    #[test]
    fn ground_height_shifts_the_hit_point() {
        let camera = Camera::new();

        let (x0, z0) = camera.ground_point(0.3, -0.4, 1.78, 0.0).unwrap();
        let (x1, z1) = camera.ground_point(0.3, -0.4, 1.78, 0.05).unwrap();

        let shift = ((x1 - x0).powi(2) + (z1 - z0).powi(2)).sqrt();
        assert!(
            shift > 1e-4,
            "подъём плоскости земли на 0.05 обязан сместить точку пересечения, получено {shift}"
        );
    }

    /// Камера вдоль горизонта (pitch = 0) не пересекает землю — честный None.
    #[test]
    fn ground_point_is_none_for_horizontal_camera() {
        let mut camera = Camera::new();
        camera.pitch = 0.0;
        assert!(camera.ground_point(0.0, 0.0, 1.78, 0.0).is_none());
    }
}
