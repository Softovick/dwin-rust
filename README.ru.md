# dwin-rust

Rust-инструментарий для дисплеев **DWIN DGUS II / T5L**: последовательный протокол,
декларативный компилятор прошивки, шрифты, изображения, графики, обновление по UART и
FAT32-образ флешки. [English version](README.md).

[![CI](https://github.com/softovick/dwin-rust/actions/workflows/ci.yml/badge.svg)](https://github.com/softovick/dwin-rust/actions/workflows/ci.yml)

## Возможности

| Область | Что внутри |
|---|---|
| Протокол | Кадры `5A A5`, команды `0x80–0x87`, CRC-16/MODBUS, типизированный доступ к VP, auto-upload события, опрос касаний, кривые, страницы, RTC, подсветка, flash |
| Прошивка | YAML → `DWIN_SET/`: `13.bin`, `14.bin`, `22.bin`, `T5LCFG.CFG`, библиотеки картинок и шрифтов |
| Виджеты | Все 28 экранных и 13 сенсорных типов из руководства T5L, все документированные поля; короткие псевдонимы для частых |
| Шрифты | TTF → 8-битные CP1251 и GB2312 библиотеки через `ab_glyph`, с общей базовой линией и точной ячейкой; готовые библиотеки тоже поддерживаются |
| Изображения | PNG/JPEG → `DGUS_3` ICL, baseline JPEG, снижение качества, лимиты T5L1/T5L2, уменьшение иконок |
| Слот 256 КиБ | Вторая библиотека фонов (`background_icl2` / `background_split`), автоматическое разбиение, переключение ICL на ходу |
| Графики | 8 каналов живых кривых, столбчатые диаграммы через basic-graphics |
| Заставка | необязательная информационная страница 0; `ui.json` хранит рабочую страницу для хоста |
| Обновление | UART-запись: заморозка GUI, полный `14.bin`, перезагрузка, страница обновления, keep_slots, перерисовка страницы, затем остальное с прогрессом на блок; FAT32 `.img` для ручного обновления с SD |
| Демо | Двуязычный RU/EN проект: значение, прогресс-бар, две живые кривые, ввод текста, система, две библиотеки фонов |

## Установка

Добавьте крейт из этого репозитория:

```toml
[dependencies]
dwin = { path = "../dwin-rust" }
```

Компилятору не нужны системные библиотеки; feature `serial` использует `serialport`.

## Быстрый старт

```rust
use dwin::serial_transport::SerialTransport;
use dwin::Display;

# fn main() -> dwin::Result<()> {
let mut d = Display::new(SerialTransport::open("COM3", 115200).unwrap());
println!("{:?}", d.version()?);
d.write_vp(0x5001, &[1234])?;
d.set_page(1)?;
for ev in d.poll_events(0)? {
    println!("VP 0x{:04X} = {:?}", ev.vp, ev.words);
}
# Ok(()) }
```

Сборка и прошивка проекта:

```sh
cargo run --all-features --bin dwin -- build demo/project.yaml out
cargo run --all-features --bin dwin -- disk  out/DWIN_SET out/firmware.img --size 64
cargo run --all-features --bin dwin -- push  demo/project.yaml --port COM3
```

`dwin push` замораживает GUI, пишет полный `14.bin`, перезагружает панель и ждёт ответа,
затем показывает страницу обновления, пишет `keep_slots`, перерисовывает её и передаёт 13/22/шрифты/картинки и
обновляет процент на экране после каждых 32 КиБ.

## Демо

```sh
cargo run --all-features --bin dwin -- build demo/project.yaml out
cargo run --all-features --bin dwin-demo -- --port COM3 \
    --lang-file out/lang.json --ui-file out/ui.json
```

Демо самодостаточно (YAML, TTF, фоны) и использует две библиотеки фонов, чтобы проверить
обход ограничения слота 256 КиБ.

`dwin disk` по умолчанию пропускает `T5LCFG.CFG`: тайминги LCD и байты тач-контроллера принадлежат панели. `--with-cfg` используйте только если проект патчил вендорный `libraries.cfg_base`, снятый с этой панели.

## Релизы

Каждый тег собирает GitHub Release: пакет/бинарники, `firmware.img.gz` (`gunzip` перед записью) и `DWIN_SET.zip` для
демо-панели 480×320 T5L1, а также архив демо. В образе лежит CFG этой панели; для другого
дисплея замените его вендорным CFG.

## Документация

* [Протокол](docs/ru/protocol.md)
* [Бинарные форматы](docs/ru/data-formats.md)
* [YAML, шрифты, изображения, обновление, графики](docs/ru/compiler.md)
* [Все виджеты и поля](docs/ru/widgets.md)
* [Порядок обновления по UART и восстановление](docs/ru/update.md)
* [Аппаратные заметки](docs/ru/hardware.md)
* [Разработка](docs/ru/development.md)
* English documentation: [docs/en](docs/en)

## Тесты

```sh
cargo fmt --check
cargo test --all-features
```

Тесты покрывают CRC/кадры, записи всех виджетов, равенство общего и типизированного
упаковщиков, вывод компилятора, генерацию шрифтов и картинок, разбиение фонов, структуру
FAT32 и порядок обновления по UART с фейковым транспортом.

## Лицензия

MIT OR Apache-2.0.
