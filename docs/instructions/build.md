# Сборка и запуск

Команды выполняются из корня Git-репозитория. Подробная инструкция установки для macOS находится в [TRANSFER_README.md](../../TRANSFER_README.md).

## Окружение

- Rust **1.100.1**, компоненты `rustfmt` и `clippy`: источник — [rust-toolchain.toml](../../rust-toolchain.toml).
- Версии библиотек фиксируются в [Cargo.lock](../../native/Cargo.lock).
- macOS: Command Line Tools for Xcode; рендеринг через Metal.
- Первая установка toolchain и загрузка зависимостей требуют интернета. Системные зависимости других ОС здесь пока не проверены.

```sh
rustup toolchain install
./native/run.sh --version
./native/run.sh run --release --locked
```

Редактор при запуске:

```sh
./native/run.sh run --release --locked -- --editor
```

## Сборка приложения macOS

```sh
./native/package-macos.sh --locked
open native/target/STRATA.app
```

Скрипт создаёт `native/target/STRATA.app` с локальной ad-hoc подписью. Приложение хранит карту по умолчанию в пользовательской папке и использует её после перемещения `.app`. [Спецификация хранения](../../specs/code/world-and-storage.md).

## Проверки

```sh
./native/run.sh fmt -- --check
./native/run.sh test --locked
./native/run.sh clippy --locked --all-targets -- -D warnings
```

После успешной первичной загрузки зависимостей к Cargo-командам можно добавлять `--offline`.
Диагностики реального GPU запускаются отдельно; для них требуется доступ к графическому устройству:

```sh
./native/run.sh run --locked -- --editor-test
./native/run.sh run --locked -- --water-test
./native/run.sh run --locked -- --wave-test
./native/run.sh run --locked -- --fire-test
./native/run.sh run --locked -- --layer-test
./native/run.sh run --locked -- --far-test
```

Для проверки старой карты передайте её путь диагностике редактора.

```sh
./native/run.sh run --locked -- --editor-test "$PWD/native/saves/world.strata"
```

Набор проверок выбирается по изменённой системе. Эти команды — инструкция, а не отчёт о выполненном прогоне.

## Диагностика рефакторинга среды

```sh
./native/run.sh run --locked -- --audit-test
./native/run.sh run --release --locked -- --audit-bench
./native/run.sh run --release --locked -- --state-bench
```

`--audit-test` выполняет GPU-регрессии часов, частоты кадров, плавучести и частичной передачи terrain. Принудительная ошибка checkpoint проверяется только в debug-сборке. `--audit-bench` сравнивает последовательный эталон и параллельную плавучесть в сухих сценах; измерение включает dispatch, submit и ожидание GPU, но не весь игровой кадр. `--state-bench` измеряет подготовку снимка 512 изменённых чанков и проверяет выгрузку холодных правок из RAM. Все эти команды создают отдельные тестовые сцены и не меняют пользовательскую карту.

## Каталог и измерение кадра

```sh
./native/run.sh run --locked -- --config-check --config-dir "$PWD/native/config"
./native/run.sh run --release --locked -- --catalog-bench
./native/run.sh run --release --locked -- --frame-bench
```

[Каталог материалов и объектов](../../native/config/README.md) загружается один раз при запуске; для изменения JSON не нужна пересборка. `--config-check` не создаёт окно/GPU. `--catalog-bench` сравнивает старый расчёт плотности и плотную таблицу на стандартном каталоге. `--frame-bench` измеряет 300 кадров после 90 прогревочных: перемещение лесом, воду/огонь и кисть редактора; включает фиксированный CPU-шаг (кроме паузы редактора), нативный UI, GPU и ожидание его завершения. Измерение выполняется без окна и VSync, не открывает пользовательскую карту.

Для локализации задержек в кадровой диагностике:

```sh
./native/run.sh run --release --locked -- --frame-bench --profile-frames --no-tree-prefetch
./native/run.sh run --release --locked -- --frame-bench --profile-frames
```

`--profile-frames` выводит стадии стриминга, CPU-шага, среды, UI, подготовки и encode/submit/ожидания GPU для кадров с созданием тел или длинных стадий; также показывает попадания кэша деревьев. Первый прогон отключает предварительную подготовку, второй использует рабочий вариант. Эти флаги относятся к измерению и не сохраняются в пользовательскую карту. Начальная загрузка и резкий перенос камеры всё ещё могут использовать синхронную подготовку.

## Пакеты данных

Собирать нужно из полного репозитория с `native/`, `games/strata/`, `engine-data/` и `rust-toolchain.toml`. Скрипт упаковки включает игру и инструменты импорта в `Contents/Resources`. Проверка установленного пакета из другой папки: `путь/STRATA.app/Contents/MacOS/strata-native --game-check`. Другая папка игры выбирается `--game-dir /путь/к/игре`. [Инструкция контента](../../games/strata/README.md).

Пакетные контакты снега и навигации с настоящей GPU-водой: `./native/run.sh run --release --locked -- --snow-water-test`. Проверка выполняется без окна, намеренно искажает CPU-checkpoint и проверяет точный выход талой воды и отсутствие запросов в сухой сцене.

Пропуск пустого решателя воды проверяется командой `./native/run.sh run --release --locked -- --water-idle-test`: побайтное сравнение полей, масок и обратной связи с полным решателем, включая появление воды и паузу.

Проверка пустой текущей области после посещения воды: `./native/run.sh run --release --locked -- --water-region-test`. Парный замер полного пути и GPU-флага: `./native/run.sh run --release --locked -- --water-region-bench`. Последний измеряет отправку/ожидание вычислительной среды, не полное время игрового кадра.

Точность кэша поверхностей воды: `./native/run.sh run --release --locked -- --water-column-test`. Парный замер против полного поиска: `./native/run.sh run --release --locked -- --water-column-bench` — вычислительная среда с ожиданием GPU, без рендера/UI.

Параллельный поиск первых поверхностей: `./native/run.sh run --release --locked -- --water-surface-search-test`. Парный замер против последовательного построения того же кэша: `./native/run.sh run --release --locked -- --water-surface-search-bench` — среда + GPU wait, без рендера/UI; остальные оптимизации одинаковы.

Региональные снимки воды проверяются командой `./native/run.sh run --release --locked -- --water-snapshot-test`. Парный замер с полным копированием: `./native/run.sh run --release --locked -- --water-snapshot-bench` (среда + GPU wait, без рендера/UI; показывает реальный объём копий за шаг).

Устойчивость воды на неровном мелководье и границах чанков: `./native/run.sh run --release --locked -- --water-equilibrium-test`. Точная копия проблемного мира: `./native/run.sh run --release --locked -- --water-equilibrium-snapshot /полный/путь/копия.strata` — файл только читается, внешние источники отключаются, в поле волн вводится seed ≤0.01 px. Сценарий проверяет затухание и точный объём, не изменяет исходное сохранение. Быстрая проверка чередующегося дна 2/3 px: добавить `--shallow-only` к первому сценарию.

Точность сокращённых проверок волн: `./native/run.sh run --release --locked -- --water-wave-reads-test`. Парный замер: `./native/run.sh run --release --locked -- --water-wave-reads-bench` — среда с GPU wait и отдельные пакеты повторного wave-pass на нулевом поле; время отправки/ожидания пакета нормировано на 32 прохода, не является полным FPS или GPU timestamp.

Универсальная библиотека и тепловое ядро: `./native/run.sh run --release --locked -- --material-model-test`. Это headless-пример нагрева, частичного плавления, охлаждения и сериализации компонента по настоящему каталогу игры; он не включает тепловую симуляцию клеток мира. Независимые тесты: `./native/run.sh test --locked --test material_model --test material_library_catalog`.

Проверочный тепловой стенд на настоящих клетках World:

```sh
./native/run.sh run --release --locked -- --thermal-world-test
./native/run.sh run --release --locked -- --thermal-world-report /tmp/strata-thermal-world.html
```

Откройте HTML в браузере и нажмите «Воспроизвести» или двигайте ползунок. Проверьте температурную полку 0 °C во время частичного плавления, неизменную массу и возврат к исходному льду после охлаждения. Слева показан материал реальных ячеек мира, справа — доля жидкой фазы. Кадры рассчитывает Rust; браузер только показывает запись. Это вспомогательный CPU-стенд без течения. Игровой GPU-путь описан ниже; CPU-версия остаётся эталоном формул. Тесты адаптера: `./native/run.sh test --locked --test thermal_world`.

Термика **уже подключена к обычной игровой воде/льду на GPU**. Проверять её нужно на озере игровым оружием:

```sh
./native/run.sh run --release --locked -- --thermal-demo
```

Этот запуск ставит персонажа у существующего сгенерированного озера; специальных резервуаров и новой геометрии не создаёт. В обычной игре F9 переводит к такому же озеру текущего мира. F8 выбирает «Заморозку», F4 — огнемёт. Удерживайте ЛКМ, направив холодную струю на поверхность: вода превращается в твёрдый лёд, по которому можно ходить. Огнемётом растопите образовавшийся участок — возвращается текучая вода. Нагрев тратится сначала на температуру и скрытую теплоту, а не мгновенную смену ID. Состояние тепла/льда сохраняется с картой; текущий снег пока использует прежний адаптер.

Автоматическая GPU-проверка на том же озере, с настоящим оружием, капсулой игрока и сохранением: `./native/run.sh run --release --locked -- --thermal-gameplay-test`. Команда работает без окна и проверяет точное целочисленное количество воды+льда. Общий CPU-стенд выше остаётся вспомогательной проверкой формул.

Быстрая тестовая `.app` для параллельной визуальной проверки:

```sh
./native/package-test-macos.sh --locked --offline
```

Сначала выдаём пользователю `native/target/STRATA-Test.app`, затем выполняем длительные тесты и release-упаковку. Это dev-профиль с отдельным bundle ID `local.strata.native.test`: он открывается отдельно от обычной игры. Скорость dev-сборки не является замером release-производительности. Если успешная dev-компиляция уже выполнена, внутренний флаг `--use-built` только упаковывает её без повторной сборки. Рабочая release-сборка по-прежнему находится в `native/target/STRATA.app`.
