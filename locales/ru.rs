pub fn translate(english: &'static str) -> &'static str {
    match english {
        "ASL, DiagnosticReports, CreativeCloud, and Adobe logs. Administrator privileges may be required." => {
            "Журналы ASL, DiagnosticReports, CreativeCloud и Adobe. Могут потребоваться права администратора."
        }
        "About Cleanup" => "О программе Cleanup",
        "Adobe Media Cache" => "Медиакэш Adobe",
        "Adobe, Docker Desktop, and Quick Look Caches" => "Кэши Adobe, Docker Desktop и Quick Look",
        "All Folders in Path" => "Все папки в пути",
        "All selected actions completed." => "Все выбранные действия выполнены.",
        "All simulators will stop. Their apps and data will be permanently erased." => {
            "Все симуляторы будут остановлены. Их приложения и данные будут стёрты безвозвратно."
        }
        "An Error Occurred" => "Произошла ошибка",
        "An app now owns this folder or its path has changed. Scan for leftovers again." => {
            "У папки появился владелец или изменился путь. Повторите поиск остатков."
        }
        "Android Cache" => "Кэш Android",
        "Another volume is mounted inside this folder" => "Внутри каталога смонтирован другой том",
        "App Leftovers…" => "Остатки приложений…",
        "App Logs" => "Журналы приложений",
        "App and thumbnail caches. Keeps documents and Docker images." => {
            "Кэши приложений и миниатюр. Документы и образы Docker не затрагиваются."
        }
        "Appearance" => "Оформление",
        "Apps" => "Приложения",
        "Arc Cache" => "Кэш Arc",
        "B" => "Б",
        "Back" => "Назад",
        "Bash and Zsh History" => "История Bash и Zsh",
        "Blur" => "Размытие",
        "Brave Cache" => "Кэш Brave",
        "Build and dependency caches in ~/.gradle/caches." => {
            "Кэши сборки и зависимостей в ~/.gradle/caches."
        }
        "Bun Cache" => "Кэш Bun",
        "Bypasses Trash" => "Без Корзины",
        "Calculating disk usage…" => "Считаю занятое место…",
        "Calculating file sizes…" => "Считаю объём файлов…",
        "Calculating folder sizes…" => "Считаю размеры папок…",
        "Cancel" => "Отмена",
        "Cancelled" => "Прервано",
        "Cargo Cache" => "Кэш Cargo",
        "Change which folders Cleanup can access." => {
            "Здесь можно изменить доступ Cleanup к отдельным папкам."
        }
        "Check" => "Проверить",
        "Check shared folders. Other apps may use them." => {
            "Проверьте общие папки: ими могут пользоваться другие приложения."
        }
        "Check the full path of the selected file." => "Проверьте полный путь к выбранному файлу.",
        "Checked the Application Support folders." => "Проверены папки Application Support.",
        "Checking access…" => "Проверяю доступ…",
        "Checking for changes…" => "Проверяю изменения…",
        "Choose Folder…" => "Выбрать папку…",
        "Choose a Folder" => "Выберите папку",
        "Choose a folder to check access" => "Выбрать папку для проверки доступа",
        "Choose a regular file" => "Выберите обычный файл",
        "Chromium Cache" => "Кэш Chromium",
        "Clean Up" => "Очистка",
        "Cleanup Complete" => "Очистка завершена",
        "Cleanup Failed" => "Очистка не удалась",
        "Cleanup Stopped" => "Очистка остановлена",
        "Cleanup could read the list of files in this folder." => {
            "Cleanup смог прочитать список файлов в этой папке."
        }
        "Cleanup needs administrator privileges for the selected protected actions." => {
            "Cleanup запрашивает права для выбранных защищённых действий."
        }
        "Cleanup on GitHub" => "Cleanup на GitHub",
        "Clear Memory Cache" => "Сбросить кэш памяти",
        "Click + and add Cleanup.app. If macOS asks, reopen Cleanup." => {
            "Нажмите «+» и добавьте Cleanup.app. Если macOS попросит, перезапустите Cleanup."
        }
        "Click a folder to open it or a file to review it." => {
            "Нажмите на папку, чтобы открыть её, или на файл для проверки."
        }
        "Close Window" => "Закрыть окно",
        "CocoaPods Cache" => "Кэш CocoaPods",
        "CocoaPods Cache (Command)" => "Кэш CocoaPods (команда)",
        "Command" => "Команда",
        "Command Completed" => "Выполнена",
        "Compiled C and C++ files. Keeps ccache settings." => {
            "Скомпилированные файлы C и C++. Настройки ccache сохраняются."
        }
        "Compiled C, C++, and Rust files." => "Скомпилированные файлы C, C++ и Rust.",
        "Completed" => "Выполнено",
        "Completed actions were not undone." => "Уже выполненные действия не отменены.",
        "Composer Cache" => "Кэш Composer",
        "Composer Cache (Command)" => "Кэш Composer (команда)",
        "Confirm…" => "Подтвердить…",
        "Contents" => "Содержимое",
        "Contents of Adobe/Common/Media Cache Files." => {
            "Содержимое Adobe/Common/Media Cache Files."
        }
        "Contents of MobileSync/Backup. Check that you have other backups before deleting these." => {
            "Содержимое MobileSync/Backup. Перед удалением проверьте, есть ли другие резервные копии."
        }
        "Contents of Xcode/Archives. Deleting archives also deletes their debug symbols." => {
            "Содержимое Xcode/Archives. Вместе с архивами удаляются символы отладки."
        }
        "Contents of Xcode/DerivedData. Xcode will rebuild your projects." => {
            "Содержимое Xcode/DerivedData. Xcode пересоберёт проекты."
        }
        "Contents of Xcode/iOS Device Logs." => "Содержимое Xcode/iOS Device Logs.",
        "Contents of steamapps/download. Incomplete downloads will need to start over." => {
            "Содержимое steamapps/download. Незавершённые загрузки придётся начать заново."
        }
        "Contents of ~/Dropbox/.dropbox.cache. The cache may contain local copies of files." => {
            "Содержимое ~/Dropbox/.dropbox.cache. Кэш может содержать локальные копии файлов."
        }
        "Copies of apps from iTunes Media/Mobile Applications. Some apps may no longer be available to download." => {
            "Копии приложений из iTunes Media/Mobile Applications. Повторная загрузка может быть недоступна."
        }
        "Could not open Finder" => "Не удалось открыть Finder",
        "Could not open folder" => "Не удалось открыть папку",
        "Could not read the cache. Check disk access and click Refresh." => {
            "Не удалось прочитать кэш. Проверьте доступ к диску и нажмите «Обновить»."
        }
        "Couldn't open Docker Desktop." => "Не удалось запустить Docker Desktop.",
        "Couldn’t choose a folder" => "Не удалось выбрать папку",
        "Couldn’t open System Settings" => "Не удалось открыть раздел macOS",
        "Dark" => "Тёмная",
        "Delete Permanently" => "Удалить навсегда",
        "Delete Permanently…" => "Удалить навсегда…",
        "Deleted" => "Удалено",
        "Deno Cache" => "Кэш Deno",
        "Deselect All" => "Снять отметки",
        "Deselect Data" => "Снять с данных",
        "Deselect items you want to keep. This won't change your saved categories." => {
            "Снимите отметки с того, что хотите оставить. Это не изменит сохранённый набор категорий."
        }
        "Desktop" => "Рабочий стол",
        "Details" => "Подробности",
        "Discord Cache" => "Кэш Discord",
        "Disk Access" => "Доступ к диску",
        "Disk Map" => "Карта диска",
        "Docker Cleanup" => "Очистка Docker",
        "Docker Desktop isn't ready. Check its window and try cleaning again." => {
            "Docker Desktop не готов. Проверьте его окно и повторите очистку."
        }
        "Documents" => "Документы",
        "Done" => "Готово",
        "Downloaded Rust packages. Keeps installed compilers and components." => {
            "Загруженные пакеты Rust. Установленные компиляторы и компоненты сохраняются."
        }
        "Downloads" => "Загрузки",
        "Drives" => "Диски",
        "Dropbox Cache" => "Кэш Dropbox",
        "Editor and IDE caches. Keeps extensions, settings, and projects." => {
            "Кэши редакторов и IDE. Расширения, настройки и проекты не затрагиваются."
        }
        "Effect" => "Эффект",
        "Empty Trash" => "Опустошить Корзину",
        "Error" => "Ошибка",
        "Expand an app to see its data. Selecting data also selects the app." => {
            "Раскройте строку. Выбор данных отмечает и приложение."
        }
        "External Disk or Network Folder" => "Внешний диск или сетевая папка",
        "Failures" => "Ошибок",
        "File" => "Файл",
        "File and App Removal" => "Удаление файлов и приложений",
        "File from Disk Map" => "Файл с карты диска",
        "Files & Folders" => "Файлы и папки",
        "Files matching /private/var/folders/bh/*/*/*/*. Apps may be using these files." => {
            "Совпадения /private/var/folders/bh/*/*/*/*. Программы могут использовать эти файлы."
        }
        "Finding apps…" => "Ищу приложения…",
        "Finding related files…" => "Ищу связанные файлы…",
        "Firefox Cache" => "Кэш Firefox",
        "Flush DNS Cache" => "Сбросить кэш DNS",
        "Flush mDNS Cache" => "Сбросить кэш mDNS",
        "Folder" => "Папка",
        "Folder…" => "Папка…",
        "Force Quit" => "Завершить принудительно",
        "Force Quit?" => "Завершить принудительно?",
        "Forward" => "Вперёд",
        "Full Disk Access" => "Полный доступ к диску",
        "GB" => "ГБ",
        "Glass" => "Стекло",
        "Go Build Cache" => "Кэш сборки Go",
        "Go Modules Cache" => "Кэш Go Modules",
        "Go to Folder" => "К папке",
        "Google Chrome Cache" => "Кэш Google Chrome",
        "Google Drive Cache" => "Кэш Google Drive",
        "Gradle Cache" => "Кэш Gradle",
        "Home" => "Домой",
        "Home folder unavailable." => "Нет домашней папки",
        "Homebrew Cache" => "Кэш Homebrew",
        "Homebrew Cleanup" => "Очистка Homebrew",
        "Image, code, and graphics caches. Keeps your session and local storage." => {
            "Кэш изображений, кода и графики. Сеанс и локальное хранилище сохраняются."
        }
        "In Trash" => "В Корзине",
        "KB" => "КБ",
        "Large Files" => "Крупные файлы",
        "Large files will appear when the scan finishes." => {
            "Крупные файлы появятся после подсчёта."
        }
        "Light" => "Светлая",
        "List" => "Список",
        "Local Docker isn't running, and Docker Desktop isn't installed." => {
            "Локальный Docker не запущен, а Docker Desktop не установлен."
        }
        "Looking for leftovers in Application Support…" => "Ищу остатки в Application Support…",
        "Lunar Client Cache" => "Кэш Lunar Client",
        "MB" => "МБ",
        "Map" => "Карта",
        "Microsoft Edge Cache" => "Кэш Microsoft Edge",
        "Microsoft Teams Caches" => "Кэши Microsoft Teams",
        "Minecraft Cache" => "Кэш Minecraft",
        "Move to Trash" => "В Корзину",
        "Move to Trash…" => "В Корзину…",
        "Moved to Trash" => "В Корзину",
        "No Cache" => "Нет кэша",
        "No cleanup actions ran." => "Действия по очистке не выполнялись.",
        "No disk usage data" => "Нет данных о занятом месте",
        "No files available" => "Нет доступных файлов",
        "No matching folders found" => "Подходящих папок не найдено",
        "None" => "Выключено",
        "Not Started" => "Не начато",
        "Not a file or folder" => "Не файл и не каталог",
        "Nothing to Clean" => "Нечего очищать",
        "OK" => "OK",
        "Off" => "Выкл.",
        "Old Gem Versions" => "Старые версии gem",
        "On" => "Вкл.",
        "Once you confirm, Cleanup permanently deletes the selected items. This can’t be undone." => {
            "После подтверждения Cleanup удалит выбранные объекты навсегда. Отменить это нельзя."
        }
        "Only the selected folder is checked." => "Проверяется только выбранная папка.",
        "Open" => "Открыть",
        "Open Folder" => "Открыть папку",
        "Open System Settings" => "Открыть macOS",
        "Opening folder picker…" => "Открываю выбор папки…",
        "Opera Cache" => "Кэш Opera",
        "Other" => "Остальные",
        "Packages will download again the next time you install them." => {
            "При следующей установке пакеты скачаются заново."
        }
        "Page and graphics caches. Keeps history, passwords, and settings." => {
            "Кэш страниц и графики. История, пароли и настройки сохраняются."
        }
        "Parallel Processing" => "Параллельная работа",
        "Permanent deletion can't be undone." => "Удаление без Корзины нельзя отменить.",
        "Permanently deletes the listed items from ~/.Trash and your Trash on mounted volumes." => {
            "Необратимо удаляет показанные элементы из ~/.Trash и корзин текущего пользователя на подключённых томах."
        }
        "Poetry Cache" => "Кэш Poetry",
        "Possible App Leftovers" => "Возможные остатки приложений",
        "Python package cache. Keeps virtual environments." => {
            "Кэш пакетов Python. Виртуальные окружения сохраняются."
        }
        "Quit Cleanup" => "Завершить Cleanup",
        "Quit and Delete Permanently" => "Закрыть и удалить навсегда",
        "Quit and Move to Trash" => "Закрыть и переместить в Корзину",
        "Quit and Run Actions" => "Закрыть и выполнить",
        "Quits Google Drive before cleaning. You may lose offline copies and unsynced changes." => {
            "Закроет Google Drive перед очисткой. Офлайн-копии и несинхронизированные изменения могут пропасть."
        }
        "Quits Simulator, shuts down all simulated devices, and permanently erases their apps and data." => {
            "Закроет Simulator, остановит все устройства и безвозвратно сотрёт их приложения и данные."
        }
        "Quitting apps…" => "Закрываю приложения…",
        "Refresh" => "Обновить",
        "Related Data" => "Связанные данные",
        "Repair Homebrew Links" => "Восстановить ссылки Homebrew",
        "Reset Simulators" => "Очистка симуляторов",
        "Review Cleanup" => "Проверка очистки",
        "Review Selection" => "Проверить выбор",
        "Run Actions" => "Выполнить",
        "Run Actions…" => "Выполнить…",
        "Running selected actions…" => "Выполняю выбранные действия…",
        "Safari Cache" => "Кэш Safari",
        "Safari and other apps use the WebKit network cache." => {
            "Кэш сети WebKit используют Safari и другие приложения."
        }
        "See the Contents tab" => "См. вкладку «Содержимое»",
        "See the list below for details." => "Причины ошибок указаны в списке ниже.",
        "See what takes up space in this folder." => "Карта покажет, что занимает место.",
        "Select All" => "Выбрать всё",
        "Select All Data" => "Все данные",
        "Select items to clean up." => "Выберите объекты для очистки.",
        "Selected Folder" => "Выбранная папка",
        "Selected apps and data will be deleted permanently." => {
            "Программы и отмеченные данные удалятся без Корзины."
        }
        "Settings" => "Настройки",
        "Settings…" => "Настройки…",
        "Shared WebKit Cache" => "Общий кэш WebKit",
        "Show in Finder" => "В Finder",
        "Some Actions Failed" => "Часть действий не выполнена",
        "Some actions can't be undone. The size shown excludes commands." => {
            "Есть необратимые действия. Объём команд не учтён."
        }
        "Some folders couldn't be read." => "Часть папок не удалось прочитать.",
        "Starts Docker Desktop if needed. Removes stopped containers, unused networks and images, and build cache. Keeps volumes." => {
            "При необходимости запустит Docker Desktop. Удалит остановленные контейнеры, лишние сети, образы и кэш сборки. Тома останутся."
        }
        "Steam Cache" => "Кэш Steam",
        "Steam Downloads" => "Загрузки Steam",
        "SwiftPM Cache" => "Кэш SwiftPM",
        "System Caches" => "Системные кэши",
        "System Cleanup" => "Очистка системы",
        "System Default" => "Системная",
        "System Logs" => "Системные журналы",
        "System Settings → Privacy & Security" => {
            "Системные настройки → Конфиденциальность и безопасность"
        }
        "TB" => "ТБ",
        "Teams caches. Keeps your session and local storage." => {
            "Кэши Teams. Сеанс и локальное хранилище не затрагиваются."
        }
        "The Trash has changed. Scan again." => "Корзина изменилась. Повторите поиск.",
        "The check reads the file list without saving it. macOS may ask for access." => {
            "Проверка только читает список файлов и не сохраняет его. macOS может запросить доступ."
        }
        "The contents have changed. Scan again." => "Содержимое изменилось. Повторите поиск.",
        "The item has changed or is protected. Scan again." => {
            "Объект изменился или защищён. Повторите поиск."
        }
        "The item has changed. Scan again." => "Объект изменился. Повторите поиск.",
        "The next build may take longer." => "Следующая сборка может занять больше времени.",
        "The request was canceled." => "Запрос отменён.",
        "The size has changed. Scan again." => "Размер изменился. Повторите поиск.",
        "The tool isn't installed." => "Инструмент не установлен",
        "Theme" => "Тема",
        "These folders may contain projects and profiles. Check their contents in Finder." => {
            "В папках могут быть проекты и профили. Проверьте содержимое в Finder."
        }
        "To free disk space, empty the Trash." => "Место освободится после очистки Корзины.",
        "Unavailable" => "Недоступно",
        "Unsafe path or link" => "Небезопасный путь или ссылка",
        "Up One Level" => "На уровень выше",
        "User Caches" => "Кэши пользователя",
        "User logs for Mail, CoreSimulator, JetBrains, Cacher, and Kite." => {
            "Пользовательские журналы Mail, CoreSimulator, JetBrains, Cacher и Kite."
        }
        "Uses up to four threads for the disk map, scanning, and cleaning up files that can be handled independently." => {
            "До четырёх потоков для карты диска, поиска и очистки независимых файлов."
        }
        "VS Code, Cursor, and JetBrains Caches" => "Кэши VS Code, Cursor и JetBrains",
        "Visible contents of /Library/Caches and /System/Library/Caches. macOS protects some files." => {
            "Видимое содержимое /Library/Caches и /System/Library/Caches. Некоторые файлы защищены macOS."
        }
        "Visible contents of ~/Library/Caches not listed separately." => {
            "Видимое содержимое ~/Library/Caches, не показанное отдельно."
        }
        "Vivaldi Cache" => "Кэш Vivaldi",
        "Wget Log and Data" => "Журнал и данные Wget",
        "Xcode Archives" => "Архивы Xcode",
        "Xcode Build Cache" => "Кэш сборок Xcode",
        "Xcode Device Logs" => "Журналы устройств Xcode",
        "Xcode and Simulator Caches" => "Кэши Xcode и симулятора",
        "Xcode, CoreSimulator, and SwiftUI Previews caches. Keeps devices and archives." => {
            "Кэши Xcode, CoreSimulator и SwiftUI Previews. Устройства и архивы не затрагиваются."
        }
        "Yandex Browser Cache" => "Кэш Яндекс Браузера",
        "Yarn Cache" => "Кэш Yarn",
        "Yarn Cache (Command)" => "Кэш Yarn (команда)",
        "You can open folders while the scan runs." => {
            "Можно открыть папку, не дожидаясь подсчёта."
        }
        "You can restore files from the Trash. Running commands and emptying the Trash can’t be undone." => {
            "Файлы можно вернуть из Корзины. Команды и очистку самой Корзины отменить нельзя."
        }
        "Your Trash is unavailable on this volume" => {
            "Корзина пользователя недоступна на этом томе"
        }
        "Your selection is saved automatically. You can review each path before cleanup." => {
            "Выбор сохраняется автоматически. Перед очисткой можно проверить каждый путь."
        }
        "Your selection is saved, but there's nothing to review right now." => {
            "Выбор сохранится. Сейчас в проверку ничего не попадёт."
        }
        "Zen Cache" => "Кэш Zen",
        "Zig Cache" => "Кэш Zig",
        "appcache, depotcache, logs, steamapps/shadercache, and steamapps/temp." => {
            "appcache, depotcache, logs, steamapps/shadercache и steamapps/temp."
        }
        "brew cleanup -s: Permanently deletes old versions, downloads, and stale lock files. Does not update software." => {
            "brew cleanup -s: необратимо удаляет старые версии, загрузки и устаревшие блокировки Homebrew. ПО не обновляет."
        }
        "brew tap --repair: Recreates tap links and may overwrite existing links. Does not update software." => {
            "brew tap --repair: пересоздаёт ссылки для tap. Может перезаписать ссылки; ПО не обновляет."
        }
        "ccache Cache" => "Кэш ccache",
        "composer clearcache: Permanently deletes the Composer cache without moving it to Trash." => {
            "composer clearcache: необратимо удаляет кэш Composer, минуя Корзину."
        }
        "dscacheutil -flushcache: Clears the system cache. Requires administrator privileges. No files are deleted." => {
            "dscacheutil -flushcache: сбрасывает системный кэш. Файлы не удаляет; нужны права администратора."
        }
        "game-cache, launcher-cache, logs, and log files in offline/* and offline/files/*." => {
            "game-cache, launcher-cache, logs и журналы в offline/* и offline/files/*."
        }
        "gem cleanup: Permanently deletes old gem versions from the current GEM_HOME." => {
            "gem cleanup: необратимо удаляет старые версии gem из текущего GEM_HOME."
        }
        "iOS App Packages" => "Пакеты приложений iOS",
        "iOS Backups" => "Резервные копии iOS",
        "killall -HUP mDNSResponder: Clears the mDNSResponder cache. Requires administrator privileges. No files are deleted." => {
            "killall -HUP mDNSResponder: сбрасывает кэш mDNSResponder. Файлы не удаляет; нужны права администратора."
        }
        "logs, crash-reports, webcache, webcache2, *.log, launcher_cef_log.txt, and .mixin.out. Your worlds are kept." => {
            "logs, crash-reports, webcache, webcache2, *.log, launcher_cef_log.txt и .mixin.out. Миры не затрагиваются."
        }
        "macOS Temporary Files" => "Временные файлы macOS",
        "macOS can't represent this path" => "macOS не может представить этот путь",
        "macOS didn't confirm the action" => "macOS не подтвердила выполнение действия",
        "npm Cache" => "Кэш npm",
        "npm Cache (Command)" => "Кэш npm (команда)",
        "npm cache clean --force: Permanently clears the npm cache without moving it to Trash." => {
            "npm cache clean --force: необратимо очищает кэш npm, минуя Корзину."
        }
        "pip Cache" => "Кэш pip",
        "pnpm Cache" => "Кэш pnpm",
        "pod cache clean --all: Permanently clears the entire CocoaPods cache without moving it to Trash." => {
            "pod cache clean --all: необратимо очищает весь кэш CocoaPods, минуя Корзину."
        }
        "purge: Clears the disk cache in memory and may temporarily slow down your Mac. Requires administrator privileges. No files are deleted." => {
            "purge: сбрасывает дисковый кэш в памяти; временно замедляет работу. Файлы не удаляет; нужны права администратора."
        }
        "pyenv Cache" => "Кэш pyenv",
        "pyenv and pyenv-virtualenv downloads in ~/.pyenv/cache. Keeps installed versions and environments." => {
            "Загрузки pyenv и pyenv-virtualenv в ~/.pyenv/cache. Установленные версии и окружения сохраняются."
        }
        "rustup Download Cache" => "Кэш загрузок rustup",
        "sccache Cache" => "Кэш sccache",
        "uv Cache" => "Кэш uv",
        "yarn cache clean: Permanently clears the Yarn cache without moving it to Trash." => {
            "yarn cache clean: необратимо очищает кэш Yarn, минуя Корзину."
        }
        "~/.android/cache. Keeps settings and emulators." => {
            "~/.android/cache. Настройки и эмуляторы не затрагиваются."
        }
        "~/.bash_history and ~/.zhistory. Deletes your saved command history." => {
            "~/.bash_history и ~/.zhistory. Удаляется сохранённая история команд."
        }
        "~/wget-log and ~/.wget-hsts. Wget will lose its saved HTTPS rules." => {
            "~/wget-log и ~/.wget-hsts. Wget потеряет сохранённые правила HTTPS."
        }
        _ => english,
    }
}

macro_rules! template {
    ("  ·  Skipped: {}") => { "  ·  Пропущено: {}" };
    ("Apps: {}  ·  Data items: {}  ·  {}") => { "Приложений: {}  ·  Данных: {}  ·  {}" };
    ("Can't be undone · {}") => { "Без отмены · {}" };
    ("Check access to the “{}” folder") => { "Проверить доступ к папке «{}»" };
    ("Collapse {}") => { "Свернуть {}" };
    ("Commands completed: {} of {}") => { "Команд выполнено: {} из {}" };
    ("Commands to run: {}. They can't be undone.") => { "Выполнить команд: {}. Отменить их нельзя." };
    ("Could not check Application Support: {}") => { "Не удалось проверить Application Support: {}" };
    ("Could not load your selection: {}") => { "Не удалось загрузить выбор: {}" };
    ("Couldn't check for related files: {}") => { "Не удалось проверить: {}" };
    ("Couldn’t read the folder: {}") => { "Не удалось прочитать папку: {}" };
    ("Couldn’t save the selection: {}") => { "Не удалось сохранить выбор: {}" };
    ("Delete Permanently: {}. These items will skip the Trash. This can't be undone.") => { "Удалить навсегда: {}. Объекты не попадут в Корзину. Отменить удаление нельзя." };
    ("Expand {}") => { "Раскрыть {}" };
    ("Found: {}") => { "Найдено: {}" };
    ("Items in list: {}") => { "Объектов в списке: {}" };
    ("Counted: {}") => { "Подсчитано: {}" };
    ("Items: {}") => { "Объектов: {}" };
    ("Items: {}     Skipped: {}") => { "Объектов: {}     Пропущено: {}" };
    ("Move to Trash: {}. To free disk space, empty the Trash.") => { "Переместить в Корзину: {}. Место освободится после её очистки." };
    ("No app found with the identifier {}") => { "Не найдено приложение с ID {}" };
    ("Open {} → {}.") => { "Откройте вручную: {} → {}." };
    ("Permission denied. Check {} in System Settings.") => { "Не удалось прочитать папку: нет доступа. Проверьте раздел «{}» в настройках macOS." };
    ("Quit these apps before removing items: {}? Save changes in open documents.\n\n{}") => { "Закрыть перед удалением: {}? Сохраните изменения в открытых документах.\n\n{}" };
    ("Remove these apps: {}?") => { "Удалить приложения: {}?" };
    ("Select {}") => { "Выбрать {}" };
    ("Selected Categories: {}") => { "Выбрано категорий: {}" };
    ("Selected: {}  ·  {}") => { "Выбрано: {}  ·  {}" };
    ("Skipped: {}") => { "Пропущено: {}" };
    ("These apps are still running: {}. Nothing was removed. Quit the apps and try again.") => { "Всё ещё работают: {}. Ничего не удалено. Закройте программы и повторите попытку." };
    ("These apps didn't quit: {}. Unsaved changes may be lost. If you cancel, Cleanup won't remove anything.") => { "Не закрылись: {}. Несохранённые изменения могут пропасть. При отмене Cleanup ничего не удалит." };
    ("Too small to show: {}. See Contents.") => { "Без отдельной плитки: {}. См. «Содержимое»." };
    ("Unavailable or changed: {}. Your selection is saved automatically.") => { "Недоступно или изменилось: {}. Выбор сохраняется автоматически." };
    ("Used: {}") => { "Занято: {}" };
    ("{}  ·  Related items: {}") => { "{}  ·  Связанных объектов: {}" };
    ("{}, {}, {}") => { "{}, {}, {}" };
    ("{}, {}. Show in List") => { "{}, {}. Показать в списке" };
}

pub(crate) use template;
