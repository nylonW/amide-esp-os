//! Micro-kernel core for **AmideOS** (`amide-esp-os`): coordinates hardware services,
//! input events, active applications, and the 60 FPS strip compositor.

pub mod input;
pub mod services;

use waveshare_175c_hal::types::ColorMode;
use waveshare_175c_hal::BoardHal;

use crate::apps::AppManager;
use crate::gfx::StripCompositor;
use input::InputManager;
use services::SystemServices;

pub struct AmideKernel {
    pub services: SystemServices,
    pub input: InputManager,
    pub compositor: StripCompositor,
    pub apps: AppManager,
    pub display_dimmed: bool,
}

impl AmideKernel {
    pub const fn new() -> Self {
        Self {
            services: SystemServices::new(),
            input: InputManager::new(),
            compositor: StripCompositor::new(),
            apps: AppManager::new(),
            display_dimmed: false,
        }
    }

    fn apply_brightness(&self, hal: &mut dyn BoardHal) {
        let br = if self.display_dimmed {
            48
        } else {
            self.apps.settings.desired_brightness()
        };
        hal.display_set_brightness(br);
    }

    pub fn boot(&mut self, hal: &mut dyn BoardHal) {
        hal.display_set_colmod(ColorMode::Rgb565);
        self.apply_brightness(hal);
        hal.display_set_te_enabled(true);

        // Accurate static SRAM telemetry (kernel + ping-pong strip buffers + 32 KB stack reserve)
        let sram_est = (core::mem::size_of::<Self>() + 32 * 1024) as u32;
        hal.report_sram_usage(sram_est);

        self.compositor.init();
        self.services.init(hal);
        self.apps.init(hal);
        hal.log_str("[amide-os] Micro-kernel booted (60 Hz AMOLED, Strip-DMA ready)");
    }

    pub fn tick(&mut self, hal: &mut dyn BoardHal) {
        // 1. Poll touch + hardware buttons -> continuous 2D drag + high-level InputEvent
        let touch = hal.touch_read();
        let btns = hal.buttons_read();
        let touch_frame = self.input.poll(touch, btns);

        // PWR button toggles AMOLED low-power dim / wake using Settings' saved brightness!
        if matches!(touch_frame.event, input::InputEvent::PwrPressed) {
            self.display_dimmed = !self.display_dimmed;
            self.apply_brightness(hal);
            hal.log_str(if self.display_dimmed {
                "[amide-os] Display dimmed (low-power AOD brightness)"
            } else {
                "[amide-os] Display awake (restored saved brightness)"
            });
        }

        // 2. Tick throttled hardware services (60 Hz IMU, 2 Hz RTC/PMIC, sub-second clock)
        self.services.tick(hal);

        // 3. Dispatch touch & button events to active app / launcher
        let prev_screen = self.apps.screen;
        let brightness_changed = self.apps.update(touch_frame, &self.services, hal);
        if brightness_changed {
            self.display_dimmed = false;
            self.apply_brightness(hal);
        }
        if self.apps.screen != prev_screen {
            self.input.cancel_active_gesture();
        }

        // 4. Sync to 60 Hz AMOLED TE VSync and render via ping-pong Internal SRAM strips!
        hal.display_wait_te();
        let apps = &self.apps;
        let services = &self.services;
        self.compositor.render_frame(hal, |strip| {
            apps.render_strip(strip, services);
        });
    }
}

impl Default for AmideKernel {
    fn default() -> Self {
        Self::new()
    }
}
