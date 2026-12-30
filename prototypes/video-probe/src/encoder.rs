//! Codificador H.264 da GPU pelo Media Foundation. Serve para NVIDIA, Intel e AMD.

// Os nomes dos eventos vêm assim do Windows.
#![allow(non_upper_case_globals)]

use std::mem::ManuallyDrop;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;

use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Variant::VARIANT;
use windows::core::{GUID, Interface, PWSTR, Result};

use crate::gpu::{Adapter, Gpu, Size};
use crate::h264;

pub struct Settings {
    pub size: Size,
    pub frame_rate: u32,
    /// Em bits por segundo.
    pub bitrate: u32,
}

#[derive(Debug)]
pub struct Encoded {
    pub data: Vec<u8>,
    pub key: bool,
    /// O mesmo valor entregue com a imagem, em 100 ns.
    pub time: i64,
}

/// O Media Foundation permite chamar o codificador assíncrono de várias threads.
#[derive(Clone)]
struct Shared<T>(T);
unsafe impl<T> Send for Shared<T> {}

impl<T> Shared<T> {
    // Um método faz a closure capturar o invólucro inteiro, e não o campo.
    fn into_inner(self) -> T {
        self.0
    }
}

pub struct Encoder {
    pub name: String,
    transform: IMFTransform,
    codec: ICodecAPI,
    /// Um aviso para cada imagem que o codificador aceita receber.
    ready: Receiver<()>,
    thread: Option<JoinHandle<Result<()>>>,
    frame_duration: i64,
}

/// Codificadores H.264 da placa, com o nome de cada um.
pub fn available(adapter: &Adapter) -> Result<Vec<(String, IMFActivate)>> {
    let output = MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: MFVideoFormat_H264,
    };
    let mut found = Vec::new();
    unsafe {
        let mut attributes = None;
        MFCreateAttributes(&mut attributes, 1)?;
        let attributes = attributes.expect("sem atributos");
        let luid = std::slice::from_raw_parts(
            (&raw const adapter.luid).cast::<u8>(),
            size_of_val(&adapter.luid),
        );
        attributes.SetBlob(&MFT_ENUM_ADAPTER_LUID, luid)?;
        let (mut list, mut count) = (std::ptr::null_mut(), 0);
        MFTEnum2(
            MFT_CATEGORY_VIDEO_ENCODER,
            MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER,
            None,
            Some(&output),
            &attributes,
            &mut list,
            &mut count,
        )?;
        for index in 0..count as usize {
            if let Some(activate) = list.add(index).read() {
                let (mut name, mut length) = (PWSTR::null(), 0);
                activate.GetAllocatedString(
                    &MFT_FRIENDLY_NAME_Attribute,
                    &mut name,
                    &mut length,
                )?;
                let text = name.to_string().unwrap_or_default();
                windows::Win32::System::Com::CoTaskMemFree(Some(name.as_ptr().cast()));
                found.push((text, activate));
            }
        }
        windows::Win32::System::Com::CoTaskMemFree(Some(list.cast()));
    }
    Ok(found)
}

fn pair(high: u32, low: u32) -> u64 {
    (high as u64) << 32 | low as u64
}

fn media_type(format: &GUID, settings: &Settings) -> Result<IMFMediaType> {
    unsafe {
        let kind = MFCreateMediaType()?;
        kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        kind.SetGUID(&MF_MT_SUBTYPE, format)?;
        let size = pair(settings.size.width, settings.size.height);
        kind.SetUINT64(&MF_MT_FRAME_SIZE, size)?;
        kind.SetUINT64(&MF_MT_FRAME_RATE, pair(settings.frame_rate, 1))?;
        kind.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
        kind.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        // Sem isto o navegador pode adivinhar as cores errado.
        kind.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
        kind.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
        kind.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
        kind.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
        Ok(kind)
    }
}

impl Encoder {
    /// `output` roda na thread do codificador, a cada quadro pronto.
    pub fn start(
        gpu: &Gpu,
        adapter: &Adapter,
        settings: &Settings,
        output: impl FnMut(Encoded) + Send + 'static,
    ) -> std::result::Result<Self, String> {
        let failed = |error: windows::core::Error| error.to_string();
        let mut problems = Vec::new();
        let mut output = Some(output);
        for (name, activate) in available(adapter).map_err(failed)? {
            match configure(gpu, adapter, &activate, settings) {
                Ok((transform, codec)) => {
                    let output = output.take().expect("só um codificador é iniciado");
                    return Self::run(name, transform, codec, settings, output).map_err(failed);
                }
                Err(error) => problems.push(format!("{name}: {error}")),
            }
        }
        if problems.is_empty() {
            return Err(format!("{} não tem codificador H.264", adapter.name));
        }
        Err(problems.join("; "))
    }

    fn run(
        name: String,
        transform: IMFTransform,
        codec: ICodecAPI,
        settings: &Settings,
        output: impl FnMut(Encoded) + Send + 'static,
    ) -> Result<Self> {
        let (accept, ready) = mpsc::channel();
        let shared = Shared(transform.clone());
        unsafe {
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
        }
        let thread = std::thread::Builder::new()
            .name("codificador".into())
            .spawn(move || collect(&shared.into_inner(), &accept, output))
            .expect("não deu para abrir a thread do codificador");
        Ok(Self {
            name,
            transform,
            codec,
            ready,
            thread: Some(thread),
            frame_duration: 10_000_000 / settings.frame_rate as i64,
        })
    }

    /// Devolve `false` se o codificador está ocupado e a imagem foi descartada.
    pub fn encode(&mut self, image: &ID3D11Texture2D, time: i64) -> Result<bool> {
        if self.ready.try_recv().is_err() {
            return Ok(false);
        }
        unsafe {
            let buffer = MFCreateDXGISurfaceBuffer(&ID3D11Texture2D::IID, image, 0, false)?;
            buffer.SetCurrentLength(buffer.GetMaxLength()?)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(time)?;
            sample.SetSampleDuration(self.frame_duration)?;
            self.transform.ProcessInput(0, &sample, 0)?;
        }
        Ok(true)
    }

    pub fn request_key(&self) -> Result<()> {
        self.set(&CODECAPI_AVEncVideoForceKeyFrame, 1)
    }

    pub fn set_bitrate(&self, bitrate: u32) -> Result<()> {
        self.set(&CODECAPI_AVEncCommonMeanBitRate, bitrate)
    }

    fn set(&self, property: &GUID, value: u32) -> Result<()> {
        unsafe { self.codec.SetValue(property, &VARIANT::from(value)) }
    }

    pub fn finish(mut self) -> std::result::Result<(), String> {
        unsafe {
            self.transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0)
                .and_then(|()| self.transform.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0))
                .map_err(|error| error.to_string())?;
        }
        match self.thread.take().map(JoinHandle::join) {
            Some(Ok(result)) => result.map_err(|error| error.to_string()),
            _ => Err("a thread do codificador morreu".into()),
        }
    }
}

fn configure(
    gpu: &Gpu,
    adapter: &Adapter,
    activate: &IMFActivate,
    settings: &Settings,
) -> Result<(IMFTransform, ICodecAPI)> {
    unsafe {
        let transform: IMFTransform = activate.ActivateObject()?;
        let attributes = transform.GetAttributes()?;
        attributes.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)?;

        let (mut token, mut manager) = (0, None);
        MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
        let manager: IMFDXGIDeviceManager = manager.expect("sem gerenciador D3D");
        manager.ResetDevice(&gpu.device, token)?;
        transform.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, manager.as_raw() as usize)?;

        let codec: ICodecAPI = transform.cast()?;
        let set = |property: &GUID, value: VARIANT| codec.SetValue(property, &value);
        set(
            &CODECAPI_AVEncCommonRateControlMode,
            VARIANT::from(eAVEncCommonRateControlMode_CBR.0 as u32),
        )?;
        set(
            &CODECAPI_AVEncCommonMeanBitRate,
            VARIANT::from(settings.bitrate),
        )?;
        // Ajustes que alguns drivers recusam. Sem eles o vídeo ainda funciona.
        for (property, value) in [
            // Na Intel, este modo aceita um quadro por vez e não sustenta 60 fps (medido).
            (&CODECAPI_AVLowLatencyMode, VARIANT::from(!adapter.is_intel)),
            (&CODECAPI_AVEncMPVDefaultBPictureCount, VARIANT::from(0u32)),
            // Quadros-chave só a pedido: os periódicos são grandes e travavam a imagem.
            (
                &CODECAPI_AVEncMPVGOPSize,
                VARIANT::from(settings.frame_rate * 3600),
            ),
            // Folga de 1/8 de segundo, em bytes. Com mais, uma troca de cena gera um
            // quadro enorme, que atrasa os próximos e trava a imagem (medido).
            (
                &CODECAPI_AVEncCommonBufferSize,
                VARIANT::from(settings.bitrate / 8 / 8),
            ),
        ] {
            let _ = set(property, value);
        }

        let compressed = media_type(&MFVideoFormat_H264, settings)?;
        compressed.SetUINT32(&MF_MT_AVG_BITRATE, settings.bitrate)?;
        compressed.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
        transform.SetOutputType(0, &compressed, 0)?;
        transform.SetInputType(0, &media_type(&MFVideoFormat_NV12, settings)?, 0)?;
        Ok((transform, codec))
    }
}

/// Recebe os avisos do codificador até ele terminar.
fn collect(
    transform: &IMFTransform,
    accept: &Sender<()>,
    mut output: impl FnMut(Encoded),
) -> Result<()> {
    let events: IMFMediaEventGenerator = transform.cast()?;
    loop {
        let event = unsafe { events.GetEvent(MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS(0))? };
        match MF_EVENT_TYPE(unsafe { event.GetType()? } as i32) {
            METransformNeedInput => {
                let _ = accept.send(());
            }
            METransformHaveOutput => {
                if let Some(encoded) = take_output(transform)? {
                    output(encoded);
                }
            }
            METransformDrainComplete => return Ok(()),
            _ => {}
        }
    }
}

fn take_output(transform: &IMFTransform) -> Result<Option<Encoded>> {
    let mut buffers = [MFT_OUTPUT_DATA_BUFFER::default()];
    let mut status = 0;
    let result = unsafe { transform.ProcessOutput(0, &mut buffers, &mut status) };
    let [mut buffer] = buffers;
    // Os dois campos não são liberados sozinhos.
    let sample = unsafe {
        ManuallyDrop::drop(&mut buffer.pEvents);
        ManuallyDrop::take(&mut buffer.pSample)
    };
    match result {
        Err(error) if error.code() == MF_E_TRANSFORM_STREAM_CHANGE => unsafe {
            transform.SetOutputType(0, &transform.GetOutputAvailableType(0, 0)?, 0)?;
            return Ok(None);
        },
        other => other?,
    }
    let Some(sample) = sample else {
        return Ok(None);
    };
    unsafe {
        let buffer = sample.ConvertToContiguousBuffer()?;
        let (mut start, mut length) = (std::ptr::null_mut(), 0);
        buffer.Lock(&mut start, None, Some(&mut length))?;
        let data = std::slice::from_raw_parts(start, length as usize).to_vec();
        buffer.Unlock()?;
        let unit = h264::prepare(&data, &header(transform)?);
        Ok(Some(Encoded {
            data: unit.data,
            key: unit.key,
            time: sample.GetSampleTime()?,
        }))
    }
}

fn header(transform: &IMFTransform) -> Result<Vec<u8>> {
    unsafe {
        let kind = transform.GetOutputCurrentType(0)?;
        let Ok(size) = kind.GetBlobSize(&MF_MT_MPEG_SEQUENCE_HEADER) else {
            return Ok(Vec::new());
        };
        let mut header = vec![0; size as usize];
        kind.GetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &mut header, None)?;
        Ok(header)
    }
}
