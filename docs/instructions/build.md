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
