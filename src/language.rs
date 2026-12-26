use serde::{Deserialize, Serialize};
use std::{fs, io, path::PathBuf};
use windows::Win32::Globalization::GetUserDefaultUILanguage;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    System,
    English,
    Russian,
}

fn path() -> io::Result<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA").ok_or(io::ErrorKind::NotFound)?;
    Ok(PathBuf::from(base)
        .join("RustWorkspace")
        .join("language.json"))
}

impl Language {
    pub fn load() -> Self {
        path()
            .ok()
            .and_then(|p| fs::read(p).ok())
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default()
    }

    pub fn save(self) -> io::Result<()> {
        let file = path()?;
        fs::create_dir_all(file.parent().unwrap())?;
        let temp = file.with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&temp, serde_json::to_vec(&self)?)?;
        fs::rename(temp, file)
    }

    fn resolve(self, langid: u16) -> Self {
        match self {
            Self::System if langid & 0x3ff == 0x19 => Self::Russian,
            Self::System => Self::English,
            language => language,
        }
    }

    pub fn effective(self) -> Self {
        self.resolve(unsafe { GetUserDefaultUILanguage() })
    }

    pub fn text(self, english: &str) -> &str {
        if self != Self::Russian {
            return english;
        }
        match english {
            "Auto" => "Авто",
            "Managed" => "Управление",
            "Embedded" => "Встраивание",
            "Window unavailable. Refresh the list." => "Окно недоступно. Обновите список.",
            "Could not monitor this window." => "Не удалось следить за окном",
            "Install GitHub CLI." => "Установите GitHub CLI",
            "Updates require GitHub CLI." => "Для обновлений нужен GitHub CLI",
            "GitHub timed out." => "GitHub не ответил вовремя",
            "Check your connection and run gh auth login." => {
                "Проверьте сеть и доступ через gh auth login"
            }
            "Incomplete release." => "Релиз неполный",
            "Folder access denied." => "Нет доступа к папке",
            "Download interrupted." => "Загрузка прервалась",
            "Move RustWorkspace to a writable folder." => {
                "Нет доступа на запись рядом с программой"
            }
            "Could not read the file." => "Ошибка чтения",
            "Could not read release information." => "Не удалось прочитать релиз",
            "Signature missing." => "Нет подписи",
            "Invalid update signature." => "Подпись обновления недействительна",
            "Could not stage the update." => "Не удалось подготовить обновление",
            "App path unavailable." => "Путь к приложению недоступен",
            "Rename the app to RustWorkspace.exe." => "Верните файлу имя RustWorkspace.exe",
            "Check for updates again." => "Проверьте обновления ещё раз",
            "Could not launch the update." => "Не удалось запустить обновление",
            "Windows denied the change. Check app permissions." => {
                "Windows не разрешила изменить окно. Проверьте права приложения."
            }
            "Window busy. Close its dialog and try again." => {
                "Окно занято. Закройте диалог приложения и повторите."
            }
            "Window already closed." => "Окно уже закрыто",
            "Incompatible DPI settings. Try Managed mode." => {
                "Масштабирование несовместимо. Выберите «Управление»."
            }
            "Access denied. Choose an app with the same privileges." => {
                "Нет доступа к окну. Выберите приложение с теми же правами."
            }
            "Could not create the tab surface." => "Не удалось создать область вкладки",
            "Could not configure the tab surface." => "Не удалось настроить область вкладки",
            "Embedding failed. Try Managed mode." => {
                "Встраивание не поддерживается. Попробуйте «Управление»."
            }
            "The app rejected the frame change." => "Приложение отклонило смену рамки",
            "Checking for updates…" => "Проверяем обновления…",
            "Automatic checks every 6 hours" => "Автопроверка каждые 6 часов",
            "Update failed. Previous version restored." => {
                "Обновление не удалось. Возвращена предыдущая версия."
            }
            "Update installed." => "Обновление установлено.",
            "Updates" => "Обновления",
            "Update ready" => "Доступно обновление",
            "Downloading" => "Загрузка",
            "Restart now" => "Перезапустить",
            "Tomorrow" => "Завтра",
            "Reminder set for tomorrow" => "Напомним завтра",
            "Restarting returns all windows to the desktop." => {
                "При перезапуске окна вернутся на рабочий стол."
            }
            "Up to date" => "Последняя версия",
            "Return to desktop" => "Вернуть на рабочий стол",
            "Add window · Ctrl+Alt+O" => "Добавить окно · Ctrl+Alt+O",
            "Update and restart" => "Обновить и перезапустить",
            "Minimize" => "Свернуть",
            "Maximize or restore" => "Изменить размер",
            "Close and restore all windows" => "Закрыть и вернуть окна",
            "Check for updates" => "Проверить обновления",
            "Group your windows" => "Окна в одной группе",
            "Choose an open window to create your first tab." => {
                "Выберите открытое окно для первой вкладки"
            }
            "Add window on the right" => "Добавить окно справа",
            "Add window below" => "Добавить окно снизу",
            "Split right · Ctrl+Alt+Right" => "Разделить вправо · Ctrl+Alt+→",
            "Split down · Ctrl+Alt+Down" => "Разделить вниз · Ctrl+Alt+↓",
            "Merge all panes · Ctrl+Alt+M" => "Объединить все панели · Ctrl+Alt+M",
            "Merge with adjacent pane" => "Объединить с соседней панелью",
            "Drag to resize · Double-click to balance" => {
                "Потяните для изменения размера · Двойной щелчок делит поровну"
            }
            "Add window to pane" => "Добавить окно в панель",
            "Left" => "Слева",
            "Right" => "Справа",
            "Above" => "Сверху",
            "Below" => "Снизу",
            "Move here" => "Перенести сюда",
            "Add window" => "Добавить окно",
            "Ctrl + Alt + O   ·   Or hold Ctrl and drag a window to the top bar" => {
                "Ctrl + Alt + O   ·   Или перетащите окно с Ctrl на верхнюю панель"
            }
            "No matching windows. Refresh or try a different search." => {
                "Нет подходящих окон. Обновите список или измените поиск."
            }
            "Refresh · F5" => "Обновить · F5",
            "Back · Esc" => "Назад · Esc",
            "Type a window or app name…" => "Начните вводить название…",
            "Chooses a mode based on the window type and display scaling." => {
                "Подбирает режим по типу окна и масштабу экрана."
            }
            "Keeps the window independent. Best for browsers and chat apps." => {
                "Окно остаётся самостоятельным. Подходит для браузеров и чатов."
            }
            "Experimental. Some apps may lose focus or keyboard input." => {
                "Экспериментально. Возможны проблемы с фокусом и вводом."
            }
            "Lost contact with the window manager. Restart RustWorkspace." => {
                "Связь с окнами прервана. Перезапустите RustWorkspace."
            }
            "Settings" => "Настройки",
            "Language" => "Язык",
            "System" => "Системный",
            "Follow the Windows display language." => "Использовать язык интерфейса Windows.",
            "Changes apply immediately." => "Изменения применяются сразу.",
            "Could not save your preference." => "Не удалось сохранить выбор.",
            "Done" => "Готово",
            "Settings · Ctrl+," => "Настройки · Ctrl+,",
            _ => english,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn language_selection() {
        assert_eq!(Language::System.resolve(0x419), Language::Russian);
        assert_eq!(Language::System.resolve(0x819), Language::Russian);
        assert_eq!(Language::System.resolve(0x409), Language::English);
        assert_eq!(Language::System.resolve(0x411), Language::English);
        assert_eq!(Language::English.resolve(0x419), Language::English);
        assert_eq!(Language::Russian.resolve(0x409), Language::Russian);
        for lang in [Language::System, Language::English, Language::Russian] {
            assert_eq!(
                serde_json::from_slice::<Language>(&serde_json::to_vec(&lang).unwrap()).unwrap(),
                lang
            );
        }
    }
}
