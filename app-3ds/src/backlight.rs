//! Turns the screens off and on, and makes sure the HOME menu is never left in the dark.

use std::ffi::c_void;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};

use ctru_sys::{
    APT_HookType, APTHOOK_ONRESTORE, APTHOOK_ONSUSPEND, APTHOOK_ONWAKEUP, GSPLCD_PowerOffBacklight,
    GSPLCD_PowerOnBacklight, GSPLCD_SCREEN_BOTTOM, GSPLCD_SCREEN_TOP, R_SUCCEEDED, aptHook,
    aptHookCookie, aptUnhook, gspLcdExit, gspLcdInit,
};

/// What the app wants. Kept here because the system's callback has to read it.
static TOP_ON: AtomicBool = AtomicBool::new(true);
static BOTTOM_ON: AtomicBool = AtomicBool::new(true);

pub struct Backlight {
    /// `None` if the system does not let us control the screens.
    hook: Option<Pin<Box<aptHookCookie>>>,
}

impl Backlight {
    pub fn new() -> Self {
        // SAFETY: matched by `gspLcdExit` in `drop`.
        if !R_SUCCEEDED(unsafe { gspLcdInit() }) {
            return Self { hook: None };
        }
        let mut hook = Box::pin(aptHookCookie::default());
        // SAFETY: the cookie is boxed, so it stays in place until `drop` removes it.
        unsafe { aptHook(&mut *hook, Some(on_system_event), std::ptr::null_mut()) };
        Self { hook: Some(hook) }
    }

    /// Returns whether it worked.
    pub fn set(&mut self, top: bool, bottom: bool) -> bool {
        if self.hook.is_none() {
            return false;
        }
        TOP_ON.store(top, Ordering::Relaxed);
        BOTTOM_ON.store(bottom, Ordering::Relaxed);
        switch(top, bottom)
    }
}

impl Drop for Backlight {
    fn drop(&mut self) {
        if let Some(hook) = &mut self.hook {
            switch(true, true);
            // SAFETY: both were set up in `new`.
            unsafe {
                aptUnhook(&mut **hook);
                gspLcdExit();
            }
        }
    }
}

fn switch(top: bool, bottom: bool) -> bool {
    let one = |screen: u8, on: bool| {
        // SAFETY: only called while the service is initialised.
        R_SUCCEEDED(unsafe {
            if on {
                GSPLCD_PowerOnBacklight(screen.into())
            } else {
                GSPLCD_PowerOffBacklight(screen.into())
            }
        })
    };
    // Not `&&`: one failure must not leave the other screen alone.
    one(GSPLCD_SCREEN_TOP, top) & one(GSPLCD_SCREEN_BOTTOM, bottom)
}

unsafe extern "C" fn on_system_event(event: APT_HookType, _: *mut c_void) {
    match event {
        APTHOOK_ONSUSPEND => {
            switch(true, true);
        }
        APTHOOK_ONRESTORE | APTHOOK_ONWAKEUP => {
            switch(
                TOP_ON.load(Ordering::Relaxed),
                BOTTOM_ON.load(Ordering::Relaxed),
            );
        }
        _ => {}
    }
}
