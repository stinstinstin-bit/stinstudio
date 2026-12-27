//! How a macOS audio device is connected, from CoreAudio's transport type (cpal does not report it).

use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::{null, NonNull};

use objc2_core_audio::{
    kAudioDevicePropertyTransportType, kAudioDeviceTransportTypeBluetooth, kAudioDeviceTransportTypeBluetoothLE,
    kAudioDeviceTransportTypeUnknown, kAudioHardwarePropertyTranslateUIDToDevice, kAudioObjectPropertyElementMain,
    kAudioObjectPropertyScopeGlobal, kAudioObjectSystemObject, kAudioObjectUnknown, AudioObjectGetPropertyData, AudioObjectID,
    AudioObjectPropertyAddress, AudioObjectPropertySelector,
};
use objc2_core_foundation::CFString;

/// A `u32` property of `object`; None when the system refuses.
fn get_u32(object: AudioObjectID, selector: AudioObjectPropertySelector, qualifier: Option<&CFString>) -> Option<u32> {
    let address = AudioObjectPropertyAddress {
        mSelector: selector,
        mScope: kAudioObjectPropertyScopeGlobal,
        mElement: kAudioObjectPropertyElementMain,
    };
    let q: Option<*const CFString> = qualifier.map(|s| s as *const _);
    let (q_size, q_ptr) = match &q {
        Some(p) => (size_of::<*const CFString>() as u32, p as *const *const CFString as *const c_void),
        None => (0, null()),
    };
    let mut out = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: every pointer is to a live local; the property is a UInt32 (an AudioObjectID is one
    // too) and `size` says so; the qualifier, when given, is a CFStringRef as documented.
    let status = unsafe {
        AudioObjectGetPropertyData(object, NonNull::from(&address), q_size, q_ptr, NonNull::from(&mut size), NonNull::from(&mut out).cast())
    };
    (status == 0 && size == size_of::<u32>() as u32).then_some(out)
}

/// The meaning of a transport type; None for "unknown".
fn is_bluetooth(kind: u32) -> Option<bool> {
    (kind != kAudioDeviceTransportTypeUnknown)
        .then_some(kind == kAudioDeviceTransportTypeBluetooth || kind == kAudioDeviceTransportTypeBluetoothLE)
}

/// Whether the device with this unique id is connected over Bluetooth; None when not known.
pub fn bluetooth(uid: &str) -> Option<bool> {
    let uid = CFString::from_str(uid);
    let device = get_u32(kAudioObjectSystemObject as AudioObjectID, kAudioHardwarePropertyTranslateUIDToDevice, Some(&uid))?;
    if device == kAudioObjectUnknown {
        return None;
    }
    is_bluetooth(get_u32(device, kAudioDevicePropertyTransportType, None)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transport_types_are_read_as_bluetooth_or_not() {
        let code = |s: &[u8; 4]| u32::from_be_bytes(*s);
        assert_eq!(is_bluetooth(code(b"blue")), Some(true));
        assert_eq!(is_bluetooth(code(b"blea")), Some(true));
        assert_eq!(is_bluetooth(code(b"bltn")), Some(false));
        assert_eq!(is_bluetooth(code(b"usb ")), Some(false));
        assert_eq!(is_bluetooth(0), None);
    }

    #[test]
    fn a_device_that_is_not_there_is_not_known() {
        assert_eq!(bluetooth("no such device"), None);
    }

    /// Every output of this computer answers, as the system's own report does (opens no device).
    #[test]
    fn the_real_outputs_of_this_computer_are_read() {
        use cpal::traits::{DeviceTrait, HostTrait};
        for d in cpal::default_host().output_devices().into_iter().flatten() {
            let (Ok(id), Ok(desc)) = (d.id(), d.description()) else { continue };
            println!("{}: {:?}", desc.name(), bluetooth(id.id()));
            if desc.name().contains("MacBook") {
                assert_eq!(bluetooth(id.id()), Some(false));
            }
        }
    }
}
