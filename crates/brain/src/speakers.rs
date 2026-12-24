//! Which speakers this PC has. It only looks: nothing of Windows' own sound is changed.
#![allow(unsafe_code)]

use anyhow::Result;
use shared::Choice;
use tokio::sync::mpsc::UnboundedSender;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::{
    DEVICE_STATE, DEVICE_STATE_ACTIVE, EDataFlow, ERole, IMMDeviceEnumerator,
    IMMNotificationClient, IMMNotificationClient_Impl, MMDeviceEnumerator, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, CoCreateInstance, CoIncrementMTAUsage, CoTaskMemFree, STGM_READ,
};
use windows::core::{PCWSTR, implement};

use crate::room::News;

/// None that can be read is the same as none: the usual ones still work.
pub fn all() -> Vec<Choice> {
    look().unwrap_or_default()
}

fn look() -> Result<Vec<Choice>> {
    let mut speakers = Vec::new();
    // SAFETY: only reading, each from what the one before gave. The id is ours to free.
    unsafe {
        let all = devices()?.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        for n in 0..all.GetCount()? {
            let one = all.Item(n)?;
            let name = one.OpenPropertyStore(STGM_READ)?;
            let name = name.GetValue(&PKEY_Device_FriendlyName)?.to_string();
            let id = one.GetId()?;
            let said = id.to_string();
            CoTaskMemFree(Some(id.0.cast()));
            let words = "output headphones headset sound";
            speakers.push(Choice::new(&said?.to_lowercase(), name.trim(), words));
        }
    }
    Ok(speakers)
}

fn devices() -> Result<IMMDeviceEnumerator> {
    // SAFETY: it only makes Windows' own list of devices usable from this thread.
    unsafe {
        CoIncrementMTAUsage()?;
        Ok(CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?)
    }
}

/// Tells the brain when one is plugged in or out, for as long as it is kept.
pub struct Watch {
    devices: IMMDeviceEnumerator,
    hears: IMMNotificationClient,
}

pub fn watch(say: UnboundedSender<News>) -> Result<Watch> {
    let devices = devices()?;
    let hears = Hears(say).into();
    // SAFETY: it is taken back before `hears` is gone.
    unsafe { devices.RegisterEndpointNotificationCallback(&hears)? };
    Ok(Watch { devices, hears })
}

impl Drop for Watch {
    fn drop(&mut self) {
        // SAFETY: the same one that was given.
        let _ = unsafe {
            self.devices
                .UnregisterEndpointNotificationCallback(&self.hears)
        };
    }
}

#[implement(IMMNotificationClient)]
struct Hears(UnboundedSender<News>);

impl Hears {
    fn tell(&self) -> windows::core::Result<()> {
        let _ = self.0.send(News::Speakers);
        Ok(())
    }
}

impl IMMNotificationClient_Impl for Hears_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> windows::core::Result<()> {
        self.tell()
    }

    fn OnDeviceAdded(&self, _: &PCWSTR) -> windows::core::Result<()> {
        self.tell()
    }

    fn OnDeviceRemoved(&self, _: &PCWSTR) -> windows::core::Result<()> {
        self.tell()
    }

    // Whoever plays on the usual ones goes along by itself.
    fn OnDefaultDeviceChanged(
        &self,
        _: EDataFlow,
        _: ERole,
        _: &PCWSTR,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnPropertyValueChanged(&self, _: &PCWSTR, key: &PROPERTYKEY) -> windows::core::Result<()> {
        if *key == PKEY_Device_FriendlyName {
            return self.tell();
        }
        Ok(())
    }
}
