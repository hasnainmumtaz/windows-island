//! Core Audio for default playback and microphone mute. All calls stay on the UI thread.
use std::{
    marker::PhantomData,
    ptr::null,
    rc::Rc,
    time::{Duration, Instant},
};
use windows::{
    core::Result,
    Win32::{
        Foundation::{BOOL, RPC_E_CHANGED_MODE},
        Media::Audio::{
            eCapture, eMultimedia, eRender, EDataFlow, Endpoints::IAudioEndpointVolume,
            IMMDeviceEnumerator, MMDeviceEnumerator,
        },
        System::Com::{
            CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
            COINIT_APARTMENTTHREADED,
        },
    },
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct VolumeState {
    pub percent: u8,
    pub muted: bool,
}

struct Apartment {
    owned: bool,
    _thread: PhantomData<Rc<()>>,
}

impl Apartment {
    fn enter() -> Option<Self> {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        // An existing MTA is also suitable. Only balance successful initializations.
        (hr.is_ok() || hr == RPC_E_CHANGED_MODE).then_some(Self {
            owned: hr.is_ok(),
            _thread: PhantomData,
        })
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        if self.owned {
            unsafe { CoUninitialize() };
        }
    }
}

struct Endpoint {
    id: Vec<u16>,
    control: IAudioEndpointVolume,
    // Keep the baseline with the device so reconnects and switches start silently.
    last_mute: Option<bool>,
}

struct DefaultDevice {
    flow: EDataFlow,
    endpoint: Option<Endpoint>,
    devices: Option<IMMDeviceEnumerator>,
    next_check: Instant,
}

impl DefaultDevice {
    fn new(flow: EDataFlow) -> Self {
        Self {
            flow,
            devices: None,
            endpoint: None,
            next_check: Instant::now(),
        }
    }

    fn refresh_device(&mut self) -> Result<()> {
        unsafe {
            let devices = match &self.devices {
                Some(devices) => devices,
                None => {
                    self.devices
                        .insert(CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?)
                }
            };
            let device = devices.GetDefaultAudioEndpoint(self.flow, eMultimedia)?;
            let raw = device.GetId()?;
            let id = raw.as_wide().to_vec();
            CoTaskMemFree(Some(raw.0.cast()));
            if self.endpoint.as_ref().is_none_or(|ep| ep.id != id) {
                self.endpoint = Some(Endpoint {
                    id,
                    control: device.Activate(CLSCTX_ALL, None)?,
                    last_mute: None,
                });
            }
        }
        Ok(())
    }

    fn access<T>(
        &mut self,
        writing: bool,
        action: impl FnOnce(&mut Endpoint) -> Result<T>,
    ) -> Option<T> {
        // A write always targets the latest default, even just after a device switch.
        let now = Instant::now();
        if writing || now >= self.next_check {
            self.next_check = now + Duration::from_secs(1);
            if self.refresh_device().is_err() {
                self.endpoint = None;
                self.devices = None;
                return None;
            }
        }
        let state = action(self.endpoint.as_mut()?);
        if state.is_err() {
            // A removed device or a restarted audio service invalidates these objects.
            self.endpoint = None;
            self.devices = None;
        }
        state.ok()
    }
}

pub struct Volume {
    playback: DefaultDevice,
    microphone: DefaultDevice,
    // Fields drop in declaration order. Release the devices before leaving COM.
    apartment: Option<Apartment>,
}

impl Volume {
    pub fn new() -> Self {
        Self {
            apartment: Apartment::enter(),
            playback: DefaultDevice::new(eRender),
            microphone: DefaultDevice::new(eCapture),
        }
    }

    /// Read the endpoint mute flag without opening a recording stream.
    pub fn poll_microphone_change(&mut self) -> Option<bool> {
        self.apartment.as_ref()?;
        self.microphone.access(false, |endpoint| {
            let muted = unsafe { endpoint.control.GetMute()?.as_bool() };
            Ok(mute_change(&mut endpoint.last_mute, muted))
        })?
    }

    fn access(
        &mut self,
        writing: bool,
        action: impl FnOnce(&IAudioEndpointVolume) -> Result<()>,
    ) -> Option<VolumeState> {
        self.apartment.as_ref()?;
        self.playback.access(writing, |endpoint| unsafe {
            let control = &endpoint.control;
            action(control)?;
            Ok(VolumeState {
                percent: to_percent(control.GetMasterVolumeLevelScalar()?),
                muted: control.GetMute()?.as_bool(),
            })
        })
    }

    pub fn poll(&mut self) -> Option<VolumeState> {
        self.access(false, |_| Ok(()))
    }

    pub fn set(&mut self, percent: u8) -> Option<VolumeState> {
        self.access(true, |control| unsafe {
            control.SetMasterVolumeLevelScalar(to_scalar(percent.into()), null())
        })
    }

    pub fn step(&mut self, delta: i32) -> Option<VolumeState> {
        self.access(true, |control| unsafe {
            let current = i32::from(to_percent(control.GetMasterVolumeLevelScalar()?));
            control.SetMasterVolumeLevelScalar(to_scalar(current.saturating_add(delta)), null())
        })
    }

    pub fn toggle_mute(&mut self) -> Option<VolumeState> {
        self.access(true, |control| unsafe {
            let muted = control.GetMute()?.as_bool();
            control.SetMute(BOOL::from(!muted), null())
        })
    }
}

fn mute_change(previous: &mut Option<bool>, muted: bool) -> Option<bool> {
    (previous.replace(muted)? != muted).then_some(muted)
}

fn to_percent(scalar: f32) -> u8 {
    (scalar.clamp(0.0, 1.0) * 100.0).round() as u8
}

fn to_scalar(percent: i32) -> f32 {
    percent.clamp(0, 100) as f32 / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn microphone_reports_only_transitions_on_the_same_endpoint() {
        let mut first = None;
        assert_eq!(mute_change(&mut first, false), None);
        assert_eq!(mute_change(&mut first, true), Some(true));
        assert_eq!(mute_change(&mut first, true), None);
        assert_eq!(mute_change(&mut first, false), Some(false));
        assert_eq!(mute_change(&mut first, false), None);

        let mut replacement = None;
        assert_eq!(mute_change(&mut replacement, true), None);
        assert_eq!(mute_change(&mut replacement, false), Some(false));
    }

    #[test]
    #[ignore = "requires a default Windows microphone"]
    fn native_microphone_reads_mute_without_changing_the_device() {
        let mut volume = Volume::new();
        assert_eq!(volume.poll_microphone_change(), None);
        let endpoint = volume.microphone.endpoint.as_mut().expect("default input");
        let muted = endpoint.last_mute.expect("mute flag");
        // Simulate an earlier opposite state in memory. Never unmute a real mic.
        endpoint.last_mute = Some(!muted);
        assert_eq!(volume.poll_microphone_change(), Some(muted));
        assert_eq!(volume.poll_microphone_change(), None);
    }

    #[test]
    fn volume_round_trip_and_limits() {
        for n in 0..=100 {
            assert_eq!(to_percent(to_scalar(n)), n as u8);
        }
        assert_eq!(to_scalar(-2), 0.0);
        assert_eq!(to_scalar(102), 1.0);
        assert_eq!(to_percent(0.817), 82);
    }
}
