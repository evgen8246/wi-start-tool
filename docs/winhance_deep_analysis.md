# Глубокий анализ Winhance и полная карта всех 552 настроек

> **Важное уточнение по названию и лицензии**
> - В сообщении указано *«WinTweaks»*, однако в нашей рабочей папке и контексте диалога изучается репозиторий [memstechtips/Winhance](https://github.com/memstechtips/Winhance) (актуальный снимок каталога `26.12.20`, эталонные билды `Win10 19045` и `Win11 26100`).
> - **Лицензия:** `PolyForm Shield 1.0.0` ([LICENSE.txt](https://github.com/memstechtips/Winhance/blob/main/LICENSE.txt), [README.md](https://github.com/memstechtips/Winhance/blob/main/README.md#L96-L100)). Утилиту можно свободно использовать для себя и обслуживания клиентов, но **нельзя форкать, ребрендить и распространять как конкурирующий продукт**. Изучать архитектурные паттерны, механизмы Windows и ключи реестра для написания собственного оригинального приложения с нуля — правильный и безопасный путь.

---

## 1. Архитектура программы и ключевые инженерные паттерны

Winhance — это **не набор разовых PowerShell-скриптов**, а декларативная система управления состоянием Windows с единым источником истины (`SettingCatalog.All`):

- **`Winhance.Core`** — чистая модель предметной области без UI и системных вызовов:
  - [SettingCatalog.cs](https://github.com/memstechtips/Winhance/blob/main/src/Winhance.Core/Features/Common/Catalog/SettingCatalog.cs) объединяет **13 каталогов** и **552 настройки**.
  - [SettingIdAliases.cs](https://github.com/memstechtips/Winhance/blob/main/src/Winhance.Core/Features/Common/Catalog/SettingIdAliases.cs) нормализует старые ID, чтобы сохранённые пользовательские конфиги не ломались после переименований.
  - [AppRemovalPlan.cs](https://github.com/memstechtips/Winhance/blob/main/src/Winhance.Core/Features/SoftwareApps/Utilities/AppRemovalPlan.cs) разделяет выбранные элементы на `Packages`, `Capabilities`, `Features`, `SpecialApps` (удаление по реестру, например OneNote) и `Dedicated` (отдельные скрипты для Edge, WebView2, OneDrive, Photos, Copilot) и считает SHA-256 fingerprint для офлайн-образов.
  - [PowerPlanCatalog.cs](https://github.com/memstechtips/Winhance/blob/main/src/Winhance.Core/Features/Common/Catalog/PowerPlanCatalog.cs) создаёт оптимизированный план питания **клонированием `Balanced` (`381b4222-f694-41f0-9685-ff5bb260df2e`)**, а не `Ultimate Performance` (который может быть скрыт/заблокирован, а на AMD X3D парковка ядер V-Cache работает корректно именно от Balanced!).
- **`Winhance.Infrastructure`** — изолированный слой записи/чтения системы:
  - [WindowsStateWriter.cs](https://github.com/memstechtips/Winhance/blob/main/src/Winhance.Infrastructure/Features/Common/Catalog/WindowsStateWriter.cs) реализует **6 примитивов реестра** вместо простого `SetValue`:
    1. `WriteRegistry` — запись значения; если пишется `Start` (`2..4`) у службы, сразу вызывается `ServiceStartControl.Apply(service, start)`.
    2. `DeleteRegistry` — если `ValueName == null`, удаляется **весь ключ**, иначе только конкретное значение.
    3. `SetRegistryBit` / `SetRegistryByte` — точечная правка одного бита или байта в бинарных массивах (например, `UserPreferencesMask`, `ShellState`, `StuckRects3`).
    4. `SetRegistryStringFlag` — битовая маска внутри десятичной строки (например, `Accessibility\*\Flags`), при отсутствии значения стартует с `absentBase` (дефолт ОС), а не с `0`.
    5. `SetRegistryListItem` — слияние списков через `;` (`hide:` / `showonly:` в `SettingsPageVisibility`), не затирая групповые политики.
    6. `UnlockKey` / `LockKey` — работа с ACL защищённых веток реестра.
  - Поддержка **WinGet COM API** (`WindowsPackageManager.Interop`), Chocolatey и прямых загрузок для **470 сторонних приложений** в 16 категориях.
- **Один каталог → 3 режима работы:**
  1. Живая Windows 10/11 (чтение `Current`, сравнение с `Default` и `Recommended`).
  2. Генерация `autounattend.xml` + `Winhancements.ps1` (48 настроек в `Autounattend`).
  3. Офлайн-обслуживание примонтированного WIM/ISO (`WimUtil`), включая интеграцию драйверов, обновлений, приложений и правку оффлайн-кустов реестра (`$SoftwareRoot`, `$SystemRoot`, `$UserRoot`).

### Сводная статистика каталога (`catalog.json` v26.12.20)

| Метрика | Значение | Зачем это важно в твоей программе |
| :--- | :---: | :--- |
| Всего настроек (`SettingCatalog.All`) | **552** | В 13 функциональных разделах |
| Удаляемых компонентов Windows | **75** | 58 Windows Apps + 10 Capabilities + 7 Optional Features |
| Каталог внешнего ПО | **470** | В 16 категориях (через WinGet) |
| Build-gated (`availability.builds`) | **102** | Настройки, существующие только в конкретных билдах Win10/Win11 (вплоть до `26100.9445`, `26100.9711`, `26200`, `26300`) |
| Разница Win10 vs Win11 (`matrixWin10`) | **22** | Разные ключи или значения по умолчанию между Windows 10 и 11 |
| Hardware-gated (`availability.hardware`) | **13** | 12 завязаны на `Battery` / `HybridSleepCapable` + `Battery Report` |
| Требуют `requiresAdvancedUnlock` | **9** | Скрытые параметры управления питанием процессора |
| С явными предупреждениями (`optionWarnings`) | **16** | Критические предупреждения UI (11 в `GamingPerformance`, 2 в `Update`, по 1 в `WindowsTheme`, `StartMenu`, `Power`) |
| С межпараметровыми связями (`optionLinks`) | **41** | Мастер-переключатели, зависимости и побочные эффекты |
| Со скриптами / доп. действиями (`AlsoRuns`) | **51** | Импорт `.reg`, `powercfg`/PS-скрипты, перезапуск Explorer |
| Субъективные предпочтения (`isSubjectivePreference`) | **284** | UX/вкус, не влияющие напрямую на приватность/стабильность |

---

## 2. Матрица безопасности: что отключить и удалить для заметного ускорения и уменьшения веса

> **Честная инженерная оценка:** «Отключить всё подряд из `Recommended`» — плохая стратегия. Даже в самом Winhance часть рекомендаций несёт реальные компромиссы по безопасности или функциям. Ниже всё разделено на **4 уровня** по реальному эффекту (диск / RAM / фоновый CPU & I/O / задержка) и риску.

### Уровень 1 — Золотой стандарт (максимальный эффект, практически нулевой риск ошибок)

#### A. Заметное уменьшение веса на диске и RAM (удаление компонентов)
1. **Отключение гибернации** (`power-hibernation-enable` → `Off`) — удаляет `hiberfil.sys`, мгновенно освобождая **40–75% от объёма ОЗУ** (6–24 ГБ на ПК с 16–32 ГБ RAM). Автоматически выключает Fast Startup, что даже *уменьшает* количество глюков с драйверами и накопленным uptime.
2. **Очистка после обновлений / системного мусора** (логика секции `Autounattend` cleanup: DISM component cleanup старых версий WinSxS, скачанные файлы Windows Update, архивные CBS/DISM логи, Windows Temp, отчёты о сбоях) — обычно освобождает **от 3 до 15+ ГБ**.
3. **AI-пакеты и Copilot (если не используются):**
   - `windows-app-ai-workloads` (20 пакетов `WindowsWorkload.*` — локальные ИИ-модели OCR, super-res, суммаризации; *самый тяжёлый бесполезный груз на современных билдах Win11*).
   - `windows-app-copilot-plus-pc` (5 пакетов `MicrosoftWindows.Voiess/Speion/Livtop/InpApp/Filons` для NPU).
   - `windows-app-copilot`, `windows-app-client-aix`, `windows-app-client-copilot`, `windows-app-office-actions-server`, `windows-app-ai-manager`, `windows-app-writing-assistant`, `windows-app-edge-game-assist`.
   - Опциональный компонент `Recall` (`feature-recall`).
   - *Учти:* у системных AI-пакетов стоит `CanBeReinstalled = false` (но обычным пользователям они не нужны; исключение — OCR в Snipping Tool, см. Уровень 3).
4. **Безопасный consumer bloatware (0 влияния на ядро Windows):**
   - `Clipchamp` (`Clipchamp.Clipchamp`), `Bing Search`, `Microsoft News`, `MSN Weather`, `Solitaire Collection`, `Power Automate`, `Feedback Hub`, `Get Help`, `Tips` (`Microsoft.Getstarted`), `3D Viewer`, `Mixed Reality Portal`, `Paint 3D`, `Cortana`, `Skype` (закрыт в мае 2025), `Maps` (удалён из Store в июле 2025), `People`, `Microsoft Family Safety`, `To Do`, `Movies & TV`, `Mail and Calendar` (если не используется).
   - **`Widgets` (`MicrosoftWindows.Client.WebExperience`)** — заметно экономит RAM (постоянные фоновые процессы `Widgets.exe` / `WidgetService.exe` + WebView2). Требует перезапуска Explorer.
   - **`OneDrive`** — экономит RAM, фоновый дисковый и сетевой I/O (удалять через выделенный скрипт с сохранением `%USERPROFILE%\OneDrive` и динамическим поиском CLSID в `SyncRootManager`!).
   - **`Microsoft Teams`** (`MSTeams`), **`Outlook for Windows`** (`Microsoft.OutlookForWindows`), **`MS 365 Copilot / Office Hub`** (`Microsoft.MicrosoftOfficeHub` — *проверяй манифест на `copilotapp_proxy.exe`!*), **`OneNote`** — если не используются.
5. **Устаревшие Capabilities (если не нужны):**
   - `Browser.InternetExplorer`, `App.StepsRecorder`, `App.Support.QuickAssist`, `Media.WindowsMediaPlayer`, `Microsoft.Windows.WordPad`, `Microsoft.Windows.PowerShell.ISE`, `OpenSSH.Server` (держим `OpenSSH.Client`, если пользуешься git/ssh!).
6. **Опциональные компоненты (если не нужны):**
   - `Microsoft-Windows-Subsystem-Linux`, `Microsoft-Hyper-V-All`, `Microsoft-Hyper-V-Hypervisor`, `Containers-DisposableClientVM`, `NetFx3` (выключать только если не нужны Docker/WSL2/VM/старые программы).

#### B. Снижение фоновой нагрузки (службы, планировщик, политики)
1. **Службы → `Disabled`:**
   - `DiagTrack` (*Connected User Experiences and Telemetry*) — главный источник фоновой телеметрии, CPU/IO/сети *(оговорка: может повлиять на трекинг достижений Xbox)*.
   - `WSAIFabricSvc` (*Windows AI Fabric Service*) — фоновая служба AI в Win11.
   - `Fax`, `WMPNetworkSvc` — устаревшие неиспользуемые службы.
2. **Безопасные задачи планировщика (`Off`):**
   - `Application Experience`: `Microsoft Compatibility Appraiser`, `ProgramDataUpdater`, `MareBackup`, `StartupAppTask` *(Appraiser особенно известен резкими скачками CPU/диска!)*.
   - `Customer Experience Improvement Program`: `Consolidator`, `UsbCeip`.
   - `DiskDiagnostic\Microsoft-Windows-DiskDiagnosticDataCollector`.
   - `Feedback\Siuf`: `DmClient`, `DmClientOnScenarioDownload`.
   - `Windows Error Reporting\QueueReporting`.
   - `PI\Sqm-Tasks`.
   - `Maps\MapsUpdateTask`.
   - `Shell\FamilySafetyMonitor`.
   - `Power Efficiency Diagnostics\AnalyzeSystem`.
   - `WindowsAI`: `RecallConfiguration`, `RecallPipeline`.
   - `Office\Office Actions Server`.
3. **Политики рекламы, автоустановки bloatware и облачного мусора (экономит диск, сеть и предотвращает возвращение мусора):**
   - Весь блок `Content Delivery & Advertising` (11 настроек: `ContentDeliveryAllowed`, `SubscribedContentEnabled`, `OemPreInstalledAppsEnabled`, `PreInstalledAppsEnabled`, `SilentInstalledAppsEnabled`, `SoftLandingEnabled`, `DisableGetStarted` и др.).
   - `Diagnostics & Feedback`: `privacy-diagnostics` (`AllowTelemetry`), `privacy-tailored-experiences`, `privacy-feedback-frequency`, `privacy-improve-inking-typing`.
   - `Search permissions`: `privacy-search-highlights`, `privacy-search-store-suggestions`, `privacy-search-msa-cloud`, `privacy-search-aad-cloud`, `privacy-allow-cortana`, а также `start-disable-bing-search-results` (убирает веб-запросы и WebView2-подгрузку из поиска Пуска).
   - **Весь блок `Windows AI` (кроме `systemAIModels`, см. Уровень 3):** Copilot, Recall, Click to Do, Settings Agent, Agent Connectors/Workspaces, Copilot Runtime/Hardware Key/Nudges, AI-функции Paint и Notepad.
   - **Весь блок `Microsoft Edge AI` (12 политик)** и **`Microsoft Office AI` (6 политик)** — не вызывают ошибок в ОС, полностью убирают AI-фоновый трафик.
   - `Update`: **`Delivery Optimization` = `Disabled`** (останавливает P2P-раздачу обновлений в фоне), **`Driver Co-Installers` = `Off`** (предотвращает автоустановку вендорского софта вроде Razer Synapse при подключении устройств!), **`Automatic Restart After Updates` = `Off`**, **`Get the latest updates as soon as they're available` = `Off`**, **`Auto Update Microsoft Store Apps` = `Off`** (по желанию).
   - `Notifications` → `Additional Settings`: все 4 настройки подсказок (`Welcome experience`, `ScoobeSystemSettingEnabled`, `Tips and suggestions`, `SystemPaneSuggestionsEnabled`).
   - `Sound`: `sound-voice-activation` (`AgentActivationEnabled`), `sound-narrator-audio-ducking`, `sound-accessibility-activation/warnings`.

#### C. Ускорение отклика UI и игрового конвейера (без побочек)
- `gaming-game-mode` = `On` (по умолчанию вкл).
- `gaming-xbox-game-dvr` = `Off` (экономит GPU/VRAM/CPU кодировщика, обязательно отключать при удалении Game Bar!).
- `gaming-game-bar-controller` = `Off`, `gaming-game-bar-tips` = `Off`.
- `gaming-performance-autostart-delay` (`StartupDelayInMSec`) = `0` (мгновенный старт автозагрузки вместо паузы 10с).
- `gaming-performance-explorer-menu-show-delay` (`MenuShowDelay`) = `0` (вместо 400мс).
- `gaming-performance-mouse-hover-time` (`MouseHoverTime`) = `1` (опционально, вместо 400мс).
- `power-throttling` (`PowerThrottlingOff`) = `1` (отключает троттлинг фоновых процессов, особенно заметно при стриминге/компиляции на десктопе; на ноутбуках чуть выше расход батареи).
- `gaming-system-responsiveness` = `10` (вместо `20`; Winhance *правильно* НЕ ставит `0`, чтобы не душить звук и критические потоки!).
- `gaming-cpu-priority` = `6` и `gaming-scheduling-category` = `High` (в ветке `Multimedia\SystemProfile\Tasks\Games`).
- `gaming-gpu-scheduling` (`HwSchMode`) = `On` (для современных GPU).
- `gaming-directx-flip-model` (Optimizations for windowed games) = `On`.
- **Визуальные эффекты** (ощутимо ускоряют интерфейс, особенно на iGPU и слабых ПК): `theme-transparency` = `Off`, `theme-signin-acrylic-blur` = `Off`, `ui-effects`, `window-animation`, `taskbar-animations`, `menu-animation`, `fade-tooltip`, `fade-menu-items`, `window-shadows`, `combo-box-animation`, `smooth-scroll-listboxes`, `drop-shadows` → `Off`. *(При этом **оставить `On`**: `font-smoothing`, `show-thumbnails`, `drag-full-windows` — иначе текст и работа с окнами станут неприятными.)*
- `explorer-customization-prelaunch` = `Off` (новое в Win11 24H2/25H2 — отключает предзагрузку проводника в фоне, экономит RAM).
- `usb-selective-suspend` = `Disabled` и `pci-link-state-power-management` = `Off` (на десктопах устраняет микролаги и «засыпание» USB-девайсов/NVMe; на ноутбуках лучше оставить баланс).

---

### Уровень 2 — Безопасно, но с конкретными условиями (проверять железо/сценарий!)

| Настройка / компонент | Что даёт | Условие безопасности |
| :--- | :--- | :--- |
| `SysMain` (`gaming-sysmain-service`) | Экономит RAM и фоновые записи на диск | **Только на SSD!** На HDD отключение резко замедляет запуск программ. |
| `Prefetch` (`gaming-performance-prefetch`) | Чуть меньше I/O | На SSD выигрыш минимален; в некоторых случаях программы стартуют медленнее. |
| `WSearch` (`gaming-windows-search-service`) | Снижает фоновую нагрузку CPU/диска от индексатора | Ставить **`Manual`**, **не** `Disabled`! `Disabled` ломает поиск Outlook и резко тормозит поиск в Пуске/Проводнике. |
| `PcaSvc`, `MapsBroker`, `StorSvc` | Меньше фоновых служб в покое | Ставить **`Manual`**, **не** `Disabled`! (`StorSvc = Disabled` ломает раздел «Хранилище», Storage Sense и съёмные диски!) |
| `Spooler` (`Print Spooler`) | Экономит RAM + закрывает вектор атак | `Disabled` **только если принтер не используется**. |
| `Microsoft Edge` (мягкое удаление) | Освобождает сотни МБ и автозагрузку Edge | Оставлять **`EdgeUpdate`, `EdgeWebView` и `EdgeCore`**, останавливать `edgeupdate`/`edgeupdatem` перед удалением, настроить IFEO-редирект `microsoft-edge:` (`ie_to_edge_stub.exe`). |
| `Xbox Game Bar` (`Microsoft.XboxGamingOverlay`) | Убирает фоновый оверлей | **Проверять `HKLM\SYSTEM\CurrentControlSet\Services\amd3dvcacheSvc`!** На AMD Ryzen X3D Game Bar нужен драйверу чипсета для парковки игр на V-Cache ядрах! Плюс обязательно отключать `GameDVR` и редиректить `ms-gamebar:`/`ms-gamebarservices:` на `systray.exe`. |
| `Windows Advanced Settings` (`Microsoft.Windows.DevHome`) | Удаляет пакет Dev Home | В Win11 25H2 этот пакет обслуживает страницу `System > Advanced` (`sudo`, длинные пути, Dev Drive, Git). |
| `gaming-performance-search-webview2` | Убирает процессы WebView2 внутри `SearchHost.exe` | Использует **недокументированный флаг** `FeatureManagement\Overrides\8\1694661260` — может перестать работать после обновления Windows. |
| `power-plan-selection` = Winhance/Balanced | Стабильные частоты и задержки | На ноутбуках и современных CPU **осторожно с `Minimum processor state = 100%`** (в Winhance это `REC`, но вызывает постоянный нагрев, шум и жор батареи в простое). |
| `updates-policy-mode` = `Security Updates Only` | Убирает крупные feature-апдейты и навязчивые перезагрузки | `AUOptions=2`, `DeferFeatureUpdates=1` (365 дн.), `DeferQualityUpdates=1` (7 дн.) — безопасно и не ломает Store. |
| `explorer-ntfs-8dot3-names` | Меньше метаданных NTFS при массовом создании файлов | `DEF=REC="Per Volume"`. Отключать стоит только на томах с миллионами мелких файлов, старые 16-бит/DOS программы требуют 8.3. |
| `gaming-disable-mpo` / `mpo-min-fps` | Убирает мерцания/чёрные экраны/статтеры в браузере и Discord | Применять **только при наличии проблемы**, не вслепую (по умолчанию лучше `On`). |
| `gaming-disable-all-overlays` | Принудительная программная композиция | **Не трогать:** ломает оверлеи **Steam, Discord и RTSS**. |
| `gaming-fullscreen-optimizations` | Возвращает классический exclusive fullscreen | Оставлять `On` для современных игр; выключать только для старых проблемных игр. |

---

### Уровень 3 — Компромисс (выигрыш есть, но ломает функции или безопасность)

- **`gaming-virtualization-based-security` (VBS) и `gaming-memory-integrity` (HVCI):** реально дают **+5–15% FPS** в CPU-ограниченных играх, но **снижают защиту ядра**. Давать пользователю как опцию с явным предупреждением, а не включать молча.
- **`gaming-background-apps` = `Force Deny`:** экономит RAM/CPU, но *сам Winhance предупреждает*, что это убирает переключатель из Параметров и **ломает фоновые уведомления Teams, Zoom, WhatsApp**.
- **`privacy-deny-system-ai-models`:** Winhance ставит `REC="Off"`, но в его же описании указано, что это **ломает извлечение текста (OCR) в Snipping Tool** (*Extract text, Copy all text, Copy as table*).
- **`CDPSvc` / `CDPUserSvc` (`Manual` или `Disabled`):** предупреждение Winhance — может **сломать Ночной свет (Night Light)**, Phone Link, Nearby Sharing и синхронизацию буфера обмена!
- **`security-automatic-maintenance` = `Off`:** убирает фоновые пики, но останавливает авто-TRIM, фоновую диагностику и быстрое сканирование Defender по расписанию.
- **`gaming-storage-sense` = `Off`:** Winhance рекомендует `Off`, но для **облегчения веса диска** лучше наоборот включить `Storage Sense` с безопасной настройкой (временные файлы + Корзина 30 дней, Downloads = Never).
- **`gaming-task-autochk-proxy`:** само описание Winhance советует *«Consider keeping enabled for disk health monitoring»* (хотя флаг `REC="Off"`).
- **`security-bitlocker-auto-encryption` = `Off`:** полезно для защиты от внезапного шифрования диска при чистой установке (не расшифровывает уже зашифрованные диски), не влияет на FPS.
- **`updates-policy-mode` = `Disabled`:** категорически **не рекомендуется** — дыры безопасности и **поломка установок из Microsoft Store**.
- **`windows-app-edge-webview` (WebView2 + EdgeUpdate):** ломает Widgets, Copilot, часть системных диалогов и сторонние десктоп-приложения (Teams, Discord-модули и т. д.).

---

### Уровень 4 — НЕ трогать (минимальный выигрыш, высокий риск поломки Windows)

- **`TabletInputService` / `TextInputManagementService`** (`gaming-touch-keyboard-service`): **критический риск** — на Win11 отключение ломает **ввод текста в Пуске и Поиске Windows**, панель эмодзи (`Win+.`), историю буфера обмена (`Win+V`), голосовой ввод, IME и **создание учётной записи в OOBE**!
- **`Microsoft.DesktopAppInstaller` (`windows-app-app-installer`):** ломает `winget` и установку MSIX/AppX-пакетов.
- **`Microsoft.WindowsStore` (`windows-app-store`):** ломает магазин и обновления встроенных приложений.
- **`TermService` (`Disabled`):** мгновенно обрывает активные сессии RDP.
- **`XblAuthManager` (`Disabled`):** ломает игры из Xbox Game Pass и Microsoft Store.
- **`TapiSrv` (`Disabled`):** ломает аудио-релей Phone Link, модемы, факс, софтфоны (3CX, Cisco Jabber).
- **`SharedAccess` (`Disabled`):** ломает мобильный хот-спот и ICS.
- **`NetworkThrottlingIndex = -1` (отключение):** сам Winhance *правильно* оставляет дефолтные `10` пакетов/мс — полное отключение может ухудшать DPC latency!
- **`Nagle's Algorithm` (`Off`):** для общей работы оставлять `On`; отключать только точечно для онлайн-игр.
- **`SvchostSplitThresholdInKB`:** на ПК с 16–32 ГБ RAM объединение служб экономит копейки памяти, но один сбой внутри `svchost` роняет сразу группу служб.
- **`ServicesPipeTimeout = 30000` вместо `60000`:** влияет только на время ожидания *зависшей* службы при загрузке.
- **`security-uac-level` / `security-smart-app-control`:** отключение не ускоряет ОС заметно, но резко снижает безопасность.

---

## 3. Критические грабли Windows из исходников (для твоей программы)

1. **Последовательность удаления AppX ([BloatRemovalScriptGenerator.cs](https://github.com/memstechtips/Winhance/blob/main/src/Winhance.Core/Features/SoftwareApps/Utilities/BloatRemovalScriptGenerator.cs#L251-L253)):** сначала `Remove-AppxProvisionedPackage -Online`, затем `Remove-AppxPackage -AllUsers` (иначе на Win10 ошибка `0x80070002`).
2. **Параллельное удаление через PowerShell RunspacePool** (до 10 потоков для AppX, до 5 для Capabilities) с fallback на последовательный цикл — в разы ускоряет очистку.
3. **Заглушка протоколов Game Bar:** редирект `ms-gamebar` и `ms-gamebarservices` на `C:\Windows\System32\systray.exe` + `NoOpenWith` — иначе после удаления Game Bar игры спамят окном Store.
4. **Teams:** перед удалением принудительно завершать `*teams*`, иначе удаление зависает на минуты.
5. **Edge ([EdgeRemovalScript.cs](https://github.com/memstechtips/Winhance/blob/main/src/Winhance.Core/Features/SoftwareApps/Models/EdgeRemovalScript.cs)):** останавливать `edgeupdate`/`edgeupdatem` до удаления; в офлайн-образе брать владение через `takeown` + `icacls` (файлы принадлежат `TrustedInstaller`); для `microsoft-edge:` использовать `ie_to_edge_stub.exe` + `OpenWebSearch.cmd`.
6. **OneDrive ([OneDriveRemovalScript.cs](https://github.com/memstechtips/Winhance/blob/main/src/Winhance.Core/Features/SoftwareApps/Models/OneDriveRemovalScript.cs)):** общий мьютекс `Global\WinhanceOneDriveRemoval` (конфликт с `PhotosRemovalScript`), сохранение пользовательских файлов, **запрет** запуска `HKCU UninstallString` из-под `SYSTEM`, очередь удаления занятых файлов через `MoveFileEx(..., MOVEFILE_DELAY_UNTIL_REBOOT = 4)`.
7. **Photos ([PhotosRemovalScript.cs](https://github.com/memstechtips/Winhance/blob/main/src/Winhance.Core/Features/SoftwareApps/Models/PhotosRemovalScript.cs)):** `Microsoft.OneDrive.Photos` имеет пер-юзерный деинсталлятор в `%LOCALAPPDATA%` — Winhance запускает его через временную задачу планировщика с `LogonType Interactive -RunLevel Limited`, предварительно проверяя Authenticode-подпись `CN=Microsoft Corporation` и regex версии.
8. **Copilot ([CopilotRemovalScript.cs](https://github.com/memstechtips/Winhance/blob/main/src/Winhance.Core/Features/SoftwareApps/Models/CopilotRemovalScript.cs)):** `Microsoft.MicrosoftOfficeHub` может быть обёрткой над `copilotapp_proxy.exe`; код выхода `60` от `copilot_setup.exe` означает блокировку Chromium singleton (обновляется Edge/WebView2) — нужен цикл повторов до 120 сек с перечитыванием `DisplayVersion`.
9. **Взаимосвязь Настройки ↔ Пуск:** выключение `start-recommended-section` (в `Win11 Home` лишь очищает секцию, скрывает только на `Pro+`!) также убирает Windows Spotlight с экрана блокировки и рекомендации в Параметрах.
10. **Windows Spotlight:** Windows не даёт приложениям программно *включить* Spotlight обратно (только через UI Параметров) — отключение в одну сторону.

---

## 4. Рекомендуемая архитектура для твоей собственной программы

- **Декларативный формат каталога** (JSON/YAML/C#-рекорды): `id`, `category`, `targets[]` (реестр / битовый флаг / список / служба / задача / `powercfg` / скрипт), `defaultWin10`, `defaultWin11`, `recommended`, `riskTier` (`Safe` / `Conditional` / `Tradeoff` / `Dangerous`), `minBuild/maxBuild`, `hardwareCheck` (`Battery`, `SSD/HDD`, `amd3dvcacheSvc`, `HyperV`), `dependencies[]`, `warnings[]`.
- **Обязательная проверка `Current State`** до и после применения + автосоздание точки восстановления системы + экспорт/импорт профиля + **режим Undo / Rollback** (хранить снимок предыдущих значений, а не полагаться только на «дефолты Windows»).
- **Стек:** если нужен нативный лёгкий `.exe` без рантайма — C# (.NET NativeAOT или self-contained WPF/WinUI 3) либо Rust + Tauri/egui; PowerShell запускать только для специфичных задач (`Appx`, `DISM`, `Get-WindowsCapability`) с явным таймаутом и логированием.

---

## Приложение А. Полный перечень удаляемых компонентов Windows (75 шт.) и внешнего ПО (470 шт.)

### A.1. Windows Apps (58 шт.)

| # | Группа | Название | ID | Пакеты AppX / идентификатор | Флаги |
| :-: | :--- | :--- | :--- | :--- | :--- |
| 1 | 3D/Mixed Reality | 3D Viewer | `windows-app-3d-viewer` | `Microsoft.Microsoft3DViewer` | — |
| 2 | 3D/Mixed Reality | Mixed Reality Portal | `windows-app-mixed-reality-portal` | `Microsoft.MixedReality.Portal` | — |
| 3 | Bing/Search | Bing Search | `windows-app-bing-search` | `Microsoft.BingSearch` | — |
| 4 | Bing/Search | Microsoft News | `windows-app-microsoft-news` | `Microsoft.BingNews` | — |
| 5 | Bing/Search | MSN Weather | `windows-app-msn-weather` | `Microsoft.BingWeather` | — |
| 6 | Camera/Media | Camera | `windows-app-camera` | `Microsoft.WindowsCamera` | — |
| 7 | Camera/Media | Clipchamp | `windows-app-clipchamp` | `Clipchamp.Clipchamp` | — |
| 8 | System Utilities | Alarms & Clock | `windows-app-alarms-clock` | `Microsoft.WindowsAlarms` | — |
| 9 | System Utilities | Cortana | `windows-app-cortana` | `Microsoft.549981C3F5F10` | Непереустанавливаемо |
| 10 | System Utilities | Get Help | `windows-app-get-help` | `Microsoft.GetHelp` | — |
| 11 | System Utilities | Calculator | `windows-app-calculator` | `Microsoft.WindowsCalculator` | — |
| 12 | Development | Windows Advanced Settings | `windows-app-dev-home` | `Microsoft.Windows.DevHome` | — |
| 13 | Communication | Microsoft Family Safety | `windows-app-family-safety` | `MicrosoftCorporationII.MicrosoftFamily` | — |
| 14 | Communication | Mail and Calendar | `windows-app-mail-calendar` | `microsoft.windowscommunicationsapps` | — |
| 15 | Communication | Skype | `windows-app-skype` | `Microsoft.SkypeApp` | Непереустанавливаемо |
| 16 | Communication | Microsoft Teams | `windows-app-teams` | `MSTeams` | — |
| 17 | System Tools | Feedback Hub | `windows-app-feedback-hub` | `Microsoft.WindowsFeedbackHub` | — |
| 18 | System Tools | Maps | `windows-app-maps` | `Microsoft.WindowsMaps` | Непереустанавливаемо |
| 19 | System Tools | Terminal | `windows-app-terminal` | `Microsoft.WindowsTerminal` | — |
| 20 | Office | MS 365 Copilot (Office Hub) | `windows-app-office-hub` | `Microsoft.MicrosoftOfficeHub` | — |
| 21 | Office | Outlook for Windows | `windows-app-outlook` | `Microsoft.OutlookForWindows` | — |
| 22 | Graphics | Paint 3D | `windows-app-paint-3d` | `Microsoft.MSPaint` | Непереустанавливаемо |
| 23 | Graphics | Paint | `windows-app-paint` | `Microsoft.Paint` | — |
| 24 | Graphics | Photos | `windows-app-photos` | `Microsoft.Windows.Photos, Microsoft.OneDrive.Photos` | — |
| 25 | Graphics | Snipping Tool | `windows-app-snipping-tool` | `Microsoft.ScreenSketch` | — |
| 26 | Social | People | `windows-app-people` | `Microsoft.People` | Непереустанавливаемо |
| 27 | Automation | Power Automate | `windows-app-power-automate` | `Microsoft.PowerAutomateDesktop` | — |
| 28 | Support | Quick Assist | `windows-app-quick-assist` | `MicrosoftCorporationII.QuickAssist` | — |
| 29 | Games | Solitaire Collection | `windows-app-solitaire` | `Microsoft.MicrosoftSolitaireCollection` | — |
| 30 | Games | Xbox | `windows-app-xbox` | `Microsoft.GamingApp, Microsoft.XboxApp` | — |
| 31 | Games | Xbox Identity Provider | `windows-app-xbox-identity-provider` | `Microsoft.XboxIdentityProvider` | — |
| 32 | Games | Xbox Game Bar Plugin | `windows-app-xbox-game-bar-plugin` | `Microsoft.XboxGameOverlay` | Непереустанавливаемо |
| 33 | Games | Xbox Live In-Game Experience | `windows-app-xbox-live-ingame` | `Microsoft.Xbox.TCUI` | — |
| 34 | Games | Xbox Game Bar | `windows-app-xbox-game-bar` | `Microsoft.XboxGamingOverlay` | ⚠️ Проверка `amd3dvcacheSvc` |
| 35 | Store | Microsoft Store | `windows-app-store` | `Microsoft.WindowsStore` | — |
| 36 | Media | Media Player | `windows-app-media-player` | `Microsoft.ZuneMusic` | — |
| 37 | Media | Movies & TV | `windows-app-movies-tv` | `Microsoft.ZuneVideo` | — |
| 38 | Media | Sound Recorder | `windows-app-sound-recorder` | `Microsoft.WindowsSoundRecorder` | — |
| 39 | Productivity | Sticky Notes | `windows-app-sticky-notes` | `Microsoft.MicrosoftStickyNotes` | — |
| 40 | Productivity | Tips | `windows-app-tips` | `Microsoft.Getstarted` | Непереустанавливаемо |
| 41 | Productivity | To Do: Lists, Tasks & Reminders | `windows-app-todo` | `Microsoft.Todos` | — |
| 42 | Productivity | Notepad | `windows-app-notepad` | `Microsoft.WindowsNotepad` | — |
| 43 | Phone | Phone Link | `windows-app-phone-link` | `Microsoft.YourPhone` | — |
| 44 | AI | Copilot | `windows-app-copilot` | `Microsoft.Copilot, Microsoft.Windows.Ai.Copilot.Provider, Microsoft.Copilot_8wekyb3d8bbwe` | — |
| 45 | AI | Windows AI Experience | `windows-app-client-aix` | `MicrosoftWindows.Client.AIX` | Непереустанавливаемо |
| 46 | AI | Windows Copilot Client | `windows-app-client-copilot` | `MicrosoftWindows.Client.CoPilot` | Непереустанавливаемо |
| 47 | AI | Microsoft Edge Game Assist | `windows-app-edge-game-assist` | `Microsoft.Edge.GameAssist` | Непереустанавливаемо |
| 48 | AI | Office Actions Server | `windows-app-office-actions-server` | `Microsoft.Office.ActionsServer` | Непереустанавливаемо |
| 49 | AI | AI Manager | `windows-app-ai-manager` | `aimgr` | Непереустанавливаемо |
| 50 | AI | Writing Assistant | `windows-app-writing-assistant` | `Microsoft.WritingAssistant` | Непереустанавливаемо |
| 51 | AI | AI Workload Packages | `windows-app-ai-workloads` | `WindowsWorkload.OnnxRuntimeGenAI, WindowsWorkload.SemanticTextSimilarity, WindowsWorkload.ImageSearch, WindowsWorkloa...` | Непереустанавливаемо |
| 52 | AI | Copilot+ PC AI Packages | `windows-app-copilot-plus-pc` | `MicrosoftWindows.Voiess, MicrosoftWindows.Speion, MicrosoftWindows.Livtop, MicrosoftWindows.InpApp, MicrosoftWindows....` | Непереустанавливаемо |
| 53 | Browsers | Microsoft Edge | `windows-app-edge` | `Microsoft.MicrosoftEdge.Stable` | ⚠️ Риск нестабильности; Выделенный скрипт |
| 54 | Browsers | Microsoft Edge WebView2 and EdgeUpdate | `windows-app-edge-webview` | `Desktop: Microsoft Edge WebView2 Runtime` | ⚠️ Риск нестабильности; Выделенный скрипт; AlsoRemoves: `windows-app-edge` |
| 55 | System | App Installer | `windows-app-app-installer` | `Microsoft.DesktopAppInstaller` | ⚠️ Риск нестабильности |
| 56 | System | OneDrive | `windows-app-onedrive` | `Microsoft.OneDriveSync, Microsoft.OneDrive.Photos` | Выделенный скрипт |
| 57 | System | Widgets | `windows-app-widgets` | `MicrosoftWindows.Client.WebExperience` | Перезапуск Explorer |
| 58 | Office | OneNote | `windows-app-onenote` | `Microsoft.Office.OneNote` | — |

### A.2. Legacy Capabilities (10 шт.)

| # | Группа | Название | ID | CapabilityName | Флаги |
| :-: | :--- | :--- | :--- | :--- | :--- |
| 1 | Browser | Internet Explorer | `capability-internet-explorer` | `Browser.InternetExplorer` | Непереустанавливаемо |
| 2 | Development | PowerShell ISE | `capability-powershell-ise` | `Microsoft.Windows.PowerShell.ISE` | — |
| 3 | System | Quick Assist (Legacy) | `capability-quick-assist` | `App.Support.QuickAssist` | Непереустанавливаемо |
| 4 | Utilities | Steps Recorder | `capability-steps-recorder` | `App.StepsRecorder` | — |
| 5 | Media | Windows Media Player | `capability-windows-media-player` | `Media.WindowsMediaPlayer` | — |
| 6 | Productivity | WordPad | `capability-wordpad` | `Microsoft.Windows.WordPad` | Непереустанавливаемо |
| 7 | Productivity | Notepad (Legacy) | `capability-notepad` | `Microsoft.Windows.Notepad` | Непереустанавливаемо |
| 8 | Graphics | Paint (Legacy) | `capability-paint-legacy` | `Microsoft.Windows.MSPaint` | Непереустанавливаемо |
| 9 | Networking | OpenSSH Client | `capability-openssh-client` | `OpenSSH.Client` | — |
| 10 | Networking | OpenSSH Server | `capability-openssh-server` | `OpenSSH.Server` | — |

### A.3. Optional Features (7 шт.)

| # | Группа | Название | ID | OptionalFeatureName | Перезагрузка |
| :-: | :--- | :--- | :--- | :--- | :-: |
| 1 | Development | Subsystem for Linux | `feature-wsl` | `Microsoft-Windows-Subsystem-Linux` | Да |
| 2 | Virtualization | Windows Hypervisor Platform | `feature-hyperv-platform` | `Microsoft-Hyper-V-Hypervisor` | Да |
| 3 | Virtualization | Hyper-V | `feature-hyperv` | `Microsoft-Hyper-V-All` | Да |
| 4 | Virtualization | Hyper-V Management Tools | `feature-hyperv-tools` | `Microsoft-Hyper-V-Tools-All` | Нет |
| 5 | Development | .NET Framework 3.5 | `feature-dotnet35` | `NetFx3` | Да |
| 6 | Security | Windows Sandbox | `feature-windows-sandbox` | `Containers-DisposableClientVM` | Да |
| 7 | System | Recall | `feature-recall` | `Recall` | Нет |

### A.4. Категории внешнего ПО (470 программ, установка через WinGet)

| Категория | Кол-во программ |
| :--- | :-: |
| Browsers | 44 |
| Compression | 9 |
| CustomizationUtilities | 30 |
| DevelopmentApps | 27 |
| DocumentViewers | 34 |
| FileDiskManagement | 34 |
| Gaming | 21 |
| Imaging | 33 |
| MessagingEmailCalendar | 25 |
| Multimedia | 73 |
| OnlineStorageBackup | 13 |
| OpticalDiscTools | 7 |
| OtherUtilities | 35 |
| PrivacySecurity | 14 |
| RemoteAccess | 25 |
| RuntimesAndDependencies | 46 |

---

## Приложение Б. Полная машинно-извлечённая карта всех 552 настроек (v26.12.20)

Легенда флагов: `SUBJ` — субъективное предпочтение; `ADV` — требует `requiresAdvancedUnlock`; `BUILD[...]` — ограничение по билдам Windows; `HW[...]` — проверка железа; `WARN` — есть предупреждение UI; `DIFF_W10` — отличается на Windows 10 и 11; `LINK` — влияет на другие настройки; `CODE` — выполняет скрипт / `.reg` / доп. действие; `PARENT:...` — вложенная настройка.

### WindowsTheme (14)

#### Theme mode (5)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Choose your mode | `theme-mode-windows` | Selection | SUBJ DIFF_W10 LINK | DEF: Light Mode / REC: Dark Mode | `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize [AppsUseLightTheme, SystemUsesLightTheme]` |
| Apps Use Light Theme | `theme-mode-apps` | Toggle | SUBJ PARENT:theme-mode-windows | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize [AppsUseLightTheme]` |
| Windows Uses Light Theme | `theme-mode-system` | Toggle | SUBJ DIFF_W10 PARENT:theme-mode-windows | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize [SystemUsesLightTheme]` |
| Show accent color on Start and taskbar | `theme-accent-color-start-taskbar` | Toggle | SUBJ | DEF: Off / REC: — | `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize [ColorPrevalence]` |
| Show accent color on title bars and window borders | `theme-accent-color-title-bars` | Toggle | SUBJ | DEF: Off / REC: — | `HKCU\Software\Microsoft\Windows\DWM [ColorPrevalence]` |

#### Transparency (2)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Transparency effects | `theme-transparency` | Toggle | SUBJ | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize [EnableTransparency]` |
| Sign-in screen acrylic blur | `theme-signin-acrylic-blur` | Toggle | SUBJ LINK | DEF: On / REC: Off | `HKLM\SOFTWARE\Policies\Microsoft\Windows\System [DisableAcrylicBackgroundOnLogon]` |

#### Background (7)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Desktop background | `theme-wallpaper` | Selection | SUBJ WARN | DEF: Picture / REC: — | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Wallpapers; HKCU\Control Panel\Desktop; HKCU\Software\Microsoft\Windows\CurrentVersion\DesktopSpotlight\Settings [BackgroundType, WallPaper, EnabledState]` |
| Choose a photo | `theme-wallpaper-picture` | KeyedSelection | SUBJ PARENT:theme-wallpaper | DEF: — / REC: — | `HKCU\Control Panel\Desktop; HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Wallpapers [WallPaper, TranscodedImageCount, TranscodedImageCache, TranscodedImageCache_000, CurrentWallpaperPath, BackgroundType, Ba...` |
| Fit | `theme-wallpaper-fit` | Selection | SUBJ PARENT:theme-wallpaper | DEF: Fill / REC: — | `HKCU\Control Panel\Desktop [WallpaperStyle, TileWallpaper]` |
| Choose your background color | `theme-wallpaper-color` | KeyedSelection | SUBJ PARENT:theme-wallpaper | DEF: — / REC: — | `HKCU\Control Panel\Colors; HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Wallpapers [Background, BackgroundType, Value]` |
| Choose a picture album for a slideshow | `theme-wallpaper-album` | TextBox | SUBJ CODE PARENT:theme-wallpaper | DEF: — / REC: — | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Wallpapers [album, BackgroundType, SlideshowDirectoryPath1]` |
| Change picture every | `theme-wallpaper-interval` | Selection | SUBJ PARENT:theme-wallpaper | DEF: 30 minutes / REC: — | `HKCU\Control Panel\Personalization\Desktop Slideshow [Interval]` |
| Shuffle the picture order | `theme-wallpaper-shuffle` | Toggle | SUBJ PARENT:theme-wallpaper | DEF: Off / REC: — | `HKCU\Control Panel\Personalization\Desktop Slideshow [Shuffle]` |

### Explorer (85)

#### Desktop (9)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Show windows from all desktops on the taskbar | `explorer-taskbar-all-desktops` | Toggle | SUBJ BUILD[26300.0-*] | DEF: — / REC: — | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [VirtualDesktopTaskbarFilter]` |
| Show windows from all desktops in Alt+Tab | `explorer-alt-tab-all-desktops` | Toggle | SUBJ BUILD[26300.0-*] | DEF: — / REC: — | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [VirtualDesktopAltTabFilter]` |
| Shortcut Naming | `explorer-customization-shortcut-suffix` | Selection | SUBJ | DEF: Keep '- Shortcut' suffix / REC: Keep '- Shortcut' suffix | `HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer [link]` |
| Shortcut Arrow Icon | `explorer-customization-shortcut-arrow` | Selection | SUBJ CODE | DEF: Show arrow icon / REC: Remove arrow icon | `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\Shell Icons [29, Script]` |
| Show This PC on desktop | `explorer-customization-desktop-icon-this-pc` | Toggle | SUBJ | DEF: Off / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\NewStartPanel; HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\ClassicStartMenu [{20D04FE0-3AEA-1069-A2D8-08002B30309D}]` |
| Show Recycle Bin on desktop | `explorer-customization-desktop-icon-recycle-bin` | Toggle | SUBJ | DEF: On / REC: On | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\NewStartPanel; HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\ClassicStartMenu [{645FF040-5081-101B-9F08-00AA002F954E}]` |
| Show User's Files on desktop | `explorer-customization-desktop-icon-users-files` | Toggle | SUBJ | DEF: Off / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\NewStartPanel; HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\ClassicStartMenu [{59031A47-3F72-44A7-89C5-5595FE6B30EE}]` |
| Show Control Panel on desktop | `explorer-customization-desktop-icon-control-panel` | Toggle | SUBJ | DEF: Off / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\NewStartPanel; HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\ClassicStartMenu [{5399E694-6CE5-4D6C-8FCE-1D8870FDCBA0}]` |
| Show Network on desktop | `explorer-customization-desktop-icon-network` | Toggle | SUBJ | DEF: Off / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\NewStartPanel; HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\HideDesktopIcons\ClassicStartMenu [{F02C1A0D-BE21-4350-88B0-7367FC96EF3C}]` |

#### Devices and Peripherals (6)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Use Dynamic Lighting on my devices | `devices-dynamic-lighting-ambient` | Toggle | SUBJ BUILD[22000.0-*] | DEF: On / REC: Off | `HKCU\Software\Microsoft\Lighting [AmbientLightingEnabled]` |
| Compatible apps in the foreground always control lighting | `devices-dynamic-lighting-foreground-app` | Toggle | SUBJ BUILD[22000.0-*] | DEF: On / REC: Off | `HKCU\Software\Microsoft\Lighting [ControlledByForegroundApp]` |
| Automatic Default Printer Management | `devices-default-printer-management` | Toggle | SUBJ | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows NT\CurrentVersion\Windows [LegacyDefaultPrinterMode]` |
| Num Lock at startup | `devices-numlock-at-startup` | Toggle | SUBJ | DEF: Off / REC: — | `HKCU\Control Panel\Keyboard; HKU\.DEFAULT\Control Panel\Keyboard [InitialKeyboardIndicators]` |
| Autoplay | `explorer-autoplay` | Toggle | — | DEF: On / REC: On | `HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\AutoplayHandlers; HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\Explorer [DisableAutoplay, NoDriveTypeAutoRun]` |
| Nearby sharing | `devices-nearby-sharing` | Selection | SUBJ | DEF: Off / REC: — | `HKCU\Software\Microsoft\Windows\CurrentVersion\CDP; HKCU\Software\Microsoft\Windows\CurrentVersion\CDP\SettingsPage [NearShareChannelUserAuthzPolicy, CdpSessionUserAuthzPolicy, NearShareChannelUserAuthzPolicy]` |

#### Multitasking (9)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Snap windows | `explorer-snap-windows` | Toggle | SUBJ | DEF: On / REC: — | `HKCU\Control Panel\Desktop [WindowArrangementActive]` |
| Snap suggestions | `explorer-snap-suggestions` | Toggle | SUBJ PARENT:explorer-snap-windows | DEF: On / REC: — | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [SnapAssist]` |
| Snap layouts on the maximize button | `explorer-snap-layouts-maximize-button` | Toggle | SUBJ BUILD[22000.0-*] PARENT:explorer-snap-windows | DEF: On / REC: — | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [EnableSnapAssistFlyout]` |
| Snap layouts at the top of the screen | `explorer-snap-layouts-top-of-screen` | Toggle | SUBJ BUILD[22000.0-*] PARENT:explorer-snap-windows | DEF: On / REC: — | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [EnableSnapBar]` |
| Snapped windows in task switching | `explorer-snap-groups-in-switchers` | Toggle | SUBJ BUILD[22000.0-*] PARENT:explorer-snap-windows | DEF: On / REC: — | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [EnableTaskGroups]` |
| Snap without reaching the edge | `explorer-snap-without-edge` | Toggle | SUBJ BUILD[22000.0-*] PARENT:explorer-snap-windows | DEF: On / REC: — | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [DITest]` |
| Open apps maximized | `explorer-open-apps-maximized` | Toggle | SUBJ BUILD[26100.9711-26100.2147483647,26200.9711-26200.2147483647,26300.0-*] | DEF: Off / REC: — | `HKCU\Software\Microsoft\Accessibility [MaximizeWindowsByDefault]` |
| Title bar window shake | `explorer-title-bar-window-shake` | Toggle | SUBJ BUILD[22621.0-*] | DEF: Off / REC: — | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [DisallowShaking]` |
| Clipboard history | `explorer-clipboard-history` | Toggle | SUBJ LINK | DEF: Off / REC: — | `HKCU\Software\Microsoft\Clipboard [EnableClipboardHistory]` |

#### General (7)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Open File Explorer to | `explorer-customization-launch-to` | Selection | SUBJ | DEF: Home / REC: This PC | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [LaunchTo]` |
| Preload File Explorer | `explorer-customization-prelaunch` | Toggle | BUILD[26100.9445-26100.2147483647,26200.9445-26200.2147483647,26300.0-*] | DEF: On / REC: — | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced; HKLM\SOFTWARE\Policies\Microsoft\Windows\Explorer [ShouldPrelaunchFileExplorer, DisableFileExplorerPrelaunch]` |
| Browse folders | `explorer-customization-browse-folders` | Selection | SUBJ | DEF: Open each folder in the same window / REC: Open each folder in the same window | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\CabinetState [Settings]` |
| Click items as follows | `explorer-customization-click-items` | Selection | SUBJ | DEF: Double-click to open an item (single-click to select) / REC: Double-click to open an item (single-click to select) | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer [ShellState, IconUnderline]` |
| Show recently used files | `explorer-customization-show-recent-files` | Toggle | — | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer [ShowRecent, ShowRecommendations]` |
| Show frequently used folders | `explorer-customization-show-frequent-folders` | Toggle | — | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer [ShowFrequent]` |
| Show files from Office.com | `explorer-customization-show-office-files` | Toggle | BUILD[22000.0-*] | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer [ShowCloudFilesInQuickAccess]` |

#### Files and Folders (28)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Always show icons, never thumbnails | `explorer-customization-show-thumbnails` | Toggle | SUBJ | DEF: Off / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [IconsOnly]` |
| Always show menus | `explorer-customization-show-menus` | Toggle | SUBJ BUILD[0.0-21999.2147483647] | DEF: Off / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [AlwaysShowMenus]` |
| Decrease space between items (compact view) | `explorer-customization-item-space` | Toggle | SUBJ BUILD[22000.0-*] | DEF: Off / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [UseCompactMode]` |
| Display file icon on thumbnails | `explorer-customization-icon-thumbnails` | Toggle | SUBJ | DEF: On / REC: On | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [ShowTypeOverlay]` |
| Icon cache size | `explorer-customization-icon-cache-size` | Selection | SUBJ | DEF: Windows default / REC: Windows default | `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer [MaxCachedIcons]` |
| Automatic thumbnail cache cleanup | `explorer-customization-thumbnail-cache-cleanup` | Toggle | SUBJ | DEF: On / REC: On | `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\VolumeCaches\Thumbnail Cache; HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Explorer\VolumeCaches\Thumbnail Cache [Autorun]` |
| Folder view | `explorer-customization-folder-view` | Selection | SUBJ CODE | DEF: Automatic / REC: — | `HKCU\Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\Bags\AllFolders\Shell; HKCU\Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\Bags\AllFolders\Shell\{5C4F28B5-F869-4E84-8E60-F11DB97...` |
| Display file size information in folder tips | `explorer-customization-folder-tips` | Toggle | SUBJ | DEF: On / REC: On | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [FolderContentsInfoTip]` |
| Display the full path in the title bar | `explorer-customization-full-path` | Toggle | SUBJ | DEF: Off / REC: On | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\CabinetState [FullPath]` |
| Show hidden files, folders & drives | `explorer-customization-show-hidden-files` | Toggle | SUBJ | DEF: Off / REC: On | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [Hidden]` |
| Hide empty drives | `explorer-customization-hide-empty-drives` | Toggle | SUBJ | DEF: On / REC: On | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [HideDrivesWithNoMedia]` |
| Show file extensions | `explorer-customization-show-file-ext` | Toggle | SUBJ | DEF: Off / REC: On | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [HideFileExt]` |
| Show .lnk file extension | `explorer-customization-show-lnk-extension` | Toggle | SUBJ LINK | DEF: Off / REC: Off | `HKLM\SOFTWARE\Classes\lnkfile [NeverShowExt]` |
| Hide folder merge conflicts | `explorer-customization-hide-merge-conflicts` | Toggle | SUBJ | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [HideMergeConflicts]` |
| Show protected operating system files | `explorer-customization-hide-protected-files` | Toggle | SUBJ | DEF: Off / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [ShowSuperHidden]` |
| Launch folder windows in a separate process | `explorer-customization-separate-process` | Toggle | SUBJ | DEF: Off / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [SeparateProcess]` |
| Restore previous folder windows at logon | `explorer-customization-persist-browsers` | Toggle | SUBJ | DEF: Off / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [PersistBrowsers]` |
| Show drive letters | `explorer-customization-show-drive-letters` | Toggle | SUBJ | DEF: On / REC: On | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [ShowDriveLettersFirst]` |
| Show encrypted or compressed NTFS files in color | `explorer-customization-compressed-color` | Toggle | SUBJ | DEF: Off / REC: On | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [ShowEncryptCompressedColor]` |
| Show pop-up description for folder and desktop items | `explorer-customization-popup-descriptions` | Toggle | SUBJ | DEF: On / REC: On | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [ShowInfoTip]` |
| Show preview handlers in preview pane | `explorer-customization-preview-handlers` | Toggle | SUBJ | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [ShowPreviewHandlers]` |
| Show status bar | `explorer-customization-status-bar` | Toggle | SUBJ | DEF: On / REC: On | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [ShowStatusBar]` |
| Show sync provider notifications | `explorer-customization-disable-sync-provider-notifications` | Toggle | SUBJ | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [ShowSyncProviderNotifications]` |
| Use check boxes to select items | `explorer-customization-checkbox-select` | Toggle | SUBJ | DEF: Off / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [AutoCheckSelect]` |
| Use sharing wizard | `explorer-customization-sharing-wizard` | Toggle | SUBJ | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [SharingWizardOn]` |
| When typing into list view | `explorer-customization-typing-behavior` | Selection | SUBJ | DEF: Select the typed item in the view / REC: Select the typed item in the view | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [TypeAhead]` |
| Enable Long File Paths | `explorer-long-file-paths` | Toggle | SUBJ | DEF: Off / REC: On | `HKLM\SYSTEM\CurrentControlSet\Control\FileSystem [LongPathsEnabled]` |
| NTFS 8.3 Short File Names | `explorer-ntfs-8dot3-names` | Selection | SUBJ | DEF: Per Volume (Default) / REC: Per Volume (Default) | `HKLM\SYSTEM\CurrentControlSet\Control\FileSystem [NtfsDisable8dot3NameCreation]` |

#### File Associations (4)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Enable Windows Photo Viewer | `explorer-enable-photo-viewer` | Toggle | SUBJ CODE | DEF: Off / REC: Off | `HKCU\Software\Classes\.bmp [(Default), .reg file]` |
| Use Legacy Notepad for text files | `explorer-customization-legacy-notepad` | Toggle | SUBJ BUILD[22000.0-*] CODE | DEF: Off / REC: Off | `HKLM\SOFTWARE\Classes\Applications\notepad.exe; HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\notepad.exe [NoOpenWith, UseFilter, Script]` |
| Notepad word wrap | `explorer-customization-notepad-word-wrap` | Toggle | SUBJ BUILD[22000.0-*] PARENT:explorer-customization-legacy-notepad | DEF: Off / REC: — | `HKCU\Software\Microsoft\Notepad [fWrap]` |
| Notepad status bar | `explorer-customization-notepad-status-bar` | Toggle | SUBJ BUILD[22000.0-*] PARENT:explorer-customization-legacy-notepad | DEF: On / REC: — | `HKCU\Software\Microsoft\Notepad [StatusBar]` |

#### This PC Folders (7)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Show Desktop in This PC | `explorer-customization-thispc-folder-desktop` | Toggle | SUBJ DIFF_W10 | DEF: Off / REC: Off | `HKLM\Software\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\{B4BFCC3A-DB2C-424C-B029-7FE99A87C641}; HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\{B4BFCC3A-D...` |
| Show Documents in This PC | `explorer-customization-thispc-folder-documents` | Toggle | SUBJ DIFF_W10 | DEF: Off / REC: Off | `HKLM\Software\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\{D3162B92-9365-467A-956B-92703ACA08AF}; HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\{D3162B92-9...` |
| Show Downloads in This PC | `explorer-customization-thispc-folder-downloads` | Toggle | SUBJ DIFF_W10 | DEF: Off / REC: Off | `HKLM\Software\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\{088E3905-0323-4B02-9826-5D99428E115F}; HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\{088E3905-0...` |
| Show Music in This PC | `explorer-customization-thispc-folder-music` | Toggle | SUBJ DIFF_W10 | DEF: Off / REC: Off | `HKLM\Software\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\{3DFDF296-DBEC-4FB4-81D1-6A3438BCF4DE}; HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\{3DFDF296-D...` |
| Show Pictures in This PC | `explorer-customization-thispc-folder-pictures` | Toggle | SUBJ DIFF_W10 | DEF: Off / REC: Off | `HKLM\Software\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\{24AD3AD4-A569-4530-98E1-AB02F9417AA8}; HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\{24AD3AD4-A...` |
| Show Videos in This PC | `explorer-customization-thispc-folder-videos` | Toggle | SUBJ DIFF_W10 | DEF: Off / REC: Off | `HKLM\Software\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\{F86FA3AB-70D2-4FC7-9C99-FCBF05467F3A}; HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\{F86FA3AB-7...` |
| Show 3D Objects | `explorer-customization-3d-objects` | Toggle | BUILD[0.0-21999.2147483647] | DEF: On / REC: Off | `HKLM\Software\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\{0DB7E03F-FC29-4DC6-9020-FF41B59E513A}; HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Explorer\MyComputer\NameSpace\{0DB7E03F-F...` |

#### Navigation Pane (14)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Show Home Folder | `explorer-customization-home-folder` | Toggle | BUILD[22000.0-*] | DEF: On / REC: Off | `HKCU\Software\Classes\CLSID\{f874310e-b6b7-47dc-bc84-b9e6b38f5903}; HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\NonEnum; HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\Desktop\NameSpace\{f874310e-...` |
| Show Gallery | `explorer-customization-gallery` | Toggle | BUILD[22000.0-*] | DEF: On / REC: Off | `HKCU\Software\Classes\CLSID\{e88865ea-0e1c-4e20-9aa6-edcd0212c87c}; HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\NonEnum; HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\Desktop\NameSpace\{e88865ea-...` |
| Always show availability status | `explorer-customization-show-availability-status` | Toggle | — | DEF: Off / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [NavPaneShowAllCloudStates]` |
| Expand to open folder | `explorer-customization-nav-expand-current` | Toggle | SUBJ | DEF: Off / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [NavPaneExpandToCurrentFolder]` |
| Show all folders | `explorer-customization-nav-show-all-folders` | Toggle | SUBJ LINK | DEF: Off / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [NavPaneShowAllFolders]` |
| Show Desktop folder | `explorer-customization-nav-saf-desktop` | Toggle | SUBJ PARENT:explorer-customization-nav-show-all-folders | DEF: On / REC: On | `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\NonEnum; HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\Desktop\NameSpace\{B4BFCC3A-DB2C-424C-B029-7FE99A87C641} [{B4BFCC3A-DB2C-424C-B029-7FE99A87C641}...` |
| Show Documents folder | `explorer-customization-nav-saf-documents` | Toggle | SUBJ PARENT:explorer-customization-nav-show-all-folders | DEF: On / REC: On | `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\NonEnum; HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\Desktop\NameSpace\{A8CDFF1C-4878-43be-B5FD-F8091C1C60D0} [{A8CDFF1C-4878-43be-B5FD-F8091C1C60D0}...` |
| Show Downloads folder | `explorer-customization-nav-saf-downloads` | Toggle | SUBJ PARENT:explorer-customization-nav-show-all-folders | DEF: On / REC: On | `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\NonEnum; HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\Desktop\NameSpace\{374DE290-123F-4565-9164-39C4925E467B} [{374DE290-123F-4565-9164-39C4925E467B}...` |
| Show Music folder | `explorer-customization-nav-saf-music` | Toggle | SUBJ PARENT:explorer-customization-nav-show-all-folders | DEF: On / REC: On | `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\NonEnum; HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\Desktop\NameSpace\{1CF1260C-4DD0-4ebb-811F-33C572699FDE} [{1CF1260C-4DD0-4ebb-811F-33C572699FDE}...` |
| Show Pictures folder | `explorer-customization-nav-saf-pictures` | Toggle | SUBJ PARENT:explorer-customization-nav-show-all-folders | DEF: On / REC: On | `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\NonEnum; HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\Desktop\NameSpace\{3ADD1653-EB32-4cb0-BBD7-DFA0ABB5ACCA} [{3ADD1653-EB32-4cb0-BBD7-DFA0ABB5ACCA}...` |
| Show Videos folder | `explorer-customization-nav-saf-videos` | Toggle | SUBJ PARENT:explorer-customization-nav-show-all-folders | DEF: On / REC: On | `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\NonEnum; HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\Desktop\NameSpace\{A0953C92-50DC-43bf-BE83-3742FED03C9C} [{A0953C92-50DC-43bf-BE83-3742FED03C9C}...` |
| Show Libraries | `explorer-customization-nav-show-libraries` | Toggle | SUBJ | DEF: Off / REC: Off | `HKCU\Software\Classes\CLSID\{031E4825-7B94-4dc3-B131-E946B44C8DD5}; HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\NonEnum; HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\Desktop\NameSpace\{031E4825-...` |
| Show Recycle Bin | `explorer-customization-nav-recycle-bin` | Toggle | SUBJ | DEF: Off / REC: — | `HKCU\Software\Classes\CLSID\{645FF040-5081-101B-9F08-00AA002F954E} [System.IsPinnedToNameSpaceTree]` |
| Show Duplicate Removable Drives | `explorer-customization-duplicate-removable-drives` | Toggle | SUBJ | DEF: On / REC: Off | `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\Desktop\NameSpace\DelegateFolders\{F5FB2C77-0E2F-4A16-A381-3E560C68BC83}; HKLM\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Explorer\Desktop\NameSpace\D...` |

#### Network (1)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Show Auto-Login Option in User Accounts | `explorer-customization-netplwiz-auto-login` | Toggle | SUBJ | DEF: Off / REC: Off | `HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\PasswordLess\Device [DevicePasswordLessBuildVersion]` |

### ContextMenu (26)

#### General (4)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Use Classic Context Menu | `context-menu-classic` | Toggle | SUBJ BUILD[22000.0-*] | DEF: Off / REC: On | `HKCU\Software\Classes\CLSID\{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}\InprocServer32; HKCU\Software\Classes\CLSID\{51668040-5e31-4023-bbe3-149163bd80f1}\InprocServer32 [(Default), (Default)]` |
| Show 'Ask Copilot' in Context Menu | `context-menu-ask-copilot` | Toggle | SUBJ | DEF: On / REC: Off | `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Shell Extensions\Blocked [{CB3B0003-8088-4EDE-8769-8B354AB2FF8C}]` |
| Show 'Open in Windows Terminal' in Context Menu | `context-menu-windows-terminal` | Toggle | SUBJ BUILD[22000.0-*] | DEF: On / REC: On | `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Shell Extensions\Blocked [{9F156763-7844-4DC4-B2B1-901F640F5155}]` |
| Add 'Compress To' to Context Menu | `context-menu-compress-to` | Toggle | SUBJ BUILD[26100.0-*] LINK CODE | DEF: Off / REC: Off | `HKLM\SOFTWARE\Classes\*\shell\CompressToFullMenu_ForOldContextMenu [ExplorerCommandHandler, .reg file]` |

#### Files and Folders (4)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Add 'Take Ownership' to Context Menu | `context-menu-take-ownership` | Toggle | SUBJ CODE | DEF: Off / REC: On | `HKLM\SOFTWARE\Classes\*\shell\TakeOwnership [(Default), .reg file]` |
| Add 'Windows Firewall' to Context Menu | `context-menu-firewall` | Toggle | SUBJ CODE | DEF: Off / REC: Off | `HKLM\SOFTWARE\Classes\exefile\shell\WinhanceFirewall [MUIVerb, .reg file]` |
| Add 'Show/Hide Extensions' to Context Menu | `context-menu-toggle-extensions` | Toggle | SUBJ CODE | DEF: Off / REC: Off | `HKLM\SOFTWARE\Classes\AllFilesystemObjects\shell\Windows.ShowFileExtensions [ExplorerCommandHandler, .reg file]` |
| Add 'Edit or Run with' to PS1 Context Menu | `context-menu-ps1-edit-run` | Toggle | SUBJ CODE | DEF: Off / REC: Off | `HKLM\SOFTWARE\Classes\SystemFileAssociations\.ps1\Shell\Edit-Run-with [MUIVerb, .reg file]` |

#### Repair and Maintenance (10)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Add 'Repair and Maintenance' Menu to Context Menu | `context-menu-repair-menu` | Toggle | SUBJ LINK CODE | DEF: Off / REC: Off | `HKLM\SOFTWARE\Classes\Directory\Background\shell\RepairAndMaintenance [MUIVerb, .reg file]` |
| Add 'Repair Windows' to Context Menu | `context-menu-repair-windows` | Toggle | SUBJ LINK CODE PARENT:context-menu-repair-menu | DEF: Off / REC: Off | `HKLM\SOFTWARE\Classes\Directory\Background\shell\RepairAndMaintenance\shell\01RepairWindows [MUIVerb, .reg file]` |
| Add 'SFC /SCANNOW' to Context Menu | `context-menu-sfc` | Toggle | SUBJ LINK CODE PARENT:context-menu-repair-menu | DEF: Off / REC: Off | `HKLM\SOFTWARE\Classes\Directory\Background\shell\RepairAndMaintenance\shell\02SFC [MUIVerb, .reg file]` |
| Add 'DISM' to Context Menu | `context-menu-dism` | Toggle | SUBJ LINK CODE PARENT:context-menu-repair-menu | DEF: Off / REC: Off | `HKLM\SOFTWARE\Classes\Directory\Background\shell\RepairAndMaintenance\shell\03RepairWindowsImage [MUIVerb, .reg file]` |
| Add 'CHKDSK' to Context Menu | `context-menu-chkdsk` | Toggle | SUBJ LINK CODE PARENT:context-menu-repair-menu | DEF: Off / REC: Off | `HKLM\SOFTWARE\Classes\Directory\Background\shell\RepairAndMaintenance\shell\04CHKDSK [MUIVerb, .reg file]` |
| Add 'Create Restore Point' to Context Menu | `context-menu-restore-point` | Toggle | SUBJ LINK CODE PARENT:context-menu-repair-menu | DEF: Off / REC: Off | `HKLM\SOFTWARE\Classes\Directory\Background\shell\RepairAndMaintenance\shell\05CreateRestorePoint [MUIVerb, .reg file]` |
| Add 'Disk Cleanup' to Context Menu | `context-menu-disk-cleanup` | Toggle | SUBJ LINK CODE PARENT:context-menu-repair-menu | DEF: Off / REC: Off | `HKLM\SOFTWARE\Classes\Directory\Background\shell\RepairAndMaintenance\shell\06DiskCleanup [MUIVerb, .reg file]` |
| Add 'Optimize Drives' to Context Menu | `context-menu-optimize-drives` | Toggle | SUBJ LINK CODE PARENT:context-menu-repair-menu | DEF: Off / REC: Off | `HKLM\SOFTWARE\Classes\Directory\Background\shell\RepairAndMaintenance\shell\07OptimizeDrives [MUIVerb, .reg file]` |
| Add 'Windows Memory Diagnostic' to Context Menu | `context-menu-memory-diagnostic` | Toggle | SUBJ LINK CODE PARENT:context-menu-repair-menu | DEF: Off / REC: Off | `HKLM\SOFTWARE\Classes\Directory\Background\shell\RepairAndMaintenance\shell\08MemoryDiagnostic [MUIVerb, .reg file]` |
| Add 'Rebuild Icon Cache' to Context Menu | `context-menu-icon-cache` | Toggle | SUBJ LINK CODE PARENT:context-menu-repair-menu | DEF: Off / REC: Off | `HKLM\SOFTWARE\Classes\Directory\Background\shell\RepairAndMaintenance\shell\09RebuildIconCache [MUIVerb, .reg file]` |

#### Troubleshooting (8)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Add 'Troubleshooting' Menu to Context Menu | `context-menu-troubleshooting-menu` | Toggle | SUBJ LINK CODE | DEF: Off / REC: Off | `HKLM\SOFTWARE\Classes\Directory\Background\shell\Troubleshooting [MUIVerb, .reg file]` |
| Add 'Restart Explorer' to Context Menu | `context-menu-restart-explorer` | Toggle | SUBJ LINK CODE PARENT:context-menu-troubleshooting-menu | DEF: Off / REC: Off | `HKLM\SOFTWARE\Classes\Directory\Background\shell\Troubleshooting\shell\01RestartExplorer [MUIVerb, .reg file]` |
| Add 'Restart Into' to Context Menu | `context-menu-restart-into` | Toggle | SUBJ LINK CODE PARENT:context-menu-troubleshooting-menu | DEF: Off / REC: Off | `HKLM\SOFTWARE\Classes\Directory\Background\shell\Troubleshooting\shell\02RestartInto [MUIVerb, .reg file]` |
| Add 'Network' to Context Menu | `context-menu-network` | Toggle | SUBJ LINK CODE PARENT:context-menu-troubleshooting-menu | DEF: Off / REC: Off | `HKLM\SOFTWARE\Classes\Directory\Background\shell\Troubleshooting\shell\03NetworkTools [MUIVerb, .reg file]` |
| Add 'End Apps Not Responding' to Context Menu | `context-menu-end-frozen-apps` | Toggle | SUBJ LINK CODE PARENT:context-menu-troubleshooting-menu | DEF: Off / REC: Off | `HKLM\SOFTWARE\Classes\Directory\Background\shell\Troubleshooting\shell\04EndFrozenApps [MUIVerb, .reg file]` |
| Add 'Reset Microsoft Store Cache' to Context Menu | `context-menu-store-reset` | Toggle | SUBJ LINK CODE PARENT:context-menu-troubleshooting-menu | DEF: Off / REC: Off | `HKLM\SOFTWARE\Classes\Directory\Background\shell\Troubleshooting\shell\05ResetStoreCache [MUIVerb, .reg file]` |
| Add 'Reliability Monitor' to Context Menu | `context-menu-reliability-monitor` | Toggle | SUBJ LINK CODE PARENT:context-menu-troubleshooting-menu | DEF: Off / REC: Off | `HKLM\SOFTWARE\Classes\Directory\Background\shell\Troubleshooting\shell\06ReliabilityMonitor [MUIVerb, .reg file]` |
| Add 'Battery Report' to Context Menu | `context-menu-battery-report` | Toggle | SUBJ HW[Battery] LINK CODE PARENT:context-menu-troubleshooting-menu | DEF: Off / REC: Off | `HKLM\SOFTWARE\Classes\Directory\Background\shell\Troubleshooting\shell\07BatteryReport [MUIVerb, .reg file]` |

### Taskbar (31)

#### Layout (1)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Clean Taskbar | `taskbar-clean` | Action | SUBJ DIFF_W10 | DEF: — / REC: — | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Taskband [Favorites]` |

#### Taskbar Icons (9)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Search in taskbar | `taskbar-search-box-11` | Selection | SUBJ BUILD[22000.0-*] | DEF: Search box / REC: Hide | `HKCU\Software\Microsoft\Windows\CurrentVersion\Search [SearchboxTaskbarMode]` |
| Search in taskbar | `taskbar-search-box-10` | Selection | SUBJ BUILD[0.0-21999.2147483647] | DEF: Search box / REC: Hide | `HKCU\Software\Microsoft\Windows\CurrentVersion\Search [SearchboxTaskbarMode]` |
| Remove 'Meet Now' button from system tray | `taskbar-meet-now` | Toggle | BUILD[0.0-21999.2147483647] | DEF: Off / REC: On | `HKCU\Software\Policies\Microsoft\Windows\Explorer; HKCU\Software\Microsoft\Windows\CurrentVersion\Policies\Explorer; HKLM\Software\Microsoft\Windows\CurrentVersion\Policies\Explorer [HideSCAMeetNow]` |
| Show Task View button | `taskbar-task-view` | Toggle | SUBJ | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [ShowTaskViewButton]` |
| Copilot Preview Button | `taskbar-copilot` | Toggle | BUILD[22621.0-26099.2147483647] | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [ShowCopilotButton]` |
| Copilot Companion Button | `taskbar-copilot-companion` | Toggle | BUILD[22000.0-*] | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [TaskbarCompanion]` |
| Copilot PWA Pin | `taskbar-copilot-pwa-pin` | Toggle | BUILD[22000.0-*] | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [CopilotPWAPin]` |
| Recall Pin | `taskbar-recall-pin` | Toggle | BUILD[22000.0-*] | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [RecallPin]` |
| Show News and Interests | `taskbar-news-and-interests` | Toggle | BUILD[0.0-21999.2147483647] | DEF: On / REC: Off | `HKCU\Software\Policies\Microsoft\Windows\Windows Feeds; HKLM\Software\Policies\Microsoft\Windows\Windows Feeds [EnableFeeds]` |

#### Taskbar Behavior (21)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Taskbar alignment | `taskbar-alignment` | Selection | SUBJ BUILD[22000.0-*] | DEF: Center / REC: Left | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [TaskbarAl]` |
| Taskbar position | `taskbar-position` | Selection | SUBJ BUILD[26100.9445-26100.2147483647,26200.9445-26200.2147483647,26300.0-*] | DEF: Bottom / REC: — | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [TaskbarLocation]` |
| Taskbar size | `taskbar-size` | Selection | SUBJ BUILD[26100.9445-26100.2147483647,26200.9445-26200.2147483647,26300.0-*] | DEF: Default / REC: — | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [TaskbarSize]` |
| Lock taskbar position and size | `taskbar-lock-position-size` | Toggle | SUBJ BUILD[26300.0-*] PARENT:taskbar-position | DEF: Off / REC: — | `HKCU\Software\Policies\Microsoft\Windows\Explorer; HKLM\Software\Policies\Microsoft\Windows\Explorer [DisableTaskbarPosition, DisableTaskbarSize]` |
| Automatically hide the taskbar | `taskbar-auto-hide` | Toggle | SUBJ | DEF: Off / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\StuckRects3 [Settings]` |
| Taskbar Auto-Hide Hover Delay | `taskbar-extended-hover-time` | Selection | SUBJ | DEF: 400ms (Default) / REC: 400ms (Default) | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [ExtendedUIHoverTime]` |
| Show badges on taskbar apps | `taskbar-badges` | Toggle | SUBJ | DEF: On / REC: On | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [TaskbarBadges]` |
| Show flashing on taskbar apps | `taskbar-flashing` | Toggle | SUBJ BUILD[22000.0-*] | DEF: On / REC: On | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [TaskbarFlashing]` |
| Show my taskbar on all displays | `taskbar-multi-display` | Toggle | SUBJ | DEF: On / REC: On | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [MMTaskbarEnabled]` |
| Show taskbar apps on | `taskbar-multi-display-apps` | Selection | SUBJ PARENT:taskbar-multi-display | DEF: All taskbars / REC: All taskbars | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [MMTaskbarMode]` |
| Combine taskbar buttons on other taskbars | `taskbar-combine-buttons-other` | Selection | SUBJ PARENT:taskbar-multi-display | DEF: Always / REC: Always | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [MMTaskbarGlomLevel]` |
| Share any window from my taskbar | `taskbar-share-window` | Toggle | SUBJ BUILD[22000.0-*] | DEF: On / REC: On | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [TaskbarSn]` |
| Show desktop from taskbar corner | `taskbar-show-desktop` | Toggle | SUBJ BUILD[22000.0-*] | DEF: On / REC: On | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [TaskbarSd]` |
| Combine taskbar buttons and hide labels | `taskbar-combine-buttons` | Selection | SUBJ | DEF: Always / REC: Always | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [TaskbarGlomLevel]` |
| Show smaller taskbar buttons | `taskbar-button-size` | Selection | SUBJ BUILD[26100.4484-*] | DEF: When taskbar is full / REC: When taskbar is full | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [IconSizePreference]` |
| Always show all system tray icons | `taskbar-system-tray-icons` | Toggle | SUBJ BUILD[0.0-21999.2147483647] | DEF: Off / REC: On | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer [EnableAutoTray]` |
| System tray icons | `taskbar-system-tray-icons-11` | Selection | BUILD[22000.0-*] CODE | DEF: Custom / REC: Show all icons | `—` |
| Show seconds in the taskbar clock | `taskbar-clock-seconds` | Toggle | SUBJ | DEF: Off / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [ShowSecondsInSystemClock]` |
| Taskbar Transparency | `taskbar-transparent` | Selection | SUBJ BUILD[0.0-21999.2147483647] LINK | DEF: Windows default / REC: Windows default | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [TaskbarAcrylicOpacity]` |
| Make taskbar small | `taskbar-small` | Toggle | SUBJ BUILD[0.0-21999.2147483647] | DEF: Off / REC: On | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [TaskbarSmallIcons]` |
| Enable 'End Task' in Taskbar | `taskbar-end-task` | Toggle | BUILD[22000.0-*] | DEF: Off / REC: On | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\TaskbarDeveloperSettings [TaskbarEndTask]` |

### StartMenu (20)

#### Layout (10)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Clean Start Menu | `start-menu-clean-10` | Action | BUILD[0.0-21999.2147483647] DIFF_W10 CODE | DEF: — / REC: — | `—` |
| Clean Start Menu | `start-menu-clean-11` | Action | BUILD[22000.0-*] DIFF_W10 CODE | DEF: — / REC: — | `HKLM\SOFTWARE\Microsoft\PolicyManager\current\device\Start; HKLM\SOFTWARE\Policies\Microsoft\Windows\Explorer [ConfigureStartPins, ConfigureStartPins]` |
| Start layout | `start-menu-layout` | Selection | SUBJ BUILD[22000.0-26120.2147483647] | DEF: Default / REC: More pins | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [Start_Layout]` |
| All apps view | `start-all-apps-view` | Selection | SUBJ BUILD[26100.7171-*] | DEF: Category / REC: List | `HKCU\Software\Microsoft\Windows\CurrentVersion\Start [AllAppsViewMode]` |
| Recommended section | `start-recommended-section` | Selection | SUBJ BUILD[22000.0-*] WARN | DEF: Show / REC: Hide | `HKCU\SOFTWARE\Policies\Microsoft\Windows\Explorer; HKLM\SOFTWARE\Policies\Microsoft\Windows\Explorer; HKLM\SOFTWARE\Microsoft\PolicyManager\current\device\Start; HKLM\SOFTWARE\Microsoft\PolicyManager\current\device\Ed...` |
| Start menu size | `start-menu-size` | Selection | SUBJ BUILD[26100.9445-26100.2147483647,26200.9445-26200.2147483647,26300.0-*] | DEF: Automatic / REC: — | `HKCU\Software\Microsoft\Windows\CurrentVersion\Start [StartMenuSize]` |
| Show the Pinned section | `start-show-pinned-section` | Toggle | SUBJ BUILD[26100.9445-26100.2147483647,26200.9445-26200.2147483647,26300.0-*] | DEF: On / REC: — | `HKCU\Software\Microsoft\Windows\CurrentVersion\Start [ShowPinnedSection]` |
| Show the Recent section | `start-show-recent-section` | Toggle | SUBJ BUILD[26100.9445-26100.2147483647,26200.9445-26200.2147483647,26300.0-*] | DEF: On / REC: — | `HKCU\Software\Microsoft\Windows\CurrentVersion\Start [ShowRecentSection]` |
| Show the All section | `start-show-all-apps-section` | Toggle | SUBJ BUILD[26100.9445-26100.2147483647,26200.9445-26200.2147483647,26300.0-*] | DEF: On / REC: — | `HKCU\Software\Microsoft\Windows\CurrentVersion\Start [ShowAllAppsSection]` |
| Show account name and picture | `start-show-user-info` | Toggle | SUBJ BUILD[26100.9445-26100.2147483647,26200.9445-26200.2147483647,26300.0-*] | DEF: On / REC: — | `HKCU\Software\Microsoft\Windows\CurrentVersion\Start [HideUserInformation]` |

#### Start Menu Settings (10)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Show recently added apps | `start-show-recently-added-apps` | Toggle | — | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Start [ShowRecentList]` |
| Show most used apps | `start-show-frequent-list` | Toggle | BUILD[22000.0-*] | DEF: Off / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Start [ShowFrequentList]` |
| Show most used apps | `start-track-progs` | Toggle | BUILD[0.0-21999.2147483647] | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [Start_TrackProgs]` |
| Show suggestions in Start | `start-show-suggestions` | Toggle | BUILD[0.0-21999.2147483647] | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager [SubscribedContent-338388Enabled]` |
| Show recommended files and recently opened items | `start-show-recommended-files` | Toggle | LINK | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced; HKCU\Software\Microsoft\Windows\CurrentVersion\Start [Start_TrackDocs, ShowSuggestedFiles]` |
| Show recent items in jump lists and File Explorer | `start-jump-list-recent-items` | Toggle | BUILD[26100.9445-26100.2147483647,26200.9445-26200.2147483647,26300.0-*] | DEF: On / REC: — | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [Start_TrackDocs]` |
| Show recommendations for tips, shortcuts, new apps, and more | `start-menu-recommendations` | Toggle | BUILD[22000.0-*] | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [Start_IrisRecommendations]` |
| Show account-related notifications | `start-show-account-notifications` | Toggle | BUILD[22000.0-*] | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [Start_AccountNotifications]` |
| Bing Search Results in Start Menu | `start-disable-bing-search-results` | Toggle | — | DEF: On / REC: Off | `HKCU\Software\Policies\Microsoft\Windows\Explorer; HKLM\Software\Policies\Microsoft\Windows\Explorer; HKCU\Software\Microsoft\Windows\CurrentVersion\Search; HKCU\Software\Microsoft\Windows\CurrentVersion\SearchSetting...` |
| Alt+F4 shut down dialog default | `start-shut-down-dialog-default` | Selection | SUBJ | DEF: Shut down / REC: — | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [Start_PowerButtonAction]` |

### TimeRegionLanguage (15)

#### Time (3)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Time Zone | `region-time-zone` | KeyedSelection | SUBJ | DEF: — / REC: — | `specialize; Microsoft-Windows-Shell-Setup; TimeZone; HKLM\SYSTEM\CurrentControlSet\Control\TimeZoneInformation [TimeZone, TimeZoneKeyName]` |
| Set time automatically | `region-set-time-automatically` | Toggle | SUBJ CODE | DEF: On / REC: — | `HKLM\SYSTEM\CurrentControlSet\Services\W32Time\Parameters; HKLM\SYSTEM\CurrentControlSet\Services\W32Time [Type, Start, Script]` |
| Set time zone automatically | `region-set-time-zone-automatically` | Toggle | SUBJ LINK CODE | DEF: Off / REC: — | `HKLM\SYSTEM\CurrentControlSet\Services\tzautoupdate [Start, Script]` |

#### Region (2)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Regional Format | `region-format` | KeyedSelection | SUBJ | DEF: — / REC: — | `oobeSystem; Microsoft-Windows-International-Core; UserLocale; HKCU\Control Panel\International [UserLocale, LocaleName, Locale, sDecimal, sThousand, sList, sShortDate, sLongDate, sTimeFormat, sShortTime, iFirstDayOfWe...` |
| Home Location | `region-home-location` | KeyedSelection | SUBJ | DEF: — / REC: — | `HKCU\Control Panel\International\Geo [Nation, Name]` |

#### Language and keyboard (4)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Windows Display Language | `region-display-language` | KeyedSelection | SUBJ | DEF: — / REC: — | `oobeSystem; Microsoft-Windows-International-Core; UILanguage; HKCU\Control Panel\Desktop [UILanguage, PreferredUILanguages]` |
| Keyboard Layout | `region-keyboard-layout` | KeyedSelection | SUBJ | DEF: — / REC: — | `HKCU\Keyboard Layout\Preload; HKCU\Keyboard Layout\Substitutes [1, (Key)]` |
| Language for Non-Unicode Programs | `region-system-locale` | KeyedSelection | SUBJ | DEF: — / REC: — | `oobeSystem; Microsoft-Windows-International-Core; SystemLocale; HKLM\SYSTEM\CurrentControlSet\Control\Nls\Language; HKLM\SYSTEM\CurrentControlSet\Control\Nls\CodePage [SystemLocale, Default, ACP, OEMCP, MACCP]` |
| Beta: Use Unicode UTF-8 for worldwide language support | `region-unicode-utf8` | Toggle | SUBJ CODE | DEF: Off / REC: — | `HKLM\SYSTEM\CurrentControlSet\Control\Nls\CodePage [ACP, OEMCP, MACCP, Script]` |

#### Formats (6)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Short Date Format | `region-short-date` | KeyedSelection | SUBJ | DEF: — / REC: — | `HKCU\Control Panel\International [sShortDate]` |
| First Day of Week | `region-first-day-of-week` | Selection | SUBJ | DEF: — / REC: — | `HKCU\Control Panel\International [iFirstDayOfWeek]` |
| Number Decimal Symbol | `region-number-decimal` | Selection | SUBJ | DEF: — / REC: — | `HKCU\Control Panel\International [sDecimal]` |
| List Separator | `region-list-separator` | Selection | SUBJ | DEF: — / REC: — | `HKCU\Control Panel\International [sList]` |
| Measurement System | `region-measurement-system` | Selection | SUBJ | DEF: — / REC: — | `HKCU\Control Panel\International [iMeasure]` |
| Currency Decimal Symbol | `region-currency-decimal` | Selection | SUBJ | DEF: — / REC: — | `HKCU\Control Panel\International [sMonDecimalSep]` |

### Sound (7)

#### System Sounds (7)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Startup Sound During Boot | `sound-startup` | Toggle | SUBJ | DEF: Off / REC: Off | `HKLM\Software\Microsoft\Windows\CurrentVersion\Authentication\LogonUI\BootAnimation; HKLM\Software\Microsoft\Windows\CurrentVersion\EditionOverrides [DisableStartupSound, UserSetting_DisableStartupSound]` |
| Sound Ducking Preference | `sound-communication-ducking` | Selection | SUBJ | DEF: Reduce the volume of other sounds by 80% / REC: Do nothing | `HKCU\Software\Microsoft\Multimedia\Audio [UserDuckingPreference]` |
| Narrator Audio Ducking | `sound-narrator-audio-ducking` | Toggle | — | DEF: On / REC: Off | `HKCU\Software\Microsoft\Narrator\NoRoam [DuckAudio]` |
| Voice Activation for Apps | `sound-voice-activation` | Toggle | — | DEF: On / REC: Off | `HKLM\Software\Microsoft\Windows\CurrentVersion\SpeechOneCore\Settings [AgentActivationEnabled]` |
| Last Used Voice Activation Setting | `sound-voice-activation-last-used` | Toggle | — | DEF: On / REC: Off | `HKLM\Software\Microsoft\Windows\CurrentVersion\SpeechOneCore\Settings [AgentActivationLastUsed]` |
| Accessibility Activation Sounds | `sound-accessibility-activation` | Toggle | — | DEF: On / REC: Off | `HKCU\Control Panel\Accessibility [Sound on Activation]` |
| Accessibility Warning Sounds | `sound-accessibility-warnings` | Toggle | — | DEF: On / REC: Off | `HKCU\Control Panel\Accessibility [Warning Sounds]` |

### Update (12)

#### Update Policy (1)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Windows Update Policy | `updates-policy-mode` | Selection | SUBJ WARN | DEF: Normal (Windows Default) / REC: Security Updates Only (Recommended) | `HKCU\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU; HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU; HKLM\SOFTWARE\Microsoft\WindowsUpdate\UX\Settings [NoAutoUpdate, AUOptions, NoAUShutdownOption, Alw...` |

#### Delivery & Store (2)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Delivery Optimization | `updates-delivery-optimization` | Selection | — | DEF: Windows Default / REC: Disabled | `HKCU\SOFTWARE\Policies\Microsoft\Windows\DeliveryOptimization; HKLM\SOFTWARE\Policies\Microsoft\Windows\DeliveryOptimization [DODownloadMode]` |
| Auto Update Microsoft Store Apps | `updates-store-auto-download` | Toggle | — | DEF: On / REC: Off | `HKCU\SOFTWARE\Policies\Microsoft\WindowsStore; HKLM\SOFTWARE\Policies\Microsoft\WindowsStore [AutoDownload]` |

#### Update Behavior (9)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Get the latest updates as soon as they're available | `updates-latest-updates` | Toggle | — | DEF: On / REC: Off | `HKLM\SOFTWARE\Microsoft\WindowsUpdate\UX\Settings [IsContinuousInnovationOptedIn]` |
| Receive updates for other Microsoft products | `updates-other-products` | Toggle | SUBJ | DEF: Off / REC: Off | `HKLM\Software\Microsoft\WindowsUpdate\UX\Settings [AllowMUUpdateService]` |
| Get me up to date | `updates-restart-asap` | Toggle | — | DEF: Off / REC: Off | `HKLM\Software\Microsoft\WindowsUpdate\UX\Settings [IsExpedited]` |
| Automatic Restart After Updates | `updates-restart-options` | Toggle | — | DEF: On / REC: Off | `HKCU\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU; HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU [NoAutoRebootWithLoggedOnUsers]` |
| Update Notifications | `updates-notification-level` | Selection | SUBJ WARN | DEF: Show all update notifications / REC: Show all update notifications | `HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate; HKCU\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate [SetUpdateNotificationLevel, UpdateNotificationLevel, NoUpdateNotificationsDuringActiveHours, SetUpdateNot...` |
| Notify me when a restart is required to finish updating | `updates-restart-notification` | Toggle | SUBJ | DEF: Off / REC: Off | `HKLM\Software\Microsoft\WindowsUpdate\UX\Settings [RestartNotificationsAllowed2]` |
| Download updates over metered connections | `updates-metered-connection` | Toggle | — | DEF: Off / REC: Off | `HKLM\SOFTWARE\Microsoft\WindowsUpdate\UX\Settings [AllowAutoWindowsUpdateDownloadOverMeteredNetwork]` |
| Driver Updates via Windows Update | `updates-driver-controls` | Toggle | SUBJ | DEF: On / REC: Off | `HKCU\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate; HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate [ExcludeWUDriversInQualityUpdate]` |
| Driver Co-Installers | `updates-driver-coinstallers` | Toggle | SUBJ | DEF: On / REC: Off | `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Device Installer [DisableCoInstallers]` |

### Notifications (17)

#### General / Uncategorized (5)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Show Notifications | `windows-pushnotifications` | Toggle | SUBJ | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\PushNotifications [ToastEnabled]` |
| Allow notifications to play sounds | `notifications-sound` | Toggle | SUBJ PARENT:windows-pushnotifications | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Notifications\Settings [NOC_GLOBAL_SETTING_ALLOW_NOTIFICATION_SOUND]` |
| Show notifications on the lock screen | `notifications-toast-above-lock` | Toggle | SUBJ LINK PARENT:windows-pushnotifications | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Notifications\Settings; HKCU\Software\Microsoft\Windows\CurrentVersion\PushNotifications [NOC_GLOBAL_SETTING_ALLOW_TOASTS_ABOVE_LOCK, LockScreenToastEnabled]` |
| Show reminders and incoming VoIP calls on the lock screen | `notifications-critical-toast-above-lock` | Toggle | SUBJ LINK PARENT:windows-pushnotifications | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Notifications\Settings [NOC_GLOBAL_SETTING_ALLOW_CRITICAL_TOASTS_ABOVE_LOCK]` |
| Show notification bell icon | `notifications-show-bell-icon` | Toggle | SUBJ PARENT:windows-pushnotifications | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [ShowNotificationIcon]` |

#### Additional Settings (4)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Show the Windows welcome experience after updates | `notifications-welcome-experience` | Toggle | — | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager [SubscribedContent-310093Enabled]` |
| Suggest ways to get the most out of Windows and finish setting up this device | `notifications-system-setting-engagement` | Toggle | — | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\UserProfileEngagement [ScoobeSystemSettingEnabled]` |
| Get tips and suggestions when using Windows | `notifications-tips-suggestions` | Toggle | — | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager [SubscribedContent-338389Enabled]` |
| Show suggestions in Notification Center | `notifications-system-pane-suggestions` | Toggle | — | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager [SystemPaneSuggestionsEnabled]` |

#### System Notifications (5)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Notification display time | `notifications-banner-duration` | Selection | SUBJ BUILD[26300.0-*] | DEF: — / REC: — | `HKCU\Control Panel\Accessibility [MessageDuration]` |
| USB connection notifications | `notifications-usb-errors` | Toggle | SUBJ BUILD[26300.0-*] | DEF: — / REC: — | `HKCU\Software\Microsoft\Shell\USB [NotifyOnUsbErrors]` |
| Capability Access Notifications | `notifications-capability-access` | Toggle | — | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Notifications\Settings\Windows.SystemToast.CapabilityAccess [Enabled]` |
| Startup App Notifications | `notifications-startup-app` | Toggle | — | DEF: Off / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Notifications\Settings\Windows.SystemToast.StartupApp [Enabled]` |
| Clock Change Notifications | `notifications-clock-change` | Toggle | — | DEF: On / REC: Off | `HKCU\Control Panel\Desktop [DstNotification]` |

#### Privacy Notifications (1)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Notify when apps request location | `notifications-app-location-request` | Toggle | — | DEF: On / REC: On | `HKCU\Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\location [ShowGlobalPrompts]` |

#### Security Notifications (2)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Windows Security Notifications | `notifications-windows-security` | Toggle | — | DEF: On / REC: On | `HKLM\Software\Microsoft\Windows Defender Security Center\Notifications; HKCU\Software\Policies\Microsoft\Windows Defender Security Center\Notifications; HKLM\Software\Policies\Microsoft\Windows Defender Security Cente...` |
| Security and Maintenance Notifications | `notifications-security-maintenance` | Toggle | — | DEF: On / REC: On | `HKCU\Software\Microsoft\Windows\CurrentVersion\Notifications\Settings\Windows.SystemToast.SecurityAndMaintenance [Enabled]` |

### GamingPerformance (126)

#### General / Uncategorized (19)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Game Mode | `gaming-game-mode` | Toggle | — | DEF: On / REC: On | `HKCU\Software\Microsoft\GameBar [AutoGameModeEnabled]` |
| Enhance Pointer Precision | `gaming-performance-explorer-mouse-precision` | Toggle | SUBJ | DEF: On / REC: Off | `HKCU\Control Panel\Mouse [MouseSpeed]` |
| Mouse Hover Time | `gaming-performance-mouse-hover-time` | Selection | SUBJ | DEF: 400ms (Default) / REC: 1ms (Instant) | `HKCU\Control Panel\Mouse [MouseHoverTime]` |
| Startup Delay for Apps | `gaming-performance-autostart-delay` | Slider | SUBJ | DEF: 10000 Milliseconds / REC: 0 Milliseconds | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Serialize [StartupDelayInMSec]` |
| Background App Permissions | `gaming-background-apps` | Selection | SUBJ WARN | DEF: User in Control (Default) / REC: Force Deny | `HKCU\SOFTWARE\Policies\Microsoft\Windows\AppPrivacy; HKLM\SOFTWARE\Policies\Microsoft\Windows\AppPrivacy [LetAppsRunInBackground]` |
| Storage Sense | `gaming-storage-sense` | Toggle | SUBJ | DEF: On / REC: Off | `HKCU\SOFTWARE\Policies\Microsoft\Windows\StorageSense; HKLM\SOFTWARE\Policies\Microsoft\Windows\StorageSense [AllowStorageSenseGlobal]` |
| Temporary file cleanup | `gaming-storage-sense-temporary-files` | Toggle | SUBJ BUILD[26300.0-*] PARENT:gaming-storage-sense | DEF: — / REC: — | `HKCU\Software\Microsoft\Windows\CurrentVersion\StorageSense\Parameters\StoragePolicy [04]` |
| Run Storage Sense | `gaming-storage-sense-frequency` | Selection | SUBJ PARENT:gaming-storage-sense | DEF: During low free disk space / REC: — | `HKCU\Software\Microsoft\Windows\CurrentVersion\StorageSense\Parameters\StoragePolicy [2048]` |
| Empty the Recycle Bin | `gaming-storage-sense-recycle-bin` | Selection | SUBJ PARENT:gaming-storage-sense | DEF: 30 days / REC: — | `HKCU\Software\Microsoft\Windows\CurrentVersion\StorageSense\Parameters\StoragePolicy [08, 256]` |
| Clean up the Downloads folder | `gaming-storage-sense-downloads` | Selection | SUBJ PARENT:gaming-storage-sense | DEF: Never / REC: — | `HKCU\Software\Microsoft\Windows\CurrentVersion\StorageSense\Parameters\StoragePolicy [32, 512]` |
| Archive apps | `gaming-archive-apps` | Toggle | SUBJ BUILD[22000.0-*] | DEF: On / REC: — | `HKLM\SOFTWARE\Policies\Microsoft\Windows\Appx [AllowAutomaticAppArchiving]` |
| Search Entire File System | `gaming-performance-explorer-search` | Toggle | — | DEF: Off / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Search\Preferences [WholeFileSystem]` |
| WebView2 in Windows Search | `gaming-performance-search-webview2` | Toggle | — | DEF: On / REC: Off | `HKLM\SYSTEM\CurrentControlSet\Control\FeatureManagement\Overrides\8\1694661260 [EnabledState, EnabledStateOptions, Variant, VariantPayload, VariantPayloadKind]` |
| Allow Desktop Wallpaper Compression | `gaming-performance-wallpaper-compression` | Toggle | — | DEF: On / REC: Off | `HKCU\Control Panel\Desktop [JPEGImportQuality]` |
| Menu Show Delay | `gaming-performance-explorer-menu-show-delay` | Slider | SUBJ | DEF: 400 Milliseconds / REC: 0 Milliseconds | `HKCU\Control Panel\Desktop [MenuShowDelay]` |
| App tabs in Alt+Tab | `gaming-explorer-alt-tab-filter` | Selection | SUBJ DIFF_W10 | DEF: 3 most recent tabs / REC: Don't show tabs | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [MultiTaskingAltTabFilter, MultiTaskingAltTabFilter]` |
| System Protection (Restore Points) | `system-restore-protection` | Toggle | SUBJ CODE | DEF: On / REC: On | `—` |
| Detailed BSoD Information | `system-detailed-bsod` | Toggle | SUBJ | DEF: Off / REC: Off | `HKLM\SYSTEM\CurrentControlSet\Control\CrashControl [DisplayParameters, DisableEmoticon]` |
| Verbose Logon Status Messages | `system-verbose-logon-status` | Toggle | SUBJ | DEF: Off / REC: Off | `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System [VerboseStatus]` |

#### Processor (5)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Adjust processor for best performance of | `gaming-win32-priority` | Selection | — | DEF: Programs / REC: Programs | `HKLM\System\CurrentControlSet\Control\PriorityControl [Win32PrioritySeparation]` |
| System Responsiveness for Games | `gaming-system-responsiveness` | Toggle | — | DEF: Off / REC: On | `HKLM\Software\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile [SystemResponsiveness]` |
| CPU Priority for Gaming | `gaming-cpu-priority` | Toggle | — | DEF: Off / REC: On | `HKLM\Software\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile\Tasks\Games [Priority]` |
| High Scheduling Category for Gaming | `gaming-scheduling-category` | Toggle | — | DEF: Off / REC: On | `HKLM\Software\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile\Tasks\Games [Scheduling Category]` |
| Svchost Split Threshold | `gaming-performance-svchost-split-threshold` | Selection | SUBJ | DEF: Default / REC: Default | `HKLM\SYSTEM\CurrentControlSet\Control [SvcHostSplitThresholdInKB]` |

#### Graphics (12)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| GPU Priority for Gaming | `gaming-gpu-priority` | Toggle | — | DEF: On / REC: On | `HKLM\Software\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile\Tasks\Games [GPU Priority]` |
| Hardware-Accelerated GPU Scheduling | `gaming-gpu-scheduling` | Toggle | — | DEF: On / REC: On | `HKLM\System\CurrentControlSet\Control\GraphicsDrivers [HwSchMode]` |
| Optimizations for windowed games | `gaming-directx-flip-model` | Toggle | — | DEF: On / REC: On | `HKCU\Software\Microsoft\DirectX\UserGpuPreferences [DirectXUserGlobalSettings]` |
| Variable refresh rate for older games | `gaming-directx-vrr-optimizations` | Toggle | SUBJ | DEF: On / REC: On | `HKCU\Software\Microsoft\DirectX\UserGpuPreferences [DirectXUserGlobalSettings]` |
| Auto HDR | `gaming-directx-auto-hdr` | Toggle | SUBJ BUILD[22000.0-*] | DEF: Off / REC: Off | `HKCU\Software\Microsoft\DirectX\UserGpuPreferences [DirectXUserGlobalSettings]` |
| Legacy NVIDIA Sharpening | `gaming-nvidia-sharpening` | Toggle | SUBJ | DEF: Off / REC: On | `HKLM\Software\NVIDIA Corporation\Global\FTS [EnableGR535]` |
| Fullscreen Optimizations | `gaming-fullscreen-optimizations` | Toggle | — | DEF: On / REC: On | `HKCU\System\GameConfigStore [GameDVR_FSEBehaviorMode, GameDVR_HonorUserFSEBehaviorMode]` |
| Desktop Composition Effects | `gaming-performance-desktop-composition` | Toggle | — | DEF: On / REC: On | `HKCU\Software\Microsoft\Windows\DWM [CompositionPolicy]` |
| Automatically manage color for apps | `gaming-auto-color-management` | Toggle | SUBJ BUILD[22000.0-*] | DEF: Off / REC: Off | `HKLM\SYSTEM\CurrentControlSet\Control\GraphicsDrivers\MonitorDataStore [AutoColorManagementEnabled]` |
| Multi-Plane Overlay (MPO) | `gaming-disable-mpo` | Toggle | SUBJ | DEF: On / REC: On | `HKLM\SOFTWARE\Microsoft\Windows\Dwm [OverlayTestMode]` |
| Hardware Overlays | `gaming-disable-all-overlays` | Toggle | SUBJ | DEF: On / REC: On | `HKLM\SYSTEM\CurrentControlSet\Control\GraphicsDrivers [DisableOverlays]` |
| MPO Minimum Frame Rate Requirement | `gaming-disable-mpo-min-fps` | Toggle | SUBJ | DEF: On / REC: On | `HKLM\SOFTWARE\Microsoft\Windows\Dwm [OverlayMinFPS]` |

#### Network (3)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Network Throttling | `gaming-network-throttling` | Toggle | SUBJ | DEF: On / REC: On | `HKLM\Software\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile [NetworkThrottlingIndex]` |
| Nagle's Algorithm | `gaming-nagle-algorithm` | Toggle | SUBJ | DEF: On / REC: On | `HKLM\SYSTEM\CurrentControlSet\Services\Tcpip\Parameters\Interfaces [TcpAckFrequency, TCPNoDelay]` |
| DNS Server | `gaming-dns-server` | Selection | SUBJ | DEF: Automatic (DHCP) / REC: Automatic (DHCP) | `HKLM\SYSTEM\CurrentControlSet\Services\Tcpip\Parameters\Interfaces\{adapter}; HKLM\SYSTEM\CurrentControlSet\Services\Tcpip6\Parameters\Interfaces\{adapter}; HKLM\SYSTEM\CurrentControlSet\Services\Dnscache\InterfaceSpe...` |

#### Security (2)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Virtualization Based Security (VBS) | `gaming-virtualization-based-security` | Toggle | SUBJ | DEF: On / REC: Off | `HKLM\SYSTEM\CurrentControlSet\Control\DeviceGuard [EnableVirtualizationBasedSecurity, RequirePlatformSecurityFeatures, Locked]` |
| Memory Integrity (HVCI) | `gaming-memory-integrity` | Toggle | SUBJ LINK PARENT:gaming-virtualization-based-security | DEF: On / REC: Off | `HKLM\SYSTEM\CurrentControlSet\Control\DeviceGuard\Scenarios\HypervisorEnforcedCodeIntegrity [Enabled, Locked, WasEnabledBy]` |

#### Xbox (3)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Xbox Game DVR | `gaming-xbox-game-dvr` | Toggle | — | DEF: On / REC: Off | `HKCU\System\GameConfigStore; HKCU\Software\Microsoft\Windows\CurrentVersion\GameDVR; HKLM\SOFTWARE\Policies\Microsoft\Windows\GameDVR [GameDVR_Enabled, AppCaptureEnabled, AllowGameDVR]` |
| Game Bar Controller Access | `gaming-game-bar-controller` | Toggle | — | DEF: On / REC: Off | `HKCU\Software\Microsoft\GameBar [UseNexusForGameBarEnabled]` |
| Game Bar Tips and Hints | `gaming-game-bar-tips` | Toggle | — | DEF: On / REC: Off | `HKCU\Software\Microsoft\GameBar [ShowStartupPanel]` |

#### System Services (40)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Optimize Background Services | `gaming-performance-background-services` | Toggle | — | DEF: Off / REC: On | `HKLM\SYSTEM\CurrentControlSet\Control [ServicesPipeTimeout]` |
| SysMain Service (Superfetch) | `gaming-sysmain-service` | Selection | SUBJ WARN | DEF: Automatic (Recommended for HDD) / REC: Disabled (Recommended for SSD) | `HKLM\SYSTEM\CurrentControlSet\Services\SysMain [Start]` |
| Prefetch Feature | `gaming-performance-prefetch` | Toggle | SUBJ PARENT:gaming-sysmain-service | DEF: On / REC: Off | `HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management\PrefetchParameters [EnablePrefetcher]` |
| Windows Search Indexing Service | `gaming-windows-search-service` | Selection | SUBJ WARN | DEF: Automatic / REC: Manual (Recommended) | `HKLM\SYSTEM\CurrentControlSet\Services\WSearch [Start]` |
| Print Spooler Service | `gaming-print-spooler-service` | Selection | SUBJ | DEF: Automatic (Recommended) / REC: Automatic (Recommended) | `HKLM\SYSTEM\CurrentControlSet\Services\Spooler [Start]` |
| Connected User Experiences and Telemetry Service | `gaming-telemetry-service` | Selection | WARN | DEF: Automatic / REC: Disabled (Recommended) | `HKLM\SYSTEM\CurrentControlSet\Services\DiagTrack [Start]` |
| Connected Devices Platform Service | `gaming-connected-devices-platform-service` | Selection | SUBJ WARN | DEF: Automatic / REC: Manual (Recommended) | `HKLM\SYSTEM\CurrentControlSet\Services\CDPSvc; HKLM\SYSTEM\CurrentControlSet\Services\CDPUserSvc [Start]` |
| Program Compatibility Assistant Service | `gaming-compatibility-assistant-service` | Selection | DIFF_W10 | DEF: Automatic / REC: Manual (Recommended) | `HKLM\SYSTEM\CurrentControlSet\Services\PcaSvc [Start]` |
| Windows Error Reporting Service | `gaming-error-reporting-service` | Selection | — | DEF: Manual (Recommended) / REC: Manual (Recommended) | `HKLM\SYSTEM\CurrentControlSet\Services\WerSvc [Start]` |
| Geolocation Service | `gaming-geolocation-service` | Selection | — | DEF: Manual (Recommended) / REC: Manual (Recommended) | `HKLM\SYSTEM\CurrentControlSet\Services\lfsvc [Start]` |
| Retail Demo Service | `gaming-retail-demo-service` | Selection | — | DEF: Manual (Recommended) / REC: Manual (Recommended) | `HKLM\SYSTEM\CurrentControlSet\Services\RetailDemo [Start]` |
| Windows Insider Service | `gaming-insider-service` | Selection | — | DEF: Manual (Recommended) / REC: Manual (Recommended) | `HKLM\SYSTEM\CurrentControlSet\Services\wisvc [Start]` |
| Phone Service | `gaming-phone-service` | Selection | SUBJ | DEF: Manual (Recommended) / REC: Manual (Recommended) | `HKLM\SYSTEM\CurrentControlSet\Services\PhoneSvc [Start]` |
| Wallet Service | `gaming-wallet-service` | Selection | — | DEF: Manual (Recommended) / REC: Manual (Recommended) | `HKLM\SYSTEM\CurrentControlSet\Services\WalletService [Start]` |
| Smart Card Services | `gaming-smart-card-services` | Selection | — | DEF: Manual (Recommended) / REC: Manual (Recommended) | `HKLM\SYSTEM\CurrentControlSet\Services\SCardSvr; HKLM\SYSTEM\CurrentControlSet\Services\ScDeviceEnum; HKLM\SYSTEM\CurrentControlSet\Services\SCPolicySvc [Start]` |
| Downloaded Maps Manager | `gaming-maps-broker-service` | Selection | — | DEF: Automatic / REC: Manual (Recommended) | `HKLM\SYSTEM\CurrentControlSet\Services\MapsBroker [Start]` |
| Fax Service | `gaming-fax-service` | Selection | DIFF_W10 | DEF: Disabled (Recommended) / REC: Disabled (Recommended) | `HKLM\SYSTEM\CurrentControlSet\Services\Fax [Start]` |
| Windows Media Player Network Sharing Service | `gaming-wmp-network-service` | Selection | — | DEF: Manual / REC: Disabled (Recommended) | `HKLM\SYSTEM\CurrentControlSet\Services\WMPNetworkSvc [Start]` |
| Windows Mixed Reality OpenXR Service | `gaming-mixed-reality-service` | Selection | DIFF_W10 | DEF: Disabled / REC: Manual (Recommended) | `HKLM\SYSTEM\CurrentControlSet\Services\MixedRealityOpenXRSvc [Start]` |
| Windows Mobile Hotspot Service | `gaming-mobile-hotspot-service` | Selection | SUBJ | DEF: Manual (Recommended) / REC: Manual (Recommended) | `HKLM\SYSTEM\CurrentControlSet\Services\icssvc [Start]` |
| Microsoft Windows SMS Router Service | `gaming-sms-router-service` | Selection | — | DEF: Manual (Recommended) / REC: Manual (Recommended) | `HKLM\SYSTEM\CurrentControlSet\Services\SmsRouter [Start]` |
| Parental Controls Service | `gaming-parental-controls-service` | Selection | SUBJ | DEF: Manual (Recommended) / REC: Manual (Recommended) | `HKLM\SYSTEM\CurrentControlSet\Services\WpcMonSvc [Start]` |
| Payments and NFC/SE Manager | `gaming-payments-nfc-service` | Selection | — | DEF: Manual (Recommended) / REC: Manual (Recommended) | `HKLM\SYSTEM\CurrentControlSet\Services\SEMgrSvc [Start]` |
| Spot Verifier Service | `gaming-spot-verifier-service` | Selection | — | DEF: Manual (Recommended) / REC: Manual (Recommended) | `HKLM\SYSTEM\CurrentControlSet\Services\svsvc [Start]` |
| Remote Access Connection Manager | `gaming-remote-access-manager` | Selection | SUBJ DIFF_W10 | DEF: Manual (Recommended) / REC: Manual (Recommended) | `HKLM\SYSTEM\CurrentControlSet\Services\RasMan [Start]` |
| Remote Access Auto Connection Manager | `gaming-remote-access-auto` | Selection | SUBJ | DEF: Manual (Recommended) / REC: Manual (Recommended) | `HKLM\SYSTEM\CurrentControlSet\Services\RasAuto [Start]` |
| Remote Desktop Services | `gaming-remote-desktop-services` | Selection | SUBJ WARN | DEF: Manual (Recommended) / REC: Manual (Recommended) | `HKLM\SYSTEM\CurrentControlSet\Services\TermService [Start]` |
| Remote Desktop Configuration | `gaming-remote-desktop-configuration` | Selection | SUBJ | DEF: Manual (Recommended) / REC: Manual (Recommended) | `HKLM\SYSTEM\CurrentControlSet\Services\SessionEnv [Start]` |
| Remote Desktop Services UserMode Port Redirector | `gaming-remote-desktop-port-redirector` | Selection | SUBJ | DEF: Manual (Recommended) / REC: Manual (Recommended) | `HKLM\SYSTEM\CurrentControlSet\Services\UmRdpService [Start]` |
| Xbox Live Auth Manager | `gaming-xbox-auth-manager` | Selection | SUBJ WARN | DEF: Manual (Recommended) / REC: Manual (Recommended) | `HKLM\SYSTEM\CurrentControlSet\Services\XblAuthManager [Start]` |
| Xbox Live Game Save | `gaming-xbox-game-save` | Selection | SUBJ | DEF: Manual (Recommended) / REC: Manual (Recommended) | `HKLM\SYSTEM\CurrentControlSet\Services\XblGameSave [Start]` |
| Xbox Live Networking Service | `gaming-xbox-networking` | Selection | SUBJ | DEF: Manual (Recommended) / REC: Manual (Recommended) | `HKLM\SYSTEM\CurrentControlSet\Services\XboxNetApiSvc [Start]` |
| Windows Biometric Service | `gaming-biometric-service` | Selection | SUBJ | DEF: Manual (Recommended) / REC: Manual (Recommended) | `HKLM\SYSTEM\CurrentControlSet\Services\WbioSrvc [Start]` |
| Touch Keyboard and Handwriting Panel Service | `gaming-touch-keyboard-service` | Selection | SUBJ WARN DIFF_W10 CODE | DEF: Automatic (Recommended) / REC: Automatic (Recommended) | `HKLM\SYSTEM\CurrentControlSet\Services\TabletInputService; HKLM\SYSTEM\CurrentControlSet\Services\TextInputManagementService; HKCU\Software\Microsoft\input [Start, Start, IsInputAppPreloadEnabled, Script]` |
| Telephony Service | `gaming-telephony-service` | Selection | SUBJ WARN | DEF: Manual (Recommended) / REC: Manual (Recommended) | `HKLM\SYSTEM\CurrentControlSet\Services\TapiSrv [Start]` |
| Sensor Monitoring Service | `gaming-sensor-monitoring-service` | Selection | — | DEF: Manual (Recommended) / REC: Manual (Recommended) | `HKLM\SYSTEM\CurrentControlSet\Services\SensrSvc [Start]` |
| Sensor Data Service | `gaming-sensor-data-service` | Selection | — | DEF: Manual (Recommended) / REC: Manual (Recommended) | `HKLM\SYSTEM\CurrentControlSet\Services\SensorDataService [Start]` |
| Windows AI Fabric Service | `gaming-ai-fabric-service` | Selection | BUILD[22000.0-*] | DEF: Automatic / REC: Disabled (Recommended) | `HKLM\SYSTEM\CurrentControlSet\Services\WSAIFabricSvc [Start]` |
| Internet Connection Sharing (ICS) Service | `gaming-ics-service` | Selection | SUBJ WARN | DEF: Manual (Recommended) / REC: Manual (Recommended) | `HKLM\SYSTEM\CurrentControlSet\Services\SharedAccess [Start]` |
| Storage Service | `gaming-storage-service` | Selection | SUBJ WARN | DEF: Automatic / REC: Manual (Recommended) | `HKLM\SYSTEM\CurrentControlSet\Services\StorSvc [Start]` |

#### Scheduled Tasks (17)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Microsoft Compatibility Appraiser Task | `gaming-task-compatibility-appraiser` | Toggle | — | DEF: On / REC: Off | `\Microsoft\Windows\Application Experience\Microsoft Compatibility Appraiser [Microsoft Compatibility Appraiser]` |
| Program Data Updater Task | `gaming-task-program-data-updater` | Toggle | — | DEF: On / REC: Off | `\Microsoft\Windows\Application Experience\ProgramDataUpdater [ProgramDataUpdater]` |
| Customer Experience Improvement Program Consolidator | `gaming-task-ceip-consolidator` | Toggle | — | DEF: On / REC: Off | `\Microsoft\Windows\Customer Experience Improvement Program\Consolidator [Consolidator]` |
| USB CEIP Task | `gaming-task-usb-ceip` | Toggle | — | DEF: On / REC: Off | `\Microsoft\Windows\Customer Experience Improvement Program\UsbCeip [UsbCeip]` |
| Disk Diagnostic Data Collector Task | `gaming-task-disk-diagnostic` | Toggle | — | DEF: On / REC: Off | `\Microsoft\Windows\DiskDiagnostic\Microsoft-Windows-DiskDiagnosticDataCollector [Microsoft-Windows-DiskDiagnosticDataCollector]` |
| Feedback DmClient Task | `gaming-task-feedback-dmclient` | Toggle | — | DEF: On / REC: Off | `\Microsoft\Windows\Feedback\Siuf\DmClient [DmClient]` |
| Feedback DmClient Scenario Download Task | `gaming-task-feedback-dmclient-download` | Toggle | — | DEF: On / REC: Off | `\Microsoft\Windows\Feedback\Siuf\DmClientOnScenarioDownload [DmClientOnScenarioDownload]` |
| Windows Error Reporting Queue Task | `gaming-task-error-reporting-queue` | Toggle | — | DEF: On / REC: Off | `\Microsoft\Windows\Windows Error Reporting\QueueReporting [QueueReporting]` |
| Software Quality Metrics Task | `gaming-task-sqm` | Toggle | — | DEF: On / REC: Off | `\Microsoft\Windows\PI\Sqm-Tasks [Sqm-Tasks]` |
| MAR (Malicious Software Removal) Backup Task | `gaming-task-mare-backup` | Toggle | — | DEF: On / REC: Off | `\Microsoft\Windows\Application Experience\MareBackup [MareBackup]` |
| Startup App Task | `gaming-task-startup-app` | Toggle | — | DEF: On / REC: Off | `\Microsoft\Windows\Application Experience\StartupAppTask [StartupAppTask]` |
| Maps Update Task | `gaming-task-maps-update` | Toggle | — | DEF: Off / REC: Off | `\Microsoft\Windows\Maps\MapsUpdateTask [MapsUpdateTask]` |
| AutoChk Proxy Task | `gaming-task-autochk-proxy` | Toggle | — | DEF: On / REC: Off | `\Microsoft\Windows\Autochk\Proxy [Proxy]` |
| Family Safety Monitor Task | `gaming-task-family-safety` | Toggle | SUBJ | DEF: On / REC: Off | `\Microsoft\Windows\Shell\FamilySafetyMonitor [FamilySafetyMonitor]` |
| Power Efficiency Diagnostics Task | `gaming-task-power-efficiency` | Toggle | — | DEF: On / REC: Off | `\Microsoft\Windows\Power Efficiency Diagnostics\AnalyzeSystem [AnalyzeSystem]` |
| Windows AI Tasks | `gaming-task-windows-ai` | Toggle | BUILD[22000.0-*] | DEF: On / REC: Off | `\Microsoft\Windows\WindowsAI\RecallConfiguration; \Microsoft\Windows\WindowsAI\RecallPipeline [RecallConfiguration, RecallPipeline]` |
| Office Actions Server Task | `gaming-task-office-actions-server` | Toggle | — | DEF: On / REC: Off | `\Microsoft\Office\Office Actions Server [Office Actions Server]` |

#### Visual Effects (18)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Visual Effects | `visual-effects-mode` | Selection | SUBJ LINK | DEF: Let Windows choose what's best for my computer / REC: Custom | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\VisualEffects [VisualFXSetting]` |
| Animate controls and elements inside windows | `ui-effects` | Toggle | SUBJ | DEF: On / REC: Off | `HKCU\Control Panel\Desktop [UserPreferencesMask]` |
| Animate windows when minimizing and maximizing | `window-animation` | Toggle | SUBJ | DEF: On / REC: Off | `HKCU\Control Panel\Desktop\WindowMetrics [MinAnimate]` |
| Animations in the taskbar | `taskbar-animations` | Toggle | SUBJ | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [TaskbarAnimations]` |
| Enable Peek | `enable-peek` | Toggle | SUBJ | DEF: On / REC: On | `HKCU\Software\Microsoft\Windows\DWM [EnableAeroPeek]` |
| Fade or slide menus into view | `menu-animation` | Toggle | SUBJ | DEF: On / REC: Off | `HKCU\Control Panel\Desktop [UserPreferencesMask]` |
| Fade or slide ToolTips into view | `fade-tooltip` | Toggle | SUBJ | DEF: On / REC: Off | `HKCU\Control Panel\Desktop [UserPreferencesMask]` |
| Fade out menu items after clicking | `fade-menu-items` | Toggle | SUBJ | DEF: On / REC: Off | `HKCU\Control Panel\Desktop [UserPreferencesMask]` |
| Save taskbar thumbnail previews | `taskbar-thumbnails` | Toggle | SUBJ | DEF: Off / REC: Off | `HKCU\Software\Microsoft\Windows\DWM [AlwaysHibernateThumbnails]` |
| Show shadows under mouse pointer | `mouse-shadow` | Toggle | SUBJ | DEF: Off / REC: Off | `HKCU\Control Panel\Desktop [UserPreferencesMask]` |
| Show shadows under windows | `window-shadows` | Toggle | SUBJ | DEF: On / REC: Off | `HKCU\Control Panel\Desktop [UserPreferencesMask]` |
| Show thumbnails instead of icons | `show-thumbnails` | Toggle | SUBJ | DEF: On / REC: On | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [IconsOnly]` |
| Show translucent selection rectangle | `translucent-selection` | Toggle | SUBJ | DEF: On / REC: On | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [ListviewAlphaSelect]` |
| Show window contents while dragging | `drag-full-windows` | Toggle | SUBJ | DEF: On / REC: On | `HKCU\Control Panel\Desktop [DragFullWindows]` |
| Slide open combo boxes | `combo-box-animation` | Toggle | SUBJ | DEF: On / REC: Off | `HKCU\Control Panel\Desktop [UserPreferencesMask]` |
| Smooth edges of screen fonts | `font-smoothing` | Toggle | SUBJ | DEF: On / REC: On | `HKCU\Control Panel\Desktop [FontSmoothing]` |
| Smooth-scroll list boxes | `smooth-scroll-listboxes` | Toggle | SUBJ | DEF: On / REC: Off | `HKCU\Control Panel\Desktop [UserPreferencesMask]` |
| Use drop shadows for icon labels on the desktop | `drop-shadows` | Toggle | SUBJ | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [ListviewShadow]` |

#### Accessibility (7)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Always show scrollbars | `explorer-always-show-scrollbars` | Toggle | SUBJ BUILD[26300.0-*] | DEF: — / REC: — | `HKCU\Control Panel\Accessibility [DynamicScrollbars]` |
| Narrator Win+Ctrl+Enter Hotkey | `gaming-narrator-hotkey` | Toggle | SUBJ | DEF: On / REC: Off | `HKCU\Software\Microsoft\Narrator\NoRoam [WinEnterLaunchEnabled]` |
| StickyKeys Hotkey (Shift×5) | `accessibility-stickykeys-hotkey` | Toggle | SUBJ | DEF: On / REC: Off | `HKCU\Control Panel\Accessibility\StickyKeys [Flags]` |
| FilterKeys Hotkey (Right Shift 8s) | `accessibility-filterkeys-hotkey` | Toggle | SUBJ | DEF: On / REC: Off | `HKCU\Control Panel\Accessibility\Keyboard Response [Flags]` |
| ToggleKeys Hotkey (Num Lock 5s) | `accessibility-togglekeys-hotkey` | Toggle | SUBJ | DEF: On / REC: Off | `HKCU\Control Panel\Accessibility\ToggleKeys [Flags]` |
| MouseKeys Hotkey (Alt+Shift+NumLock) | `accessibility-mousekeys-hotkey` | Toggle | SUBJ | DEF: On / REC: Off | `HKCU\Control Panel\Accessibility\MouseKeys [Flags]` |
| High Contrast Hotkey (Alt+Shift+PrtScn) | `accessibility-highcontrast-hotkey` | Toggle | SUBJ | DEF: On / REC: Off | `HKCU\Control Panel\Accessibility\HighContrast [Flags]` |

### Privacy (98)

#### Security (12)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| User Account Control Level | `security-uac-level` | Selection | — | DEF: Notify when apps try to make changes / REC: Notify when apps try to make changes | `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System [ConsentPromptBehaviorAdmin, PromptOnSecureDesktop]` |
| Workplace Join Message Prompts | `security-workplace-join-messages` | Toggle | — | DEF: On / REC: Off | `HKLM\SOFTWARE\Policies\Microsoft\Windows\WorkplaceJoin; HKCU\SOFTWARE\Policies\Microsoft\Windows\WorkplaceJoin [BlockAADWorkplaceJoin]` |
| BitLocker Auto Encryption | `security-bitlocker-auto-encryption` | Toggle | SUBJ BUILD[22000.0-*] | DEF: On / REC: Off | `HKLM\SYSTEM\CurrentControlSet\Control\BitLocker [PreventDeviceEncryption]` |
| Firmware Startup Programs (WPBT) | `security-wpbt-execution` | Toggle | SUBJ | DEF: On / REC: On | `HKLM\SYSTEM\CurrentControlSet\Control\Session Manager [DisableWpbtExecution]` |
| WiFi-Sense | `security-wifi-sense` | Toggle | — | DEF: — / REC: Off | `HKLM\Software\Microsoft\PolicyManager\default\WiFi\AllowWiFiHotSpotReporting; HKLM\Software\Microsoft\PolicyManager\default\WiFi\AllowAutoConnectToWiFiSenseHotspots [Value]` |
| Automatic Maintenance | `security-automatic-maintenance` | Toggle | — | DEF: On / REC: Off | `HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Schedule\Maintenance [MaintenanceDisabled]` |
| Windows Error Reporting | `security-error-reporting` | Toggle | — | DEF: On / REC: Off | `HKLM\SOFTWARE\Policies\Microsoft\Windows\Windows Error Reporting; HKCU\SOFTWARE\Policies\Microsoft\Windows\Windows Error Reporting [Disabled]` |
| Remote Assistance | `security-remote-assistance` | Toggle | — | DEF: On / REC: Off | `HKLM\SYSTEM\CurrentControlSet\Control\Remote Assistance [fAllowToGetHelp]` |
| Smart App Control | `security-smart-app-control` | Selection | SUBJ BUILD[22621.0-*] | DEF: Evaluation Mode / REC: — | `HKLM\SYSTEM\CurrentControlSet\Control\CI\Policy [VerifiedAndReputablePolicyState]` |
| Developer Mode | `security-developer-mode` | Toggle | SUBJ | DEF: Off / REC: Off | `HKLM\Software\Microsoft\Windows\CurrentVersion\AppModelUnlock [AllowDevelopmentWithoutDevLicense]` |
| PowerShell Execution Policy | `security-powershell-execution-policy` | Selection | SUBJ | DEF: Restricted / REC: RemoteSigned | `HKCU\Software\Microsoft\PowerShell\1\ShellIds\Microsoft.PowerShell; HKLM\Software\Microsoft\PowerShell\1\ShellIds\Microsoft.PowerShell [ExecutionPolicy]` |
| Choose where to get apps | `security-app-install-source` | Selection | — | DEF: Anywhere / REC: — | `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer [AicEnabled]` |

#### Content Delivery & Advertising (11)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Ads, Suggestions and Promotional Content | `privacy-ads-promotional-master` | Selection | LINK | DEF: Custom / REC: Deny | `HKCU\Software\Winhance\Settings [AdsPromotionalContentMode]` |
| Content Delivery | `privacy-content-delivery-allowed` | Toggle | — | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager [ContentDeliveryAllowed]` |
| Subscribed Content | `privacy-subscribed-content` | Toggle | — | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager [SubscribedContentEnabled]` |
| Feature Management | `privacy-feature-management` | Toggle | — | DEF: Off / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager [FeatureManagementEnabled]` |
| Soft Landing Experiences | `privacy-soft-landing` | Toggle | — | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager [SoftLandingEnabled]` |
| OEM Pre-installed Apps | `privacy-oem-preinstalled-apps` | Toggle | — | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager [OemPreInstalledAppsEnabled]` |
| Pre-installed Suggested Apps | `privacy-preinstalled-apps` | Toggle | — | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager [PreInstalledAppsEnabled]` |
| Pre-installed Apps History Tracking | `privacy-preinstalled-apps-ever` | Toggle | — | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager [PreInstalledAppsEverEnabled]` |
| Silent App Installation | `privacy-silent-installed-apps` | Toggle | — | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager [SilentInstalledAppsEnabled]` |
| Show suggested apps when sharing | `privacy-share-suggested-apps` | Toggle | BUILD[26100.9445-26100.2147483647,26200.9445-26200.2147483647,26300.0-*] | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\CDP [EnablePromotionalAppsForShare]` |
| Get Started app at sign-in | `privacy-get-started` | Toggle | BUILD[22000.0-*] | DEF: On / REC: Off | `HKLM\SOFTWARE\Policies\Microsoft\Windows\CloudContent [DisableGetStarted]` |

#### Lock Screen (4)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Lock Screen | `privacy-lock-screen` | Toggle | SUBJ | DEF: On / REC: On | `HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon [DisableLockWorkstation]` |
| Windows Spotlight on Lock Screen | `privacy-rotating-lock-screen` | Toggle | LINK PARENT:privacy-lock-screen | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager [RotatingLockScreenEnabled, SubscribedContent-338387Enabled]` |
| Lock Screen Fun Facts and Tips | `privacy-lock-screen-overlay` | Toggle | PARENT:privacy-lock-screen | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager [RotatingLockScreenOverlayEnabled]` |
| Show Lock Screen Before Sign-In | `privacy-show-lock-screen` | Toggle | SUBJ | DEF: On / REC: — | `HKLM\SOFTWARE\Policies\Microsoft\Windows\Personalization [NoLockScreen]` |

#### General (6)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Let apps show me personalized ads by using my advertising ID | `privacy-advertising-id` | Toggle | DIFF_W10 | DEF: Off / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo; HKCU\Software\Microsoft\Windows\CurrentVersion\CPSS\Store\AdvertisingInfo; HKCU\SOFTWARE\Policies\Microsoft\Windows\AdvertisingInfo; HKLM\SOFTWARE\Polici...` |
| Let websites show me locally relevant content by accessing my language list | `privacy-language-list` | Toggle | — | DEF: On / REC: Off | `HKCU\Control Panel\International\User Profile [HttpAcceptLanguageOptOut]` |
| Let Windows improve Start and search results by tracking app launches | `privacy-app-launch-tracking` | Toggle | — | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [Start_TrackProgs]` |
| Show me suggested content in the Settings app | `privacy-settings-content` | Toggle | LINK | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager [SubscribedContent-338393Enabled, SubscribedContent-353694Enabled, SubscribedContent-353696Enabled]` |
| Show the Home page in Settings | `privacy-settings-home` | Toggle | SUBJ BUILD[22000.0-*] | DEF: On / REC: — | `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\Explorer [SettingsPageVisibility]` |
| Settings App Notifications | `privacy-settings-notifications` | Toggle | — | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\SystemSettings\AccountNotifications [EnableAccountNotifications]` |

#### Speech (3)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Online Speech Recognition | `privacy-speech-recognition` | Toggle | — | DEF: Off / REC: Off | `HKCU\Software\Microsoft\Speech_OneCore\Settings\OnlineSpeechPrivacy; HKCU\SOFTWARE\Policies\Microsoft\InputPersonalization; HKLM\SOFTWARE\Policies\Microsoft\InputPersonalization [HasAccepted, AllowInputPersonalization]` |
| Narrator Online Services | `privacy-narrator-online-services` | Toggle | — | DEF: On / REC: Off | `HKCU\Software\Microsoft\Narrator\NoRoam [OnlineServicesEnabled]` |
| Narrator Scripting Support | `privacy-narrator-scripting` | Toggle | — | DEF: On / REC: Off | `HKCU\Software\Microsoft\Narrator\NoRoam [ScriptingEnabled]` |

#### Inking and typing personalization (1)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Custom Inking and Typing Dictionary | `privacy-inking-typing-dictionary` | Toggle | — | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\CPSS\Store\InkingAndTypingPersonalization; HKCU\Software\Microsoft\Personalization\Settings; HKCU\Software\Microsoft\InputPersonalization; HKCU\Software\Microsoft\InputPe...` |

#### Diagnostics & Feedback (4)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Send optional diagnostic data | `privacy-diagnostics` | Toggle | DIFF_W10 | DEF: Off / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Diagnostics\DiagTrack; HKCU\SOFTWARE\Policies\Microsoft\Windows\DataCollection; HKCU\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\DataCollection; HKLM\SOFTWARE\Micr...` |
| Improve inking and typing | `privacy-improve-inking-typing` | Toggle | LINK | DEF: On / REC: Off | `HKCU\Software\Microsoft\Input\TIPC; HKCU\Software\Microsoft\Windows\CurrentVersion\CPSS\Store\ImproveInkingAndTyping [Enabled, Value]` |
| Tailored Experiences | `privacy-tailored-experiences` | Toggle | — | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Privacy; HKCU\Software\Policies\Microsoft\Windows\CloudContent; HKLM\Software\Policies\Microsoft\Windows\CloudContent [TailoredExperiencesWithDiagnosticDataEnabled, Disab...` |
| Allow Windows to ask you for feedback | `privacy-feedback-frequency` | Toggle | — | DEF: On / REC: Off | `HKCU\SOFTWARE\Policies\Microsoft\Windows\DataCollection; HKLM\SOFTWARE\Policies\Microsoft\Windows\DataCollection; HKCU\SOFTWARE\Microsoft\Siuf\Rules [DoNotShowFeedbackNotifications, NumberOfSIUFInPeriod]` |

#### Activity History (2)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Activity History | `privacy-activity-history` | Toggle | BUILD[0.0-21999.2147483647] | DEF: On / REC: Off | `HKCU\SOFTWARE\Policies\Microsoft\Windows\System; HKLM\SOFTWARE\Policies\Microsoft\Windows\System [PublishUserActivities]` |
| Timeline Suggestions | `privacy-timeline-suggestions` | Toggle | BUILD[0.0-21999.2147483647] | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager [SubscribedContent-353698Enabled]` |

#### Search permissions (6)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Search history on this device | `privacy-search-history` | Toggle | — | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\SearchSettings [IsDeviceSearchHistoryEnabled]` |
| Show search highlights | `privacy-search-highlights` | Toggle | — | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\SearchSettings [IsDynamicSearchBoxEnabled]` |
| Show Microsoft Store suggestions in search | `privacy-search-store-suggestions` | Toggle | BUILD[26100.9445-26100.2147483647,26200.9445-26200.2147483647,26300.0-*] | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\SearchSettings [IsStoreSuggestionsEnabled]` |
| Cloud Content Search for Microsoft account | `privacy-search-msa-cloud` | Toggle | — | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\SearchSettings [IsMSACloudSearchEnabled]` |
| Cloud Content Search for Work or School account | `privacy-search-aad-cloud` | Toggle | — | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\SearchSettings [IsAADCloudSearchEnabled]` |
| Allow Cortana | `privacy-allow-cortana` | Toggle | — | DEF: On / REC: Off | `HKLM\SOFTWARE\Policies\Microsoft\Windows\Windows Search; HKCU\SOFTWARE\Policies\Microsoft\Windows\Windows Search [AllowCortana]` |

#### App Permissions (6)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Location Services | `privacy-location-services` | Toggle | DIFF_W10 | DEF: Off / REC: Off | `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\location; HKCU\SOFTWARE\Policies\Microsoft\Windows\LocationAndSensors; HKLM\SOFTWARE\Policies\Microsoft\Windows\LocationAndSensors [V...` |
| Camera Access | `privacy-camera-access` | Toggle | SUBJ | DEF: On / REC: On | `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\webcam [Value]` |
| Microphone Access | `privacy-microphone-access` | Toggle | SUBJ | DEF: On / REC: On | `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone [Value]` |
| Account Info Access | `privacy-account-info-access` | Toggle | — | DEF: On / REC: Off | `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\userAccountInformation [Value]` |
| App Diagnostic Access | `privacy-app-diagnostic-access` | Toggle | — | DEF: On / REC: Off | `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\appDiagnostics [Value]` |
| OneDrive Automatic Backups | `privacy-onedrive-auto-backup` | Toggle | SUBJ | DEF: On / REC: Off | `HKLM\SOFTWARE\Policies\Microsoft\OneDrive; HKCU\SOFTWARE\Policies\Microsoft\OneDrive [KFMBlockOptIn]` |

#### Windows AI (25)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Windows Copilot | `privacy-turn-off-copilot` | Toggle | BUILD[22000.0-*] | DEF: On / REC: Off | `HKCU\Software\Policies\Microsoft\Windows\WindowsCopilot; HKLM\Software\Policies\Microsoft\Windows\WindowsCopilot [TurnOffWindowsCopilot]` |
| AI Data Analysis | `privacy-disable-ai-data-analysis` | Toggle | BUILD[22000.0-*] | DEF: On / REC: Off | `HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsAI [DisableAIDataAnalysis]` |
| Recall Enablement | `privacy-block-recall-enablement` | Toggle | BUILD[22000.0-*] | DEF: On / REC: Off | `HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsAI [AllowRecallEnablement]` |
| Recall Saving Snapshots | `privacy-disable-recall-snapshots` | Toggle | BUILD[22000.0-*] | DEF: On / REC: Off | `HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsAI [TurnOffSavingSnapshots]` |
| Click to Do | `privacy-disable-click-to-do` | Toggle | BUILD[22000.0-*] | DEF: On / REC: Off | `HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsAI [DisableClickToDo]` |
| AI Settings Agent | `privacy-disable-settings-agent` | Toggle | BUILD[22000.0-*] | DEF: On / REC: Off | `HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsAI [DisableSettingsAgent]` |
| AI Agent Connectors | `privacy-disable-agent-connectors` | Toggle | BUILD[22000.0-*] | DEF: On / REC: Off | `HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsAI [DisableAgentConnectors]` |
| AI Agent Workspaces | `privacy-disable-agent-workspaces` | Toggle | BUILD[22000.0-*] | DEF: On / REC: Off | `HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsAI [DisableAgentWorkspaces]` |
| Remote AI Agent Connectors | `privacy-disable-remote-agent-connectors` | Toggle | BUILD[22000.0-*] | DEF: On / REC: Off | `HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsAI [DisableRemoteAgentConnectors]` |
| Copilot Hardware Key | `privacy-disable-copilot-hardware-key` | Toggle | BUILD[22000.0-*] | DEF: On / REC: Off | `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\CopilotKey [SetCopilotHardwareKey]` |
| Copilot Runtime | `privacy-disable-copilot-runtime` | Toggle | BUILD[22000.0-*] | DEF: On / REC: Off | `HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsAI [AllowCopilotRuntime]` |
| Copilot Availability | `privacy-copilot-unavailable` | Toggle | BUILD[22000.0-*] DIFF_W10 | DEF: Off / REC: Off | `HKCU\Software\Microsoft\Windows\Shell\Copilot [IsCopilotAvailable]` |
| Bing Chat Eligibility | `privacy-disable-bing-chat` | Toggle | BUILD[22000.0-*] DIFF_W10 | DEF: Off / REC: Off | `HKCU\Software\Microsoft\Windows\Shell\Copilot\BingChat [IsUserEligible]` |
| Generative AI Access | `privacy-deny-generative-ai-access` | Toggle | BUILD[22000.0-*] | DEF: On / REC: Off | `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\generativeAI; HKLM\SOFTWARE\Policies\Microsoft\Windows\AppPrivacy [Value, LetAppsAccessGenerativeAI]` |
| System AI Models Access | `privacy-deny-system-ai-models` | Toggle | BUILD[22000.0-*] | DEF: On / REC: Off | `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\systemAIModels; HKLM\SOFTWARE\Policies\Microsoft\Windows\AppPrivacy [Value, RecordUsageData, LetAppsAccessSystemAIModels]` |
| Copilot Microphone Access | `privacy-deny-copilot-microphone` | Toggle | BUILD[22000.0-*] | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone\Microsoft.Copilot_8wekyb3d8bbwe; HKCU\Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\micro...` |
| Paint AI Image Creator | `privacy-disable-paint-ai-image-creator` | Toggle | BUILD[22000.0-*] | DEF: On / REC: Off | `HKLM\SOFTWARE\Policies\Microsoft\Paint [DisableImageCreator]` |
| Paint AI Cocreator | `privacy-disable-paint-ai-cocreator` | Toggle | BUILD[22000.0-*] | DEF: On / REC: Off | `HKLM\SOFTWARE\Policies\Microsoft\Paint [DisableCocreator]` |
| Notepad AI Features | `privacy-notepad-ai-features` | Toggle | BUILD[22000.0-*] | DEF: On / REC: Off | `HKLM\SOFTWARE\Policies\WindowsNotepad [DisableAIFeatures]` |
| Paint Generative Fill | `privacy-disable-paint-generative-fill` | Toggle | BUILD[22000.0-*] | DEF: On / REC: Off | `HKLM\SOFTWARE\Policies\Microsoft\Paint [DisableGenerativeFill]` |
| Paint Generative Erase | `privacy-disable-paint-generative-erase` | Toggle | BUILD[22000.0-*] | DEF: On / REC: Off | `HKLM\SOFTWARE\Policies\Microsoft\Paint [DisableGenerativeErase]` |
| Paint Remove Background | `privacy-disable-paint-remove-background` | Toggle | BUILD[22000.0-*] | DEF: On / REC: Off | `HKLM\SOFTWARE\Policies\Microsoft\Paint [DisableRemoveBackground]` |
| Input Insights | `privacy-disable-input-insights` | Toggle | BUILD[22000.0-*] | DEF: On / REC: Off | `HKCU\Software\Microsoft\input\Settings [InsightsEnabled]` |
| Copilot Nudges | `privacy-disable-copilot-nudges` | Toggle | BUILD[22000.0-*] | DEF: On / REC: Off | `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced [ShowCopilotNudges]` |
| AI Consumer Content | `privacy-disable-consumer-ai-content` | Toggle | BUILD[22000.0-*] | DEF: On / REC: Off | `HKLM\SOFTWARE\Policies\Microsoft\Windows\CloudContent [DisableConsumerAccountStateContent]` |

#### Microsoft Edge AI (12)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Edge Copilot CDP Page Context | `privacy-edge-copilot-cdp-page-context` | Toggle | — | DEF: On / REC: Off | `HKLM\SOFTWARE\Policies\Microsoft\Edge [CopilotCDPPageContext]` |
| Edge Copilot Page Context | `privacy-edge-copilot-page-context` | Toggle | — | DEF: On / REC: Off | `HKLM\SOFTWARE\Policies\Microsoft\Edge [CopilotPageContext]` |
| Edge Copilot Sidebar | `privacy-edge-copilot-sidebar` | Toggle | — | DEF: On / REC: Off | `HKLM\SOFTWARE\Policies\Microsoft\Edge [HubsSidebarEnabled]` |
| Edge Entra Copilot Page Context | `privacy-edge-entra-copilot` | Toggle | — | DEF: On / REC: Off | `HKLM\SOFTWARE\Policies\Microsoft\Edge [EdgeEntraCopilotPageContext]` |
| Edge M365 Copilot Chat Icon | `privacy-edge-m365-copilot-icon` | Toggle | — | DEF: On / REC: Off | `HKLM\SOFTWARE\Policies\Microsoft\Edge [Microsoft365CopilotChatIconEnabled]` |
| Edge AI History Search | `privacy-edge-ai-history-search` | Toggle | — | DEF: On / REC: Off | `HKLM\SOFTWARE\Policies\Microsoft\Edge [EdgeHistoryAISearchEnabled]` |
| Edge Inline AI Compose | `privacy-edge-inline-compose` | Toggle | — | DEF: On / REC: Off | `HKLM\SOFTWARE\Policies\Microsoft\Edge [ComposeInlineEnabled]` |
| Edge Local AI Model Settings | `privacy-edge-local-ai-model` | Toggle | — | DEF: On / REC: Off | `HKLM\SOFTWARE\Policies\Microsoft\Edge [GenAILocalFoundationalModelSettings]` |
| Edge Built-in AI APIs | `privacy-edge-builtin-ai-apis` | Toggle | — | DEF: On / REC: Off | `HKLM\SOFTWARE\Policies\Microsoft\Edge [BuiltInAIAPIsEnabled]` |
| Edge AI Generated Themes | `privacy-edge-ai-themes` | Toggle | — | DEF: On / REC: Off | `HKLM\SOFTWARE\Policies\Microsoft\Edge [AIGenThemesEnabled]` |
| Edge DevTools AI | `privacy-edge-devtools-ai` | Toggle | — | DEF: On / REC: Off | `HKLM\SOFTWARE\Policies\Microsoft\Edge [DevToolsGenAiSettings]` |
| Edge Share History with Copilot | `privacy-edge-share-history-copilot` | Toggle | — | DEF: On / REC: Off | `HKLM\SOFTWARE\Policies\Microsoft\Edge [ShareBrowsingHistoryWithCopilotSearchAllowed]` |

#### Microsoft Office AI (6)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Office AI Training | `privacy-office-ai-training` | Toggle | — | DEF: On / REC: Off | `HKCU\Software\Policies\Microsoft\office\16.0\common\ai\training [optionalconnectedexperiencesenabled]` |
| Office Connected Services | `privacy-office-connected-services` | Toggle | — | DEF: On / REC: Off | `HKCU\Software\Policies\Microsoft\office\16.0\common\privacy [controllerconnectedservicesenabled, usercontentdisabled]` |
| Word Copilot | `privacy-word-copilot` | Toggle | — | DEF: On / REC: Off | `HKCU\Software\Microsoft\Office\16.0\Word\Options [EnableCopilot]` |
| Excel Copilot | `privacy-excel-copilot` | Toggle | — | DEF: On / REC: Off | `HKCU\Software\Microsoft\Office\16.0\Excel\Options [EnableCopilot]` |
| OneNote Copilot | `privacy-onenote-copilot` | Toggle | — | DEF: On / REC: Off | `HKCU\Software\Microsoft\Office\16.0\OneNote\Options\Other [EnableCopilot, EnableCopilotNotebooks, EnableCopilotSkittle]` |
| Office AI Content Safety | `privacy-office-content-safety-ai` | Toggle | — | DEF: On / REC: Off | `HKCU\Software\Policies\Microsoft\office\16.0\common\ai [contentsafetyserviceenabled]` |

### Power (53)

#### General / Uncategorized (1)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Power Plan | `power-plan-selection` | KeyedSelection | SUBJ | DEF: — / REC: — | ` [Scheme GUID]` |

#### Display (1)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Turn off the display | `power-display-timeout` | Selection | SUBJ | DEF: 10 minutes / REC: 15 minutes | `7516b95f-f776-4464-8c53-06167f40cc99; 3c0bc021-c8a8-4e07-a973-6b14cbcb2b7e [Value]` |

#### Hard Disk (1)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Turn off hard disk after | `power-harddisk-timeout` | Slider | SUBJ | DEF: 20 Minutes / REC: 0 Minutes | `0012ee47-9041-4b5d-9b77-535fba8b1442; 6738e2c4-e8a5-4a42-b16a-e040e769756e [Value]` |

#### Internet Explorer (1)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| JavaScript Timer Frequency | `internet-explorer-javascript-timer` | Selection | — | DEF: Maximum Performance / REC: Maximum Performance | `02f815b5-a5cf-4c84-bf20-649d1f75d3d8; 4c793e7d-a264-42e1-87d3-7a0d2f523ccd [Value]` |

#### Desktop Background Settings (1)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Desktop Background Slide Show | `desktop-slideshow` | Selection | SUBJ | DEF: Available / REC: Available | `0d7dbae2-4294-402a-ba8e-26777e8488cd; 309dce9b-bef4-4119-9921-a851fb12f0f4 [Value]` |

#### Wireless Adapter Settings (1)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Power Saving Mode | `wireless-power-mode` | Selection | SUBJ | DEF: Maximum Performance / REC: Maximum Performance | `19cbb8fa-5279-450e-9fac-8a3d5fedd0c1; 12bbebe6-58d6-4636-95bb-3217ef867c1a [Value]` |

#### Sleep (9)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Put the computer to sleep | `power-sleep-timeout` | Selection | SUBJ | DEF: 30 minutes / REC: Never | `238c9fa8-0aad-41ed-83f4-97be242c8f20; 29f6c1db-86da-48c5-9fdb-f2b67b1f44da [Value]` |
| Allow wake timers | `power-wake-timers` | Selection | — | DEF: Enable / REC: Enable | `238c9fa8-0aad-41ed-83f4-97be242c8f20; bd3b718a-0680-4d9d-8ab2-e1d2b4ac806d [Value]` |
| Hibernation | `power-hibernation-enable` | Toggle | SUBJ LINK CODE | DEF: On / REC: Off | `HKLM\SYSTEM\CurrentControlSet\Control\Power [HibernateEnabled, Script]` |
| Hibernate after | `power-hibernate-timeout` | Selection | SUBJ PARENT:power-hibernation-enable | DEF: Never / REC: Never | `238c9fa8-0aad-41ed-83f4-97be242c8f20; 9d7815a6-7ee4-497e-8888-515a05f02364 [Value]` |
| Allow hybrid sleep | `power-hybrid-sleep` | Selection | SUBJ HW[HybridSleepCapable] LINK PARENT:power-hibernation-enable | DEF: On / REC: On | `238c9fa8-0aad-41ed-83f4-97be242c8f20; 94ac6d29-73ce-41a6-809f-6363ba21b47e [Value]` |
| Fast Startup | `power-fast-startup` | Toggle | LINK PARENT:power-hibernation-enable | DEF: On / REC: Off | `HKLM\SYSTEM\ControlSet001\Control\Session Manager\Power [HiberbootEnabled]` |
| Sleep Mode (Modern Standby / S3) | `power-sleep-mode` | Selection | SUBJ WARN | DEF: Modern Standby (Default) / REC: Modern Standby (Default) | `HKLM\SYSTEM\CurrentControlSet\Control\Power [PlatformAoAcOverride]` |
| Network Connectivity in Standby | `power-standby-network-connectivity` | Selection | SUBJ | DEF: Enabled / REC: Enabled | `fea3413e-7e05-4911-9a71-700331f1c294; f15576e8-98b7-4186-b944-eafa664402d9 [Value]` |
| Show Hibernate Option | `start-power-hibernate-option` | Toggle | SUBJ LINK PARENT:power-hibernation-enable | DEF: Off / REC: Off | `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\FlyoutMenuSettings [ShowHibernateOption]` |

#### USB settings (3)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| USB Hub Selective Suspend Timeout | `usb-hub-selective-suspend-timeout` | Slider | — | DEF: 50 Milliseconds / REC: 50 Milliseconds | `2a737441-1930-4402-8d77-b2bebba308a3; 0853a681-27c8-4100-a2fd-82013e970683 [Value]` |
| USB selective suspend setting | `usb-selective-suspend` | Selection | — | DEF: Enabled / REC: Disabled | `2a737441-1930-4402-8d77-b2bebba308a3; 48e6b7a6-50f5-4782-a5d4-53bb8f07e226 [Value]` |
| USB 3 Link Power Management | `usb3-link-power-management` | Selection | — | DEF: Moderate power savings / REC: Off | `2a737441-1930-4402-8d77-b2bebba308a3; d4e98f31-5ffe-4ce1-be31-1b38b384c009 [Value]` |

#### Intel(R) Graphics Settings (1)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Intel(R) Graphics Power Plan | `intel-graphics-power-plan` | Selection | — | DEF: Balanced / REC: Maximum Performance | `44f3beca-a7c0-460e-9df2-bb8b99e0cba6; 3619c3f2-afb2-4afc-b0e9-e7fef372de36 [Value]` |

#### Power Buttons and Lid (3)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Power button action | `power-button-action` | Selection | SUBJ | DEF: Shut down / REC: Shut down | `4f971e89-eebd-4455-a8de-9e59040e7347; 7648efa3-dd9c-4e3e-b566-50f929386280 [Value]` |
| Sleep button action | `sleep-button-action` | Selection | SUBJ | DEF: Sleep / REC: Sleep | `4f971e89-eebd-4455-a8de-9e59040e7347; 96996bc0-ad50-47ec-923b-6f41874dd9eb [Value]` |
| Lid close action | `lid-close-action` | Selection | SUBJ HW[Battery] | DEF: Sleep / REC: Sleep | `4f971e89-eebd-4455-a8de-9e59040e7347; 5ca83367-6e45-459f-a27b-476b1d01c936 [Value]` |

#### PCI Express (1)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Link State Power Management | `pci-link-state-power-management` | Selection | — | DEF: Moderate power savings / REC: Off | `501a4d13-42af-4429-9fd1-a8218c268e20; ee12f906-d277-404b-b6da-e5fa1a576df5 [Value]` |

#### Processor Power Management (12)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Minimum processor state | `processor-min-state` | Slider | — | DEF: 5 % / REC: 100 % | `54533251-82be-4824-96c1-47b60b740d00; 893dee8e-2bef-41e0-89c6-b55d0929964c [Value]` |
| Maximum processor state | `processor-max-state` | Slider | — | DEF: 100 % / REC: 100 % | `54533251-82be-4824-96c1-47b60b740d00; bc5038f7-23e0-4960-96da-33abaf5935ec [Value]` |
| System cooling policy | `system-cooling-policy` | Selection | ADV | DEF: Active / REC: Active | `54533251-82be-4824-96c1-47b60b740d00; 94d3a615-a899-4ac5-ae2b-e4d8f634367f [Value]` |
| Processor performance boost mode | `processor-performance-boost-mode` | Selection | ADV | DEF: Aggressive / REC: Aggressive | `54533251-82be-4824-96c1-47b60b740d00; be337238-0d82-4146-a960-4f3749d470c7 [Value]` |
| Processor Performance Increase Policy | `processor-performance-increase-policy` | Selection | ADV | DEF: Ideal / REC: Rocket | `54533251-82be-4824-96c1-47b60b740d00; 465e1f50-b610-473a-ab58-00d1077dc418 [Value]` |
| Processor Performance Decrease Policy | `processor-performance-decrease-policy` | Selection | ADV | DEF: Ideal / REC: Single | `54533251-82be-4824-96c1-47b60b740d00; 40fbefc7-2e9d-4d25-a185-0cfd8574bac6 [Value]` |
| CPU Core Parking Minimum Cores | `processor-core-parking-min-cores` | Slider | ADV | DEF: 100 % / REC: 100 % | `54533251-82be-4824-96c1-47b60b740d00; 0cc5b647-c1df-4637-891a-dec35c318583 [Value]` |
| CPU Core Parking Maximum Cores | `processor-core-parking-max-cores` | Slider | ADV | DEF: 100 % / REC: 100 % | `54533251-82be-4824-96c1-47b60b740d00; ea062031-0e34-4ff1-9b6d-eb1059334028 [Value]` |
| Processor Energy Performance Preference | `processor-energy-performance-preference` | Slider | ADV | DEF: 33 % / REC: 0 % | `54533251-82be-4824-96c1-47b60b740d00; 36687f9e-e3a5-4dbf-b1dc-15eb381c6863 [Value]` |
| Processor Performance Increase Threshold | `processor-performance-increase-threshold` | Slider | ADV | DEF: 60 % / REC: 30 % | `54533251-82be-4824-96c1-47b60b740d00; 06cadf0e-64ed-448a-8927-ce7bf90eb35d [Value]` |
| Processor Performance Decrease Threshold | `processor-performance-decrease-threshold` | Slider | ADV | DEF: 20 % / REC: 10 % | `54533251-82be-4824-96c1-47b60b740d00; 12a0ab44-fe28-4fa9-b3bd-4b64f44960a6 [Value]` |
| Power Throttling | `power-throttling` | Toggle | — | DEF: On / REC: Off | `HKLM\SYSTEM\CurrentControlSet\Control\Power\PowerThrottling [PowerThrottlingOff]` |

#### Multimedia Settings (3)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| When Sharing Media | `multimedia-when-sharing-media` | Selection | — | DEF: Prevent idling to sleep / REC: Prevent idling to sleep | `9596fb26-9850-41fd-ac3e-f7c3c00afd4b; 03680956-93bc-4294-bba6-4e0f09bb717f [Value]` |
| Video Playback Quality Bias | `multimedia-video-playback-quality-bias` | Selection | — | DEF: Video playback performance bias / REC: Video playback performance bias | `9596fb26-9850-41fd-ac3e-f7c3c00afd4b; 10778347-1370-4ee0-8bbd-33bdacaade49 [Value]` |
| When Playing Video | `multimedia-when-playing-video` | Selection | — | DEF: Optimize video quality / REC: Optimize video quality | `9596fb26-9850-41fd-ac3e-f7c3c00afd4b; 34c7b99f-9a6d-4b3c-8dc7-b6693b78cef4 [Value]` |

#### Battery (7)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Critical battery notification | `critical-battery-notification` | Selection | HW[Battery] | DEF: On / REC: On | `e73a048d-bf27-4f12-9731-8b2076e8891f; 5dbb7c9f-38e9-40d2-9749-4f8a0e9f640f [Value]` |
| Critical battery action | `critical-battery-action` | Selection | HW[Battery] | DEF: Hibernate / REC: Hibernate | `e73a048d-bf27-4f12-9731-8b2076e8891f; 637ea02f-bbcb-4015-8e2c-a1c7b9c0b546 [Value]` |
| Low battery level | `low-battery-level` | Slider | SUBJ HW[Battery] | DEF: 10 % / REC: 10 % | `e73a048d-bf27-4f12-9731-8b2076e8891f; 8183ba9a-e910-48da-8769-14ae6dc1170a [Value]` |
| Critical battery level | `critical-battery-level` | Slider | HW[Battery] | DEF: 5 % / REC: 5 % | `e73a048d-bf27-4f12-9731-8b2076e8891f; 9a66d8d7-4ff7-4ef9-b5a2-5a326ca2a469 [Value]` |
| Low battery notification | `low-battery-notification` | Selection | HW[Battery] | DEF: On / REC: On | `e73a048d-bf27-4f12-9731-8b2076e8891f; bcded951-187b-4d05-bccc-f7e51960c258 [Value]` |
| Low battery action | `low-battery-action` | Selection | SUBJ HW[Battery] | DEF: Do nothing / REC: Do nothing | `e73a048d-bf27-4f12-9731-8b2076e8891f; d8742dcb-3e6a-4b3c-b3fe-374623cdcf06 [Value]` |
| Reserve battery level | `reserve-battery-level` | Slider | HW[Battery] | DEF: 7 % / REC: 7 % | `e73a048d-bf27-4f12-9731-8b2076e8891f; f3c5027d-cd16-4930-aa6b-90db844a8f00 [Value]` |

#### Energy Saver (3)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Energy Saver battery level | `energy-saver-battery-level` | Slider | HW[Battery] | DEF: 0 % / REC: 0 % | `de830923-a562-41af-a086-e3a2c6bad2da; e69653ca-cf7f-4f05-aa73-cb833fa90ad4 [Value]` |
| Energy Saver screen brightness | `energy-saver-brightness` | Slider | SUBJ HW[Battery] | DEF: 70 % / REC: 70 % | `de830923-a562-41af-a086-e3a2c6bad2da; 13d09884-f74e-474a-a852-b6bde8ad03a8 [Value]` |
| Energy Saver policy | `energy-saver-policy` | Selection | HW[Battery] | DEF: User / REC: User | `de830923-a562-41af-a086-e3a2c6bad2da; 5c5bb349-ad29-4ee2-9d0b-2b25270f7a81 [Value]` |

#### AMD Power Slider (1)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Overlay | `amd-power-slider-overlay` | Selection | — | DEF: Better Performance / REC: Best Performance | `c763b4ec-0e50-4b6b-9bed-2b92a6ee884e; 7ec1751b-60ed-4588-afb5-9819d3d77d90 [Value]` |

#### ATI PowerPlay (1)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| ATI PowerPlay Setting | `ati-powerplay-setting` | Selection | — | DEF: Balanced / REC: Maximum Performance | `f693fb01-e858-4f00-b20f-f30e12ac06d6; 191f65b5-d45c-4a4f-8aae-1ab8bfd980e6 [Value]` |

#### Switchable Graphics (1)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| GPU Preference | `switchable-graphics-gpu-preference` | Selection | — | DEF: Optimize Power Savings / REC: Maximize Performance | `e276e160-7cb0-43c6-b20b-73f5dce39954; a1662ab2-9d34-4e53-ba8b-2639b9e20857 [Value]` |

#### Start Menu (2)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Show Lock Option | `start-power-lock-option` | Toggle | SUBJ LINK | DEF: On / REC: Off | `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\FlyoutMenuSettings [ShowLockOption]` |
| Show Sleep Option | `start-power-sleep-option` | Toggle | SUBJ | DEF: On / REC: Off | `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\FlyoutMenuSettings [ShowSleepOption]` |

### Autounattend (48)

#### General (13)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| .NET Framework 3.5 | `autounattend-netfx3` | Toggle | CODE | DEF: Off / REC: On | `—` |
| Remove the .NET Framework source files | `autounattend-netfx3-remove-source` | Toggle | PARENT:autounattend-netfx3 | DEF: Off / REC: Off | `—` |
| Removed apps after updates | `autounattend-keep-removed` | Selection | — | DEF: Keep them removed with scripts and scheduled tasks / REC: Keep them removed with scripts and scheduled tasks | `—` |
| Clean up after setup | `autounattend-cleanup` | Toggle | — | DEF: Off / REC: On | `—` |
| Old component versions | `autounattend-cleanup-old-components` | CheckBox | PARENT:autounattend-cleanup | DEF: Unchecked / REC: Checked | `—` |
| Downloaded update files | `autounattend-cleanup-update-downloads` | CheckBox | PARENT:autounattend-cleanup | DEF: Unchecked / REC: Checked | `—` |
| Archived servicing logs | `autounattend-cleanup-servicing-logs` | CheckBox | PARENT:autounattend-cleanup | DEF: Unchecked / REC: Checked | `—` |
| Temp files | `autounattend-cleanup-temp-files` | CheckBox | PARENT:autounattend-cleanup | DEF: Unchecked / REC: Checked | `—` |
| Crash reports | `autounattend-cleanup-crash-reports` | CheckBox | PARENT:autounattend-cleanup | DEF: Unchecked / REC: Checked | `—` |
| Winhance on the new PC | `autounattend-desktop-shortcut` | Selection | CODE | DEF: Don't add / REC: Desktop shortcut | `—` |
| Delete app installers after they install | `autounattend-delete-installers` | Toggle | CODE PARENT:autounattend-desktop-shortcut | DEF: On / REC: On | `—` |
| Put the installers on the ISO so they install offline | `autounattend-stage-apps` | CheckBox | — | DEF: Checked / REC: Checked | `—` |
| Your own installers | `autounattend-own-installers` | List | — | DEF: — / REC: — | `—` |

#### Processor architecture (3)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| x64 | `autounattend-architecture-x64` | CheckBox | — | DEF: Checked / REC: — | `HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment [PROCESSOR_ARCHITECTURE, amd64]` |
| ARM64 | `autounattend-architecture-arm64` | CheckBox | — | DEF: Checked / REC: — | `HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment [PROCESSOR_ARCHITECTURE, arm64]` |
| x86 | `autounattend-architecture-x86` | CheckBox | — | DEF: Checked / REC: — | `HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment [PROCESSOR_ARCHITECTURE, x86]` |

#### Edition and product key (4)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Windows edition | `autounattend-edition` | Selection | — | DEF: Ask me during setup / REC: Ask me during setup | `windowsPE; Microsoft-Windows-Setup; UserData/ProductKey/Key; UserData/ProductKey/WillShowUI [Key, WillShowUI]` |
| Product key | `autounattend-product-key` | TextBox | PARENT:autounattend-edition | DEF: — / REC: — | `windowsPE; Microsoft-Windows-Setup; UserData/ProductKey/Key; specialize; Microsoft-Windows-Shell-Setup; ProductKey [Key, ProductKey]` |
| Editions on the media | `autounattend-media-editions` | Selection | PARENT:autounattend-edition | DEF: Keep all editions / REC: Keep all editions | `—` |
| Editions to keep | `autounattend-media-editions-list` | CheckList | PARENT:autounattend-edition | DEF: — / REC: — | `—` |

#### Windows 11 requirements (1)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Hardware checks | `autounattend-hardware-checks` | Toggle | CODE | DEF: On / REC: Off | `—` |

#### Disk and partitions (7)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Disk setup | `autounattend-disk` | Selection | — | DEF: Ask during Setup / REC: Ask during Setup | `windowsPE; Microsoft-Windows-Setup; DiskConfiguration/WillShowUI [WillShowUI]` |
| Disk to wipe | `autounattend-disk-number` | TextBox | PARENT:autounattend-disk | DEF: — / REC: — | `windowsPE; Microsoft-Windows-Setup; DiskConfiguration/Disk/DiskID [DiskID]` |
| System partition size | `autounattend-disk-system-size` | TextBox | PARENT:autounattend-disk | DEF: — / REC: — | `windowsPE; Microsoft-Windows-Setup; DiskConfiguration/Disk/CreatePartitions [CreatePartitions]` |
| Recovery partition size | `autounattend-disk-recovery-size` | TextBox | PARENT:autounattend-disk | DEF: — / REC: — | `windowsPE; Microsoft-Windows-Setup; DiskConfiguration/Disk/CreatePartitions [CreatePartitions]` |
| Windows partition size | `autounattend-disk-windows-size` | TextBox | PARENT:autounattend-disk | DEF: — / REC: — | `windowsPE; Microsoft-Windows-Setup; DiskConfiguration/Disk/CreatePartitions [CreatePartitions]` |
| Extra partitions | `autounattend-disk-extra-partitions` | List | PARENT:autounattend-disk | DEF: — / REC: — | `windowsPE; Microsoft-Windows-Setup; DiskConfiguration/Disk/CreatePartitions [CreatePartitions]` |
| Compact install | `autounattend-compact` | Toggle | — | DEF: Off / REC: Off | `windowsPE; Microsoft-Windows-Setup; ImageInstall/OSImage/Compact [Compact]` |

#### Accounts (11)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Account at setup | `autounattend-account` | Selection | LINK CODE | DEF: Microsoft account / REC: Local account | `oobeSystem; Microsoft-Windows-Shell-Setup; OOBE/HideOnlineAccountScreens [HideOnlineAccountScreens]` |
| Accounts to create | `autounattend-accounts` | List | PARENT:autounattend-account | DEF: — / REC: — | `oobeSystem; Microsoft-Windows-Shell-Setup; UserAccounts/LocalAccounts; HKCU\Volatile Environment; HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Authentication\LogonUI [LocalAccounts, USERNAME, LastLoggedOnDisplayName]` |
| Internet during Setup | `autounattend-oobe-network` | Selection | CODE PARENT:autounattend-account | DEF: Stay connected / REC: Disconnect until Setup finishes | `—` |
| User folders location | `autounattend-user-folders` | Selection | CODE | DEF: Leave them in C:\Users / REC: Leave them in C:\Users | `—` |
| Drive label | `autounattend-user-folders-label` | KeyedSelection | CODE PARENT:autounattend-user-folders | DEF: — / REC: — | `—` |
| Drive label | `autounattend-user-folders-label-typed` | TextBox | CODE PARENT:autounattend-user-folders | DEF: — / REC: — | `—` |
| Minimum size (GB) | `autounattend-user-folders-min-size` | TextBox | CODE PARENT:autounattend-user-folders | DEF: — / REC: — | `—` |
| Drive type | `autounattend-user-folders-drive-type` | Selection | CODE PARENT:autounattend-user-folders | DEF: Any / REC: Any | `—` |
| Prepare a blank drive | `autounattend-user-folders-blank` | Toggle | CODE PARENT:autounattend-user-folders | DEF: Off / REC: Off | `—` |
| Drive letter | `autounattend-user-folders-letter` | Selection | CODE PARENT:autounattend-user-folders | DEF: D: / REC: D: | `—` |
| Folder on that drive | `autounattend-user-folders-folder` | TextBox | CODE PARENT:autounattend-user-folders | DEF: — / REC: — | `—` |

#### Setup screens (7)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Setup language | `autounattend-setup-language` | KeyedSelection | — | DEF: — / REC: — | `windowsPE; Microsoft-Windows-International-Core-WinPE; SetupUILanguage/UILanguage; UILanguage [UILanguage, UILanguage]` |
| Show licence page | `autounattend-licence-page` | Toggle | — | DEF: On / REC: Off | `oobeSystem; Microsoft-Windows-Shell-Setup; OOBE/HideEULAPage [HideEULAPage]` |
| Show OEM registration | `autounattend-oem-registration-page` | Toggle | — | DEF: On / REC: Off | `oobeSystem; Microsoft-Windows-Shell-Setup; OOBE/HideOEMRegistrationScreen [HideOEMRegistrationScreen]` |
| Show network page | `autounattend-network-page` | Toggle | — | DEF: On / REC: Off | `oobeSystem; Microsoft-Windows-Shell-Setup; OOBE/HideWirelessSetupInOOBE [HideWirelessSetupInOOBE]` |
| Privacy settings | `autounattend-privacy` | Selection | — | DEF: Ask me during setup / REC: Turn them all off | `oobeSystem; Microsoft-Windows-Shell-Setup; OOBE/ProtectYourPC [ProtectYourPC]` |
| Computer name | `autounattend-computer-name` | TextBox | — | DEF: — / REC: — | `specialize; Microsoft-Windows-Shell-Setup; ComputerName; HKLM\SYSTEM\CurrentControlSet\Services\Tcpip\Parameters [ComputerName, Hostname]` |
| Unique name for each PC | `autounattend-computer-name-unique` | Toggle | PARENT:autounattend-computer-name | DEF: Off / REC: Off | `specialize; Microsoft-Windows-Shell-Setup; ComputerName [ComputerName]` |

#### Your own scripts (2)

| Настройка | ID | Тип | Флаги | DEF / REC | Цель (реестр / служба / задача / Power / XML) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Your system-wide script | `autounattend-user-script-system` | List | — | DEF: — / REC: — | `—` |
| Your per-user script | `autounattend-user-script-user` | List | — | DEF: — / REC: — | `—` |

