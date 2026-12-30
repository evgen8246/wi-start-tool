# Выпуск `v1.1.0` и приёмка

## Проверенная сборка Windows и артефакт

- **Целевая ОС:** Windows 11 Pro x64 `26H2`, проверенная сборка **`26300.10251`** (`EditionID: Professional`, детект по `CurrentBuildNumber` / `UBR`, без опоры на `ProductName`).
- **Сборка:** `cargo build --release --target x86_64-pc-windows-msvc` (`+crt-static`).
- **Артефакт:** `target/x86_64-pc-windows-msvc/release/wi-start-tool.exe`
  - Размер: `15 838 720` байт (~15.1 МБ)
  - SHA-256: `0E26CECBDBACA3CB54CFFC531979AC59A8ACF326F590168DAF3880CCCBCDEC6C`
  - Внешние рантаймы: отсутствуют (`dumpbin /dependents` показывает только системные DLL Windows, включая `uiautomationcore.dll` и `opengl32.dll`).
  - Релиз GitHub: [`v1.1.0`](https://github.com/evgen8246/wi-start-tool/releases/tag/v1.1.0)
- **Каталог:** `schema_version = 1`, `catalog_version = 1`, **`34` действия** (`14` конфиденциальность/реклама, `7` очистка диска, `13` встроенных AppX текущего профиля).

## История релизов

| Версия | Основные изменения |
| --- | --- |
| [`v1.0.0`](https://github.com/evgen8246/wi-start-tool/releases/tag/v1.0.0) | Первый полный выпуск v1: 34 действия, пакетный опрос AppX (1 вызов PowerShell), точная проверка значений политик (`conflict_value`), персональные флаги `--exe-args`/`--requires-reboot-before` в CLI `install`, открепление консоли при двойном клике по GUI. |
| [`v1.0.1`](https://github.com/evgen8246/wi-start-tool/releases/tag/v1.0.1) | Закрытие пробелов аудита контракта: проверка зарегистрированного продукта в `Uninstall` до/после установки (`verified_state`), интерактивное предложение перезагрузки (`[y/N]` в CLI и чекбокс/кнопка в GUI), фильтрация `latest_applied_log()` по откатываемым логам, отдельное подтверждение отката и явный список необратимых операций в GUI, уточнение `--help`. |
| [`v1.0.2`](https://github.com/evgen8246/wi-start-tool/releases/tag/v1.0.2) | Флаг `/English` для `DISM /AnalyzeComponentStore` (исправляет поломку парсера из-за OEM-кодировки CP866 на русской Windows 11 `26H2`) и fallback-рендерер `eframe` `glow` (OpenGL). |
| **`v1.1.0`** | Новый bento-дизайн GUI (светлая лавандово-пастельная и тёмная глубоко-бирюзовая темы, поиск, чипы-фильтры, KPI-карточки, правая панель-сводка), дефолт `WGPU_BACKEND=dx12,gl` на Windows (устраняет нативный `0xC0000005` Vulkan в ВМ/Sandbox), drag-and-drop `.exe`/`.msi` в любое место окна, встроенное редактирование очереди и автоопределение тихих аргументов для **Inno Setup**, **NSIS** и **WiX Burn**. |

## Что нового в `v1.1.0`

- **Интерфейс GUI (`egui`/`eframe`, без новых зависимостей):**
  - Переключатель **светлой** (лавандово-пастельные карточки) и **тёмной** (глубоко-бирюзовые панели) тем.
  - Верхняя панель с бейджем сборки, округлым поиском по действиям, кнопками `Сканировать` и `JSON`.
  - Чипы-фильтры (`Все 34`, `Конфиденциальность 14`, `Очистка 7`, `Приложения 13`, `Установщики`, `Журнал`).
  - KPI-карточки реальных данных (оценка очистки, доступные настройки конфиденциальности, найденные AppX).
  - Правая панель-сводка с выбранным количеством, оценкой освобождаемого места, разбивкой по категориям, кнопкой `Построить план`, отдельным списком необратимых операций, подтверждением отката и индикатором незавершённых запусков.
- **Пакетная тихая установка (drag-and-drop + автоопределение движка):**
  - Перетаскивание `.exe` и `.msi` из Проводника в любое место окна с автопереключением на вкладку `Установщики`, дедупликацией и фильтрацией расширений.
  - Редактирование аргументов каждого пакета прямо в очереди, `Отложить при перезагрузке`, кнопки `Убрать` и `Очистить`.
  - Автоопределение тихих флагов без сети (потоковым чтением до 64 МБ один раз при добавлении):
    - **`.msi`** → `/i <file> /qn /norestart` (через системный `msiexec.exe`).
    - **Inno Setup** (`Inno Setup Setup Data` / `Inno Setup Messages`) → `/VERYSILENT /SUPPRESSMSGBOXES /NORESTART`.
    - **NSIS** (`NullsoftInst`) → `/S`.
    - **WiX Burn** (`.wixburn` / `WixBundle`) → `/quiet /norestart`.
    - **Неизвестный `.exe`** — помечается как не определённый; без явных аргументов безопасно пропускается с причиной.
- **Стабильность графики в ВМ/Sandbox:**
  - На Windows по умолчанию выставляется `WGPU_BACKEND=dx12,gl` (если переменная не задана пользователем), чтобы пропускать падающий Vulkan ICD (`0xC0000005` в Windows Sandbox).

## Инструкции для PowerShell

Запуск без аргументов открывает GUI (`egui`/`eframe`) с автоматическим откреплением консоли при двойном клике. С аргументами работает CLI того же Portable EXE:

```powershell
# Сканирование (только чтение, работает без интерактивного терминала)
.\wi-start-tool.exe scan
.\wi-start-tool.exe scan --json

# Проверка комплектующих и готовности драйверов (добавлено в main после v1.1.0; только чтение)
.\wi-start-tool.exe hardware
.\wi-start-tool.exe hardware --json

# Построение плана (работает без интерактивного терминала)
.\wi-start-tool.exe plan --select privacy-feedback-frequency,cleanup-user-temp --out .\plan.json

# Применение плана (только интерактивный терминал; отдельные подтверждения плана и необратимых операций)
.\wi-start-tool.exe apply --plan .\plan.json

# Откат обратимых настроек в обратном порядке (только интерактивный терминал; конфликты сохраняются)
.\wi-start-tool.exe rollback --log "$env:LOCALAPPDATA\wi-start-tool\logs\<plan-id>.json"

# Пакетная тихая установка локальных MSI / EXE (только интерактивный терминал)
# Флаги --exe-args и --requires-reboot-before относятся к предыдущему --file.
# Для Inno Setup, NSIS и WiX Burn тихие аргументы определяются автоматически, если --exe-args не указан.
.\wi-start-tool.exe install --file .\app1.msi --file .\app2.exe --exe-args "/VERYSILENT" --requires-reboot-before
```

**Коды выхода:** `0` — успех, `1` — ошибка выполнения/схемы, `2` — неверные аргументы, `4` — требуется интерактивный терминал (`apply`, `rollback`, `install` в неинтерактивной PowerShell).

**Хранилище состояния:** `%LOCALAPPDATA%\wi-start-tool\` (`active.lock`, `plans/`, `logs/`), атомарная запись (`tmp` + `sync_all` + `rename`).

## Матрица приёмки (`v1.1.0`)

| Требование контракта | Автотесты (`15/15`) | Живой прогон на хосте (`26300.10251`) | Офлайн Windows Sandbox (`Enterprise 24H2 26100.10251`) | Открытые ручные проверки |
| --- | :---: | :---: | :---: | --- |
| Portable EXE без доп. рантаймов | — | `dumpbin` OK, копия в `%TEMP%` `EXIT 0` | `--help`/`scan` OK без сети (`237 мс`) | Запуск на чистом образе Win11 Pro `26H2` |
| GUI и CLI на одном ядре, клавиатура и UIA | OK | `GUI_ALIVE=True`, `UIA=227` | `default` (`dx12,gl`) => `ALIVE_AFTER_5S` (ранее `vulkan` падал `0xC0000005`) | Визуальный осмотр и живой аудиопрогон с Narrator |
| Повторный `scan` (идемпотентность и скорость) | OK | `667 мс`, `scan --json` идентичен | `IDEMPOTENT=True` | — |
| Гард неподдерживаемой ОС/редакции | OK | `Target v1 supported: true` | `Target v1 supported: false`, 34 `skipped`, `plan`=`EXIT 1` | — |
| Конфиденциальность и реклама (`14` + `conflict_value`) | OK | `9 applicable`, `5 skipped` (реальные политики) | — | Живое переключение и откат `HKLM` с UAC |
| Очистка диска (`7`, reparse/boundary, `DISM /English` без `/ResetBase`) | OK | Оценка (`~1.88 ГБ`), баг CP866 пойман и исправлен `/English` | — | Повышенный прогон `DISM /English` и очистки на тестовом образе |
| AppX (`13`, `-ccontains`, без `-AllUsers`, данные, зависимости, Game Bar) | OK | Все `13` корректно `not installed` | — | Тест удаления Xbox на двух профилях (сохранность Game Bar и входа) |
| Очередь MSI/EXE (SHA-256, подпись, drag-and-drop, авто-флаги, `Uninstall`, перезагрузка) | OK | `Downloads`: `Frost`→`NSIS`, `NoxPlayer`→`Inno Setup`, `VencordInstaller`→`unknown` | `Frost` (`NSIS /S`) `EXIT 0`, `ADDED=[Frost]`; `NoxPlayer` (`Inno Setup`) `EXIT 0`, `ADDED=[NoxPlayer, версия 1.6.22]` | Реальные `.msi` и WiX Burn `.exe`; живое перетаскивание мышью; код `3010` + перезагрузка |
| Блокировка, отказы, устаревший план/SID, сбой снимка, конфликт отката | OK | Фильтр `latest_applied_log()` и подтверждение отката в GUI | — | Ручное прерывание во время применения |
| Неинтерактивная PowerShell (`scan`/`plan` OK, остальное `EXIT 4`) | OK | `plan`=`0`, `apply`/`rollback`/`install`=`4`, bad order=`2` | `apply`/`rollback`/`install`=`4` | — |

## Изменения в `main` после `v1.1.0`

- **Проверка комплектующих и драйверов (`7e2e761`):**
  - Модуль `src/platform/windows/hardware.rs` (`Get-CimInstance` + `Get-PhysicalDisk` + `Win32_PnPEntity` + `Win32_PnPSignedDriver`, только чтение, без сети).
  - Команда CLI: `.\wi-start-tool.exe hardware [--json]` (выход `0`, работает без интерактивного терминала).
  - Вкладка GUI **`Железо`** (`Проверить железо`, `Копировать JSON`, KPI-карточки, фильтр по поиску, копируемые `Hardware ID`, пометка `[MS]` для базовых драйверов Microsoft).
  - Проверки (`26300.10251`): `cargo test` **`16 passed; 0 failed`**, релизный EXE `16 019 456` байт (`SHA-256: 081A6166C6E382C067F9378681089FF6016B1520581084EF0382CD1E02F29246`), живой `hardware` `EXIT 0` (`5.6 с`), GUI `ALIVE=True`, `UIA=228`.
- **Контракт `v1.2` (`99db664`):** добавлен [docs/v1.2-contract.md](v1.2-contract.md) (онлайн-поиск и установка драйверов, только GUI; реализация пока не начата).
