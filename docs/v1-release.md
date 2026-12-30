# Выпуск v1 и приёмка

## Проверенная сборка Windows и артефакт

- **Целевая ОС:** Windows 11 Pro x64 `26H2`, проверенная сборка **`26300.10251`** (`EditionID: Professional`, детект по `CurrentBuildNumber` / `UBR`, без опоры на `ProductName`).
- **Сборка:** `cargo build --release --target x86_64-pc-windows-msvc` (`+crt-static`).
- **Артефакт:** `target/x86_64-pc-windows-msvc/release/wi-start-tool.exe`
  - Размер: `15 735 808` байт (~15.0 МБ)
  - SHA-256: `CF30CDBFBD6AFACD022BED7428C5C1B1BEE6CB48E30DDB7DF7AC66635729C468`
  - Релиз GitHub: [`v1.0.1`](https://github.com/evgen8246/wi-start-tool/releases/tag/v1.0.1) *(в `main` дополнительно вошли фикс `DISM /English` и fallback-рендерер `glow` для сред без GPU)*
  - Внешние рантаймы: отсутствуют (`dumpbin /dependents` показывает только системные DLL Windows, включая `uiautomationcore.dll`).
- **Каталог:** `schema_version = 1`, `catalog_version = 1`, **`34` действия** (`14` конфиденциальность/реклама, `7` очистка диска, `13` встроенных AppX текущего профиля).

## Инструкции для PowerShell

Запуск без аргументов открывает GUI (`egui`/`eframe`). С аргументами работает CLI того же Portable EXE:

```powershell
# Сканирование (только чтение, работает без интерактивного терминала)
.\wi-start-tool.exe scan
.\wi-start-tool.exe scan --json

# Построение плана (работает без интерактивного терминала)
.\wi-start-tool.exe plan --select privacy-feedback-frequency,cleanup-user-temp --out .\plan.json

# Применение плана (только интерактивный терминал; отдельные подтверждения плана и необратимых операций)
.\wi-start-tool.exe apply --plan .\plan.json

# Откат обратимых настроек в обратном порядке (только интерактивный терминал; конфликты сохраняются)
.\wi-start-tool.exe rollback --log "$env:LOCALAPPDATA\wi-start-tool\logs\<plan-id>.json"

# Пакетная тихая установка локальных MSI / EXE (только интерактивный терминал)
.\wi-start-tool.exe install --file .\app1.msi --file .\app2.exe --exe-args "/VERYSILENT"
```

**Коды выхода:** `0` — успех, `1` — ошибка выполнения/схемы, `2` — неверные аргументы, `4` — требуется интерактивный терминал (`apply`, `rollback`, `install` в неинтерактивной PowerShell).

**Хранилище состояния:** `%LOCALAPPDATA%\wi-start-tool\` (`active.lock`, `plans/`, `logs/`), атомарная запись (`tmp` + `sync_all` + `rename`).

## Матрица приёмки v1

| Требование контракта | Автотесты (`15/15`) | Живой прогон (`26300.10251`) | Открытые ручные проверки |
| --- | :---: | :---: | --- |
| Portable EXE без доп. рантаймов | — | `dumpbin` OK | Запуск на **чистом** образе Win11 Pro 26H2 |
| GUI и CLI на одном ядре, клавиатура и UIA | OK | `scan` совпадает (`1.97 с`, 1 пакетный вызов AppX), GUI `52` UIA-потомка | Живой аудиопрогон с Экранным диктором |
| Повторный `scan` (идемпотентность) | OK | `scan --json` идентичен | — |
| Конфиденциальность и реклама (`14` настроек + политики) | OK | `9 applicable`, `5 skipped` (реальные политики) | Живое переключение `HKLM`-ключей с UAC |
| Очистка диска (`7` действий, границы, reparse points, DISM) | OK | Оценка (`~1.88 ГБ`), `DISM` `skipped` без admin | Повышенный прогон `DISM` и очистка на тестовом образе |
| AppX (`13` пакетов, данные, зависимости, сохранение Game Bar) | OK | Все `13` корректно `not installed` | Тест удаления на двух профилях с установленным Xbox |
| Очередь MSI/EXE (SHA-256, подпись, сбои, `3010`/`DeferredReboot`) | OK | `--help` и гард `EXIT 4` | Живой запуск локальных тестовых `.msi` и `.exe` |
| Блокировка, отказы, устаревший план/SID, сбой снимка, конфликт отката | OK | — | Ручное прерывание во время применения |
| Неинтерактивная PowerShell (`scan`/`plan` OK, остальное `EXIT 4`) | OK | `plan`=`0`, `apply`/`rollback`/`install`=`4` | — |
