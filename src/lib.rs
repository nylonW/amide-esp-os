#![no_std]

//! **AmideOS** (`amide-esp-os`) — Universal `#![no_std]` 60 FPS Rust operating system
//! for ESP32 smart displays & embedded devices (starting with Waveshare ESP32-S3-Touch-AMOLED-1.75C).

#[cfg(all(test, not(target_arch = "wasm32")))]
extern crate std;

pub mod apps;
pub mod gfx;
pub mod kernel;

use kernel::AmideKernel;
use waveshare_175c_hal::{BoardHal, WaveshareOs};

impl WaveshareOs for AmideKernel {
    fn init(&mut self, hal: &mut dyn BoardHal) {
        self.boot(hal);
    }

    fn tick(&mut self, hal: &mut dyn BoardHal) {
        AmideKernel::tick(self, hal);
    }
}

#[cfg(all(target_arch = "wasm32", not(test)))]
mod wasm_entry {
    use super::*;
    use waveshare_175c_hal::wasm_hal::WasmBoardHal;

    static mut KERNEL: AmideKernel = AmideKernel::new();

    #[panic_handler]
    fn panic(_info: &core::panic::PanicInfo) -> ! {
        core::arch::wasm32::unreachable()
    }

    #[no_mangle]
    pub extern "C" fn os_init() {
        let mut hal = WasmBoardHal;
        unsafe {
            let k = core::ptr::addr_of_mut!(KERNEL);
            (*k).boot(&mut hal);
        }
    }

    #[no_mangle]
    pub extern "C" fn os_frame() {
        let mut hal = WasmBoardHal;
        unsafe {
            let k = core::ptr::addr_of_mut!(KERNEL);
            (*k).tick(&mut hal);
        }
    }
}
