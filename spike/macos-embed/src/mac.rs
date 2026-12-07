use cef::application_mac::{CefAppProtocol, CrAppControlProtocol, CrAppProtocol};
use objc2::{
    define_class, extern_methods, msg_send,
    rc::Retained,
    runtime::{AnyObject, Bool, NSObjectProtocol},
    ClassType, DefinedClass, MainThreadMarker,
};
use objc2_app_kit::{NSApp, NSApplication, NSEvent};
use std::cell::Cell;

#[derive(Default)]
pub struct Ivars {
    handling: Cell<Bool>,
}

define_class!(
    #[unsafe(super(NSApplication))]
    #[name = "SpikeApplication"]
    #[ivars = Ivars]
    pub struct SpikeApplication;

    impl SpikeApplication {
        #[unsafe(method(sendEvent:))]
        unsafe fn send_event(&self, event: &NSEvent) {
            let was = self.ivars().handling.get().as_bool();
            if !was {
                self.ivars().handling.set(Bool::YES);
            }
            let _: () = msg_send![super(self), sendEvent: event];
            if !was {
                self.ivars().handling.set(Bool::NO);
            }
        }

        #[unsafe(method(terminate:))]
        unsafe fn terminate(&self, _sender: Option<&AnyObject>) {
            crate::log("NSApp terminate: received");
            crate::request_quit();
        }
    }

    unsafe impl CrAppControlProtocol for SpikeApplication {
        #[unsafe(method(setHandlingSendEvent:))]
        unsafe fn _set_handling_send_event(&self, handling: Bool) {
            self.ivars().handling.set(handling);
        }
    }

    unsafe impl CrAppProtocol for SpikeApplication {
        #[unsafe(method(isHandlingSendEvent))]
        unsafe fn _is_handling_send_event(&self) -> Bool {
            self.ivars().handling.get()
        }
    }

    unsafe impl CefAppProtocol for SpikeApplication {}
);

impl SpikeApplication {
    extern_methods! {
        #[unsafe(method(sharedApplication))]
        fn shared_application() -> Retained<Self>;
    }
}

pub fn setup() {
    let _ = SpikeApplication::shared_application();
    let mtm = MainThreadMarker::new().expect("main thread");
    assert!(NSApp(mtm).isKindOfClass(SpikeApplication::class()));
}
