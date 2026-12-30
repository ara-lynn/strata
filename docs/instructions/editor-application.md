# Отдельный редактор STRATA

Игра и редактор используют один каталог с game.json, каталогами и спрайтами.
Первая сборка использует существующие инструменты карты, объектов и тумана;
запускается на паузе. UI нативного разрешения, вьюпорт пиксельный.

Из корня репозитория:

```sh
./native/run.sh run --locked --bin strata-editor -- --project ../games/strata --gpu-grains
./native/run.sh run --locked --bin strata-native -- --project ../games/strata --gpu-grains
```

run.sh переходит в native: ../games/strata относится к native. Допустим абсолютный
путь. Синоним --game-dir сохранён. В обоих процессах указывайте один проект и
одинаковые override, если намеренно используете --config-dir / STRATA_CONFIG_DIR.

## Приложения macOS

```sh
./native/package-editor-macos.sh
# Либо release:
./native/package-editor-macos.sh --release
```

Результат: native/target/STRATA-Workspace/STRATA.app и STRATA-Editor.app.
Оба открывают непосредственно games/strata репозитория. Запускайте вручную:
сборочный скрипт ничего не запускает, STRATA-Stable.app не изменяется.

Для другого Mac:

```sh
./native/package-editor-macos.sh --release --portable
```

Переносите **всю папку native/target/STRATA-Portable**: два приложения и общую Game.
Ресурсы копируются один раз. Повторная упаковка сохраняет правки существующей
Game; изменения исходного games/strata не заменяют её содержимое автоматически.

## Проверка

Заголовок редактора содержит путь. Без окна, из корня репозитория:

```sh
./native/target/debug/strata-native --project games/strata --game-check
./native/target/debug/strata-editor --project games/strata --game-check
```

PROJECT и каталог должны совпасть, HOST различается. Атласы, оружие и эффекты
подхватываются прежним live reload. Физические свойства и генерация требуют
перезапуска обоих процессов. Неверный путь вызывает ошибку.

Кисть B, ластик E, область R, выбор V, камера ПКМ/СКМ, отмена Cmd+Z, сохранение
Cmd+S. Тест запускает временную симуляцию, Стоп возвращает черновик. Tab не закрывает
отдельный редактор. [Подробное управление](play-and-editor.md).

Перетаскиваемые панели и визуальное редактирование файлов библиотеки — следующие
этапы; сейчас переиспользуется UI карты.
