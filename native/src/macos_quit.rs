use anyhow::{Result, ensure};
use objc2::{
    class, ffi, msg_send,
    runtime::{AnyObject, Imp, Sel},
    sel,
};
use std::sync::atomic::{AtomicBool, Ordering};

static QUIT_REQUESTED: AtomicBool = AtomicBool::new(false);

extern "C-unwind" fn should_terminate(_: &AnyObject, _: Sel, _: &AnyObject) -> usize {
    QUIT_REQUESTED.store(true, Ordering::Relaxed);
    0 // NSTerminateCancel. Winit will exit after the map workflow completes.
}

pub(super) fn install() -> Result<()> {
    ensure!(
        objc2::MainThreadMarker::new().is_some(),
        "AppKit requires the main thread"
    );
    // Winit owns the delegate. Add AppKit's optional quit callback without replacing it.
    // The callback and encoding match applicationShouldTerminate: on 64-bit macOS.
    unsafe {
        let app: &AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let delegate: Option<&AnyObject> = msg_send![app, delegate];
        let delegate = delegate.ok_or_else(|| anyhow::anyhow!("Missing AppKit delegate"))?;
        let class = delegate.class();
        let selector = sel!(applicationShouldTerminate:);
        ensure!(
            class.instance_method(selector).is_none(),
            "AppKit quit callback already installed"
        );
        let callback: extern "C-unwind" fn(&AnyObject, Sel, &AnyObject) -> usize = should_terminate;
        let implementation: Imp = std::mem::transmute(callback);
        ensure!(
            ffi::class_addMethod(
                std::ptr::from_ref(class).cast_mut(),
                selector,
                implementation,
                c"Q@:@".as_ptr()
            )
            .as_bool(),
            "Could not install AppKit quit callback"
        );
    }
    Ok(())
}

pub(super) fn take_request() -> bool {
    QUIT_REQUESTED.swap(false, Ordering::Relaxed)
}
