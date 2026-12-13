# Разработка

## Структура

```
src/                      протокол, транспорт, клиент, значения, поиск портов
src/adv/                  компилятор YAML: spec, record, display, touch, ICL, fonts, cfg,
                          build, image, charts, disk, preview
src/bin/dwin.rs           CLI (build, push, disk, info, read, write, page, events, ...)
src/bin/dwin-demo.rs      двуязычное демо
spec/widgets.json         таблицы полей всех 28+13 элементов (встраиваются при сборке)
demo/                     самостоятельный проект, ассеты, рантайм
examples/                 небольшие программы по возможностям
tests/                    тесты cargo (железо не нужно)
docs/                     техническая документация, английская и русская
```

## Команды

```sh
cargo fmt
cargo test --all-features
cargo build --all-features

cargo run --all-features --bin dwin -- build demo/project.yaml out
cargo run --all-features --bin dwin -- disk out/DWIN_SET out/firmware.img --size 64
cargo run --all-features --bin dwin -- push demo/project.yaml --port COM3
cargo run --all-features --bin dwin-demo -- --port COM3 --lang-file out/lang.json --ui-file out/ui.json
```

`dwin build` пишет `out/DWIN_SET/`, `out/lang.json`, `out/ui.json` и `out/preview/`.

## Как добавить или изменить виджет

1. Обновите `spec/widgets.json` (смещения, длина, kind).
2. Добавьте короткий псевдоним или вычисляемое поле в `adv/record.rs` при необходимости.
3. Добавьте тест на длину записи и важные байты.
4. Пересоберите демо и проверьте на железе.

Все реализации используют одну схему `widgets.json`, поэтому элемент добавляется один раз
и портируется механически.

## Побайтовая точность

`display.rs` / `touch.rs` — ручные конструкторы, которыми пользуется демо. Общий упаковщик
`record.rs` читает те же таблицы; `tests/adv.rs` держит оба пути побайтово одинаковыми для
частых виджетов. Python-, Go- и Rust-реализации должны выдавать одинаковые `13.bin`, `14.bin`,
`22.bin`, `T5LCFG.CFG` и библиотеки шрифтов; отличаться могут только JPEG-кодировщик и
растеризатор TTF (подходит любой корректный baseline JPEG и любая читаемая библиотека глифов).

## Железо

Эталонная панель — 320×480 T5L1 с `GUI V65 / OS V22`, холст 480×320 при `direction: 90`,
порт `COM3`/`/dev/ttyUSB0`, 115200. Измеренные особенности перечислены в `hardware.md` и в
документе протокола. Страницу обновления нужно проверять на реальной панели: если прогресс
не виден, это ошибка.
