//! Menu-bar icon and settings menu. Menu items live on the main thread: clicks are queued by the
//! menu's event handler and applied in `Tray::poll`, called from the overlay's update loop.

use crate::models::ModelChoice;
use crate::mt::prompt::lang_name;
use crate::settings::Settings;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{TrayIcon, TrayIconBuilder};

/// Text of the menu-bar icon.
const TITLE: &str = "Sub";
const LANGS: &[&str] = &["bg", "de", "fr", "es", "it", "ru", "uk", "pl", "pt", "nl", "el", "tr", "ro", "cs", "sv", "ja", "ko", "zh", "en"];
const FONT_SIZES: &[f32] = &[22.0, 28.0, 34.0, 40.0, 48.0, 60.0, 72.0];
const MODELS: &[ModelChoice] = &[ModelChoice::Gemma4B, ModelChoice::Gemma12B];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayAction {
    None,
    Changed,
    Quit,
}

pub struct Tray {
    icon: TrayIcon,
    events: Receiver<MenuEvent>,
    settings: Arc<Mutex<Settings>>,
    enabled: CheckMenuItem,
    only_over_chrome: CheckMenuItem,
    show_original: CheckMenuItem,
    show_brackets: CheckMenuItem,
    langs: Vec<(String, CheckMenuItem)>,
    models: Vec<(ModelChoice, CheckMenuItem)>,
    fonts: Vec<(f32, CheckMenuItem)>,
    quit: MenuItem,
    status: MenuItem,
    status_text: std::cell::RefCell<String>,
    model: MenuItem,
    model_text: std::cell::RefCell<String>,
    player: MenuItem,
    player_text: std::cell::RefCell<String>,
    link: MenuItem,
    link_text: std::cell::RefCell<String>,
    notice: std::cell::RefCell<Option<String>>,
}

/// Build on the main thread once the event loop is running; clicks are queued for `Tray::poll`.
pub fn build_tray(settings: Arc<Mutex<Settings>>) -> Result<Tray, String> {
    let s = settings.lock().unwrap().clone();
    let enabled = CheckMenuItem::new("Enabled", true, s.enabled, None);
    let only_over_chrome = CheckMenuItem::new("Only when Chrome is active", true, s.only_over_chrome, None);
    let show_original = CheckMenuItem::new("Show original", true, s.show_original, None);
    let show_brackets = CheckMenuItem::new("Show [sound descriptions]", true, s.show_brackets, None);
    let langs: Vec<_> = LANGS
        .iter()
        .map(|c| (c.to_string(), CheckMenuItem::new(lang_name(c).unwrap_or(c), true, s.target_lang == *c, None)))
        .collect();
    let models: Vec<_> = MODELS.iter().map(|m| (*m, CheckMenuItem::new(m.name(), true, s.model == *m, None))).collect();
    let fonts: Vec<_> = FONT_SIZES
        .iter()
        .map(|f| (*f, CheckMenuItem::new(format!("{f:.0}"), true, (s.font_size - f).abs() < 0.5, None)))
        .collect();
    let version = MenuItem::new(format!("Version {}", crate::VERSION), false, None);
    let quit = MenuItem::new("Quit Subtrans", true, None);
    let status = MenuItem::new("Status: starting…", false, None);
    let model = MenuItem::new("Model: starting…", false, None);
    let player = MenuItem::new("Player: starting…", false, None);
    let link = MenuItem::new("Chrome: starting…", false, None);

    let lang_menu = Submenu::new("Target language", true);
    for (_, item) in &langs {
        lang_menu.append(item).map_err(|e| e.to_string())?;
    }
    let model_menu = Submenu::new("Model", true);
    for (_, item) in &models {
        model_menu.append(item).map_err(|e| e.to_string())?;
    }
    let font_menu = Submenu::new("Font size", true);
    for (_, item) in &fonts {
        font_menu.append(item).map_err(|e| e.to_string())?;
    }
    let menu = Menu::new();
    menu.append_items(&[
        &status,
        &model,
        &player,
        &link,
        &PredefinedMenuItem::separator(),
        &enabled,
        &only_over_chrome,
        &PredefinedMenuItem::separator(),
        &lang_menu,
        &model_menu,
        &show_original,
        &show_brackets,
        &font_menu,
        &PredefinedMenuItem::separator(),
        &version,
        &quit,
    ])
    .map_err(|e| e.to_string())?;

    let (tx, events) = channel();
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
        let _ = tx.send(e);
    })));
    let icon = TrayIconBuilder::new()
        .with_title(TITLE)
        .with_tooltip("Subtrans")
        .with_menu(Box::new(menu))
        .build()
        .map_err(|e| e.to_string())?;
    let (status_text, model_text) = (std::cell::RefCell::new(String::new()), std::cell::RefCell::new(String::new()));
    let notice = std::cell::RefCell::new(None);
    let (player_text, link_text) = (std::cell::RefCell::new(String::new()), std::cell::RefCell::new(String::new()));
    Ok(Tray {
        icon,
        events,
        settings,
        enabled,
        only_over_chrome,
        show_original,
        show_brackets,
        langs,
        models,
        fonts,
        quit,
        status,
        status_text,
        model,
        model_text,
        player,
        player_text,
        link,
        link_text,
        notice,
    })
}

impl Tray {
    /// Update the (disabled) status line at the top of the menu; cheap when unchanged.
    pub fn set_status(&self, text: &str) {
        set_if_changed(&self.status, &self.status_text, text);
    }

    /// Update the (disabled) model line under the status line; cheap when unchanged.
    pub fn set_model(&self, text: &str) {
        set_if_changed(&self.model, &self.model_text, text);
    }

    /// Update the (disabled) player line under the model line; cheap when unchanged.
    pub fn set_player(&self, text: &str) {
        set_if_changed(&self.player, &self.player_text, text);
    }

    /// Update the (disabled) Chrome line under the player line; cheap when unchanged.
    pub fn set_link(&self, text: &str) {
        set_if_changed(&self.link, &self.link_text, text);
    }

    /// Show `message` next to the menu-bar icon, or the icon's own text alone; cheap when unchanged.
    pub fn set_notice(&self, message: Option<&str>) {
        let mut current = self.notice.borrow_mut();
        if current.as_deref() != message {
            let title = message.map_or_else(|| TITLE.to_string(), |m| format!("{TITLE} · {m}"));
            self.icon.set_title(Some(title));
            *current = message.map(str::to_string);
        }
    }

    /// Apply queued clicks: update and save settings, keep radio-style groups consistent.
    pub fn poll(&self) -> TrayAction {
        let mut action = TrayAction::None;
        while let Ok(event) = self.events.try_recv() {
            let id = event.id();
            if id == self.quit.id() {
                return TrayAction::Quit;
            }
            let mut s = self.settings.lock().unwrap();
            if id == self.enabled.id() {
                s.enabled = self.enabled.is_checked();
            } else if id == self.only_over_chrome.id() {
                s.only_over_chrome = self.only_over_chrome.is_checked();
            } else if id == self.show_original.id() {
                s.show_original = self.show_original.is_checked();
            } else if id == self.show_brackets.id() {
                s.show_brackets = self.show_brackets.is_checked();
            } else if let Some((code, _)) = self.langs.iter().find(|(_, i)| i.id() == id) {
                s.target_lang = code.clone();
            } else if let Some((m, _)) = self.models.iter().find(|(_, i)| i.id() == id) {
                s.model = *m;
            } else if let Some((f, _)) = self.fonts.iter().find(|(_, i)| i.id() == id) {
                s.font_size = *f;
            } else {
                continue;
            }
            for (code, item) in &self.langs {
                item.set_checked(*code == s.target_lang);
            }
            for (m, item) in &self.models {
                item.set_checked(*m == s.model);
            }
            for (f, item) in &self.fonts {
                item.set_checked((s.font_size - f).abs() < 0.5);
            }
            if let Err(e) = s.save() {
                log::warn!("could not save settings: {e}");
            }
            action = TrayAction::Changed;
        }
        action
    }
}

fn set_if_changed(item: &MenuItem, shown: &std::cell::RefCell<String>, text: &str) {
    let mut current = shown.borrow_mut();
    if *current != text {
        item.set_text(text);
        *current = text.to_string();
    }
}
