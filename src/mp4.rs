//! Writes pictures and sound into an MP4 file, with the video encoder of the graphics card.

use crate::clock::SECOND;
use crate::gpu::{Canvas, Gpu};
use crate::sound::{RATE, Sample};
use crate::sources::attributes;
use std::mem::ManuallyDrop;
use std::path::Path;
use std::time::Duration;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::core::{GUID, HSTRING, Interface, Result};

pub struct Mp4 {
    writer: IMFSinkWriter,
    converter: Converter,
    pictures: IMFVideoSampleAllocatorEx,
    video: u32,
    sound: Option<u32>,
    fps: u32,
}

impl Mp4 {
    /// Everything that is drawn on `canvas` can be added later.
    pub fn create(gpu: &Gpu, canvas: &Canvas, path: &Path, fps: u32, sound: bool) -> Result<Mp4> {
        // Some computers have no video encoder in the graphics card, or a broken one.
        Mp4::create_with(gpu, canvas, path, fps, sound, true)
            .or_else(|_| Mp4::create_with(gpu, canvas, path, fps, sound, false))
    }

    pub fn create_with(
        gpu: &Gpu,
        canvas: &Canvas,
        path: &Path,
        fps: u32,
        sound: bool,
        hardware: bool,
    ) -> Result<Mp4> {
        unsafe {
            let (mut token, mut manager) = (0, None);
            MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
            let manager = manager.expect("creating it worked");
            manager.ResetDevice(&gpu.device, token)?;

            let settings = attributes(3)?;
            settings.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4)?;
            if hardware {
                settings.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
                settings.SetUnknown(&MF_SINK_WRITER_D3D_MANAGER, &manager)?;
            }
            let writer = MFCreateSinkWriterFromURL(&HSTRING::from(path), None, &settings)?;

            let size = canvas.size();
            let encoded = video_type(&MFVideoFormat_H264, size, fps)?;
            encoded.SetUINT32(&MF_MT_AVG_BITRATE, bits_per_second(size, fps))?;
            encoded.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
            let video = writer.AddStream(&encoded)?;
            let raw = video_type(&MFVideoFormat_NV12, size, fps)?;
            let tuning = attributes(4)?;
            // Pictures that stand still take almost no space this way.
            let mode = eAVEncCommonRateControlMode_PeakConstrainedVBR.0 as u32;
            tuning.SetUINT32(&CODECAPI_AVEncCommonRateControlMode, mode)?;
            let average = bits_per_second(size, fps);
            tuning.SetUINT32(&CODECAPI_AVEncCommonMeanBitRate, average)?;
            tuning.SetUINT32(&CODECAPI_AVEncCommonMaxBitRate, average * 2)?;
            // A whole picture every two seconds, so that players can jump around quickly.
            tuning.SetUINT32(&CODECAPI_AVEncMPVGOPSize, fps * 2)?;
            writer.SetInputMediaType(video, &raw, &tuning)?;

            let sound = if sound {
                let stream = writer.AddStream(&sound_type(&MFAudioFormat_AAC, 24_000)?)?;
                let raw = sound_type(&MFAudioFormat_PCM, RATE * 4)?;
                raw.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
                writer.SetInputMediaType(stream, &raw, None)?;
                Some(stream)
            } else {
                None
            };

            let mut pictures = std::ptr::null_mut();
            MFCreateVideoSampleAllocatorEx(&IMFVideoSampleAllocatorEx::IID, &mut pictures)?;
            let pictures = IMFVideoSampleAllocatorEx::from_raw(pictures);
            pictures.SetDirectXManager(&manager)?;
            let settings = attributes(1)?;
            settings.SetUINT32(&MF_SA_D3D11_BINDFLAGS, D3D11_BIND_RENDER_TARGET.0 as u32)?;
            pictures.InitializeSampleAllocatorEx(2, 20, &settings, &raw)?;

            writer.BeginWriting()?;
            Ok(Mp4 {
                writer,
                converter: Converter::new(gpu, canvas, fps)?,
                pictures,
                video,
                sound,
                fps,
            })
        }
    }

    /// Adds what is on the canvas now, as the picture with this number.
    pub fn add_picture(&mut self, number: i64) -> Result<()> {
        unsafe {
            let mut tries = 0;
            let sample = loop {
                match self.pictures.AllocateSample() {
                    // The encoder is still busy with all of them.
                    Err(error) if error.code() == MF_E_SAMPLEALLOCATOR_EMPTY && tries < 2000 => {
                        tries += 1;
                        std::thread::sleep(Duration::from_millis(1));
                    }
                    result => break result?,
                }
            };
            let buffer = sample.GetBufferByIndex(0)?;
            let access: IMFDXGIBuffer = buffer.cast()?;
            let mut texture = std::ptr::null_mut();
            access.GetResource(&ID3D11Texture2D::IID, &mut texture)?;
            let texture = ID3D11Texture2D::from_raw(texture);
            self.converter.convert_to(&texture)?;
            buffer.SetCurrentLength(buffer.cast::<IMF2DBuffer>()?.GetContiguousLength()?)?;

            let time = |number: i64| number * SECOND / self.fps as i64;
            sample.SetSampleTime(time(number))?;
            sample.SetSampleDuration(time(number + 1) - time(number))?;
            self.writer.WriteSample(self.video, &sample)
        }
    }

    /// Adds sound that begins at a position, in samples since the start.
    pub fn add_sound(&mut self, from: i64, sound: &[Sample]) -> Result<()> {
        let Some(stream) = self.sound.filter(|_| !sound.is_empty()) else {
            return Ok(());
        };
        let bytes: Vec<u8> = sound
            .iter()
            .flatten()
            .flat_map(|sample| ((sample.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes())
            .collect();
        unsafe {
            let buffer = MFCreateMemoryBuffer(bytes.len() as u32)?;
            let mut target = std::ptr::null_mut();
            buffer.Lock(&mut target, None, None)?;
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), target, bytes.len());
            buffer.Unlock()?;
            buffer.SetCurrentLength(bytes.len() as u32)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            let time = |position: i64| position * SECOND / RATE as i64;
            sample.SetSampleTime(time(from))?;
            sample.SetSampleDuration(time(from + sound.len() as i64) - time(from))?;
            self.writer.WriteSample(stream, &sample)
        }
    }

    /// Without this, the file cannot be played.
    pub fn finish(self) -> Result<()> {
        unsafe { self.writer.Finalize() }
    }
}

/// Enough to keep small text sharp.
fn bits_per_second([width, height]: [u32; 2], fps: u32) -> u32 {
    let pixels = width as f64 * height as f64;
    // Twice as many pictures per second do not need twice the space.
    let smooth = (fps as f64 / 30.0).sqrt();
    (pixels * 4.0 * smooth).clamp(2e6, 6e7) as u32
}

fn video_type(format: &GUID, [width, height]: [u32; 2], fps: u32) -> Result<IMFMediaType> {
    let pair = |a: u32, b: u32| (a as u64) << 32 | b as u64;
    unsafe {
        let kind = MFCreateMediaType()?;
        kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        kind.SetGUID(&MF_MT_SUBTYPE, format)?;
        kind.SetUINT64(&MF_MT_FRAME_SIZE, pair(width, height))?;
        kind.SetUINT64(&MF_MT_FRAME_RATE, pair(fps, 1))?;
        kind.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
        kind.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        // Tells players which colors are meant. Must fit to what `Converter` does.
        kind.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
        kind.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
        kind.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
        kind.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
        Ok(kind)
    }
}

fn sound_type(format: &GUID, bytes_per_second: u32) -> Result<IMFMediaType> {
    unsafe {
        let kind = MFCreateMediaType()?;
        kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        kind.SetGUID(&MF_MT_SUBTYPE, format)?;
        kind.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        kind.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE)?;
        kind.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
        kind.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bytes_per_second)?;
        Ok(kind)
    }
}

/// Turns the colors of the screen into the kind that video uses.
struct Converter {
    gpu: Gpu,
    device: ID3D11VideoDevice,
    context: ID3D11VideoContext1,
    settings: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
    from: ID3D11VideoProcessorInputView,
}

impl Converter {
    fn new(gpu: &Gpu, canvas: &Canvas, fps: u32) -> Result<Converter> {
        let [width, height] = canvas.size();
        let rate = DXGI_RATIONAL {
            Numerator: fps,
            Denominator: 1,
        };
        let content = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: rate,
            InputWidth: width,
            InputHeight: height,
            OutputFrameRate: rate,
            OutputWidth: width,
            OutputHeight: height,
            Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
        };
        let _lock = gpu.lock();
        unsafe {
            let device: ID3D11VideoDevice = gpu.device.cast()?;
            let context: ID3D11VideoContext1 = gpu.context.cast()?;
            let settings = device.CreateVideoProcessorEnumerator(&content)?;
            let processor = device.CreateVideoProcessor(&settings, 0)?;
            let screen = DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709;
            context.VideoProcessorSetStreamColorSpace1(&processor, 0, screen);
            let video = DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709;
            context.VideoProcessorSetOutputColorSpace1(&processor, video);
            // Drivers would like to make it "nicer".
            context.VideoProcessorSetStreamAutoProcessingMode(&processor, 0, false);

            let view = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                ..Default::default()
            };
            let mut from = None;
            let canvas = canvas.texture();
            device.CreateVideoProcessorInputView(canvas, &settings, &view, Some(&mut from))?;
            Ok(Converter {
                gpu: gpu.clone(),
                device,
                context,
                settings,
                processor,
                from: from.expect("creating it worked"),
            })
        }
    }

    fn convert_to(&self, texture: &ID3D11Texture2D) -> Result<()> {
        let view = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
            ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
            ..Default::default()
        };
        let _lock = self.gpu.lock();
        unsafe {
            let (device, settings) = (&self.device, &self.settings);
            let mut to = None;
            device.CreateVideoProcessorOutputView(texture, settings, &view, Some(&mut to))?;
            let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: ManuallyDrop::new(Some(self.from.clone())),
                ..Default::default()
            };
            let streams = std::slice::from_ref(&stream);
            let result = self
                .context
                .VideoProcessorBlt(&self.processor, to.as_ref(), 0, streams);
            ManuallyDrop::drop(&mut stream.pInputSurface);
            result
        }
    }
}
