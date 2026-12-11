//! Рендерер Systemic RPG Engine.
//!
//! Крейт отвечает за всё, что связано с показом мира на экране (Фаза 2
//! roadmap): доступ к GPU через `wgpu`, изометрическая ортографическая
//! камера и отрисовка объектов.
//!
//! Границы крейта:
//!
//! * рендерер *не знает* о gameplay: он рисует то, что ему показали
//!   (список [`instance::Instance`] за кадр), и не хранит авторитетного
//!   состояния мира (разделы 2.2 и 4.11);
//! * рендерер знает о `winit::window::Window` только в одном месте — при
//!   создании поверхности отрисовки в [`gpu::GpuContext::new`];
//! * симуляция должна работать и без рендера: движок можно гонять головой
//!   без окна, проверяя результаты тестами (раздел 11).
//!
//! Публичный API на этом шаге намеренно минимальный:
//!
//! ```no_run
//! # use std::sync::Arc;
//! # use glam::Vec3;
//! # fn demo(window: &Arc<winit::window::Window>) -> renderer::Result<()> {
//! let mut renderer = renderer::Renderer::new(window)?;
//! renderer.resize(1280, 720);
//! renderer.camera.zoom_by(1.1);
//!
//! // Один и тот же меш можно показать сколько угодно раз за кадр.
//! let instances = vec![
//!     renderer::Instance::new(Vec3::new(0.0, 0.5, 0.0), 0.0, Vec3::ONE, [0.9, 0.3, 0.2]),
//!     renderer::Instance::new(Vec3::new(1.5, 0.0, 0.0), 0.0, Vec3::ONE, [0.3, 0.7, 0.4]),
//! ];
//! renderer.render(&instances)?;
//! # Ok(())
//! # }
//! ```

pub mod camera;
pub mod error;
pub mod gpu;
pub mod instance;
pub mod mesh;
pub mod render;

pub use camera::Camera;
pub use error::{RenderError, Result};
pub use instance::Instance;
pub use render::Renderer;
