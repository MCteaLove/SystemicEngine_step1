//! Чанк — блок сетки [`CHUNK_SIZE`] × [`CHUNK_SIZE`] тайлов.
//!
//! Зачем мир делится на чанки (раздел 4.3 дизайн-документа): мир может быть
//! большим, но одновременно нужен только его кусок вокруг камеры/игроков.
//! Чанк — единица работы с этим куском: загрузить, выгрузить, отдать рендеру,
//! позже — сохранить на диск. Хранить мир «одним массивом» нельзя (он
//! неограничен), «по одному тайлу» — расточительно (расходы на каждый тайл
//! отдельно), блок 32 × 32 — практичная середина.
//!
//! Хранение — плоский массив `[TileKind; 1024]` (порядок «ряд за рядом»,
//! индекс `z * 32 + x`): один непрерывный кусок памяти, 1 КиБ на чанк,
//! итерация — обычным `iter()`. Хэш-таблица или `Vec<Option<TileKind>>`
//! дали бы то же самое ценой лишних слоёв.

use crate::coords::{LocalPos, CHUNK_AREA, CHUNK_SIZE};
use crate::tile::TileKind;

/// Сторона чанка в `u32` — для индексной арифметики `tiles()`.
const CHUNK_SIZE_U32: u32 = CHUNK_SIZE as u32;

/// Блок сетки 32 × 32 клетки.
///
/// Чанк не знает своих мировых координат: ключ чанка в [`crate::world::World`]
/// (`ChunkPos`) и есть его адрес. Дублировать его внутри структуры —
/// держать второе значение, которое может разойтись с первым.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    /// Покрытие клеток, порядок «ряд за рядом»: индекс `z * 32 + x`.
    tiles: [TileKind; CHUNK_AREA],
}

impl Chunk {
    /// Чанк, целиком заполненный одним типом клетки.
    ///
    /// Так создаётся «загруженный» чанк: земля по умолчанию (обычно трава
    /// или пустота), поверх которой рисуются детали.
    pub fn filled(kind: TileKind) -> Self {
        Self {
            tiles: [kind; CHUNK_AREA],
        }
    }

    /// Тип клетки в локальной позиции чанка.
    pub fn get(&self, local: LocalPos) -> TileKind {
        self.tiles[local.index()]
    }

    /// Записывает тип клетки в локальную позицию чанка.
    pub fn set(&mut self, local: LocalPos, kind: TileKind) {
        let index = local.index();
        self.tiles[index] = kind;
    }

    /// Перебор всех клеток чанка: локальная позиция + тип.
    ///
    /// Порядок обхода — «ряд за рядом» (сначала весь ряд z = 0, потом z = 1):
    /// потребителю (рендеру) порядок не важен, а восстанавливать локальные
    /// координаты из индекса проще всего именно в этом порядке.
    pub fn tiles(&self) -> impl Iterator<Item = (LocalPos, TileKind)> + '_ {
        self.tiles.iter().enumerate().map(|(index, &kind)| {
            let index = index as u32;
            // Обратная конверсия «индекс -> (x, z)» из формулы index() =
            // z * 32 + x: остаток — колонка, целая часть — ряд.
            let x = index % CHUNK_SIZE_U32;
            let z = index / CHUNK_SIZE_U32;
            (LocalPos::new(x, z), kind)
        })
    }
}

impl Default for Chunk {
    /// Пустой чанк: «земли нет». Содержательность мира задаёт тот, кто его
    /// заполняет — мир по умолчанию не должен подсовывать случайную траву.
    fn default() -> Self {
        Self::filled(TileKind::Empty)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Границы не нужны: чанк целиком заполнен и целиком читается.
    #[test]
    fn filled_chunk_reads_back_everywhere() {
        let chunk = Chunk::filled(TileKind::Grass);
        for (local, kind) in chunk.tiles() {
            assert_eq!(kind, TileKind::Grass);
            assert!(local.x < CHUNK_SIZE as u32 && local.z < CHUNK_SIZE as u32);
        }
    }

    /// Запись и чтение одной клетки не задевают соседей.
    #[test]
    fn set_touches_exactly_one_tile() {
        let mut chunk = Chunk::filled(TileKind::Grass);
        chunk.set(LocalPos::new(3, 4), TileKind::Water);

        assert_eq!(chunk.get(LocalPos::new(3, 4)), TileKind::Water);
        // Четыре соседа вокруг изменённой клетки — по-прежнему трава.
        for &local in &[
            LocalPos::new(2, 4),
            LocalPos::new(4, 4),
            LocalPos::new(3, 3),
            LocalPos::new(3, 5),
        ] {
            assert_eq!(chunk.get(local), TileKind::Grass);
        }
    }

    /// Обход `tiles()` возвращает ровно 1024 клетки, и каждая локальная
    /// позиция встречается ровно один раз (иначе какие-то тайлы при
    /// конверсии в инстансы потерялись бы или задвоились).
    #[test]
    fn tiles_iterator_covers_chunk_exactly_once() {
        let chunk = Chunk::filled(TileKind::Empty);
        let mut count = 0;
        let mut seen = vec![false; CHUNK_AREA];
        for (local, kind) in chunk.tiles() {
            count += 1;
            seen[local.index()] = true;
            assert_eq!(kind, TileKind::Empty);
        }
        assert_eq!(count, CHUNK_AREA);
        assert!(
            seen.iter().all(|&seen| seen),
            "каждый индекс ровно один раз"
        );
    }

    /// Дефолтный чанк — пустота, и байты клеток — нули: массив чанка
    /// действительно представляет собой 1 КиБ однобайтовых значений.
    #[test]
    fn default_chunk_is_empty_and_one_byte_per_tile() {
        let chunk = Chunk::default();
        assert!(chunk.tiles().all(|(_, kind)| kind == TileKind::Empty));
        assert_eq!(std::mem::size_of::<TileKind>(), 1);
        assert_eq!(std::mem::size_of::<Chunk>(), CHUNK_AREA);
    }
}
