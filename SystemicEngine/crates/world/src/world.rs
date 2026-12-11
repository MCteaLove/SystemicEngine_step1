//! Мир: набор чанков и доступ к тайлам по мировым координатам.
//!
//! [`World`] — «карта мира»: какие чанки сейчас загружены и что в них.
//! Ключ чанка — [`ChunkPos`], хранение — `HashMap`: чанков может быть
//! сколько угодно в любую сторону (включая отрицательные координаты),
//! а поиск по ключу — константный. Альтернативы: `BTreeMap` (упорядоченный
//! перебор чанков, пока не нужен) или `Vec` со смещением (мир пришлось бы
//! ограничить прямоугольником — противоречит неограниченной сетке).
//!
//! ## Загрузка и выгрузка (раздел 4.3)
//!
//! Пока «загрузка» — это создание чанка в памяти (`ensure_chunk`),
//! «выгрузка» — удаление (`unload_chunk`). Стриминг с диска появится
//! вместе с сериализацией; интерфейс `World` от этого не изменится —
//! изменится только то, что делает `ensure_chunk` перед возвратом чанка.
//!
//! ## Клетка живёт в чанке
//!
//! Все операции с клетками (`get_tile` / `set_tile` / `paint`) принимают
//! **мировые** координаты тайла и сами раскладывают их на «чанк + локальная
//! позиция» ([`TilePos::chunk_pos`] / [`TilePos::local`]). Вызывающему коду
//! (редактору, симуляции) не нужно знать, где проходят границы чанков —
//! это внутреннее дело хранилища.

use std::collections::HashMap;

use crate::chunk::Chunk;
use crate::coords::{ChunkPos, TilePos};
use crate::tile::TileKind;

/// Карта мира: загруженные чанки и операции над клетками.
#[derive(Debug, Clone, Default)]
pub struct World {
    /// Загруженные чанки по их мировым координатам.
    chunks: HashMap<ChunkPos, Chunk>,
}

impl World {
    /// Пустой мир: ни один чанк не загружен.
    pub fn new() -> Self {
        Self::default()
    }

    /// Чанк по его координатам, если он загружен.
    pub fn chunk(&self, pos: ChunkPos) -> Option<&Chunk> {
        self.chunks.get(&pos)
    }

    /// Загружает чанк: возвращает существующий или создаёт новый,
    /// заполненный типом `fill`.
    ///
    /// Имя `ensure_*` подчёркивает семантику «сделай, чтобы был»: повторный
    /// вызов для уже загруженного чанка ничего не перезаписывает (и `fill`
    /// игнорируется) — «загрузить» не значит «очистить».
    pub fn ensure_chunk(&mut self, pos: ChunkPos, fill: TileKind) -> &mut Chunk {
        self.chunks
            .entry(pos)
            .or_insert_with(|| Chunk::filled(fill))
    }

    /// Выгружает чанк. Возвращает выгруженный чанк, если он был загружен.
    ///
    /// Возврат `Option<Chunk>` вместо `()` — на будущее: когда появится
    /// сериализация, выгрузка «грязных» чанков захочет сначала их сохранить,
    /// то есть забрать данные с собой.
    pub fn unload_chunk(&mut self, pos: ChunkPos) -> Option<Chunk> {
        self.chunks.remove(&pos)
    }

    /// Сколько чанков сейчас загружено.
    pub fn loaded_chunk_count(&self) -> usize {
        self.chunks.len()
    }

    /// Перебор загруженных чанков: координаты + содержимое.
    ///
    /// Порядок обхода не определён (так устроен `HashMap`): потребители
    /// не должны на него рассчитывать — рендеру порядок инстансов безразличен.
    pub fn chunks(&self) -> impl Iterator<Item = (ChunkPos, &Chunk)> {
        self.chunks.iter().map(|(&pos, chunk)| (pos, chunk))
    }

    /// Тип клетки в мировом тайле. `None` — чанк с этим тайлом не загружен:
    /// «клетка неизвестна» и «клетки нет» — разные вещи, и обе выражаются
    /// через `None` (мир не знает о незагруженной области ничего).
    pub fn get_tile(&self, pos: TilePos) -> Option<TileKind> {
        let chunk = self.chunks.get(&pos.chunk_pos())?;
        Some(chunk.get(pos.local()))
    }

    /// Записывает тип клетки в мировый тайл.
    ///
    /// Если чанк с тайлом ещё не загружен, он **создаётся** (пустым, затем
    /// запись): запись в мир — намерение «здесь должно быть вот что», и
    /// требовать предварительной загрузки от редактора/симуляции не нужно.
    /// Побочный эффект — «одиночная» запись создаёт чанк из 1024 клеток;
    /// для массового заполнения существует [`World::paint`].
    pub fn set_tile(&mut self, pos: TilePos, kind: TileKind) {
        // or_default() — вставить пустой чанк, если записи ещё нет.
        let chunk = self.chunks.entry(pos.chunk_pos()).or_default();
        chunk.set(pos.local(), kind);
    }

    /// Рисует прямоугольник территории: для каждого тайла области вызывает
    /// `painter` и записывает возвращённый тип клетки.
    ///
    /// Область — от тайла `min` размером `width × height` тайлов. Прямоугольник
    /// спокойно пересекает границы чанков: каждая клетка раскладывается на
    /// свой чанк независимо, границы для вызывающего кода не существуют.
    ///
    /// Замыкание получает мировые координаты тайла — узор можно строить
    /// от мировых координат (шахматка, полосы), и он получится непрерывным
    /// через границы чанков.
    pub fn paint<F>(&mut self, min: TilePos, width: u32, height: u32, mut painter: F)
    where
        F: FnMut(TilePos) -> TileKind,
    {
        for dz in 0..height {
            for dx in 0..width {
                let pos = TilePos::new(min.x + dx as i32, min.z + dz as i32);
                self.set_tile(pos, painter(pos));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Мир без чанков пуст: ни клеток, ни чанков.
    #[test]
    fn fresh_world_is_empty() {
        let world = World::new();
        assert_eq!(world.loaded_chunk_count(), 0);
        assert_eq!(world.get_tile(TilePos::new(0, 0)), None);
        assert_eq!(world.get_tile(TilePos::new(-100, 100)), None);
    }

    /// Запись клетки создаёт чанк автоматически, чтение находит клетку
    /// в созданном чанке.
    #[test]
    fn set_tile_creates_chunk_and_get_reads_it_back() {
        let mut world = World::new();
        world.set_tile(TilePos::new(5, 7), TileKind::Water);

        assert_eq!(world.loaded_chunk_count(), 1);
        assert_eq!(world.get_tile(TilePos::new(5, 7)), Some(TileKind::Water));
        // Соседняя клетка того же чанка — пустая по умолчанию, не вода:
        // запись создаёт чанк, но не заполняет его целиком.
        assert_eq!(world.get_tile(TilePos::new(6, 7)), Some(TileKind::Empty));
    }

    /// Клетки через границу чанков живут в разных чанках, но видны через
    /// один и тот же API: (0,0) и (32,0) — соседние тайлы в *разных* чанках.
    #[test]
    fn tiles_across_chunk_border_share_one_api() {
        let mut world = World::new();
        world.set_tile(TilePos::new(31, 0), TileKind::Stone); // чанк (0, 0)
        world.set_tile(TilePos::new(32, 0), TileKind::Sand); // чанк (1, 0)

        assert_eq!(world.loaded_chunk_count(), 2);
        assert_eq!(world.get_tile(TilePos::new(31, 0)), Some(TileKind::Stone));
        assert_eq!(world.get_tile(TilePos::new(32, 0)), Some(TileKind::Sand));
    }

    /// Отрицательные координаты через тот же API: тайл (-1, -1) попадает
    /// в чанк (-1, -1), а не в (0, 0) — тест защищает конвенцию `div_euclid`
    /// на уровне мира.
    #[test]
    fn negative_coordinates_land_in_negative_chunks() {
        let mut world = World::new();
        world.set_tile(TilePos::new(-1, -1), TileKind::Grass);

        assert_eq!(
            world
                .chunk(ChunkPos::new(-1, -1))
                .map(|chunk| chunk.get(TilePos::new(-1, -1).local())),
            Some(TileKind::Grass)
        );
        assert_eq!(world.get_tile(TilePos::new(-1, -1)), Some(TileKind::Grass));
        // Тайл (0, 0) — в чанке (0, 0), который не создавался: мир о нём
        // не знает ничего — это None, а не пустая клетка.
        assert_eq!(world.get_tile(TilePos::new(0, 0)), None);
    }

    /// Выгрузка чанка убирает его клетки из мира, соседние чанки не задеты.
    #[test]
    fn unloading_chunk_hides_only_its_tiles() {
        let mut world = World::new();
        world.set_tile(TilePos::new(5, 5), TileKind::Grass); // чанк (0, 0)
        world.set_tile(TilePos::new(40, 5), TileKind::Stone); // чанк (1, 0)

        let unloaded = world.unload_chunk(ChunkPos::new(0, 0));
        assert!(unloaded.is_some());
        assert_eq!(world.get_tile(TilePos::new(5, 5)), None); // чанк выгружен
        assert_eq!(world.get_tile(TilePos::new(40, 5)), Some(TileKind::Stone)); // сосед цел

        // Повторная выгрузка — честное «ничего»: чанка больше нет.
        assert_eq!(world.unload_chunk(ChunkPos::new(0, 0)), None);
    }

    /// `ensure_chunk` не затирает содержимое существующего чанка.
    #[test]
    fn ensure_chunk_does_not_overwrite_existing_data() {
        let mut world = World::new();
        world.set_tile(TilePos::new(0, 0), TileKind::Stone);

        let chunk = world.ensure_chunk(ChunkPos::new(0, 0), TileKind::Grass);
        chunk.set(TilePos::new(1, 1).local(), TileKind::Water);

        assert_eq!(world.get_tile(TilePos::new(0, 0)), Some(TileKind::Stone));
        assert_eq!(world.get_tile(TilePos::new(1, 1)), Some(TileKind::Water));
    }

    /// `ensure_chunk` для отсутствующего чанка создаёт его заполненным.
    #[test]
    fn ensure_chunk_creates_filled_chunk() {
        let mut world = World::new();
        let chunk = world.ensure_chunk(ChunkPos::new(3, -2), TileKind::Grass);
        chunk.set(TilePos::new(100, -50).local(), TileKind::Sand);

        assert_eq!(world.loaded_chunk_count(), 1);
        // Вся остальная площадь чанка — трава (fill), кроме одной клетки.
        assert_eq!(world.get_tile(TilePos::new(96, -64)), Some(TileKind::Grass));
        assert_eq!(world.get_tile(TilePos::new(100, -50)), Some(TileKind::Sand));
    }

    /// Закраска прямоугольника, пересекающего четыре чанка: полоса шириной
    /// 64 тайла через диагональную область попадает в чанки (0,0), (1,0),
    /// (0,1), (1,1) — API рисования не знает о границах.
    #[test]
    fn paint_crosses_four_chunks_at_once() {
        let mut world = World::new();
        // Квадрат [62..66) × [62..66) лежит вокруг угла тайлов 63/64 —
        // здесь сходятся четыре чанка: (1,1), (2,1), (1,2), (2,2).
        world.paint(TilePos::new(62, 62), 4, 4, |_| TileKind::Water);

        assert_eq!(world.loaded_chunk_count(), 4);
        for &(x, z) in &[(62, 62), (65, 62), (62, 65), (65, 65), (64, 64)] {
            assert_eq!(
                world.get_tile(TilePos::new(x, z)),
                Some(TileKind::Water),
                "тайл ({x}, {z}) должен быть закрашен"
            );
        }
        // За пределами квадрата, но в созданном закраской чанке — пустая
        // клетка: запись создаёт чанк целиком, а не отдельные тайлы.
        assert_eq!(world.get_tile(TilePos::new(61, 62)), Some(TileKind::Empty));
        // Чанк, не затронутый закраской вовсе, не существует: мир «не знает»
        // о тайле — None, а не пустая клетка (см. fresh_world_is_empty).
        assert_eq!(world.get_tile(TilePos::new(30, 30)), None);
    }

    /// Рисование получает мировые координаты тайла: узор, построенный от
    /// координат, непрерывен через границу чанков.
    #[test]
    fn painter_receives_world_coordinates() {
        let mut world = World::new();
        // Шахматный узор по мировым координатам: полоса через границу
        // чанков z = 32 должна продолжаться без разрыва.
        world.paint(TilePos::new(0, 30), 8, 4, |pos| {
            if (pos.x + pos.z) % 2 == 0 {
                TileKind::Stone
            } else {
                TileKind::Sand
            }
        });

        // Проверяем пару клеток по обе стороны границы z = 32:
        // (0, 31) и (0, 32) — соседние тайлы, чётность у них разная.
        assert_eq!(world.get_tile(TilePos::new(0, 31)), Some(TileKind::Sand));
        assert_eq!(world.get_tile(TilePos::new(0, 32)), Some(TileKind::Stone));
        // И (1, 32) — чётная сумма, снова камень.
        assert_eq!(world.get_tile(TilePos::new(1, 32)), Some(TileKind::Sand));
    }
}
