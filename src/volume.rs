//! Core Audio for the current default playback device. All calls stay on the UI thread.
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
            eMultimedia, eRender, Endpoints::IAudioEndpointVolume, IMMDeviceEnumerator,
            MMDeviceEnumerator,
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
}

pub struct Volume {
    endpoint: Option<Endpoint>,
    devices: Option<IMMDeviceEnumerator>,
    next_check: Instant,
    // Fields drop in declaration order. Release both COM objects before leaving COM.
    apartment: Option<Apartment>,
}

impl Volume {
    pub fn new() -> Self {
        Self {
            apartment: Apartment::enter(),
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
            let device = devices.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
            let raw = device.GetId()?;
            let id = raw.as_wide().to_vec();
            CoTaskMemFree(Some(raw.0.cast()));
            if self.endpoint.as_ref().is_none_or(|ep| ep.id != id) {
                self.endpoint = Some(Endpoint {
                    id,
                    control: device.Activate(CLSCTX_ALL, None)?,
                });
            }
        }
        Ok(())
    }

    fn access(
        &mut self,
        writing: bool,
        action: impl FnOnce(&IAudioEndpointVolume) -> Result<()>,
    ) -> Option<VolumeState> {
        self.apartment.as_ref()?;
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
        let control = &self.endpoint.as_ref()?.control;
        let state = action(control).and_then(|()| unsafe {
            Ok(VolumeState {
                percent: to_percent(control.GetMasterVolumeLevelScalar()?),
                muted: control.GetMute()?.as_bool(),
            })
        });
        if state.is_err() {
            // A removed device or a restarted audio service invalidates these objects.
            self.endpoint = None;
            self.devices = None;
        }
        state.ok()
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
    fn volume_round_trip_and_limits() {
        for n in 0..=100 {
            assert_eq!(to_percent(to_scalar(n)), n as u8);
        }
        assert_eq!(to_scalar(-2), 0.0);
        assert_eq!(to_scalar(102), 1.0);
        assert_eq!(to_percent(0.817), 82);
    }
}
