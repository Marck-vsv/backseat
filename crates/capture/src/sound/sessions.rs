use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::S_OK;
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{
    AudioSessionStateActive, AudioSessionStateExpired, DEVICE_STATE_ACTIVE, IAudioSessionControl2,
    IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, STGM_READ};
use windows::core::Interface;

use super::process_tree::Pid;

#[derive(Debug, Clone)]
pub struct Session {
    /// 0 for the system sounds.
    pub pid: Pid,
    pub device: String,
    /// Playing now, and not just open.
    pub playing: bool,
    /// How loud it is right now, from 0 to 1.
    pub peak: f32,
}

#[derive(Debug, Default)]
pub struct Sessions {
    pub list: Vec<Session>,
    /// Outputs that could not be read. The others still count.
    pub errors: Vec<String>,
}

/// Sound sessions of every active output. Needs COM started on the thread.
pub fn list() -> windows::core::Result<Sessions> {
    let mut sessions = Sessions::default();
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let devices = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        for index in 0..devices.GetCount()? {
            // The device can be unplugged while it is being read.
            let result = devices.Item(index).and_then(|device| {
                let name = device_name(&device).unwrap_or_else(|_| "unnamed output".into());
                read_device(&device, &name, &mut sessions.list)
            });
            if let Err(error) = result {
                sessions
                    .errors
                    .push(format!("sound output {index}: {error}"));
            }
        }
    }
    Ok(sessions)
}

unsafe fn read_device(
    device: &IMMDevice,
    name: &str,
    list: &mut Vec<Session>,
) -> windows::core::Result<()> {
    unsafe {
        let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
        let sessions = manager.GetSessionEnumerator()?;
        for index in 0..sessions.GetCount()? {
            let control: IAudioSessionControl2 = sessions.GetSession(index)?.cast()?;
            let state = control.GetState()?;
            if state == AudioSessionStateExpired {
                continue;
            }
            let system = control.IsSystemSoundsSession() == S_OK;
            list.push(Session {
                pid: if system { 0 } else { control.GetProcessId()? },
                device: name.to_owned(),
                playing: state == AudioSessionStateActive,
                peak: control
                    .cast::<IAudioMeterInformation>()
                    .and_then(|meter| meter.GetPeakValue())
                    .unwrap_or_default(),
            });
        }
    }
    Ok(())
}

unsafe fn device_name(device: &IMMDevice) -> windows::core::Result<String> {
    unsafe {
        let store = device.OpenPropertyStore(STGM_READ)?;
        Ok(store.GetValue(&PKEY_Device_FriendlyName)?.to_string())
    }
}
