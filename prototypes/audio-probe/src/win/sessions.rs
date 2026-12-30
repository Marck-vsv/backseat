use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::S_OK;
use windows::Win32::Media::Audio::{
    AudioSessionStateActive, AudioSessionStateExpired, DEVICE_STATE_ACTIVE, IAudioSessionControl2,
    IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, STGM_READ};
use windows::core::Interface;

use crate::process_tree::Pid;

#[derive(Debug, Clone)]
pub struct Session {
    /// 0 para os sons do sistema.
    pub pid: Pid,
    pub device: String,
    /// Tocando agora, e não só aberta.
    pub playing: bool,
}

#[derive(Debug, Default)]
pub struct Sessions {
    pub list: Vec<Session>,
    /// Saídas que não puderam ser lidas. As outras continuam valendo.
    pub errors: Vec<String>,
}

/// Sessões de som de todas as saídas ativas. Exige o COM ligado na thread.
pub fn list() -> windows::core::Result<Sessions> {
    let mut sessions = Sessions::default();
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let devices = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        for index in 0..devices.GetCount()? {
            // O dispositivo pode ser desligado no meio da leitura.
            let result = devices.Item(index).and_then(|device| {
                let name = device_name(&device).unwrap_or_else(|_| "saída sem nome".into());
                read_device(&device, &name, &mut sessions.list)
            });
            if let Err(error) = result {
                sessions
                    .errors
                    .push(format!("saída de som {index}: {error}"));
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
