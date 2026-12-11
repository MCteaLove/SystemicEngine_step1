//! Точка входа редактора.

use tracing::info;

fn main() {
    engine_core::init_logging();

    info!(
        version = engine_core::engine_version(),
        "Systemic RPG Engine Editor запущен"
    );
}
