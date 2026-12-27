//! Notifications that end with their owner.
#![allow(unsafe_code)] // blocks that objc2 cannot prove to stay on one thread

use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AllocAnyThread, DefinedClass, MainThreadMarker, define_class, msg_send, sel};
use objc2_foundation::{
    NSDistributedNotificationCenter, NSNotification, NSNotificationCenter, NSNotificationName,
    NSNotificationSuspensionBehavior, NSObject,
};

pub struct Observation {
    center: Retained<NSNotificationCenter>,
    observer: Retained<AnyObject>,
}

impl Observation {
    /// # Safety
    /// The notification is posted on the main thread, and this is called there.
    pub unsafe fn new(
        center: &Retained<NSNotificationCenter>,
        name: &NSNotificationName,
        object: Option<&AnyObject>,
        then: impl Fn() + 'static,
    ) -> Self {
        let block = RcBlock::new(move |_: NonNull<NSNotification>| then());
        // SAFETY: without a queue the block runs where the notification is posted, which the
        // caller promises to be the main thread.
        let observer = unsafe {
            let token =
                center.addObserverForName_object_queue_usingBlock(Some(name), object, None, &block);
            Retained::cast_unchecked(token)
        };
        Self {
            center: Retained::clone(center),
            observer,
        }
    }

    /// Hears what other processes post, on the main thread. AppKit holds that back while the app is
    /// not active, but only once it has been active, so this asks for it at once.
    pub fn of_other_apps(
        _: MainThreadMarker,
        name: &NSNotificationName,
        then: impl Fn() + 'static,
    ) -> Self {
        let center = NSDistributedNotificationCenter::defaultCenter();
        let receiver = Receiver::alloc().set_ivars(Box::new(then));
        // SAFETY: NSObject's initializer. `receive:` takes one notification. The center delivers on
        // the main thread's run loop, and `drop` removes the receiver before it is released.
        let receiver: Retained<Receiver> = unsafe {
            let receiver: Retained<Receiver> = msg_send![super(receiver), init];
            center.addObserver_selector_name_object_suspensionBehavior(
                &receiver,
                sel!(receive:),
                Some(name),
                None,
                NSNotificationSuspensionBehavior::DeliverImmediately,
            );
            receiver
        };
        Self {
            center: Retained::into_super(center),
            observer: Retained::into_super(Retained::into_super(receiver)),
        }
    }
}

impl Drop for Observation {
    fn drop(&mut self) {
        // SAFETY: the observer of this center.
        unsafe { self.center.removeObserver(&self.observer) };
    }
}

define_class!(
    // SAFETY: NSObject has no rules for subclasses, and this class does not implement Drop.
    #[unsafe(super(NSObject))]
    #[ivars = Box<dyn Fn()>]
    struct Receiver;

    impl Receiver {
        #[unsafe(method(receive:))]
        fn receive(&self, _: &NSNotification) {
            (self.ivars())();
        }
    }
);
