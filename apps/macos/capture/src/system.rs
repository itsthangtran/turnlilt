//! The calls into Core Audio and AVFoundation. Each does one thing and turns the answer into a
//! Rust value. No decisions here, because no test runs this code: it would open devices.

use std::ffi::c_void;
use std::mem::{self, MaybeUninit};
use std::ptr::{self, NonNull};
use std::sync::{Once, mpsc};

use block2::RcBlock;
use objc2::AnyThread;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2_av_foundation::{AVAuthorizationStatus, AVCaptureDevice, AVMediaTypeAudio};
use objc2_core_audio::*;
use objc2_core_audio_types::{
    AudioStreamBasicDescription, kAudioFormatFlagIsFloat, kAudioFormatLinearPCM,
};
use objc2_core_foundation::{CFDictionary, CFRetained, CFString};
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSProcessInfo, NSString, NSUUID};

use crate::callback::{Registration, io_proc, play_signal, property_changed};
use crate::device::{Access, Format, Hal, Refusal, Tap, Tapped};

#[derive(Default)]
pub(crate) struct System {
    /// A device session records only the sound of its own helper, never that of other apps.
    #[cfg(any(test, feature = "device-session"))]
    pub(crate) only: Option<u32>,
}

const SYSTEM: AudioObjectID = kAudioObjectSystemObject as AudioObjectID;
const GLOBAL: u32 = kAudioObjectPropertyScopeGlobal;

/// What ends or disturbs an input. The first belongs to the system object, the rest to the device.
const WATCHED: [u32; 5] = [
    kAudioHardwarePropertyServiceRestarted,
    kAudioDevicePropertyDeviceIsAlive,
    kAudioDevicePropertyIOStoppedAbnormally,
    kAudioDevicePropertyNominalSampleRate,
    kAudioDeviceProcessorOverload,
];

fn check(status: i32) -> Result<(), Refusal> {
    #[expect(non_upper_case_globals, reason = "Apple's names")]
    match status {
        kAudioHardwareNoError => Ok(()),
        kAudioHardwareBadObjectError | kAudioHardwareBadDeviceError => Err(Refusal::Gone),
        _ => Err(Refusal::Other),
    }
}

const fn address(selector: u32, scope: u32) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress {
        mSelector: selector,
        mScope: scope,
        mElement: kAudioObjectPropertyElementMain,
    }
}

/// Reads one value. `qualifier` is the question that some properties need.
///
/// # Safety
///
/// Core Audio documents `T` as the type of the property and `Q` as that of its qualifier.
unsafe fn read<T, Q>(
    object: AudioObjectID,
    selector: u32,
    scope: u32,
    qualifier: Option<&Q>,
) -> Result<T, Refusal> {
    let mut address = address(selector, scope);
    let mut value = MaybeUninit::<T>::uninit();
    let mut size = size_of::<T>() as u32;
    // SAFETY: the pointers are valid for the call, and both sizes describe what they point to.
    check(unsafe {
        AudioObjectGetPropertyData(
            object,
            NonNull::from(&mut address),
            qualifier.map_or(0, |_| size_of::<Q>() as u32),
            qualifier.map_or(ptr::null(), |qualifier| ptr::from_ref(qualifier).cast()),
            NonNull::from(&mut size),
            NonNull::from(&mut value).cast(),
        )
    })?;
    if size as usize != size_of::<T>() {
        return Err(Refusal::Other);
    }
    // SAFETY: Core Audio wrote the whole value.
    Ok(unsafe { value.assume_init() })
}

/// The streams of a device in one direction, given as a scope.
fn streams(device: AudioObjectID, scope: u32) -> Result<Vec<AudioObjectID>, Refusal> {
    objects(device, address(kAudioDevicePropertyStreams, scope))
}

/// Reads a property that is a list of objects.
fn objects(
    object: AudioObjectID,
    mut address: AudioObjectPropertyAddress,
) -> Result<Vec<AudioObjectID>, Refusal> {
    let mut size = 0;
    // SAFETY: the pointers are valid for the call.
    check(unsafe {
        AudioObjectGetPropertyDataSize(
            object,
            NonNull::from(&mut address),
            0,
            ptr::null(),
            NonNull::from(&mut size),
        )
    })?;
    let mut streams = vec![0; size as usize / size_of::<AudioObjectID>()];
    size = size_of_val(streams.as_slice()) as u32;
    let Some(first) = NonNull::new(streams.as_mut_ptr()) else {
        return Ok(streams);
    };
    // SAFETY: `streams` has room for `size` bytes of object IDs, the type of this property.
    check(unsafe {
        AudioObjectGetPropertyData(
            object,
            NonNull::from(&mut address),
            0,
            ptr::null(),
            NonNull::from(&mut size),
            first.cast(),
        )
    })?;
    streams.truncate(size as usize / size_of::<AudioObjectID>());
    Ok(streams)
}

fn is_float(stream: AudioObjectID) -> Result<bool, Refusal> {
    // SAFETY: the value is an `AudioStreamBasicDescription`, without a qualifier.
    let format: AudioStreamBasicDescription = unsafe {
        read(
            stream,
            kAudioStreamPropertyVirtualFormat,
            GLOBAL,
            None::<&()>,
        )
    }?;
    Ok(format.mFormatID == kAudioFormatLinearPCM
        && format.mFormatFlags & kAudioFormatFlagIsFloat != 0
        && format.mBitsPerChannel == 32)
}

/// Without this, Core Audio reports changes on the main run loop, which may be busy or missing. Then
/// even a new question for the default device gets the old answer.
fn use_own_notification_thread() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let mut address = address(kAudioHardwarePropertyRunLoop, GLOBAL);
        let no_run_loop: *const c_void = ptr::null();
        // SAFETY: the property holds a `CFRunLoopRef`, for which NULL is documented.
        let _ = unsafe {
            AudioObjectSetPropertyData(
                SYSTEM,
                NonNull::from(&mut address),
                0,
                ptr::null(),
                size_of_val(&no_run_loop) as u32,
                NonNull::from(&no_run_loop).cast(),
            )
        };
    });
}

/// Finds a function that older systems lack. A direct reference would stop the whole app from
/// launching there, because the linker cannot mark it as optional.
///
/// # Safety
///
/// `F` is the type of a C function pointer with the signature of this symbol.
unsafe fn optional<F: Copy>(name: &std::ffi::CStr) -> Result<F, Refusal> {
    const { assert!(size_of::<F>() == size_of::<*mut c_void>()) };
    // SAFETY: the name ends with a zero byte.
    let symbol = unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) };
    if symbol.is_null() {
        return Err(Refusal::Other);
    }
    // SAFETY: not NULL, of the same size, and the caller promises the signature.
    Ok(unsafe { mem::transmute_copy(&symbol) })
}

type CreateTap = unsafe extern "C-unwind" fn(&CATapDescription, *mut AudioObjectID) -> i32;
type DestroyTap = unsafe extern "C-unwind" fn(AudioObjectID) -> i32;

/// The object that stands for a process in Core Audio.
fn process(pid: u32) -> Result<AudioObjectID, Refusal> {
    let pid = pid as libc::pid_t;
    // SAFETY: the qualifier is a `pid_t` and the value an object ID.
    let process: AudioObjectID = unsafe {
        read(
            SYSTEM,
            kAudioHardwarePropertyTranslatePIDToProcessObject,
            GLOBAL,
            Some(&pid),
        )
    }?;
    // Without the one of Turnlilt, a tap of all others would record Turnlilt too.
    if process == kAudioObjectUnknown {
        return Err(Refusal::Other);
    }
    Ok(process)
}

impl Hal for System {
    fn version(&self) -> (isize, isize) {
        let version = NSProcessInfo::processInfo().operatingSystemVersion();
        (version.majorVersion, version.minorVersion)
    }

    fn microphone_access(&self) -> Access {
        // SAFETY: a constant of the framework.
        let Some(audio) = (unsafe { AVMediaTypeAudio }) else {
            return Access::Denied;
        };
        // SAFETY: audio is one of the two media types that this method accepts.
        match unsafe { AVCaptureDevice::authorizationStatusForMediaType(audio) } {
            AVAuthorizationStatus::Authorized => Access::Allowed,
            AVAuthorizationStatus::NotDetermined => Access::NotAsked,
            _ => Access::Denied,
        }
    }

    fn ask_for_microphone(&self) -> bool {
        // SAFETY: a constant of the framework.
        let Some(audio) = (unsafe { AVMediaTypeAudio }) else {
            return false;
        };
        let (answer, answered) = mpsc::channel();
        let reply = RcBlock::new(move |granted: Bool| {
            let _ = answer.send(granted.as_bool());
        });
        // SAFETY: as above. The framework copies the block, which may run on any thread.
        unsafe { AVCaptureDevice::requestAccessForMediaType_completionHandler(audio, &reply) };
        // Only the framework's copy may keep the sender, so that a lost reply ends the wait.
        drop(reply);
        answered.recv().unwrap_or(false)
    }

    fn default_input(&self) -> Option<String> {
        use_own_notification_thread();
        // SAFETY: the value is an object ID, without a qualifier.
        let device: AudioObjectID = unsafe {
            read(
                SYSTEM,
                kAudioHardwarePropertyDefaultInputDevice,
                GLOBAL,
                None::<&()>,
            )
        }
        .ok()?;
        if device == kAudioObjectUnknown {
            return None;
        }
        // SAFETY: the value is a `CFStringRef`, which may be NULL.
        let uid: Option<NonNull<CFString>> =
            unsafe { read(device, kAudioDevicePropertyDeviceUID, GLOBAL, None::<&()>) }.ok()?;
        // SAFETY: the caller of this property owns the string.
        Some(unsafe { CFRetained::from_raw(uid?) }.to_string())
    }

    fn device(&self, uid: &str) -> Option<AudioObjectID> {
        let uid = CFString::from_str(uid);
        let uid: *const CFString = &raw const *uid;
        // SAFETY: the qualifier is a `CFStringRef` and the value an object ID.
        let device: AudioObjectID = unsafe {
            read(
                SYSTEM,
                kAudioHardwarePropertyTranslateUIDToDevice,
                GLOBAL,
                Some(&uid),
            )
        }
        .ok()?;
        (device != kAudioObjectUnknown).then_some(device)
    }

    fn is_alive(&self, device: AudioObjectID) -> bool {
        // SAFETY: the value is a `UInt32`, without a qualifier.
        let alive: Result<u32, _> = unsafe {
            read(
                device,
                kAudioDevicePropertyDeviceIsAlive,
                GLOBAL,
                None::<&()>,
            )
        };
        alive.is_ok_and(|alive| alive != 0)
    }

    fn format(&self, device: AudioObjectID) -> Result<Format, Refusal> {
        // SAFETY: the value is a `Float64`, without a qualifier.
        let rate: f64 = unsafe {
            read(
                device,
                kAudioDevicePropertyNominalSampleRate,
                GLOBAL,
                None::<&()>,
            )
        }?;
        let streams = streams(device, kAudioObjectPropertyScopeInput)?;
        let is_float = is_float(*streams.first().ok_or(Refusal::Other)?)?;
        Ok(Format { rate, is_float })
    }

    fn default_output(&self) -> Option<AudioObjectID> {
        use_own_notification_thread();
        // SAFETY: the value is an object ID, without a qualifier.
        let device: AudioObjectID = unsafe {
            read(
                SYSTEM,
                kAudioHardwarePropertyDefaultOutputDevice,
                GLOBAL,
                None::<&()>,
            )
        }
        .ok()?;
        (device != kAudioObjectUnknown).then_some(device)
    }

    fn others_play(&self) -> bool {
        let list = address(kAudioHardwarePropertyProcessObjectList, GLOBAL);
        let own = process(std::process::id()).ok();
        #[cfg(any(test, feature = "device-session"))]
        let helper = self.only.map(|pid| process(pid).ok());
        objects(SYSTEM, list).is_ok_and(|processes| {
            processes.into_iter().any(|process| {
                #[cfg(any(test, feature = "device-session"))]
                if helper.is_some_and(|helper| helper != Some(process)) {
                    return false;
                }
                // SAFETY: the value is a `UInt32`, without a qualifier.
                let is_running: Result<u32, _> = unsafe {
                    read(
                        process,
                        kAudioProcessPropertyIsRunningOutput,
                        GLOBAL,
                        None::<&()>,
                    )
                };
                Some(process) != own && is_running.is_ok_and(|running| running != 0)
            })
        })
    }

    fn set_rate(&self, device: AudioObjectID, rate: f64) -> Result<(), Refusal> {
        let mut address = address(kAudioDevicePropertyNominalSampleRate, GLOBAL);
        // SAFETY: the pointers are valid for the call, and the property is a `Float64`.
        check(unsafe {
            AudioObjectSetPropertyData(
                device,
                NonNull::from(&mut address),
                0,
                ptr::null(),
                size_of_val(&rate) as u32,
                NonNull::from(&rate).cast(),
            )
        })
    }

    fn create_tap(&self, tapped: Tapped) -> Result<Tap, Refusal> {
        // SAFETY: the signature is that of AudioHardwareTapping.h.
        let create: CreateTap = unsafe { optional(c"AudioHardwareCreateProcessTap") }?;
        let itself =
            NSArray::from_retained_slice(&[NSNumber::new_u32(process(std::process::id())?)]);
        #[cfg(any(test, feature = "device-session"))]
        let helper = match self.only {
            Some(pid) if tapped == Tapped::Others => Some(process(pid)?),
            _ => None,
        };
        let new = CATapDescription::alloc();
        // SAFETY: the array holds object IDs of processes.
        let (tap, mute) = unsafe {
            match tapped {
                #[cfg(any(test, feature = "device-session"))]
                Tapped::Others if helper.is_some() => {
                    let helper = helper.map(NSNumber::new_u32);
                    let helper = NSArray::from_retained_slice(helper.as_slice());
                    (
                        CATapDescription::initStereoMixdownOfProcesses(new, &helper),
                        CATapMuteBehavior::Unmuted,
                    )
                }
                Tapped::Others => (
                    CATapDescription::initStereoGlobalTapButExcludeProcesses(new, &itself),
                    CATapMuteBehavior::Unmuted,
                ),
                Tapped::Own => (
                    CATapDescription::initStereoMixdownOfProcesses(new, &itself),
                    CATapMuteBehavior::Muted,
                ),
            }
        };
        // SAFETY: plain setters.
        let uid = unsafe {
            tap.setName(&NSString::from_str("Turnlilt"));
            tap.setPrivate(true);
            tap.setMuteBehavior(mute);
            tap.UUID().UUIDString().to_string()
        };
        let mut id = kAudioObjectUnknown;
        // SAFETY: both arguments are valid for the call.
        check(unsafe { create(&tap, &raw mut id) })?;
        Ok(Tap { id, uid })
    }

    fn destroy_tap(&self, tap: AudioObjectID) -> Result<(), Refusal> {
        // SAFETY: the signature is that of AudioHardwareTapping.h.
        let destroy: DestroyTap = unsafe { optional(c"AudioHardwareDestroyProcessTap") }?;
        // SAFETY: takes a plain ID.
        check(unsafe { destroy(tap) })
    }

    fn create_aggregate(&self, tap_uid: &str) -> Result<AudioObjectID, Refusal> {
        fn text(value: &str) -> Retained<AnyObject> {
            NSString::from_str(value).into()
        }
        fn yes() -> Retained<AnyObject> {
            NSNumber::new_i32(1).into()
        }
        fn dictionary(
            entries: &[(&std::ffi::CStr, Retained<AnyObject>)],
        ) -> Retained<NSDictionary<NSString, AnyObject>> {
            let keys: Vec<_> = entries
                .iter()
                .map(|(key, _)| NSString::from_str(&key.to_string_lossy()))
                .collect();
            let keys: Vec<&NSString> = keys.iter().map(|key| &**key).collect();
            let values: Vec<_> = entries.iter().map(|(_, value)| value.clone()).collect();
            NSDictionary::from_retained_objects(&keys, &values)
        }
        // Without `kAudioAggregateDeviceTapAutoStartKey`: with it the start waits for the first
        // sound, so a quiet Mac would look like a device that does not open.
        let tap = dictionary(&[
            (kAudioSubTapUIDKey, text(tap_uid)),
            (kAudioSubTapDriftCompensationKey, yes()),
        ]);
        let taps: Retained<AnyObject> = NSArray::from_retained_slice(&[tap]).into();
        let description = dictionary(&[
            (
                kAudioAggregateDeviceUIDKey,
                text(&NSUUID::new().UUIDString().to_string()),
            ),
            (kAudioAggregateDeviceNameKey, text("Turnlilt")),
            (kAudioAggregateDeviceIsPrivateKey, yes()),
            (kAudioAggregateDeviceTapListKey, taps),
        ]);
        // SAFETY: `NSDictionary` and `CFDictionary` are the same object under two names.
        let description = unsafe { &*Retained::as_ptr(&description).cast::<CFDictionary>() };
        let mut device = kAudioObjectUnknown;
        // SAFETY: both arguments are valid for the call, and the keys have the documented types.
        check(unsafe {
            AudioHardwareCreateAggregateDevice(description, NonNull::from(&mut device))
        })?;
        Ok(device)
    }

    fn destroy_aggregate(&self, device: AudioObjectID) -> Result<(), Refusal> {
        // SAFETY: takes a plain ID.
        check(unsafe { AudioHardwareDestroyAggregateDevice(device) })
    }

    fn listen(&self, device: AudioObjectID, input: &Registration) -> Result<(), Refusal> {
        use_own_notification_thread();
        for (object, selector) in watched(device) {
            let mut address = address(selector, GLOBAL);
            // SAFETY: the listener treats its client data as a number that may be out of date.
            check(unsafe {
                AudioObjectAddPropertyListener(
                    object,
                    NonNull::from(&mut address),
                    Some(property_changed),
                    input.client(),
                )
            })?;
        }
        Ok(())
    }

    fn unlisten(&self, device: AudioObjectID, input: &Registration) {
        for (object, selector) in watched(device) {
            let mut address = address(selector, GLOBAL);
            // SAFETY: as in `listen`. Removing one that was never added only returns an error.
            let _ = unsafe {
                AudioObjectRemovePropertyListener(
                    object,
                    NonNull::from(&mut address),
                    Some(property_changed),
                    input.client(),
                )
            };
        }
    }

    fn create_callback(
        &self,
        device: AudioObjectID,
        input: &Registration,
    ) -> Result<AudioDeviceIOProcID, Refusal> {
        let mut callback = None;
        // SAFETY: `io_proc` treats its client data as a number that may be out of date. Core Audio
        // calls each ID from one thread at a time.
        check(unsafe {
            AudioDeviceCreateIOProcID(
                device,
                Some(io_proc),
                input.client(),
                NonNull::from(&mut callback),
            )
        })?;
        Ok(callback)
    }

    fn create_signal(
        &self,
        device: AudioObjectID,
        input: &Registration,
    ) -> Result<AudioDeviceIOProcID, Refusal> {
        // The bits of a quiet `f32` would be loud in a stream of integers.
        for stream in streams(device, kAudioObjectPropertyScopeOutput)? {
            if !is_float(stream)? {
                return Err(Refusal::Other);
            }
        }
        let mut callback = None;
        // SAFETY: the client data is only a number, and every stream takes `f32`.
        check(unsafe {
            AudioDeviceCreateIOProcID(
                device,
                Some(play_signal),
                input.client(),
                NonNull::from(&mut callback),
            )
        })?;
        Ok(callback)
    }

    fn start(&self, device: AudioObjectID, callback: AudioDeviceIOProcID) -> Result<(), Refusal> {
        // SAFETY: the ID came from `create_callback` for this device.
        check(unsafe { AudioDeviceStart(device, callback) })
    }

    fn stop(&self, device: AudioObjectID, callback: AudioDeviceIOProcID) -> Result<(), Refusal> {
        // SAFETY: the ID came from `create_callback` for this device.
        check(unsafe { AudioDeviceStop(device, callback) })
    }

    fn destroy_callback(
        &self,
        device: AudioObjectID,
        callback: AudioDeviceIOProcID,
    ) -> Result<(), Refusal> {
        // SAFETY: the ID came from `create_callback` for this device and is not used again.
        check(unsafe { AudioDeviceDestroyIOProcID(device, callback) })
    }
}

fn watched(device: AudioObjectID) -> impl Iterator<Item = (AudioObjectID, u32)> {
    WATCHED.into_iter().map(move |selector| {
        let object = if selector == kAudioHardwarePropertyServiceRestarted {
            SYSTEM
        } else {
            device
        };
        (object, selector)
    })
}

#[cfg(test)]
mod tests;
