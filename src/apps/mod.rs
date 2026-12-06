//! Application manager & watchOS navigation router for `watch-os`.
//!
//! Navigation (Apple Watch style):
//! - **Watchface**: Tap / Swipe Left-Right switches Analog <-> Digital; **BOOT (`B`)** or **Swipe Up** opens the **Honeycomb Menu**!
//! - **Honeycomb Menu**: Drag in 2D with spherical fisheye scaling + inertia; Tap **Watch**, **Settings**, **Timer**, **Activity**, **Level**, or **Labyrinth**; **BOOT (`B`)** returns to Watchface.
//! - **Apps**: Tap top `<` header, Swipe Right, or press **BOOT (`B`)** to return to the Honeycomb Menu.

pub mod activity;
pub mod labyrinth;
pub mod launcher;
pub mod level;
pub mod settings;
pub mod timer;
pub mod watchface;
pub mod wifi;

use waveshare_175c_hal::BoardHal;

use crate::gfx::StripCanvas;
use crate::kernel::input::{InputEvent, TouchFrame};
use crate::kernel::services::SystemServices;
use activity::{ActivityAction, ActivityApp};
use labyrinth::{LabyrinthAction, LabyrinthApp};
use launcher::{AppId, HoneycombLauncher};
use level::{LevelAction, LevelApp};
use settings::{SettingsAction, SettingsApp};
use timer::{TimerAction, TimerApp};
use watchface::WatchfaceApp;
use wifi::{WifiAction, WifiApp};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ActiveScreen {
    Watchface,
    Launcher,
    Settings,
    Wifi,
    Timer,
    Activity,
    Level,
    Labyrinth,
}

pub struct AppManager {
    pub screen: ActiveScreen,
    pub watchface: WatchfaceApp,
    pub launcher: HoneycombLauncher,
    pub settings: SettingsApp,
    pub wifi: WifiApp,
    pub timer: TimerApp,
    pub activity: ActivityApp,
    pub level: LevelApp,
    pub labyrinth: LabyrinthApp,
}

impl AppManager {
    pub const fn new() -> Self {
        Self {
            screen: ActiveScreen::Watchface,
            watchface: WatchfaceApp::new(),
            launcher: HoneycombLauncher::new(),
            settings: SettingsApp::new(),
            wifi: WifiApp::new(),
            timer: TimerApp::new(),
            activity: ActivityApp::new(),
            level: LevelApp::new(),
            labyrinth: LabyrinthApp::new(),
        }
    }

    pub fn init(&mut self, hal: &mut dyn BoardHal) {
        self.watchface.init(hal);
    }

    fn return_to_launcher(&mut self, svc: &SystemServices, hal: &mut dyn BoardHal) {
        self.screen = ActiveScreen::Launcher;
        self.launcher.on_open();
        hal.set_debug_label("AmideOS · Honeycomb Menu");
        let _ = self.launcher.update(TouchFrame::default(), svc);
    }

    /// Dispatch touch/button input to the active app. Returns `true` if a brightness change
    /// was requested by Settings (so the kernel stays the single owner of display dim/brightness).
    pub fn update(
        &mut self,
        touch: TouchFrame,
        svc: &SystemServices,
        hal: &mut dyn BoardHal,
    ) -> bool {
        // Always tick background timers so countdown expiry happens right at the deadline!
        self.timer.tick_background(svc, hal);

        match self.screen {
            ActiveScreen::Watchface => {
                if matches!(touch.event, InputEvent::BootPressed | InputEvent::SwipeUp) {
                    self.return_to_launcher(svc, hal);
                    hal.log_str("[os] Opened Apple Watch Honeycomb Menu");
                    return false;
                }
                self.watchface.update(touch.event, svc, hal);
            }
            ActiveScreen::Launcher => {
                if matches!(touch.event, InputEvent::BootPressed) {
                    self.screen = ActiveScreen::Watchface;
                    hal.set_debug_label("AmideOS · Watchface");
                    self.watchface.update(InputEvent::None, svc, hal);
                    return false;
                }
                if let Some(app) = self.launcher.update(touch, svc) {
                    match app {
                        AppId::Watch => {
                            self.screen = ActiveScreen::Watchface;
                            hal.set_debug_label("AmideOS · Watchface");
                            hal.log_str("[os] Returned to Watchface");
                            self.watchface.update(InputEvent::None, svc, hal);
                        }
                        AppId::Settings => {
                            self.screen = ActiveScreen::Settings;
                            hal.set_debug_label("AmideOS · Settings");
                            hal.log_str("[os] Opened Settings App");
                        }
                        AppId::Timer => {
                            self.screen = ActiveScreen::Timer;
                            hal.set_debug_label("AmideOS · Timer");
                            hal.log_str("[os] Opened Stopwatch & Timer App");
                        }
                        AppId::Activity => {
                            self.screen = ActiveScreen::Activity;
                            self.activity.on_open();
                            hal.set_debug_label("AmideOS · Activity");
                            hal.log_str("[os] Opened Activity & Pedometer App");
                        }
                        AppId::Level => {
                            self.screen = ActiveScreen::Level;
                            hal.set_debug_label("AmideOS · Spirit Level");
                            hal.log_str("[os] Opened 2D Spirit Level App");
                            let _ = self.level.update(TouchFrame::default(), svc);
                        }
                        AppId::Labyrinth => {
                            self.screen = ActiveScreen::Labyrinth;
                            self.labyrinth.on_open();
                            hal.set_debug_label("AmideOS · Marble Labyrinth");
                            hal.log_str("[os] Opened Marble Labyrinth Game");
                        }
                    }
                }
            }
            ActiveScreen::Settings => match self.settings.update(touch, svc, hal) {
                SettingsAction::BackToLauncher => self.return_to_launcher(svc, hal),
                SettingsAction::ToggleWatchStyle => {
                    self.watchface.toggle_style(hal);
                    hal.set_debug_label("AmideOS · Settings");
                }
                SettingsAction::OpenWifi => {
                    self.screen = ActiveScreen::Wifi;
                    self.wifi.on_open(svc, hal);
                    hal.set_debug_label("AmideOS · Wi-Fi");
                    hal.log_str("[os] Opened Wi-Fi Network Manager");
                }
                SettingsAction::BrightnessChanged(_) => return true,
                SettingsAction::None => {}
            },
            ActiveScreen::Wifi => match self.wifi.update(touch, svc, hal) {
                WifiAction::BackToSettings => {
                    self.screen = ActiveScreen::Settings;
                    hal.set_debug_label("AmideOS · Settings");
                }
                WifiAction::None => {}
            },
            ActiveScreen::Timer => match self.timer.update(touch, svc, hal) {
                TimerAction::BackToLauncher => self.return_to_launcher(svc, hal),
                TimerAction::None => {}
            },
            ActiveScreen::Activity => match self.activity.update(touch) {
                ActivityAction::BackToLauncher => self.return_to_launcher(svc, hal),
                ActivityAction::None => {}
            },
            ActiveScreen::Level => match self.level.update(touch, svc) {
                LevelAction::BackToLauncher => self.return_to_launcher(svc, hal),
                LevelAction::None => {}
            },
            ActiveScreen::Labyrinth => match self.labyrinth.update(touch, svc) {
                LabyrinthAction::BackToLauncher => self.return_to_launcher(svc, hal),
                LabyrinthAction::None => {}
            },
        }
        false
    }

    pub fn render_strip(&self, canvas: &mut StripCanvas<'_>, svc: &SystemServices) {
        match self.screen {
            ActiveScreen::Watchface => self.watchface.render_strip(canvas, svc),
            ActiveScreen::Launcher => self.launcher.render_strip(canvas),
            ActiveScreen::Settings => {
                self.settings
                    .render_strip(canvas, svc, self.watchface.style())
            }
            ActiveScreen::Wifi => self.wifi.render_strip(canvas, svc),
            ActiveScreen::Timer => self.timer.render_strip(canvas, svc),
            ActiveScreen::Activity => self.activity.render_strip(canvas, svc),
            ActiveScreen::Level => self.level.render_strip(canvas, svc),
            ActiveScreen::Labyrinth => self.labyrinth.render_strip(canvas, svc),
        }
    }
}

impl Default for AppManager {
    fn default() -> Self {
        Self::new()
    }
}
