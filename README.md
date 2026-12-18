# OnePace Sync (OnePaceApp)

**OnePace Sync** — это набор инструментов для автоматической синхронизации русских озвучек с релизами **One Pace** (сжатая фан-версия One Piece). Проект объединяет headless-пайплайн на Rust (`onepace-cli`) и нативный десктопный редактор таймлайна на **Tauri v2** (`apps/desktop`), позволяющий вручную довести результат до идеала.

Что делает система:

- **Автоматическое сопоставление и выравнивание** русской дорожки с японским видеорядом One Pace.
- **Калибровка** смещения и дрейфа аудио (offset + drift) с генерацией стерео A/B-превью.
- **AI-помощник склейки швов** (seam healing): **Whisper** (`whisper-rs`) для поиска фраз и **MDX-Net** (`Kim_Vocal_2`) для изоляции вокала на проблемных стыках.
- **Контроль качества (QA)**: оценка скоров, вердикты `AutoApprove` / `NeedsReview`, отчёт `report.json`, аудио- и видеоролики QA.
- **Сборка контейнеров**: итоговый `final.mkv` и облегчённый `telegram.mp4` для публикации.

## Конвейер обработки

Пайплайн проходит по этапам (см. `crates/pipeline`):

```
Download → Ingest → Match → Calibrate → BuildAudio → Audit → Upload (зарезервирован)
```

- **Download** — загрузка релизов One Pace и доноров через встроенный фетчер (торренты/каталог).
- **Ingest** — валидация исходников, определение аудиодорожек, `ingest_qa.json` и превью.
- **Match** — покадровое сопоставление One Pace с донорами, генерация `edl.json` и `matcher_qa.json`.
- **Calibrate** — расчёт смещения/дрейфа по EDL, `offset_qa.json` и стерео A/B-сэмплы.
- **BuildAudio** — сборка русской дорожки, самовосстановление швов (`edl_safe_cut.json`, `safe_cut_qa.json`), экспорт `final.mkv` и `telegram.mp4`.
- **Audit** — финальный аудит MKV, запись вердикта (`AutoApprove` / `NeedsReview`) и находок в SQLite (`onepace.db`).
- **Upload** — стадия зарезервирована; локальный раннер её не выполняет (крейт `tg-bridge` пока пустой), готовый `telegram.mp4` формируется на этапе сборки.

---

## Системные требования и установка

### Установка для конечных пользователей (Windows)

Готовые релизы распространяются через GitHub Releases (см. `.github/workflows/release.yml`):

1. **Установщик приложения (`OnePace Sync Setup *.exe` / `.msi`)** — включает десктопный интерфейс, `onepace-cli.exe`, статические `ffmpeg.exe` / `ffprobe.exe`, `libmpv-2.dll`, а также `onnxruntime.dll` и `DirectML.dll` (установка в один клик с ярлыками в Пуск/Рабочий стол и поддержкой обновлений).
2. **Портативный CLI-архив (`onepace-cli-windows-x64.zip`)** — автономный архив с `onepace-cli.exe` и всеми runtime-библиотеками.

При запуске установленного приложения в `Program Files` все изменяемые данные (`onepace.db`, `settings.json`, `jobs/`, `models/`, `output/`, `cache/`) автоматически хранятся в `%LOCALAPPDATA%\OnePaceSync\`. При первом запуске десктоп-приложение проверяет наличие весов Whisper (`ggml-base-q5_1.bin`) и MDX-Net (`Kim_Vocal_2.weights-fp16-v1.onnx`) и при необходимости запускает диалог загрузки с индикатором прогресса.

### Базовые инструменты для сборки из исходников

| Компонент | Назначение |
|---|---|
| **Rust** (edition 2024, желательно 1.85+; проверено на 1.100) | сборка workspace и CLI |
| **Node.js 20+** и npm | сборка фронтенда десктопа и запуск bootstrap-скрипта |
| **FFmpeg / FFprobe** | обработка и анализ медиа (пути можно задать в `settings.json`) |
| **Visual Studio Build Tools** (C++ Build Tools) на Windows | компиляция нативных зависимостей |
| **CMake + libclang** | сборка `whisper-rs` (Whisper) |
| **WebView2 Runtime** (Windows) | окно Tauri и fallback-плеер |

> Путь к `libclang` задаётся в `.cargo/config.toml` (`LIBCLANG_PATH = ...`). Если Cargo не находит libclang, укажите свой путь в этой переменной окружения перед сборкой.

### Портативная сборка и bootstrap

Кросс-платформенный скрипт `scripts/bootstrap-and-build.mjs` запускает `scripts/build-with-gpu.ps1` (Windows) или `scripts/build-with-gpu.sh` (Linux/macOS):

```bash
# Сборка CLI в release (по умолчанию собирает пакет onepace-cli)
node scripts/bootstrap-and-build.mjs --release

# Другие варианты: передайте cargo-подкоманду явно
node scripts/bootstrap-and-build.mjs build -p onepace-cli
node scripts/bootstrap-and-build.mjs check
node scripts/bootstrap-and-build.mjs test

# Только подготовка окружения (DLL, FFmpeg/FFprobe и Vulkan SDK), без сборки
node scripts/bootstrap-and-build.mjs --prepare

# Полная релизная сборка Windows (CLI + стейджинг утилит + NSIS .exe и .msi)
node scripts/bootstrap-and-build.mjs --bundle
```

Что делает bootstrap автоматически:

- **FFmpeg / FFprobe**: скачивает статическую сборку Windows x64 essentials (`ffmpeg-release-essentials.zip`) в `models/ffmpeg/` и копирует `ffmpeg.exe`, `ffprobe.exe` в `apps/desktop/src-tauri/resources/` (рантайм и CLI сначала ищут их рядом с `.exe` / в `resources/`, затем в `PATH`).
- **libmpv**: при `--prepare` скачивает `libmpv-2.dll` (архив `shinchiro/mpv-winbuild-cmake`, release `20261210`, проверка SHA-256) в `models/mpv/` и раскладывает в `resources/`. Уже существующий файл или `ONEPACE_LIBMPV_PATH` не перезаписываются.
- **ONNX Runtime / DirectML**: для `AMD64` скачивает `DirectML.dll` 1.15.4 и `onnxruntime.dll` 1.24.2 (пакеты NuGet Microsoft, с проверкой SHA-256) в `models/onnxruntime-1.24.2-x86_64/` и стейджинг `resources/`.
- **Vulkan SDK**: ищет `VULKAN_SDK` и `C:\VulkanSDK\*` (Linux — системный `glslc`/`libvulkan-dev`, при наличии `apt-get` ставит пакеты). Если SDK не найден (вне CI), пытается установить `KhronosGroup.VulkanSDK` через `winget`.
- **Автоматический CPU-fallback**: при отсутствии GPU-зависимостей или SDK сборка идёт без `--features vulkan`, а DirectML-файлы просто не используются — ONNX Runtime откатится на CPU. Если сборка с Vulkan не удалась, для `build` выполняется повторная попытка без Vulkan.
- **`ONEPACE_CPU_ONLY=1`** полностью отключает установку/использование DirectML и Vulkan.

### Десктопный редактор

```bash
cd apps/desktop
npm ci

# Режим разработки (Vite на 127.0.0.1:1420 + Tauri)
npm run tauri -- dev

# Сборка приложения и установщиков Windows (.exe / .msi)
npm run tauri -- build
npm run release:win
```

Tauri-хуки (`beforeDevCommand` / `beforeBuildCommand`) сами вызывают `node ../../scripts/bootstrap-and-build.mjs --prepare`, поэтому `libmpv-2.dll` и ONNX/DirectML подтягиваются до запуска. Cargo-раннер `scripts/tauri-cargo(.cmd)` также проксирует сборку через bootstrap.

### Модели

Каталог `models/` (путь настраивается в `settings.json` → `models_dir`):

- `ggml-base-q5_1.bin` (или `ggml-small-q5_1.bin`) — модель Whisper. При первом распознавании скачивается автоматически; для офлайна положите файл вручную.
- `Kim_Vocal_2.weights-fp16-v1.onnx` — веса MDX-Net для изоляции вокала.

---

## Основной функционал

### CLI и пакетная обработка (`onepace-cli`)

Основные команды:

| Команда | Назначение |
|---|---|
| `ingest` | Валидация One Pace и доноров, `ingest_qa.json`, превью аудио |
| `match` | Сопоставление кадров, запись EDL и matcher QA |
| `calibrate` | Калибровка offset/drift, стерео A/B-сэмплы |
| `build-audio` | Сборка русской дорожки, `final.mkv` + `telegram.mp4` |
| `audit` | Аудит финального MKV, вердикт и находки в SQLite |
| `run-job` | Очередь: `enqueue`, `status`, `pause`, `resume`, `cancel`, `reprioritize` |
| `batch-arc` | Пакетная обработка локальной арки из папок One Pace и доноров |
| `fetch-onepace` | Скачивание релизов One Pace для арки через встроенный фетчер |
| `export-completed` (`sync-output`) | Заполнение `output/<Arc Name>/` жёсткими ссылками (или копиями между дисками) для уже завершённых задач в `onepace.db` |

Особенности:

- **Состояние задач в SQLite** — `onepace.db` (очередь, батчи, каталог эпизодов, вердикты QA).
- **Resume / Retry** — `run-job --job-id <id> resume`, повторный запуск, `batch-arc --reverify` для перепроверки уже одобренных эпизодов.
- **QA-скоринг** — автоматический вердикт `AutoApprove` при нуле критичных рискованных склеек и достаточном скоре (`auto_approve_min_score`, по умолчанию 85), иначе `NeedsReview`.
- **Двойной экспорт и человекочитаемая папка `output/`** — в `jobs/<job-id>/` сохраняются `final.mkv` и `telegram.mp4` (флаг `generate_telegram_mp4`), а в `output/<Arc Name>/<Arc Name> - EP <02d>.mkv` / `.mp4` автоматически создаются жёсткие ссылки (`hard_link` на одном диске без дублирования места, `copy` между дисками) при `AutoApprove` и пересборках из редактора.
- **Быстрый доступ к папкам** — в списке задач доступна кнопка `Open Output Folder` в шапке очереди и иконка папки проекта (`Open project folder`) в столбце `ACTIONS` для открытия `jobs/<job-id>/` в проводнике.
- **Автоочистка кэша** — `auto_clean_cache_on_approve` и копирование `final.mkv` в `export_library_dir` при автоматическом одобрении.
- **Настройки** — `settings.json` (`AppSettings`: `output_dir`, пути к FFmpeg/FFprobe, каталоги, устройство инференса, поток рендера, `default_ducking_db`, `enable_self_healing`, `max_auto_stretch`, `max_l_cut_ms`, `preferred_studios` и др.).

Артефакты задачи лежат в `jobs/<job-id>/`: `manifest.json`, `edl.json`, `edl_safe_cut.json`, `offset_qa.json`, `safe_cut_qa.json`, `ingest_qa.json`, `matcher_qa.json`, `report.json`, `final.mkv`, `telegram.mp4`, `qa_reel.mp4`, `match_plot.png`, `cuts_contact_sheet.jpg`, `waveform_peaks.json`, `debug.log`.

### Десктопный таймлайн-редактор (`apps/desktop`)

Интерактивный редактор в окне плеера отображает прогресс стадий **Ingest → Match → Calibrate → Audio → QA → TG Sync / Mux** и предоставляет:

- **Раздельное воспроизведение A/V** — правки в таймлайне не требуют пересборки MKV; аудио-превью (`TimelineAudio` на базе `HTMLAudioElement`) и видео работают независимо (zero MKV remuxing во время live-редактирования).
- **Многомасштабные волновые формы** — кэшированные пики (`overview` + детальные) для JP и RU дорожек, с адаптацией под масштаб.
- **Видеобэкенд `libmpv`** с резервным **WebView2/HTML5**-плеером; порядок поиска `libmpv-2.dll`: переменная `ONEPACE_LIBMPV_PATH` → настроенный путь / каталог exe, `resources`, `models`, `models/mpv`, `bin`, `PATH`, стандартные папки mpv.
- **Воспроизведение с сохранением тона** — пресеты скорости `0.5×`–`3.0×` (включая `1.0×`–`2.0×`) с сохранением высоты голоса (`audio-pitch-correction=yes` в `libmpv`, `preservesPitch = true` в `TimelineAudio` и `<video>`), шаг клавишами `[` / `]`.
- **Неблокирующий локальный DSP/ML-рендер сегментов**:
  - `Tempo` (0.85×–1.25×, предупреждение при > 1.10×);
  - `Fade In / Fade Out` (в миллисекундах);
  - `Auto-Crossfade`;
  - `Isolate Voice` (MDX-Net `Kim_Vocal_2`);
  - `Ducking` (−30…0 dB, по умолчанию −11 dB);
  - `JP Fallback` (преобразование сегмента в Gap) и L-cut хвосты.
- **Кривая автоматизации громкости JP (`JP Env`)** — интерактивная дорожка с keyframe-узлами (`0%`–`100%`), подсветкой областей `JP Fallback`, плавной по-сэмпловой интерполяцией без щелчков в live-предпросмотре и при полной сборке, кнопками `Mute` / `Reset` и полной поддержкой `Undo`/`Redo`.
- **Инкрементальный QA-аудит** изменённых склеек.
- **Быстрая пересборка и экспорт** — `Save & Rebuild MKV` и `Save, Rebuild & Approve` выполняют быстрый stream-copy видео (`-c:v copy`) с готовой RU-дорожкой и выносят сборку `telegram.mp4` в фоновый неблокирующий экспорт (`TG Sync / Mux`) после завершения аудита.
- **Защита от потери правок** — диалог подтверждения при закрытии редактора или окна плеера с несохранёнными изменениями.
- **Транскрипция фраз** (Whisper) — вокруг плейхеда или вся серия.
- **Предпросмотр** 8-секундного фрагмента отредактированного аудио с видео (`Preview Edit`), режимы `Edited RU` / `Original RU` / `JP Reference`, зацикливание.

---

## Горячие клавиши редактора

### Плеер (работают при загруженном медиа; не срабатывают в полях ввода и при зажатом Ctrl/Alt)

| Комбинация | Действие |
|---|---|
| `Space` | Воспроизведение / пауза (игнорируется, если фокус на кнопке) |
| `←` / `→` | Перемотка на 1 секунду назад / вперёд |
| `Shift` + `←` / `→` | Перемотка на 0.042 с (≈ один кадр) |
| `[` / `]` | Уменьшить / увеличить скорость (шаг `0.1×` в `libmpv`, по пресетам `0.5`–`3.0×` в fallback) с сохранением тона |
| `F` | Полноэкранный режим |
| `Esc` | Выйти из полноэкранного режима |
| `T` | Открыть / закрыть таймлайн-редактор |

### Таймлайн-редактор

| Комбинация / действие | Действие |
|---|---|
| `C` или `Ctrl+B` | Разрезать (`Split`) выбранный или пересекающий плейхед клип |
| `Ctrl+Z` | Отменить (`Undo`) |
| `Ctrl+Y` или `Ctrl+Shift+Z` | Повторить (`Redo`) |
| `↑` / `↓` | Перейти к предыдущему / следующему рискованному QA-маркеру |
| `Delete` / `Backspace` | Превратить выбранный `Match`-сегмент в `Gap` (JP Fallback) |
| `Ctrl` + колесо мыши | Зум таймлайна |
| `Ctrl+Shift` + колесо мыши | Изменить высоту дорожек |
| Перетаскивание края клипа | Trim / Extend (обрезать / продлить) |
| `Ctrl` + перетаскивание края | Speed stretch (изменение `Tempo` сегмента) |
| Перетаскивание клипа | Перемещение, в т.ч. между дорожками `RU Main` и `RU Overlap` |
| Перетаскивание fade-хэндлов | Изменить `Fade In` / `Fade Out` |
| Клик по кривой / двойной клик в `JP Env` | Добавить точку автоматизации громкости JP |
| Перетаскивание точки в `JP Env` | Изменить время (в пределах соседей) и уровень (`0%`–`100%`) |
| ПКМ / `Alt`+клик / `Delete` на точке `JP Env` | Удалить точку автоматизации громкости JP |
| Двойной клик по клипу | Редактировать текст фразы; `Enter` — сохранить, `Esc` — отмена |

> На macOS модификатор `Ctrl` также работает как `Cmd` (`metaKey`).

---

## Структура проекта

```text
.
├─ crates/
│  ├─ cli/           # onepace-cli: subcommands, batch-arc, run-job, локальный раннер
│  ├─ core-types/    # общие типы (Manifest, Edl, JobStatus, AppSettings)
│  ├─ storage/       # SQLite-репозиторий (onepace.db)
│  ├─ fetcher/       # каталог, торрент-загрузчик, кэш медиа
│  ├─ matcher/       # покадровое сопоставление, EDL, фингерпринты
│  ├─ audio-engine/  # калибровка, сборка, self-healing, Whisper, MDX-Net
│  ├─ qa-auditor/    # аудит, QA-отчёты, plot/contact sheet, qa_reel
│  ├─ pipeline/      # стадии, очередь, локальное спаривание
│  └─ tg-bridge/     # зарезервированный крейт под загрузку в Telegram (пуст)
├─ apps/desktop/     # Tauri v2 приложение
│  ├─ src/           # React/TS: player, timeline-dock, qa-inspector, диалоги
│  └─ src-tauri/     # Rust-бэкенд Tauri, плеер (libmpv/fallback), runner
├─ scripts/
│  ├─ bootstrap-and-build.mjs  # точка входа: bootstrap + cargo/tauri
│  ├─ build-with-gpu.ps1       # подготовка DLL/Vulkan и сборка (Windows)
│  ├─ build-with-gpu.sh        # версия для Linux/macOS
│  └─ tauri-cargo(.cmd)        # раннер cargo для Tauri
├─ models/           # Whisper, MDX-Net, ONNX Runtime / DirectML, libmpv
├─ jobs/             # артефакты задач (<job-id>/...)
├─ cache/            # кэш медиа
├─ onepace.db        # SQLite-состояние очереди и каталога
└─ settings.json     # настройки приложения (AppSettings)
```

## Быстрый старт: примеры команд

### Одиночная задача (отладка по стадиям)

```bash
# 1. Ingest
target/release/onepace-cli ingest \
  --job-id demo-001 \
  --one-pace "media/[One Pace][1049-1052] Fishman Island 01 [1080p].mkv" \
  --donor "media/One Piece - 0520 [AniLibria].mkv"

# 2. Match
target/release/onepace-cli match --job-id demo-001

# 3. Calibrate
target/release/onepace-cli calibrate --job-id demo-001

# 4. Сборка
target/release/onepace-cli build-audio --job-id demo-001 --watchdog-secs 600

# 5. Аудит
target/release/onepace-cli audit --job-id demo-001 --database onepace.db
```

### Очередь и пакетная обработка арки

```bash
# Постановка одного эпизода каталога
target/release/onepace-cli run-job enqueue \
  --episode 1122135437-001 \
  --studio AniLibria \
  --sources sources.json

# Постановка всей арки
target/release/onepace-cli run-job enqueue --arc "Fishman Island" --studio AniLibria

# Запуск очереди (до 4 параллельных задач)
target/release/onepace-cli run-job --cpu-limit 2 --watchdog-secs 600

# Статус, пауза, возобновление, отмена
target/release/onepace-cli run-job status
target/release/onepace-cli run-job --job-id <id> pause
target/release/onepace-cli run-job --job-id <id> resume
target/release/onepace-cli run-job --job-id <id> cancel

# Полная пакетная обработка арки из локальных папок
target/release/onepace-cli batch-arc \
  --onepace-dir "D:/OnePace/Fishman Island" \
  --donor-dir "D:/Donors/Fishman Island" \
  --arc "Fishman Island" \
  --studio AniLibria \
  --concurrency 1 \
  --settings settings.json
```

### Синхронизация выходной папки output/<Arc Name>/ для завершённых задач
target/release/onepace-cli export-completed \
  --database onepace.db \
  --settings settings.json

# Скачивание релизов One Pace

```bash
target/release/onepace-cli fetch-onepace \
  --arc "Fishman Island" \
  --start-episode 1 \
  --limit 12 \
  --out-dir "D:/OnePace/Fishman Island"
```

### Десктопный редактор и экспорт

```bash
cd apps/desktop
npm ci
npm run tauri -- dev      # разработка
npm run tauri -- build    # сборка приложения
```

Готовые файлы находятся в `jobs/<job-id>/`:

- `final.mkv` — итоговый контейнер;
- `telegram.mp4` — облегчённый экспорт;
- `report.json` — QA-отчёт с вердиктом.

При `AutoApprove` одобренный `final.mkv` копируется в `export_library_dir` (если указан в настройках), а временные кэши очищаются при `auto_clean_cache_on_approve`.

---

## Решение частых проблем (Troubleshooting)

### `libmpv-2.dll` не найден / не загружается

- Файл ищется в: `ONEPACE_LIBMPV_PATH`, каталоге exe, `resources`, `models/mpv`, `bin`, `PATH`, стандартных папках mpv. Убедитесь, что разрядность DLL совпадает с приложением.
- Запустите bootstrap: `node scripts/bootstrap-and-build.mjs --prepare` — он скачает `libmpv-2.dll` в `models/mpv/`.
- Можно указать DLL вручную: задайте `ONEPACE_LIBMPV_PATH` или выберите файл через кнопку выбора в интерфейсе плеера.
- Если DLL нет, приложение автоматически переключается на резервный плеер на WebView2 — редактирование и аудит доступны, но без нативного рендера mpv.

### GPU vs. CPU fallback

- При отсутствии Vulkan SDK или DirectML сборка идёт с CPU-поддержкой (в выводе появится предупреждение `Vulkan unavailable or disabled. Building with CPU support.`).
- Форсировать CPU-режим: `ONEPACE_CPU_ONLY=1` (отключает установку DirectML/Vulkan).
- В `settings.json` полем `inference_device` (`auto` / `cpu`) можно управлять устройством инференса; `render_threads` задаёт число потоков, `pcm_cache_max_mb` — лимит PCM-кэша.
- Если сборка с Vulkan упала, скрипт автоматически повторит `cargo build` без Vulkan.

### Восстановление задач

- Состояние очереди хранится в `onepace.db`; список задач — `onepace-cli run-job status`.
- Зависшая или прерванная задача возвращается в очередь: `run-job --job-id <id> resume` (или `cancel` для принудительной остановки).
- Промежуточные результаты и логи лежат в `jobs/<job-id>/` (`manifest.json`, `edl.json`, `debug.log`); после устранения причины (например, `donor_ru_stream` для неоднозначной дорожки) задачу можно запустить повторно.
- Устаревшие lock-файлы (`.ingest.lock`, `.assembly.lock` и т.п.) при завершённых процессах можно удалить вручную.
- Если Whisper не может скачать модель: положите `ggml-base-q5_1.bin` или `ggml-small-q5_1.bin` в `models/` и повторите транскрипцию.
