//! What reaches the app from outside its windows while it lives in the
//! menu bar or the tray: a click on the icon, a second launch, a signal,
//! macOS's "reopen" and "quit". Each becomes a [`Wake`] in one queue that
//! the app reads as a subscription, so every way in is a message like any
//! other; and the ways out that never pass through a message (macOS
//! terminating the app, a signal the window's thread does not answer)
//! stop the work through the same [`Shutdown`] as the app's own Quit.
//!
//! Only `main.rs` installs any of this; tests send the messages
//! themselves.

use std::sync::{Mutex, OnceLock};

use iced::futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use iced::futures::{Stream, StreamExt, stream};

use crate::runner::Shutdown;
use crate::tray;

/// Something from outside the windows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Wake {
    /// Show the main window: a second launch said `show`, or macOS
    /// reopened the app.
    Show,
    /// Quit: a signal asked for it.
    Quit,
    /// The icon or its menu.
    Tray(tray::Event),
}

type Queue = (UnboundedSender<Wake>, Mutex<UnboundedReceiver<Wake>>);

fn queue() -> &'static Queue {
    static QUEUE: OnceLock<Queue> = OnceLock::new();
    QUEUE.get_or_init(|| {
        let (tx, rx) = unbounded();
        (tx, Mutex::new(rx))
    })
}

/// Queues `wake` for the app; from any thread.
pub fn send(wake: Wake) {
    let _ = queue().0.unbounded_send(wake);
}

/// The queue, for `Subscription::run`. There is one reader: the app.
pub fn wakes() -> impl Stream<Item = Wake> {
    stream::poll_fn(|cx| {
        queue()
            .1
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .poll_next_unpin(cx)
    })
}

/// How long a signal waits for the window's thread to quit by itself:
/// longer than the app's own quit can take.
#[cfg(unix)]
const SIGNAL_GRACE: std::time::Duration = std::time::Duration::from_secs(6);

/// SIGTERM, SIGINT and SIGHUP quit the app as its menu does: the signal
/// is queued as [`Wake::Quit`]. Should the window's thread not get to it,
/// the work is stopped from here the same way, and the program ends.
#[cfg(unix)]
pub fn watch_signals(shutdown: Shutdown) {
    use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
    let Ok(mut signals) = signal_hook::iterator::Signals::new([SIGTERM, SIGINT, SIGHUP]) else {
        return;
    };
    let watch = move || {
        if signals.forever().next().is_some() {
            send(Wake::Quit);
            std::thread::sleep(SIGNAL_GRACE);
            shutdown.run();
            std::process::exit(0);
        }
    };
    let _ = std::thread::Builder::new()
        .name("naturae-signals".into())
        .spawn(watch);
}

/// Windows has no such signals: closing the session ends the program
/// through its windows.
#[cfg(not(unix))]
pub fn watch_signals(_shutdown: Shutdown) {}

#[cfg(target_os = "macos")]
mod imp {
    use std::sync::OnceLock;

    use objc2::encode::{Encode, Encoding};
    use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
    use objc2::{MainThreadMarker, class, msg_send, sel};

    use super::{Wake, send};
    use crate::runner::Shutdown;

    static SHUTDOWN: OnceLock<Shutdown> = OnceLock::new();

    /// `NSApplicationActivationPolicyRegular` and `…Accessory`.
    const REGULAR: isize = 0;
    const ACCESSORY: isize = 1;
    /// `NSTerminateNow`.
    const TERMINATE_NOW: usize = 1;

    /// `NSApp`, on the main thread only.
    fn app() -> Option<*mut AnyObject> {
        MainThreadMarker::new()?;
        // SAFETY: a class method with no argument, on the main thread.
        let app: *mut AnyObject = unsafe { msg_send![class!(NSApplication), sharedApplication] };
        (!app.is_null()).then_some(app)
    }

    /// `applicationShouldHandleReopen:hasVisibleWindows:`. The app was
    /// launched again, or its Dock icon was clicked: show the window.
    /// Yes lets AppKit do its own part as well (a window in the Dock
    /// comes back).
    extern "C-unwind" fn reopen(_: &AnyObject, _: Sel, _: *mut AnyObject, _: Bool) -> Bool {
        send(Wake::Show);
        Bool::YES
    }

    /// `applicationShouldTerminate:`. Cmd-Q, "Quit" in the Dock, the end
    /// of the session: AppKit ends the program after this returns, with
    /// no message to the app. So the work is stopped here, as Quit does.
    extern "C-unwind" fn should_terminate(_: &AnyObject, _: Sel, _: *mut AnyObject) -> usize {
        if let Some(shutdown) = SHUTDOWN.get() {
            // A panic must not travel into AppKit: the program ends
            // either way, as it was asked to.
            let stopped = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| shutdown.run()));
            if stopped.is_err() {
                eprintln!("the work could not be stopped cleanly before quitting");
            }
        }
        TERMINATE_NOW
    }

    /// The class winit gives its application delegate (winit 0.30). The
    /// two methods are added to that class and to no other.
    const DELEGATE_CLASS: &str = "WinitApplicationDelegate";

    /// Why the two methods were not added.
    #[derive(Debug, PartialEq, Eq)]
    pub(super) enum NotHooked {
        /// The delegate is of another class than the one this was written
        /// for (another winit, another toolkit).
        OtherClass(String),
        /// The class answers one of the two already: nothing is replaced
        /// or shadowed.
        AlreadyAnswers(&'static str),
        /// The runtime refused.
        Refused(&'static str),
    }

    const REOPEN: &str = "applicationShouldHandleReopen:hasVisibleWindows:";
    const TERMINATE: &str = "applicationShouldTerminate:";

    /// Adds "reopen" and "should terminate" to `class`, if it is the
    /// class expected and answers neither yet (its own methods and those
    /// it inherits both count).
    pub(super) fn add_methods(class: &AnyClass) -> Result<(), NotHooked> {
        let name = class.name().to_string_lossy();
        if name != DELEGATE_CLASS {
            return Err(NotHooked::OtherClass(name.into_owned()));
        }
        let reopen_sel = sel!(applicationShouldHandleReopen:hasVisibleWindows:);
        let terminate_sel = sel!(applicationShouldTerminate:);
        if class.responds_to(reopen_sel) {
            return Err(NotHooked::AlreadyAnswers(REOPEN));
        }
        if class.responds_to(terminate_sel) {
            return Err(NotHooked::AlreadyAnswers(TERMINATE));
        }
        // The encodings of the two methods: BOOL is `B` on Apple silicon
        // and `c` on Intel.
        let reopen_types = if cfg!(target_arch = "aarch64") {
            c"B@:@B"
        } else {
            c"c@:@c"
        };
        let class = std::ptr::from_ref(class).cast_mut();
        // SAFETY: the class is the one named above, a class of winit's
        // own, checked not to answer either selector; adding a method to
        // a class is what the runtime offers, and it refuses (false) if
        // the class has the method already, so nothing is ever replaced.
        // The functions have the signatures the encodings say.
        unsafe {
            let imp: Imp = std::mem::transmute(reopen as extern "C-unwind" fn(_, _, _, _) -> _);
            if !objc2::ffi::class_addMethod(class, reopen_sel, imp, reopen_types.as_ptr()).as_bool()
            {
                return Err(NotHooked::Refused(REOPEN));
            }
            let imp: Imp =
                std::mem::transmute(should_terminate as extern "C-unwind" fn(_, _, _) -> _);
            if !objc2::ffi::class_addMethod(class, terminate_sel, imp, c"Q@:@".as_ptr()).as_bool() {
                return Err(NotHooked::Refused(TERMINATE));
            }
        }
        Ok(())
    }

    pub fn hook_app(shutdown: Shutdown) {
        let Some(app) = app() else { return };
        // SAFETY: two messages with no argument, on the main thread; the
        // class of a live object is a valid class.
        let class = unsafe {
            let delegate: *mut AnyObject = msg_send![app, delegate];
            if delegate.is_null() {
                return;
            }
            let class: *const AnyClass = msg_send![delegate, class];
            class.as_ref()
        };
        let Some(class) = class else { return };
        match add_methods(class) {
            Ok(()) => {
                let _ = SHUTDOWN.set(shutdown);
            }
            // Without them the app still quits through its own Quit and
            // through signals; the Dock's reopen and Cmd-Q are AppKit's.
            Err(why) => eprintln!("the app is not told of reopen and quit by macOS: {why:?}"),
        }
    }

    pub fn dock(visible: bool) {
        let Some(app) = app() else { return };
        let policy = if visible { REGULAR } else { ACCESSORY };
        // SAFETY: one plain number; the main thread.
        let _: bool = unsafe { msg_send![app, setActivationPolicy: policy] };
    }

    pub fn activate() {
        let Some(app) = app() else { return };
        // SAFETY: one flag; the main thread.
        let _: () = unsafe { msg_send![app, activateIgnoringOtherApps: true] };
    }

    pub fn terminate_soon() {
        let Some(app) = app() else { return };
        let nil: *mut AnyObject = std::ptr::null_mut();
        // SAFETY: asks the main run loop to send `terminate:` to NSApp at
        // its next turn, as the Quit of the app menu does.
        let _: () = unsafe {
            msg_send![app, performSelector: sel!(terminate:), withObject: nil, afterDelay: 0.0f64]
        };
    }

    /// `CGRect`, as AppKit returns it.
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Rect {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    }

    // SAFETY: four doubles laid out as CGRect { CGPoint, CGSize }.
    unsafe impl Encode for Rect {
        const ENCODING: Encoding = Encoding::Struct(
            "CGRect",
            &[
                Encoding::Struct("CGPoint", &[f64::ENCODING, f64::ENCODING]),
                Encoding::Struct("CGSize", &[f64::ENCODING, f64::ENCODING]),
            ],
        );
    }

    pub fn status_item_screen(item: &AnyObject) -> Option<(f64, (f32, f32))> {
        MainThreadMarker::new()?;
        // SAFETY: getters of AppKit objects, on the main thread; each
        // object is checked before it is asked.
        unsafe {
            let button: *mut AnyObject = msg_send![item, button];
            if button.is_null() {
                return None;
            }
            let window: *mut AnyObject = msg_send![button, window];
            if window.is_null() {
                return None;
            }
            let scale: f64 = msg_send![window, backingScaleFactor];
            let screen: *mut AnyObject = msg_send![window, screen];
            if screen.is_null() {
                return None;
            }
            let frame: Rect = msg_send![screen, frame];
            Some((scale, (frame.x as f32, (frame.x + frame.width) as f32)))
        }
    }

    #[cfg(test)]
    mod tests {
        use objc2::runtime::{AnyClass, AnyObject, ClassBuilder};
        use objc2::{class, msg_send, sel};

        use super::{NotHooked, TERMINATE_NOW, add_methods};

        /// A class of the test, under `name`, that answers nothing of the
        /// app delegate's. (winit makes its own class only when it runs
        /// an event loop, which no test does.)
        fn class_named(name: &std::ffi::CStr) -> &'static AnyClass {
            match ClassBuilder::new(name, class!(NSObject)) {
                Some(builder) => builder.register(),
                None => AnyClass::get(name).expect("the class is there"),
            }
        }

        #[test]
        fn both_selectors_answer_after_the_install_and_only_on_winits_class() {
            let reopen = sel!(applicationShouldHandleReopen:hasVisibleWindows:);
            let terminate = sel!(applicationShouldTerminate:);

            // Another class than the one expected: left alone.
            let other = class_named(c"NaturaeTestSomeOtherDelegate");
            assert_eq!(
                add_methods(other),
                Err(NotHooked::OtherClass("NaturaeTestSomeOtherDelegate".into()))
            );
            assert!(!other.responds_to(reopen) && !other.responds_to(terminate));

            let class = class_named(c"WinitApplicationDelegate");
            assert!(!class.responds_to(reopen) && !class.responds_to(terminate));
            assert_eq!(add_methods(class), Ok(()));
            assert!(class.responds_to(reopen), "reopen answers");
            assert!(class.responds_to(terminate), "should terminate answers");

            // Asked of an object: with no work to stop, quit now.
            // SAFETY: a new object of a class of NSObject; the message
            // has the signature the method was added with.
            let answer: usize = unsafe {
                let delegate: *mut AnyObject = msg_send![class, new];
                let nil: *mut AnyObject = std::ptr::null_mut();
                let answer = msg_send![delegate, applicationShouldTerminate: nil];
                let _: () = msg_send![delegate, release];
                answer
            };
            assert_eq!(answer, TERMINATE_NOW);

            // A class that answers already is never given a second method.
            assert!(matches!(
                add_methods(class),
                Err(NotHooked::AlreadyAnswers(_))
            ));
        }
    }
}

/// macOS: lets the app hear "reopen" and stop its work before AppKit
/// terminates it. Call it on the main thread once the event loop runs.
#[cfg(target_os = "macos")]
pub fn hook_app(shutdown: Shutdown) {
    imp::hook_app(shutdown);
}

#[cfg(not(target_os = "macos"))]
pub fn hook_app(_shutdown: Shutdown) {}

/// macOS: the app's icon in the Dock, there while the main window is open
/// (the activation policy "regular") and gone with it ("accessory").
/// Nothing elsewhere: a taskbar shows windows, not apps.
pub fn dock(_visible: bool) {
    #[cfg(target_os = "macos")]
    imp::dock(_visible);
}

/// macOS: brings the app to the front, so a window it just opened has the
/// keyboard (an app without a Dock icon is not in front by itself).
pub fn activate() {
    #[cfg(target_os = "macos")]
    imp::activate();
}

/// macOS: asks AppKit to terminate the app at the next turn of its loop,
/// as Cmd-Q does (the demo build's rehearsal of that way out).
pub fn terminate_soon() {
    #[cfg(target_os = "macos")]
    imp::terminate_soon();
}

/// macOS: the scale of the screen the menu-bar icon is on, and that
/// screen's left and right sides.
#[cfg(target_os = "macos")]
pub fn status_item_screen(item: &objc2::runtime::AnyObject) -> Option<(f64, (f32, f32))> {
    imp::status_item_screen(item)
}

/// Physical pixels in a logical one on the main screen. Written without a
/// Windows computer: never compiled, never run.
#[cfg(windows)]
pub fn screen_scale() -> f64 {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetDpiForSystem() -> u32;
    }
    // SAFETY: no argument.
    f64::from(unsafe { GetDpiForSystem() }) / 96.0
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn screen_scale() -> f64 {
    1.0
}
