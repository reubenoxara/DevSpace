//! macOS UserNotifications, for a bundled DevSpace.app. A notification's
//! request id is its run's id: the runner posts it, and when it's clicked
//! macOS hands the click to the app (launching it if needed), whose delegate
//! opens that run.
//!
//! The click becomes `Navigate { path: "/runs/<id>" }` (`lib.rs`), which is
//! also kept for `take_navigation` in case the click launched the app before
//! its page had loaded.

use std::sync::mpsc;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, define_class, msg_send};
use objc2_foundation::{NSBundle, NSError, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotification,
    UNNotificationPresentationOptions, UNNotificationRequest, UNNotificationResponse,
    UNNotificationSound, UNUserNotificationCenter, UNUserNotificationCenterDelegate,
};

use super::Message;

/// UserNotifications needs a bundle: true only inside DevSpace.app.
pub fn is_bundled() -> bool {
    let bundle = NSBundle::mainBundle();
    bundle.bundleIdentifier().is_some() && bundle.bundlePath().to_string().ends_with(".app")
}

/// Asks for permission to notify; macOS asks the user once and remembers.
/// Returns whether it's allowed, if the answer came within `wait`.
pub fn request_permission_and_wait(wait: Duration) -> Option<bool> {
    if !is_bundled() {
        return None;
    }
    let (tx, rx) = mpsc::channel::<bool>();
    let tx = Mutex::new(tx);
    let done = RcBlock::new(move |granted: Bool, _error: *mut NSError| {
        if let Ok(tx) = tx.lock() {
            let _ = tx.send(granted.as_bool());
        }
    });
    UNUserNotificationCenter::currentNotificationCenter()
        .requestAuthorizationWithOptions_completionHandler(
            UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound,
            &done,
        );
    rx.recv_timeout(wait).ok()
}

/// Asks for permission without waiting, e.g. when the app starts.
pub fn request_permission() {
    request_permission_and_wait(Duration::ZERO);
}

pub fn send(message: &Message) -> Result<(), String> {
    // Usually long since answered; the first time, give the user a moment.
    if request_permission_and_wait(Duration::from_secs(20)) == Some(false) {
        return Err(
            "Notifications for DevSpace are off in System Settings → Notifications.".into(),
        );
    }
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(&message.title));
    if let Some(subtitle) = &message.subtitle {
        content.setSubtitle(&NSString::from_str(subtitle));
    }
    content.setBody(&NSString::from_str(&message.body));
    content.setThreadIdentifier(&NSString::from_str(&message.thread));
    content.setSound(Some(&UNNotificationSound::defaultSound()));
    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
        &NSString::from_str(&message.run_id),
        &content,
        None,
    );

    // The runner exits right after; wait for macOS to take the notification.
    let (tx, rx) = mpsc::channel::<Option<String>>();
    let tx = Mutex::new(tx);
    let done = RcBlock::new(move |error: *mut NSError| {
        // SAFETY: the error pointer is null or a valid NSError for this call.
        let error = unsafe { error.as_ref() }.map(|e| e.localizedDescription().to_string());
        if let Ok(tx) = tx.lock() {
            let _ = tx.send(error);
        }
    });
    UNUserNotificationCenter::currentNotificationCenter()
        .addNotificationRequest_withCompletionHandler(&request, Some(&done));
    match rx.recv_timeout(Duration::from_secs(5)) {
        Ok(None) => Ok(()),
        Ok(Some(error)) => Err(format!("macOS didn't show it: {error}")),
        Err(_) => Err("macOS didn't answer within 5 seconds".into()),
    }
}

type OnOpen = Box<dyn Fn(String) + Send + Sync>;
static ON_OPEN: OnceLock<OnOpen> = OnceLock::new();

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and this class
    // doesn't implement Drop.
    #[unsafe(super(NSObject))]
    #[name = "DevSpaceNotificationDelegate"]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        /// Shows banners even while DevSpace is in front.
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(
            &self,
            _center: &UNUserNotificationCenter,
            _notification: &UNNotification,
            handler: &block2::DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            handler.call((UNNotificationPresentationOptions::Banner
                | UNNotificationPresentationOptions::List
                | UNNotificationPresentationOptions::Sound,));
        }

        /// A click: open the run named by the notification's id.
        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn did_receive(
            &self,
            _center: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            handler: &block2::DynBlock<dyn Fn()>,
        ) {
            let run_id = response.notification().request().identifier().to_string();
            if let Some(open) = ON_OPEN.get() {
                open(run_id);
            }
            handler.call(());
        }
    }
);

/// Sets the app up to receive notification clicks. Call early in start-up,
/// so a click that launched the app is delivered. `on_open` gets the run id.
pub fn listen_for_clicks(on_open: impl Fn(String) + Send + Sync + 'static) {
    if !is_bundled() || ON_OPEN.set(Box::new(on_open)).is_err() {
        return;
    }
    // SAFETY: plain NSObject subclass initialised with `init`.
    let delegate: Retained<Delegate> = unsafe { msg_send![Delegate::alloc(), init] };
    UNUserNotificationCenter::currentNotificationCenter()
        .setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    // The center keeps only a weak reference; the delegate lives for the app's life.
    std::mem::forget(delegate);
}
