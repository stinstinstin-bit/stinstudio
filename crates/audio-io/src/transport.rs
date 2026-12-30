//! What cpal does not report about a macOS audio device: how it is connected (CoreAudio's transport type) and its input volume.

use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::{null, NonNull};

use objc2_core_audio::{
    kAudioDevicePropertyScopeInput, kAudioDevicePropertyTransportType, kAudioDevicePropertyVolumeDecibels,
    kAudioDevicePropertyVolumeRangeDecibels, kAudioDeviceTransportTypeBluetooth, kAudioDeviceTransportTypeBluetoothLE,
    kAudioDeviceTransportTypeUnknown, kAudioHardwarePropertyDevices, kAudioHardwarePropertyTranslateUIDToDevice,
    kAudioObjectPropertyElementMain, kAudioObjectPropertyElementName, kAudioObjectPropertyScopeGlobal, kAudioObjectSystemObject,
    kAudioObjectUnknown, AudioObjectGetPropertyData, AudioObjectGetPropertyDataSize, AudioObjectID, AudioObjectIsPropertySettable,
    AudioObjectPropertyAddress, AudioObjectPropertySelector, AudioObjectSetPropertyData,
};
use objc2_core_foundation::{CFRetained, CFString};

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

/// The device with this unique id.
fn device_of(uid: &str) -> Option<AudioObjectID> {
    let uid = CFString::from_str(uid);
    get_u32(kAudioObjectSystemObject as AudioObjectID, kAudioHardwarePropertyTranslateUIDToDevice, Some(&uid))
        .filter(|d| *d != kAudioObjectUnknown)
}

/// Whether the device with this unique id is connected over Bluetooth; None when not known.
pub fn bluetooth(uid: &str) -> Option<bool> {
    is_bluetooth(get_u32(device_of(uid)?, kAudioDevicePropertyTransportType, None)?)
}

/// The ids of every device the system has now: a cheap way to see that one came or went.
pub fn device_ids() -> Vec<AudioObjectID> {
    let address = AudioObjectPropertyAddress {
        mSelector: kAudioHardwarePropertyDevices,
        mScope: kAudioObjectPropertyScopeGlobal,
        mElement: kAudioObjectPropertyElementMain,
    };
    let system = kAudioObjectSystemObject as AudioObjectID;
    let mut size = 0u32;
    // SAFETY: both pointers are to live locals; no qualifier.
    if unsafe { AudioObjectGetPropertyDataSize(system, NonNull::from(&address), 0, null(), NonNull::from(&mut size)) } != 0 {
        return vec![];
    }
    // room for one more than there were, never less than one
    let mut out = vec![0 as AudioObjectID; size as usize / size_of::<AudioObjectID>() + 1];
    let mut size = (out.len() * size_of::<AudioObjectID>()) as u32;
    let data = NonNull::new(out.as_mut_ptr()).expect("a vector's buffer").cast();
    // SAFETY: `data` has room for `size` bytes.
    if unsafe { AudioObjectGetPropertyData(system, NonNull::from(&address), 0, null(), NonNull::from(&mut size), data) } != 0 {
        return vec![];
    }
    out.truncate(size as usize / size_of::<AudioObjectID>());
    out
}

/// The maker's name of input `channel` (1-based) of a device, when it gives one.
pub fn input_name(uid: &str, channel: u32) -> Option<String> {
    let device = device_of(uid)?;
    let address = input_address(kAudioObjectPropertyElementName, channel);
    let mut out: *const CFString = null();
    let mut size = size_of::<*const CFString>() as u32;
    // SAFETY: the property is a CFStringRef handed over to the caller (+1), written into `out`.
    let status = unsafe {
        AudioObjectGetPropertyData(device, NonNull::from(&address), 0, null(), NonNull::from(&mut size), NonNull::from(&mut out).cast())
    };
    if status != 0 {
        return None;
    }
    // SAFETY: a non-null result is a CFString we own.
    let name = unsafe { CFRetained::from_raw(NonNull::new(out.cast_mut())?) }.to_string();
    Some(name.trim().to_string()).filter(|n| !n.is_empty())
}

fn input_address(selector: AudioObjectPropertySelector, element: u32) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress { mSelector: selector, mScope: kAudioDevicePropertyScopeInput, mElement: element }
}

/// A property holding one `T` (a number, or an array of them); None when the device does not have it or it has another size.
fn get_value<T: Copy + Default>(device: AudioObjectID, address: &AudioObjectPropertyAddress) -> Option<T> {
    let mut out = T::default();
    let mut size = size_of::<T>() as u32;
    let mut has = 0u32;
    // SAFETY: both pointers are to live locals; no qualifier.
    if unsafe { AudioObjectGetPropertyDataSize(device, NonNull::from(address), 0, null(), NonNull::from(&mut has)) } != 0 || has != size {
        return None;
    }
    // SAFETY: every pointer is to a live local and `size` is the size of `out`; no qualifier.
    let status = unsafe {
        AudioObjectGetPropertyData(device, NonNull::from(address), 0, null(), NonNull::from(&mut size), NonNull::from(&mut out).cast())
    };
    (status == 0 && size as usize == size_of::<T>()).then_some(out)
}

/// `now` moved by `db` inside `lo`..`hi`; never the other way than asked, whatever the limits say.
fn within(now: f32, db: f32, lo: f32, hi: f32) -> f32 {
    if lo.partial_cmp(&hi) != Some(std::cmp::Ordering::Less) || !(now + db).is_finite() {
        return now;
    }
    let want = (now + db).clamp(lo, hi);
    if db > 0.0 {
        want.max(now)
    } else if db < 0.0 {
        want.min(now)
    } else {
        now
    }
}

/// Changes a microphone's input volume (the slider in System Settings > Sound > Input) by `db`,
/// as far as it goes. The change made in dB; None when the device has no such volume, as many
/// interfaces with a gain knob.
pub fn nudge_input(uid: &str, db: f32) -> Option<f32> {
    let device = device_of(uid)?;
    let mut done: Option<f32> = None;
    // one volume for the device, or one per channel
    for element in [kAudioObjectPropertyElementMain, 1, 2] {
        let address = input_address(kAudioDevicePropertyVolumeDecibels, element);
        let Some(now) = get_value::<f32>(device, &address) else { continue };
        let mut settable = 0u8;
        // SAFETY: both pointers are to live locals.
        if unsafe { AudioObjectIsPropertySettable(device, NonNull::from(&address), NonNull::from(&mut settable)) } != 0 || settable == 0 {
            continue;
        }
        // (an AudioValueRange: two doubles)
        let Some([lo, hi]) = get_value::<[f64; 2]>(device, &input_address(kAudioDevicePropertyVolumeRangeDecibels, element)) else {
            continue;
        };
        let want = within(now, db, lo as f32, hi as f32);
        if want == now {
            done = Some(0.0);
            continue;
        }
        // SAFETY: `want` is a live Float32 and the size says so.
        let status = unsafe {
            AudioObjectSetPropertyData(device, NonNull::from(&address), 0, null(), size_of::<f32>() as u32, NonNull::from(&want).cast())
        };
        if status == 0 {
            done = Some(want - now);
            if element == kAudioObjectPropertyElementMain {
                break;
            }
        }
    }
    done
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
        assert_eq!(nudge_input("no such device", 1.0), None);
    }

    #[test]
    fn a_volume_moves_as_asked_and_stays_in_its_limits() {
        assert_eq!(within(3.4, 4.0, -12.0, 12.0), 7.4);
        assert_eq!(within(3.4, 20.0, -12.0, 12.0), 12.0);
        assert_eq!(within(3.4, -30.0, -12.0, 12.0), -12.0);
        assert_eq!(within(3.4, 0.0, -12.0, 0.0), 3.4, "asked for nothing, does nothing");
        assert_eq!(within(3.4, 2.0, -12.0, 0.0), 3.4, "never the other way");
        assert_eq!(within(3.4, 2.0, 0.0, -2.6), 3.4, "limits that make no sense");
    }

    /// Every input of this computer's devices can be asked for its name (opens no device).
    #[test]
    fn the_real_devices_and_their_input_names_are_read() {
        use cpal::traits::{DeviceTrait, HostTrait};
        assert!(!device_ids().is_empty());
        for d in cpal::default_host().input_devices().into_iter().flatten() {
            let Ok(id) = d.id() else { continue };
            println!("{:?} {:?}", input_name(id.id(), 1), input_name(id.id(), 2));
        }
        assert_eq!(input_name("no such device", 1), None);
    }

    /// Asks every microphone of this computer for a change of nothing: that writes nothing.
    #[test]
    fn a_change_of_nothing_leaves_the_real_microphones_alone() {
        use cpal::traits::{DeviceTrait, HostTrait};
        for d in cpal::default_host().input_devices().into_iter().flatten() {
            let (Ok(id), Ok(desc)) = (d.id(), d.description()) else { continue };
            let r = nudge_input(id.id(), 0.0);
            println!("{}: {r:?}", desc.name());
            assert!(r.is_none_or(|x| x == 0.0));
        }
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
