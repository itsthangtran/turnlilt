//! Notifications that end with their owner.
#![allow(unsafe_code)] // blocks that objc2 cannot prove to stay on one thread

use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSNotificationName};

pub struct Observation {
    center: Retained<NSNotificationCenter>,
    token: Retained<ProtocolObject<dyn NSObjectProtocol>>,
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
        let token = unsafe {
            center.addObserverForName_object_queue_usingBlock(Some(name), object, None, &block)
        };
        Self {
            center: Retained::clone(center),
            token,
        }
    }
}

impl Drop for Observation {
    fn drop(&mut self) {
        // SAFETY: the token of this center.
        unsafe { self.center.removeObserver((*self.token).as_ref()) };
    }
}
