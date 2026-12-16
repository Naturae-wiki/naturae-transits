//! What the rules of when to work need to know of this computer (plan,
//! Task 10): whether it runs on its battery, how warm the system says it
//! is, and how long ago a key or the mouse was last used. Every reader
//! only reads; a reading the system does not give is `None` (and a rule
//! without its reading never pauses).
//!
//! Each reader's manual check is the ignored test `this_computer_is_read`
//! of `tests/rules.rs`, which prints the three readings:
//!
//! - **on battery**: run it plugged in (`Some(false)`), pull the charger,
//!   run it again (`Some(true)`). macOS: the providing power source of
//!   IOKit (`pmset -g batt` says the same in its first line). Windows:
//!   `GetSystemPowerStatus`. Linux: `/sys/class/power_supply`.
//! - **thermal state**: macOS only, `NSProcessInfo.thermalState`;
//!   `Some(Nominal)` on a cool computer (`pmset -g therm` shows no
//!   limit then). Windows and Linux: `None`, and the screen says so.
//! - **idle seconds**: run it right after typing (a small number), then as
//!   `sleep 20; cargo test …` with the hands off (about 20). macOS:
//!   `HIDIdleTime` of the I/O registry. Windows: `GetLastInputInfo`.
//!   Linux: `None` (no reader yet; see [`read`]).

use std::path::Path;

use crate::rules::Machine;

/// Whether a Linux computer runs on its battery, from the folder of its
/// power supplies (`/sys/class/power_supply`): a charger that is online
/// means no; otherwise a battery of the computer itself (not of a mouse
/// or a keyboard) that is discharging means yes. `None` when the folder
/// cannot be read.
pub fn power_supplies(dir: &Path) -> Option<bool> {
    let read = |supply: &Path, file: &str| {
        std::fs::read_to_string(supply.join(file))
            .map(|s| s.trim().to_string())
            .unwrap_or_default()
    };
    let mut discharging = false;
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let supply = entry.path();
        match read(&supply, "type").as_str() {
            "Battery" => {
                discharging |=
                    read(&supply, "scope") != "Device" && read(&supply, "status") == "Discharging";
            }
            // "Mains", and the "USB" kinds of a charger on a USB-C port.
            "" | "UPS" => {}
            _ if read(&supply, "online") == "1" => return Some(false),
            _ => {}
        }
    }
    Some(discharging)
}

#[cfg(target_os = "macos")]
mod imp {
    use std::ffi::{CStr, c_char, c_void};

    use objc2::msg_send;
    use objc2::runtime::{AnyClass, AnyObject};

    use crate::rules::{Machine, Thermal};

    type Cf = *const c_void;

    /// `kCFStringEncodingUTF8`.
    const UTF8: u32 = 0x0800_0100;
    /// `kCFNumberSInt64Type`.
    const SINT64: isize = 4;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(cf: Cf);
        fn CFStringCreateWithCString(allocator: Cf, text: *const c_char, encoding: u32) -> Cf;
        fn CFStringGetCString(text: Cf, buffer: *mut c_char, size: isize, encoding: u32) -> u8;
        fn CFGetTypeID(cf: Cf) -> usize;
        fn CFNumberGetTypeID() -> usize;
        fn CFNumberGetValue(number: Cf, kind: isize, value: *mut c_void) -> u8;
    }

    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        fn IOPSCopyPowerSourcesInfo() -> Cf;
        fn IOPSGetProvidingPowerSourceType(snapshot: Cf) -> Cf;
        fn IOServiceMatching(name: *const c_char) -> Cf;
        fn IOServiceGetMatchingService(main_port: u32, matching: Cf) -> u32;
        fn IORegistryEntryCreateCFProperty(entry: u32, key: Cf, allocator: Cf, options: u32) -> Cf;
        fn IOObjectRelease(object: u32) -> i32;
    }

    // `NSProcessInfo` lives in Foundation.
    #[link(name = "Foundation", kind = "framework")]
    unsafe extern "C" {}

    /// "AC Power", "Battery Power" or "UPS Power": what the computer runs
    /// on. A UPS counts as a battery: the mains are gone.
    fn on_battery() -> Option<bool> {
        // SAFETY: the snapshot is ours (a "Copy") and released below; the
        // string belongs to the system (a "Get") and is only read, into a
        // buffer whose size is given.
        unsafe {
            let snapshot = IOPSCopyPowerSourcesInfo();
            if snapshot.is_null() {
                return None;
            }
            let kind = IOPSGetProvidingPowerSourceType(snapshot);
            let mut name = [0 as c_char; 64];
            let read = !kind.is_null()
                && CFStringGetCString(kind, name.as_mut_ptr(), name.len() as isize, UTF8) != 0;
            CFRelease(snapshot);
            if !read {
                return None;
            }
            match CStr::from_ptr(name.as_ptr()).to_bytes() {
                b"AC Power" => Some(false),
                b"Battery Power" | b"UPS Power" => Some(true),
                _ => None,
            }
        }
    }

    /// `NSProcessInfo.thermalState`: 0 nominal, 1 fair, 2 serious,
    /// 3 critical.
    fn thermal() -> Option<Thermal> {
        let class = AnyClass::get(c"NSProcessInfo")?;
        // SAFETY: `processInfo` returns the shared object of the process
        // and `thermalState` an NSInteger; both may be asked on any thread.
        let state: isize = unsafe {
            let info: *mut AnyObject = msg_send![class, processInfo];
            if info.is_null() {
                return None;
            }
            msg_send![info, thermalState]
        };
        match state {
            0 => Some(Thermal::Nominal),
            1 => Some(Thermal::Fair),
            2 => Some(Thermal::Serious),
            3 => Some(Thermal::Critical),
            _ => None,
        }
    }

    /// `HIDIdleTime` of `IOHIDSystem`: nanoseconds since the last key or
    /// mouse event.
    fn idle_seconds() -> Option<u64> {
        // SAFETY: the matching dictionary is consumed by
        // `IOServiceGetMatchingService`; the service, the key and the
        // property are ours and released; the number is checked to be one
        // before it is read into an `i64`.
        unsafe {
            let matching = IOServiceMatching(c"IOHIDSystem".as_ptr());
            if matching.is_null() {
                return None;
            }
            // 0: the default main port.
            let service = IOServiceGetMatchingService(0, matching);
            if service == 0 {
                return None;
            }
            let key = CFStringCreateWithCString(std::ptr::null(), c"HIDIdleTime".as_ptr(), UTF8);
            let property = if key.is_null() {
                std::ptr::null()
            } else {
                IORegistryEntryCreateCFProperty(service, key, std::ptr::null(), 0)
            };
            let mut nanos = 0i64;
            let read = !property.is_null()
                && CFGetTypeID(property) == CFNumberGetTypeID()
                && CFNumberGetValue(property, SINT64, (&raw mut nanos).cast()) != 0;
            if !property.is_null() {
                CFRelease(property);
            }
            if !key.is_null() {
                CFRelease(key);
            }
            IOObjectRelease(service);
            (read && nanos >= 0).then_some(nanos as u64 / 1_000_000_000)
        }
    }

    pub fn read() -> Machine {
        Machine {
            on_battery: on_battery(),
            thermal: thermal(),
            idle_seconds: idle_seconds(),
        }
    }
}

// Written from the documentation of the two calls; never compiled or run
// (no Windows computer was at hand).
#[cfg(windows)]
mod imp {
    use crate::rules::Machine;

    /// `SYSTEM_POWER_STATUS` of `<winbase.h>`.
    #[repr(C)]
    #[derive(Default)]
    struct SystemPowerStatus {
        /// 0 on battery, 1 on mains, 255 not known.
        ac_line_status: u8,
        battery_flag: u8,
        battery_life_percent: u8,
        system_status_flag: u8,
        battery_life_time: u32,
        battery_full_life_time: u32,
    }

    /// `LASTINPUTINFO` of `<winuser.h>`.
    #[repr(C)]
    struct LastInputInfo {
        size: u32,
        /// The tick count at the last key or mouse event.
        time: u32,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetSystemPowerStatus(status: *mut SystemPowerStatus) -> i32;
        fn GetTickCount() -> u32;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetLastInputInfo(info: *mut LastInputInfo) -> i32;
    }

    fn on_battery() -> Option<bool> {
        let mut status = SystemPowerStatus::default();
        // SAFETY: the system fills a structure of its own layout.
        if unsafe { GetSystemPowerStatus(&mut status) } == 0 {
            return None;
        }
        match status.ac_line_status {
            0 => Some(true),
            1 => Some(false),
            _ => None,
        }
    }

    fn idle_seconds() -> Option<u64> {
        let mut info = LastInputInfo {
            size: std::mem::size_of::<LastInputInfo>() as u32,
            time: 0,
        };
        // SAFETY: as above; the size is the structure's own.
        if unsafe { GetLastInputInfo(&mut info) } == 0 {
            return None;
        }
        // Both are milliseconds since the system started, on 32 bits.
        let ticks = unsafe { GetTickCount() };
        Some(u64::from(ticks.wrapping_sub(info.time)) / 1000)
    }

    pub fn read() -> Machine {
        Machine {
            on_battery: on_battery(),
            thermal: None,
            idle_seconds: idle_seconds(),
        }
    }
}

// Never compiled or run on Linux; `power_supplies` itself is tested on
// made-up folders wherever the tests run.
#[cfg(target_os = "linux")]
mod imp {
    use crate::rules::Machine;

    pub fn read() -> Machine {
        Machine {
            on_battery: super::power_supplies(std::path::Path::new("/sys/class/power_supply")),
            thermal: None,
            idle_seconds: None,
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
mod imp {
    pub fn read() -> crate::rules::Machine {
        crate::rules::Machine::default()
    }
}

/// This computer, now. Cheap enough for the window's thread (a few system
/// calls, no waiting).
///
/// Linux gives no idle time yet: X11's screen saver extension and the
/// idle monitor of the desktops over D-Bus each need a library this
/// program does not have, so "only when idle" says it cannot work there.
pub fn read() -> Machine {
    imp::read()
}
