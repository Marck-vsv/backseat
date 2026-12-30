//! Captures the sound of a process and its children.

use std::mem::ManuallyDrop;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::thread::JoinHandle;
use std::time::Duration;

use windows::Win32::Foundation::WAIT_FAILED;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::BLOB;
use windows::Win32::System::Com::StructuredStorage::{
    PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
};
use windows::Win32::System::Threading::{
    AvSetMmThreadCharacteristicsW, CreateEventW, WaitForSingleObject,
};
use windows::Win32::System::Variant::VT_BLOB;
use windows::core::{Error, HRESULT, IUnknown, Interface, Ref, implement, w};

use super::mixer::{Frame, SourceId};
use super::process_tree::Pid;
use super::{OwnedHandle, init_com, wave_format};

const ACTIVATION_TIMEOUT: Duration = Duration::from_secs(5);
/// 200 ms, so that a late capture thread loses nothing.
const BUFFER_100NS: i64 = 2_000_000;

pub struct Packet {
    pub source: SourceId,
    pub content: Content,
}

pub enum Content {
    Audio {
        /// Time of the first frame in 100 ns. `None` if Windows marked it as invalid.
        clock: Option<u64>,
        frames: Vec<Frame>,
    },
    /// The capture stopped and sends nothing else.
    Failed(String),
}

pub struct Capture {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Capture {
    /// Only returns after the capture started or failed.
    pub fn start(pid: Pid, source: SourceId, packets: Sender<Packet>) -> Result<Self, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let (ready, started) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name(format!("sound-{pid}"))
            .spawn({
                let stop = stop.clone();
                move || run(pid, source, &packets, &stop, &ready)
            })
            .map_err(|error| error.to_string())?;
        let capture = Self {
            stop,
            thread: Some(thread),
        };
        match started.recv() {
            Ok(Ok(())) => Ok(capture),
            Ok(Err(error)) => Err(error.to_string()),
            Err(_) => Err("the capture thread died while starting".into()),
        }
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Stream {
    client: IAudioClient,
    reader: IAudioCaptureClient,
    event: OwnedHandle,
}

fn run(
    pid: Pid,
    source: SourceId,
    packets: &Sender<Packet>,
    stop: &AtomicBool,
    ready: &Sender<windows::core::Result<()>>,
) {
    let stream = match init_com().and_then(|()| open(pid)) {
        Ok(stream) => stream,
        Err(error) => {
            let _ = ready.send(Err(error));
            return;
        }
    };
    let _ = ready.send(Ok(()));
    unsafe {
        // Audio priority, so that a heavy game does not delay it. It works without it.
        let _ = AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut 0);
        if let Err(error) = pump(&stream, source, packets, stop) {
            let _ = packets.send(Packet {
                source,
                content: Content::Failed(error.to_string()),
            });
        }
        let _ = stream.client.Stop();
    }
}

fn open(pid: Pid) -> windows::core::Result<Stream> {
    let client = activate(pid)?;
    unsafe {
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK
                | AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
            BUFFER_100NS,
            0,
            &wave_format(),
            None,
        )?;
        let event = OwnedHandle(CreateEventW(None, false, false, None)?);
        client.SetEventHandle(event.0)?;
        let reader = client.GetService()?;
        client.Start()?;
        Ok(Stream {
            client,
            reader,
            event,
        })
    }
}

unsafe fn pump(
    stream: &Stream,
    source: SourceId,
    packets: &Sender<Packet>,
    stop: &AtomicBool,
) -> windows::core::Result<()> {
    while !stop.load(Ordering::Relaxed) {
        unsafe {
            // The timeout is only there to check `stop` when no sound comes.
            if WaitForSingleObject(stream.event.0, 100) == WAIT_FAILED {
                return Err(Error::from_thread());
            }
            while stream.reader.GetNextPacketSize()? > 0 {
                let (mut data, mut count, mut flags, mut clock) =
                    (std::ptr::null_mut(), 0u32, 0u32, 0u64);
                stream.reader.GetBuffer(
                    &mut data,
                    &mut count,
                    &mut flags,
                    None,
                    Some(&mut clock),
                )?;
                let has = |flag: _AUDCLNT_BUFFERFLAGS| flags & flag.0 as u32 != 0;
                let frames = if has(AUDCLNT_BUFFERFLAGS_SILENT) || data.is_null() {
                    vec![[0.0; 2]; count as usize]
                } else {
                    std::slice::from_raw_parts(data.cast::<Frame>(), count as usize).to_vec()
                };
                stream.reader.ReleaseBuffer(count)?;
                let clock = (!has(AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR)).then_some(clock);
                let content = Content::Audio { clock, frames };
                if packets.send(Packet { source, content }).is_err() {
                    return Ok(());
                }
            }
        }
    }
    Ok(())
}

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Completion(Sender<()>);

impl IActivateAudioInterfaceCompletionHandler_Impl for Completion_Impl {
    fn ActivateCompleted(
        &self,
        _: Ref<IActivateAudioInterfaceAsyncOperation>,
    ) -> windows::core::Result<()> {
        let _ = self.0.send(());
        Ok(())
    }
}

fn activate(pid: Pid) -> windows::core::Result<IAudioClient> {
    let mut params = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: pid,
                ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
            },
        },
    };
    // The PROPVARIANT points to `params`, which is on the stack. Without ManuallyDrop its
    // destructor would try to free that memory.
    let variant = ManuallyDrop::new(PROPVARIANT {
        Anonymous: PROPVARIANT_0 {
            Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
                vt: VT_BLOB,
                wReserved1: 0,
                wReserved2: 0,
                wReserved3: 0,
                Anonymous: PROPVARIANT_0_0_0 {
                    blob: BLOB {
                        cbSize: size_of_val(&params) as u32,
                        pBlobData: (&raw mut params).cast(),
                    },
                },
            }),
        },
    });
    let (done, completed) = mpsc::channel();
    let handler: IActivateAudioInterfaceCompletionHandler = Completion(done).into();
    unsafe {
        let operation = ActivateAudioInterfaceAsync(
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
            &IAudioClient::IID,
            Some(&*variant),
            &handler,
        )?;
        if completed.recv_timeout(ACTIVATION_TIMEOUT).is_err() {
            const TIMEOUT: HRESULT = HRESULT(0x800705B4u32 as i32);
            return Err(TIMEOUT.into());
        }
        let mut status = HRESULT(0);
        let mut interface: Option<IUnknown> = None;
        operation.GetActivateResult(&mut status, &mut interface)?;
        status.ok()?;
        interface.ok_or_else(Error::empty)?.cast()
    }
}
