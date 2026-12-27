//! Connect headphones and speakers that are already paired, or let go of them. Windows has no call for it, but the driver behind each
//! of their sound outputs and inputs takes the order. Mice, keyboards and phones have no such driver: they connect from their side.
use crate::util::take;
use windows::core::*;
use windows::Win32::Devices::Properties::{DEVPKEY_Device_ContainerId, DEVPKEY_Device_FriendlyName};
use windows::Win32::Foundation::{DEVPROPKEY, PROPERTYKEY};
use windows::Win32::Media::Audio::*;
use windows::Win32::Media::KernelStreaming::*;
use windows::Win32::System::Com::StructuredStorage::PropVariantToGUID;
use windows::Win32::System::Com::*;

/// One way a device makes or takes sound; headphones with a microphone have several.
pub struct Endpoint {
    /// The same for everything that is one thing in the hand.
    container: Option<GUID>,
    name: String,
    /// Sound can go through it now.
    pub active: bool,
    control: IKsControl,
}

fn key(k: &DEVPROPKEY) -> PROPERTYKEY {
    PROPERTYKEY { fmtid: k.fmtid, pid: k.pid }
}

/// Every one that belongs to a paired Bluetooth device, there or not.
pub fn endpoints() -> Vec<Endpoint> {
    let all = || -> Result<Vec<Endpoint>> {
        unsafe {
            let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let c = e.EnumAudioEndpoints(eAll, DEVICE_STATE(DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_UNPLUGGED.0))?;
            Ok((0..c.GetCount()?).filter_map(|i| endpoint(&e, &c.Item(i).ok()?).ok().flatten()).collect())
        }
    };
    all().unwrap_or_default()
}
fn endpoint(e: &IMMDeviceEnumerator, d: &IMMDevice) -> Result<Option<Endpoint>> {
    unsafe {
        // What it hangs on. For Bluetooth that is a device of the Bluetooth driver.
        let id = take(d.Activate::<IDeviceTopology>(CLSCTX_ALL, None)?.GetConnector(0)?.GetDeviceIdConnectedTo()?);
        if !by_bluetooth(&id) {
            return Ok(None);
        }
        let control = e.GetDevice(&HSTRING::from(id))?.Activate::<IKsControl>(CLSCTX_ALL, None)?;
        let p = d.OpenPropertyStore(STGM_READ)?;
        let container = p.GetValue(&key(&DEVPKEY_Device_ContainerId)).and_then(|v| PropVariantToGUID(&v)).ok();
        let name = p.GetValue(&key(&DEVPKEY_Device_FriendlyName)).map(|v| v.to_string()).unwrap_or_default();
        Ok(Some(Endpoint { container, name, active: d.GetState()? == DEVICE_STATE_ACTIVE, control }))
    }
}
/// `{2}.\\?\bthenum#…` or `bthhfenum`, `bthleenum` and so on.
fn by_bluetooth(id: &str) -> bool {
    let id = id.to_lowercase();
    id.contains(r"\\?\bth") || id.contains("bthenum")
}
/// Windows writes the name of the device in brackets behind that of the endpoint.
fn named(endpoint: &str, device: &str) -> bool {
    !device.is_empty() && (endpoint == device || endpoint.ends_with(&format!("({device})")))
}

impl Endpoint {
    pub fn of(&self, container: Option<GUID>, name: &str) -> bool {
        match (self.container, container) {
            (Some(a), Some(b)) => a == b,
            _ => named(&self.name, name),
        }
    }
    fn order(&self, on: bool) -> bool {
        let what = if on { KSPROPERTY_ONESHOT_RECONNECT } else { KSPROPERTY_ONESHOT_DISCONNECT };
        let p = KSIDENTIFIER { Anonymous: KSIDENTIFIER_0 { Anonymous: KSIDENTIFIER_0_0 { Set: KSPROPSETID_BtAudio, Id: what.0 as u32, Flags: KSPROPERTY_TYPE_GET } } };
        let mut n = 0;
        unsafe { self.control.KsProperty(&p, size_of::<KSIDENTIFIER>() as u32, std::ptr::null_mut(), 0, &mut n) }.is_ok()
    }
}

/// Whether at least one part of the device took the order. What comes of it shows a little later.
pub fn switch(container: Option<GUID>, name: &str, on: bool) -> bool {
    // All of them, not only up to the first that agrees.
    endpoints().iter().filter(|e| e.of(container, name)).filter(|e| e.order(on)).count() > 0
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bluetooth_is_told_from_the_rest() {
        assert!(by_bluetooth(r"{2}.\\?\bthenum#{0000110b-0000-1000-8000-00805f9b34fb}_vid&0001004c#8&1#{6994ad04}\sinkwave"));
        assert!(by_bluetooth(r"{2}.\\?\BTHHFENUM#BthHFPAudio#8&2"));
        assert!(!by_bluetooth(r"{2}.\\?\hdaudio#func_01&ven_10ec#4&1#{6994ad04}\espeakertopo"));
        assert!(!by_bluetooth(r"{2}.\\?\usb#vid_046d&pid_0a87"));
    }
    #[test]
    fn names_belong_to_one_device() {
        assert!(named("Headphones (WH-1000XM4)", "WH-1000XM4"));
        assert!(named("Casque (Buds (2))", "Buds (2)"));
        assert!(!named("Headphones (WH-1000XM4)", "XM4") && !named("Speakers", ""));
    }
    #[test]
    fn looking_never_fails() {
        let (tx, rx) = std::sync::mpsc::channel();
        crate::util::thread("test", move || tx.send((endpoints().len(), switch(None, "Nobody has this", true))).unwrap());
        assert!(!rx.recv().unwrap().1);
    }
}
