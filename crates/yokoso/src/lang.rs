//! The words the shell shows, in English and Russian. `look.lang` picks one:
//! `en`, `ru`, or `auto` (a `LANG` / `LC_MESSAGES` that starts with `ru`).

use std::sync::atomic::{AtomicU8, Ordering};

/// Which catalog is in use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    En = 0,
    Ru = 1,
}

static LANG: AtomicU8 = AtomicU8::new(Lang::En as u8);

/// A sentence the shell shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phrase {
    Wifi,
    Bluetooth,
    Airplane,
    NightLight,
    Power,
    Sound,
    Displays,
    KeepAwake,
    GameMode,
    Scan,
    SignIn,
    ThisNetworkWantsSignIn,
    HiddenNetwork,
    NetworkName,
    Open,
    Password,
    Company,
    Account,
    Connect,
    Disconnect,
    Forget,
    Cancel,
    Hide,
    Show,
    Connecting,
    WrongPassword,
    Off,
    NotAvailable,
    AirplaneOn,
    WaitingForNetworkManager,
    TurnedOffBySwitch,
    NoNetworks,
    OpenToAll,
    NotSupportedYet,
    Vpn,
    Tailscale,
    Lock,
    LogOut,
    Suspend,
    Hibernate,
    Restart,
    PowerOff,
    Session,
    Appearance,
    Shell,
    System,
    LookMotion,
    Bar,
    Wallpaper,
    Launcher,
    ControlCenter,
    Notifications,
    Osd,
    Clipboard,
    Screenshots,
    LockIdle,
    SessionPage,
    Greeter,
    ExportAbout,
    Language,
    LanguageHelp,
}

/// Use the catalog `look.lang` names. Unknown words follow the locale.
pub fn use_config(lang: &str) {
    let chosen = match lang {
        "en" => Lang::En,
        "ru" => Lang::Ru,
        _ => from_locale(),
    };
    LANG.store(chosen as u8, Ordering::Relaxed);
}

pub fn current() -> Lang {
    match LANG.load(Ordering::Relaxed) {
        1 => Lang::Ru,
        _ => Lang::En,
    }
}

fn from_locale() -> Lang {
    let raw = std::env::var("LC_ALL")
        .or_else(|_| std::env::var("LC_MESSAGES"))
        .or_else(|_| std::env::var("LANG"))
        .unwrap_or_default();
    let raw = raw.to_ascii_lowercase();
    if raw.starts_with("ru") { Lang::Ru } else { Lang::En }
}

/// The phrase in the catalog now in use.
pub fn t(phrase: Phrase) -> &'static str {
    say(current(), phrase)
}

/// Help under a setting. The English sentence is the key; an unknown one stays as written.
pub fn help(english: &str) -> &str {
    crate::lang_help::help_in(current(), english)
}

/// The phrase in one catalog. Tests use this so they do not change the process language.
pub fn say(lang: Lang, phrase: Phrase) -> &'static str {
    match (lang, phrase) {
        (Lang::En, Phrase::Wifi) => "Wi-Fi",
        (Lang::Ru, Phrase::Wifi) => "Wi-Fi",
        (Lang::En, Phrase::Bluetooth) => "Bluetooth",
        (Lang::Ru, Phrase::Bluetooth) => "Bluetooth",
        (Lang::En, Phrase::Airplane) => "Airplane",
        (Lang::Ru, Phrase::Airplane) => "В самолёте",
        (Lang::En, Phrase::NightLight) => "Night light",
        (Lang::Ru, Phrase::NightLight) => "Ночной свет",
        (Lang::En, Phrase::Power) => "Power",
        (Lang::Ru, Phrase::Power) => "Питание",
        (Lang::En, Phrase::Sound) => "Sound",
        (Lang::Ru, Phrase::Sound) => "Звук",
        (Lang::En, Phrase::Displays) => "Displays",
        (Lang::Ru, Phrase::Displays) => "Экраны",
        (Lang::En, Phrase::KeepAwake) => "Keep awake",
        (Lang::Ru, Phrase::KeepAwake) => "Не засыпать",
        (Lang::En, Phrase::GameMode) => "Game mode",
        (Lang::Ru, Phrase::GameMode) => "Игра",
        (Lang::En, Phrase::Scan) => "Scan",
        (Lang::Ru, Phrase::Scan) => "Искать",
        (Lang::En, Phrase::SignIn) => "Sign in",
        (Lang::Ru, Phrase::SignIn) => "Войти",
        (Lang::En, Phrase::ThisNetworkWantsSignIn) => "This network wants a sign-in",
        (Lang::Ru, Phrase::ThisNetworkWantsSignIn) => "Сеть просит войти",
        (Lang::En, Phrase::HiddenNetwork) => "Hidden network",
        (Lang::Ru, Phrase::HiddenNetwork) => "Скрытая сеть",
        (Lang::En, Phrase::NetworkName) => "Network name",
        (Lang::Ru, Phrase::NetworkName) => "Имя сети",
        (Lang::En, Phrase::Open) => "Open",
        (Lang::Ru, Phrase::Open) => "Открытая",
        (Lang::En, Phrase::Password) => "Password",
        (Lang::Ru, Phrase::Password) => "Пароль",
        (Lang::En, Phrase::Company) => "Company",
        (Lang::Ru, Phrase::Company) => "Корпоративная",
        (Lang::En, Phrase::Account) => "Account",
        (Lang::Ru, Phrase::Account) => "Учётная запись",
        (Lang::En, Phrase::Connect) => "Connect",
        (Lang::Ru, Phrase::Connect) => "Подключить",
        (Lang::En, Phrase::Disconnect) => "Disconnect",
        (Lang::Ru, Phrase::Disconnect) => "Отключить",
        (Lang::En, Phrase::Forget) => "Forget",
        (Lang::Ru, Phrase::Forget) => "Забыть",
        (Lang::En, Phrase::Cancel) => "Cancel",
        (Lang::Ru, Phrase::Cancel) => "Отмена",
        (Lang::En, Phrase::Hide) => "Hide",
        (Lang::Ru, Phrase::Hide) => "Скрыть",
        (Lang::En, Phrase::Show) => "Show",
        (Lang::Ru, Phrase::Show) => "Показать",
        (Lang::En, Phrase::Connecting) => "Connecting",
        (Lang::Ru, Phrase::Connecting) => "Подключение",
        (Lang::En, Phrase::WrongPassword) => "Wrong password",
        (Lang::Ru, Phrase::WrongPassword) => "Неверный пароль",
        (Lang::En, Phrase::Off) => "Off",
        (Lang::Ru, Phrase::Off) => "Выкл",
        (Lang::En, Phrase::NotAvailable) => "Not available",
        (Lang::Ru, Phrase::NotAvailable) => "Недоступно",
        (Lang::En, Phrase::AirplaneOn) => "Airplane mode is on",
        (Lang::Ru, Phrase::AirplaneOn) => "Режим полёта включён",
        (Lang::En, Phrase::WaitingForNetworkManager) => "Waiting for NetworkManager",
        (Lang::Ru, Phrase::WaitingForNetworkManager) => "Ждём NetworkManager",
        (Lang::En, Phrase::TurnedOffBySwitch) => "Turned off by a switch",
        (Lang::Ru, Phrase::TurnedOffBySwitch) => "Выключено переключателем",
        (Lang::En, Phrase::NoNetworks) => "No networks in reach",
        (Lang::Ru, Phrase::NoNetworks) => "Сетей рядом нет",
        (Lang::En, Phrase::OpenToAll) => "Open to all",
        (Lang::Ru, Phrase::OpenToAll) => "Без пароля",
        (Lang::En, Phrase::NotSupportedYet) => "Not supported yet",
        (Lang::Ru, Phrase::NotSupportedYet) => "Пока не поддерживается",
        (Lang::En, Phrase::Vpn) => "VPN",
        (Lang::Ru, Phrase::Vpn) => "VPN",
        (Lang::En, Phrase::Tailscale) => "Tailscale",
        (Lang::Ru, Phrase::Tailscale) => "Tailscale",
        (Lang::En, Phrase::Lock) => "Lock",
        (Lang::Ru, Phrase::Lock) => "Заблокировать",
        (Lang::En, Phrase::LogOut) => "Log out",
        (Lang::Ru, Phrase::LogOut) => "Выйти",
        (Lang::En, Phrase::Suspend) => "Suspend",
        (Lang::Ru, Phrase::Suspend) => "Сон",
        (Lang::En, Phrase::Hibernate) => "Hibernate",
        (Lang::Ru, Phrase::Hibernate) => "Гибернация",
        (Lang::En, Phrase::Restart) => "Restart",
        (Lang::Ru, Phrase::Restart) => "Перезагрузка",
        (Lang::En, Phrase::PowerOff) => "Power off",
        (Lang::Ru, Phrase::PowerOff) => "Выключить",
        (Lang::En, Phrase::Session) => "Session",
        (Lang::Ru, Phrase::Session) => "Сессия",
        (Lang::En, Phrase::Appearance) => "Appearance",
        (Lang::Ru, Phrase::Appearance) => "Внешний вид",
        (Lang::En, Phrase::Shell) => "Shell",
        (Lang::Ru, Phrase::Shell) => "Оболочка",
        (Lang::En, Phrase::System) => "System",
        (Lang::Ru, Phrase::System) => "Система",
        (Lang::En, Phrase::LookMotion) => "Look & motion",
        (Lang::Ru, Phrase::LookMotion) => "Вид и движение",
        (Lang::En, Phrase::Bar) => "Bar",
        (Lang::Ru, Phrase::Bar) => "Бар",
        (Lang::En, Phrase::Wallpaper) => "Wallpaper",
        (Lang::Ru, Phrase::Wallpaper) => "Обои",
        (Lang::En, Phrase::Launcher) => "Launcher",
        (Lang::Ru, Phrase::Launcher) => "Лаунчер",
        (Lang::En, Phrase::ControlCenter) => "Control center",
        (Lang::Ru, Phrase::ControlCenter) => "Центр управления",
        (Lang::En, Phrase::Notifications) => "Notifications",
        (Lang::Ru, Phrase::Notifications) => "Уведомления",
        (Lang::En, Phrase::Osd) => "OSD",
        (Lang::Ru, Phrase::Osd) => "OSD",
        (Lang::En, Phrase::Clipboard) => "Clipboard",
        (Lang::Ru, Phrase::Clipboard) => "Буфер",
        (Lang::En, Phrase::Screenshots) => "Screenshots",
        (Lang::Ru, Phrase::Screenshots) => "Снимки",
        (Lang::En, Phrase::LockIdle) => "Lock & idle",
        (Lang::Ru, Phrase::LockIdle) => "Блокировка",
        (Lang::En, Phrase::SessionPage) => "Session",
        (Lang::Ru, Phrase::SessionPage) => "Сессия",
        (Lang::En, Phrase::Greeter) => "Greeter",
        (Lang::Ru, Phrase::Greeter) => "Экран входа",
        (Lang::En, Phrase::ExportAbout) => "Export & About",
        (Lang::Ru, Phrase::ExportAbout) => "Экспорт",
        (Lang::En, Phrase::Language) => "Language",
        (Lang::Ru, Phrase::Language) => "Язык",
        (Lang::En, Phrase::LanguageHelp) => "Words in the shell. System follows the locale.",
        (Lang::Ru, Phrase::LanguageHelp) => "Слова оболочки. «Система» берёт язык окружения.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn russian_is_not_the_english_sentence() {
        assert_eq!(say(Lang::En, Phrase::PowerOff), "Power off");
        assert_eq!(say(Lang::Ru, Phrase::PowerOff), "Выключить");
        assert_ne!(say(Lang::Ru, Phrase::HiddenNetwork), "Hidden network");
    }
}
