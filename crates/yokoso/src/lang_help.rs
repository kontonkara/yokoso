//! Russian for the English line under a setting or a settings page.
//! The English sentence is the key. An unknown sentence stays as written.

use crate::lang::Lang;

/// `english` in `lang`. English and anything not catalogued come back unchanged.
pub fn help_in(lang: Lang, english: &str) -> &str {
    if lang != Lang::Ru {
        return english;
    }
    match english {
        "A PNG, JPEG, WebP or SVG file; empty for the color alone." => {
            "Файл PNG, JPEG, WebP или SVG; пусто — только цвет."
        }
        "A blurred copy under niri's overview, for the rule yokoso writes for niri's config to include." => {
            "Размытая копия под обзором niri, для правила, которое yokoso пишет в конфиг niri."
        }
        "Action when scrolling on empty space in the center third of the bar." => {
            "Действие колеса на пустом месте средней трети бара."
        }
        "Action when scrolling on empty space in the left third of the bar." => {
            "Действие колеса на пустом месте левой трети бара."
        }
        "Action when scrolling on empty space in the right third of the bar." => {
            "Действие колеса на пустом месте правой трети бара."
        }
        "Actions offered in the session overlay (unavailable system actions are hidden automatically)." => {
            "Действия меню сессии (недоступные система прячет сама)."
        }
        "Additional comma-separated paths to scan for wayland session .desktop files." => {
            "Дополнительные пути через запятую, где искать .desktop сессий Wayland."
        }
        "Address template for ? queries (%s is replaced with the search text)." => {
            "Шаблон адреса для запросов ? (%s заменяется текстом)."
        }
        "After a screenshot or a recording is saved, with what may be done with the file." => {
            "После сохранения снимка или записи: что можно сделать с файлом."
        }
        "As strftime has it: %H:%M, %-I:%M %p." => "Как в strftime: %H:%M, %-I:%M %p.",
        "As strftime has it: %a %-d %b." => "Как в strftime: %a %-d %b.",
        "As strftime has it; empty for the bar's." => "Как в strftime; пусто — как у бара.",
        "At the bottom of the screen, or at the top." => "Внизу экрана или вверху.",
        "Audio tracks recorded alongside video." => "Звуковые дорожки вместе с видео.",
        "Background image, fit mode, slideshow folder, and overview backdrop." => {
            "Картинка, как она ложится, папка слайд-шоу и фон обзора."
        }
        "Bar, panels, toasts, OSD, and this window sample live windows. Writes xray false to niri.kdl." => {
            "Бар, панели, тосты, OSD и это окно берут живые окна. В niri.kdl пишется xray false."
        }
        "Base text size in logical pixels (default 14)." => "Базовый размер текста в логических пикселях (обычно 14).",
        "Comma-separated .ics files or directories shown in the calendar popup." => {
            "Файлы или папки .ics через запятую для всплывающего календаря."
        }
        "Connector or monitor description to place the greeter on (F4 cycles monitors)." => {
            "Разъём или описание монитора для экрана входа (F4 переключает)."
        }
        "Control center, calendar, launcher, and OSD." => "Центр управления, календарь, лаунчер и OSD.",
        "Corner of the screen where toasts appear." => "Угол экрана, где появляются тосты.",
        "DRM node for hardware encoding (e.g. /dev/dri/renderD128). Empty auto-picks the integrated GPU so discrete GPUs stay suspended." => {
            "Узел DRM для аппаратного кодирования (например /dev/dri/renderD128). Пусто — встроенная графика, дискретная остаётся спать."
        }
        "Dark or light, everywhere." => "Тёмная или светлая, везде.",
        "Degrees east (negative for west, -180 to 180)." => {
            "Градусы восточной долготы (запад — отрицательные, от −180 до 180)."
        }
        "Degrees north (negative for south, -90 to 90)." => {
            "Градусы северной широты (юг — отрицательные, от −90 до 90)."
        }
        "Desktop entry IDs hidden from launcher results (comma-separated)." => {
            "Идентификаторы .desktop, скрытые из лаунчера (через запятую)."
        }
        "Desktop entry IDs pinned to the top when search is empty (comma-separated, e.g. kitty, firefox)." => {
            "Идентификаторы .desktop вверху, пока поиск пуст (через запятую, например kitty, firefox)."
        }
        "Directory of wallpapers for /wall and the slideshow." => "Папка обоев для /wall и слайд-шоу.",
        "Each day at these hours, toasts are kept and not shown." => {
            "В эти часы каждый день тосты копятся и не показываются."
        }
        "Edge, duration, and which system changes show an on-screen pill." => {
            "Край, длительность и какие изменения системы показывают OSD."
        }
        "Engage game mode automatically while a fullscreen window is focused." => {
            "Включать игровой режим, когда в фокусе полноэкранное окно."
        }
        "Feedback sound volume in percent." => "Громкость звуков интерфейса, в процентах.",
        "Folders, delayed capture, hardware-accelerated recording, and audio options." => {
            "Папки, задержка, аппаратная запись и звук."
        }
        "Font family name; empty uses the system sans-serif." => "Семейство шрифта; пусто — системный без засечек.",
        "Frames per second captured during recording." => "Кадров в секунду при записи.",
        "From its start to its end: drag a part, or move it with the arrows." => {
            "От начала к концу: перетащите часть или сдвиньте стрелками."
        }
        "Global sizing multiplier for controls, icons, and text (percent)." => {
            "Общий масштаб элементов, иконок и текста (проценты)."
        }
        "Hardware codec used for encoding (paired with VAAPI on wf-recorder)." => {
            "Аппаратный кодек (вместе с VAAPI у wf-recorder)."
        }
        "Hide always, only when a fullscreen window is open, or whenever the workspace has windows." => {
            "Прятать всегда, только при полноэкранном окне или когда на столе есть окна."
        }
        "Hide the bar until the pointer touches its screen edge." => {
            "Прятать бар, пока указатель не коснётся его края."
        }
        "Hold back dimming, locking and sleep while a player is playing." => {
            "Пока играет плеер, не гасить, не блокировать и не засыпать."
        }
        "Hold back idle dimming, locking, and screen off while game mode is active." => {
            "В игровом режиме не гасить, не блокировать и не выключать экраны."
        }
        "How dark, percent of the whole; the theme's background shows through." => {
            "Насколько темно, процент; сквозь него виден фон темы."
        }
        "How far it floats from the screen's edges." => "Отступ от краёв экрана.",
        "How far the wheel goes; past 100 is louder than made to be." => {
            "Потолок колеса; выше 100 — громче, чем задумано."
        }
        "How many show; more wait their turn." => "Сколько видно сразу; остальные ждут.",
        "How solid blurred surfaces stay (percent)." => "Насколько плотно стекло (проценты).",
        "How the picture fills the screen." => "Как картинка заполняет экран.",
        "How things move: with a bounce, or calm." => "Как всё движется: с отскоком или спокойно.",
        "How tightly controls and padding are spaced." => "Насколько плотно стоят элементы и отступы.",
        "Idle dim/lock/suspend timers and lock screen appearance." => {
            "Таймеры затухания, блокировки и сна и вид экрана блокировки."
        }
        "In kilobytes; a longer one is let go by." => "В килобайтах; более длинный пропускается.",
        "Include the pointer cursor in screen recordings." => "Захватывать курсор в запись экрана.",
        "Include tray icons whose status is Passive." => "Показывать иконки трея со статусом Passive.",
        "Item IDs hidden completely from the tray (comma-separated)." => {
            "Идентификаторы, полностью скрытые из трея (через запятую)."
        }
        "Item IDs kept visible outside the tray drawer (comma-separated)." => {
            "Идентификаторы, видимые вне ящика трея (через запятую)."
        }
        "Its charge in a corner, where there is one." => "Заряд в углу, если батарея есть.",
        "Keep inactive empty workspaces visible on the bar." => "Оставлять пустые неактивные столы на баре.",
        "Keep unpinned tray icons behind a toggle button." => "Незакреплённые иконки трея прятать за кнопкой.",
        "Kelvin: lower is warmer." => "Кельвины: меньше — теплее.",
        "Kept on disk, yours alone to read; else in memory, gone when the shell stops." => {
            "На диске, только вам; иначе в памяти и пропадает с оболочкой."
        }
        "Less of it: no bounces, or none at all." => "Меньше движения: без отскока или совсем без него.",
        "Live Nix / TOML export of overrides.toml, reset controls, and paths." => {
            "Живой экспорт overrides.toml в Nix и TOML, сброс и пути."
        }
        "Logical pixels (bar thickness: height on top/bottom, width on left/right)." => {
            "Логические пиксели (толщина бара: высота сверху и снизу, ширина слева и справа)."
        }
        "Logical pixels for bars, panels, and toasts." => "Логические пиксели бара, панелей и тостов.",
        "Logical pixels." => "Логические пиксели.",
        "Login screen defaults, monitor pinning, idle fade, UEFI, and boot entries." => {
            "Экран входа: монитор, затухание, UEFI и пункты загрузки."
        }
        "Make shell transitions instant while game mode is active." => "В игровом режиме переходы оболочки мгновенные.",
        "Make this settings window translucent with compositor blur." => {
            "Это окно настроек полупрозрачное, с блюром композитора."
        }
        "Material 3 scheme extracted automatically from the current wallpaper." => {
            "Схема Material 3, снятая с текущих обоев."
        }
        "Material's, made from the accent." => "Палитра Material из акцента.",
        "Maximum characters shown for the playing track on the bar." => {
            "Сколько символов названия трека видно на баре."
        }
        "Minutes between Open-Meteo cache refreshes (minimum 10)." => {
            "Минуты между обновлениями кэша Open-Meteo (не меньше 10)."
        }
        "Minutes between wallpapers; 0 disables the slideshow." => "Минуты между обоями; 0 выключает слайд-шоу.",
        "Minutes on battery; 0 uses the AC timeout." => "Минуты от батареи; 0 — как от сети.",
        "Minutes without input before the screens dim, as a warning; 0 for never." => {
            "Минуты без ввода до приглушения экранов; 0 — никогда."
        }
        "Minutes without input; 0 for never." => "Минуты без ввода; 0 — никогда.",
        "Minutes without input; a key or a touch brings them back." => {
            "Минуты без ввода; клавиша или касание включают экраны."
        }
        "No stylix scheme found: Material's, made from the accent." => "Схемы Stylix нет: палитра Material из акцента.",
        "None chosen: the main one alone." => "Ничего не выбрано: только основной.",
        "Offer a systemd-boot entry reboot picker when supported by logind and bootctl." => {
            "Выбор пункта systemd-boot, если умеют logind и bootctl."
        }
        "Offer a two-click Reboot to UEFI Firmware button when supported by logind." => {
            "Кнопка перезагрузки в UEFI в два щелчка, если logind умеет."
        }
        "On all the time, within a clock schedule, or from local sunset to sunrise." => {
            "Всегда, по часам или от местного заката до рассвета."
        }
        "One continuous bar, separate left/center/right islands, or per-module capsules." => {
            "Цельный бар, отдельные острова слева, по центру и справа, или капсула на модуль."
        }
        "Optional 3-letter target currency (e.g. EUR, USD) for shorthand queries like 100 usd or $50." => {
            "Валюта из трёх букв (например EUR, USD) для запросов вроде 100 usd или $50."
        }
        "Optional full command template with {file} (and {geometry}); leaves [shot.record] unused while set." => {
            "Полный шаблон команды с {file} и {geometry}; пока задан, [shot.record] не используется."
        }
        "Optional latitude (-90..90); empty inherits Night Light latitude." => {
            "Широта (−90..90); пусто — широта ночного света."
        }
        "Optional longitude (-180..180); empty inherits Night Light longitude." => {
            "Долгота (−180..180); пусто — долгота ночного света."
        }
        "Optional workspace number, roman numeral, or name beside windows." => {
            "Номер стола, римская цифра или имя рядом с окнами."
        }
        "Out of their part, or down from the bar's edge." => "Из своей части или вниз от края бара.",
        "Output file extension and container." => "Расширение и контейнер файла.",
        "Over a full-screen window too." => "И поверх полноэкранного окна.",
        "Percent a notch of the wheel moves the volume." => "На сколько процентов колесо меняет громкость.",
        "Percent at which to warn (0 disables; 5% is critical)." => {
            "Процент, с которого предупреждать (0 — нет; 5% — критично)."
        }
        "Percent brightness changes per scroll notch." => "На сколько процентов яркость меняется за щелчок колеса.",
        "Pick a random wallpaper instead of alphabetical order." => "Случайные обои вместо алфавитного порядка.",
        "Play feedback sounds via pw-play on notifications, screenshots, and timer completion." => {
            "Звуки через pw-play на уведомления, снимки и конец таймера."
        }
        "Poll local Tailscale status and show a quick toggle on the Wi-Fi page." => {
            "Опрашивать локальный Tailscale и показывать переключатель на странице Wi-Fi."
        }
        "Pop-up notification toasts." => "Всплывающие уведомления.",
        "Position, style, modules, workspaces, clock, tray, and wheel actions." => {
            "Положение, вид, модули, рабочие столы, часы, трей и колесо."
        }
        "Pre-select the last logged-in user and session on the next boot." => {
            "На следующей загрузке выбирать последнего пользователя и сессию."
        }
        "Prefix for terminal apps (e.g. kitty -e). Empty uses xdg-terminal-exec or the first installed terminal." => {
            "Префикс терминальных приложений (например kitty -e). Пусто — xdg-terminal-exec или первый найденный терминал."
        }
        "Quick-toggle tiles, panel width, and night light schedule." => {
            "Плитки, ширина панели и расписание ночного света."
        }
        "Recorder to run when Custom command is empty. Auto prefers gpu-screen-recorder, then wl-screenrec, then wf-recorder." => {
            "Запись, если своя команда пуста. Auto предпочитает gpu-screen-recorder, затем wl-screenrec, затем wf-recorder."
        }
        "Require a second click before logging out, rebooting, or powering off." => {
            "Второй щелчок перед выходом, перезагрузкой или выключением."
        }
        "Scale multiplier for kiosk compositors such as cage that run at 1x." => {
            "Масштаб для киосков вроде cage, которые работают в 1×."
        }
        "Screen edge the bar attaches to (top, bottom, left, or right)." => {
            "Край экрана, к которому крепится бар (верх, низ, лево, право)."
        }
        "Script-backed /prefix modes with optional live re-querying." => {
            "Режимы через /префикс на скриптах, можно переспрашивать на лету."
        }
        "Seconds after the last change." => "Секунды после последнего изменения.",
        "Seconds before a pending confirmation resets." => "Секунды, после которых подтверждение сбрасывается.",
        "Seconds of inactivity before fading the login screen to black; 0 disables." => {
            "Секунды бездействия до затемнения экрана входа; 0 выключает."
        }
        "Seconds the launcher's delayed rows wait; 0 for none of those rows." => {
            "Секунды ожидания отложенных строк лаунчера; 0 — без них."
        }
        "Seconds to come and go; any movement takes it away at once." => {
            "Секунды появления и ухода; движение убирает сразу."
        }
        "Seconds to warm and to cool; 0 for at once." => "Секунды на нагрев и остывание; 0 — сразу.",
        "Seconds, for what matters little." => "Секунды для того, что неважно.",
        "Seconds; 0 keeps it until it is closed." => "Секунды; 0 — пока его не закроют.",
        "Seconds; 0 keeps them until closed." => "Секунды; 0 — пока их не закроют.",
        "Session .desktop name or display name (e.g. niri); empty picks the first found." => {
            "Имя сессии .desktop или как она называется (например niri); пусто — первая найденная."
        }
        "Session menu confirmation, visible actions, and polkit authentication agent." => {
            "Подтверждение меню сессии, видимые действия и агент polkit."
        }
        "Set a different image or fit mode for specific outputs by connector or description." => {
            "Другая картинка или режим для отдельных выходов по разъёму или описанию."
        }
        "Shape of the active workspace highlight." => "Форма подсветки текущего рабочего стола.",
        "Shell command run after writing $XDG_STATE_HOME/yokoso/palette.{json,css}." => {
            "Команда после записи $XDG_STATE_HOME/yokoso/palette.{json,css}."
        }
        "Shell commands printing plain text or JSON {\"text\", \"tooltip\", \"icon\"} to show on the bar." => {
            "Команды, которые печатают текст или JSON {\"text\", \"tooltip\", \"icon\"} для бара."
        }
        "Shell-backed toggles added to the control center (exit 0 = active; stdout sets subtitle)." => {
            "Переключатели центра управления на командах (код 0 — включено; stdout задаёт подпись)."
        }
        "Show ISO week numbers in the calendar popup." => "Номера недель ISO во всплывающем календаре.",
        "Show application icons instead of abstract window blocks." => {
            "Иконки приложений вместо абстрактных блоков окон."
        }
        "Show local users beside the login field when more than one exists." => {
            "Показывать локальных пользователей у поля входа, если их больше одного."
        }
        "Show seconds when using the default %H:%M format." => "Показывать секунды в формате %H:%M.",
        "Show the active media track with playback controls on the lock screen." => {
            "Текущий трек и кнопки воспроизведения на экране блокировки."
        }
        "Stylix's scheme, as the rest of the desktop has it." => "Схема Stylix, как у остального стола.",
        "Suppress non-critical notification toasts while game mode is active." => {
            "В игровом режиме не показывать неважные тосты."
        }
        "Terminal prefix, web search URL, default currency, and custom slash-modes." => {
            "Префикс терминала, поиск в сети, валюта и свои режимы через /."
        }
        "Text and image clipboard history size and persistence." => {
            "Сколько текста и картинок помнить и сохранять ли их."
        }
        "Texts copied are kept, to copy again from the launcher: /clip. Off, what was kept is forgotten." => {
            "Скопированный текст хранится, чтобы вставить снова из лаунчера: /clip. Выкл — забывается."
        }
        "The PAM service the password is checked by: a file of that name in /etc/pam.d." => {
            "Служба PAM для пароля: файл с этим именем в /etc/pam.d."
        }
        "The bar strip. With live windows on, what is under the bar shows through." => {
            "Полоска бара. С живыми окнами сквозь него видно то, что под ним."
        }
        "The color every tone is made from." => "Цвет, из которого собраны все тона.",
        "The date beside the time." => "Дата рядом со временем.",
        "The first that fits a notification decides what comes of it." => {
            "Первое подходящее правило решает судьбу уведомления."
        }
        "The folder recordings are saved in." => "Папка, куда сохраняется запись.",
        "The folder screenshots are saved in, and watched for new ones." => {
            "Папка снимков; за ней следят, чтобы заметить новые."
        }
        "The newest ones; older go." => "Новые остаются, старые уходят.",
        "The oldest goes as one more comes." => "Самое старое уходит, когда приходит новое.",
        "The panel's, in their order: drag one, or move it with the arrows; the cross takes it away." => {
            "Плитки панели по порядку: перетащите или сдвиньте стрелками; крестик убирает."
        }
        "The session locks before the machine sleeps." => "Сессия блокируется перед сном.",
        "The shell asks when an app needs more rights. From the next start; off where another agent asks." => {
            "Оболочка спрашивает, когда приложению нужны права. Со следующего запуска; выкл, если спрашивает другой агент."
        }
        "Theme, accent, glass blur, typography, motion, and UI sounds." => {
            "Тема, акцент, стекло, шрифт, движение и звуки."
        }
        "Times as fast as the spring is." => "Во сколько раз быстрее пружины.",
        "Toast position, timeouts, quiet hours, history, and per-app rules." => {
            "Место тостов, сроки, тихие часы, история и правила приложений."
        }
        "Transition duration in seconds when changing wallpapers; 0 for instant." => {
            "Секунды перехода между обоями; 0 — сразу."
        }
        "Tunnels that count as a VPN, by name." => "Туннели, которые считать VPN, по имени.",
        "Turn off compositor background blur while game mode is active." => {
            "В игровом режиме выключать блюр композитора."
        }
        "Two wide tiles per row with status text, or three compact tiles per row." => {
            "Две широкие плитки в ряд с текстом или три узкие."
        }
        "Unit used by the optional weather module (Open-Meteo, cached on disk)." => {
            "Единицы погоды (Open-Meteo, кэш на диске)."
        }
        "Username pre-filled before anyone has logged in; empty prompts to type one." => {
            "Имя до первого входа; пусто — попросить ввести."
        }
        "Verify enrolled fingerprints via fprintd alongside password entry." => {
            "Проверять отпечатки через fprintd вместе с паролем."
        }
        "Visual quality / bitrate preset." => "Качество картинки и битрейт.",
        "Volume, microphone, output, brightness, layout: what it shows a change of." => {
            "Громкость, микрофон, выход, яркость, раскладка: что показывать при изменении."
        }
        "What a click runs, as words, until it has a panel of its own." => {
            "Что запускает щелчок, словами, пока нет своей панели."
        }
        "When to show the charge percentage beside the battery icon." => {
            "Когда показывать процент заряда рядом с батареей."
        }
        "When to show the connected Wi-Fi SSID or link name beside the network icon." => {
            "Когда показывать имя Wi-Fi или соединения рядом с иконкой сети."
        }
        "When to show the volume percentage beside the speaker icon." => {
            "Когда показывать процент громкости рядом с динамиком."
        }
        "Where the picture does not reach; empty for the theme's background." => {
            "Там, куда картинка не достаёт; пусто — фон темы."
        }
        "While the screen is shared or recorded." => "Пока экран показывают или записывают.",
        "With a panel open, the pointer on another part opens its own." => {
            "При открытой панели указатель на другой части открывает её."
        }
        "Write active, inactive, and urgent focus-ring and border colors into niri.kdl." => {
            "Писать цвета рамки фокуса и границ в niri.kdl: активное, неактивное, срочное."
        }
        "polkit's own helper; empty for the one the system has." => "Помощник polkit; пусто — системный.",
        _ => english,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn russian_help_is_not_the_english_sentence() {
        let line = "Dark or light, everywhere.";
        assert_eq!(help_in(Lang::En, line), line);
        assert_eq!(help_in(Lang::Ru, line), "Тёмная или светлая, везде.");
        assert_eq!(help_in(Lang::Ru, "not catalogued"), "not catalogued");
        assert_eq!(
            help_in(
                Lang::Ru,
                "Shell commands printing plain text or JSON {\"text\", \"tooltip\", \"icon\"} to show on the bar."
            ),
            "Команды, которые печатают текст или JSON {\"text\", \"tooltip\", \"icon\"} для бара."
        );
    }
}
