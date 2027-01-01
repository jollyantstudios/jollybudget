use std::collections::HashMap;
use std::sync::{mpsc, Arc};

use muda::{
    accelerator::Accelerator, CheckMenuItem, IsMenuItem, Menu, MenuEvent, MenuId, MenuItem,
    PredefinedMenuItem, Submenu,
};

#[cfg(target_os = "macos")]
use super::locale::plain;
use super::menu::{Command, Item};

pub struct NativeMenu {
    items: Vec<Item>,
    root: Option<Menu>,
    commands: HashMap<MenuId, Command>,
    events: mpsc::Receiver<MenuEvent>,
    #[cfg(target_os = "windows")]
    hwnd: isize,
}

impl NativeMenu {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Option<Self> {
        #[cfg(target_os = "windows")]
        let hwnd = {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            let RawWindowHandle::Win32(window) = cc.window_handle().ok()?.as_raw() else {
                return None;
            };
            window.hwnd.get()
        };
        let ctx = cc.egui_ctx.clone();
        let (send, events) = mpsc::channel();
        MenuEvent::set_event_handler(Some(Arc::new(move |event| {
            let _ = send.send(event);
            ctx.request_repaint();
        })));
        Some(Self {
            items: Vec::new(),
            root: None,
            commands: HashMap::new(),
            events,
            #[cfg(target_os = "windows")]
            hwnd,
        })
    }

    pub fn refresh(&mut self, items: &[Item]) -> muda::Result<()> {
        if self.root.is_some() && self.items == items {
            return Ok(());
        }
        let menu = Menu::new();
        #[cfg(target_os = "macos")]
        {
            let named = |label: &str| super::locale::interpolate(label, &[super::APP_NAME]);
            let app = Submenu::with_items(
                super::APP_NAME,
                true,
                &[
                    &PredefinedMenuItem::about(Some(&named("About {0}")), None),
                    &PredefinedMenuItem::separator(),
                    &PredefinedMenuItem::services(Some(plain("Services"))),
                    &PredefinedMenuItem::separator(),
                    &PredefinedMenuItem::hide(Some(&named("Hide {0}"))),
                    &PredefinedMenuItem::hide_others(Some(plain("Hide Others"))),
                    &PredefinedMenuItem::show_all(Some(plain("Show all"))),
                    &PredefinedMenuItem::separator(),
                    &PredefinedMenuItem::quit(Some(&named("Quit {0}"))),
                ],
            )?;
            menu.append(&app)?;
        }
        let mut commands = HashMap::new();
        for item in items {
            menu.append(build(item, &mut commands)?.as_ref())?;
        }
        #[cfg(target_os = "macos")]
        {
            let window = Submenu::with_items(
                plain("Window"),
                true,
                &[
                    &PredefinedMenuItem::minimize(Some(plain("Minimize"))),
                    &PredefinedMenuItem::zoom(Some(plain("Zoom"))),
                ],
            )?;
            menu.append(&window)?;
            menu.init_for_nsapp();
            window.set_as_windows_menu_for_nsapp();
        }
        #[cfg(target_os = "windows")]
        unsafe {
            // Both calls run on the window thread using the live eframe HWND.
            if let Some(old) = self.root.take() {
                old.remove_for_hwnd(self.hwnd)?;
            }
            menu.init_for_hwnd(self.hwnd)?;
        }
        self.root = Some(menu);
        self.commands = commands;
        self.items = items.to_vec();
        Ok(())
    }

    pub fn drain(&self, commands: &mut Vec<Command>) {
        commands.extend(
            self.events
                .try_iter()
                .filter_map(|event| self.commands.get(&event.id).cloned()),
        );
    }
}

impl Drop for NativeMenu {
    fn drop(&mut self) {
        if let Some(root) = &self.root {
            #[cfg(target_os = "macos")]
            root.remove_for_nsapp();
            #[cfg(target_os = "windows")]
            unsafe {
                let _ = root.remove_for_hwnd(self.hwnd);
            }
        }
        MenuEvent::set_event_handler(None);
    }
}

fn build(
    item: &Item,
    commands: &mut HashMap<MenuId, Command>,
) -> muda::Result<Box<dyn IsMenuItem>> {
    Ok(match item {
        Item::Entry {
            title,
            command,
            enabled,
            key,
            checked,
        } => {
            let accelerator: Option<Accelerator> = key.and_then(|key| {
                let modifier = if cfg!(target_os = "macos") {
                    "Cmd"
                } else {
                    "Ctrl"
                };
                format!("{modifier}+{key}").parse().ok()
            });
            let title = title.replace('&', "&&");
            let entry: Box<dyn IsMenuItem> = if let Some(checked) = checked {
                Box::new(CheckMenuItem::new(title, *enabled, *checked, accelerator))
            } else {
                Box::new(MenuItem::new(title, *enabled, accelerator))
            };
            commands.insert(entry.id().clone(), command.clone());
            entry
        }
        Item::Menu { title, items } => {
            let menu = Submenu::new(title.replace('&', "&&"), !items.is_empty());
            for child in items {
                menu.append(build(child, commands)?.as_ref())?;
            }
            Box::new(menu)
        }
        Item::Separator => Box::new(PredefinedMenuItem::separator()),
    })
}
