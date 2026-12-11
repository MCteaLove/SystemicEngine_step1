# Systemic RPG Engine

Экспериментальный модульный игровой движок на Rust для изометрических RPG
с механиками immersive sim. Подробности: Game Engine Design Document.

## Состояние

Фаза 1 (Foundation) завершена: workspace, ядро `engine_core`
(логирование, конфигурация, ошибки, жизненный цикл), исполняемый файл `editor`.

Фаза 2 (окно и графика) начата: `platform` создаёт окно через `winit`,
редактор открывает его и передаёт события движку. Графики пока нет.

## Структура

```
Cargo.toml              корень workspace
crates/engine_core/     ядро: логи, конфиг, ошибки, жизненный цикл Engine
crates/platform/        платформенный слой: окно и цикл событий (winit)
editor/                 исполняемый файл редактора
```

## Команды

Выполнять из папки, где лежит корневой `Cargo.toml`:

```
cargo check
cargo test
cargo run -p editor
cargo fmt --all
cargo clippy --all-targets -- -D warnings
```

Уровень логов задаётся переменной `RUST_LOG`, например `RUST_LOG=debug`.
