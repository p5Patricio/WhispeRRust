use std::collections::HashSet;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat};

use crate::{
    error::{AudioError, Result},
    ring::{DropOldestRingBuffer, SampleFrame},
};

/// Active `cpal` capture handle plus negotiated stream parameters.
pub(crate) struct CaptureStream {
    pub _stream: cpal::Stream,
    pub sample_rate: u32,
    pub channels: usize,
}

/// Opens and starts a `cpal` input stream pushing frames into a bounded ring buffer.
pub(crate) fn open_input_stream(
    device_name: Option<&str>,
    ring_buffer_ms: u32,
    dropped_samples: Arc<AtomicU64>,
    stream_errors: Arc<AtomicU64>,
) -> Result<(CaptureStream, Arc<DropOldestRingBuffer>)> {
    let host = cpal::default_host();
    let device = select_input_device(&host, device_name)?;
    let supported = device
        .default_input_config()
        .map_err(|e| AudioError::DefaultConfig(e.to_string()))?;

    let sample_format = supported.sample_format();
    let stream_config: cpal::StreamConfig = supported.into();
    let sample_rate = stream_config.sample_rate.0;
    let channels = usize::from(stream_config.channels).max(1);

    let capacity_frames =
        ((u64::from(sample_rate) * u64::from(ring_buffer_ms.max(1))) / 1000).max(64) as usize;
    let ring = Arc::new(DropOldestRingBuffer::new(capacity_frames, dropped_samples));

    let stream = match sample_format {
        SampleFormat::F32 => {
            build_typed_stream::<f32>(&device, &stream_config, channels, &ring, stream_errors)?
        }
        SampleFormat::I16 => {
            build_typed_stream::<i16>(&device, &stream_config, channels, &ring, stream_errors)?
        }
        SampleFormat::U16 => {
            build_typed_stream::<u16>(&device, &stream_config, channels, &ring, stream_errors)?
        }
        SampleFormat::I32 => {
            build_typed_stream::<i32>(&device, &stream_config, channels, &ring, stream_errors)?
        }
        SampleFormat::U32 => {
            build_typed_stream::<u32>(&device, &stream_config, channels, &ring, stream_errors)?
        }
        SampleFormat::I8 => {
            build_typed_stream::<i8>(&device, &stream_config, channels, &ring, stream_errors)?
        }
        SampleFormat::U8 => {
            build_typed_stream::<u8>(&device, &stream_config, channels, &ring, stream_errors)?
        }
        SampleFormat::F64 => {
            build_typed_stream::<f64>(&device, &stream_config, channels, &ring, stream_errors)?
        }
        other => {
            return Err(AudioError::UnsupportedSampleFormat(format!("{other:?}")));
        }
    };

    stream
        .play()
        .map_err(|e| AudioError::StreamPlay(e.to_string()))?;

    Ok((
        CaptureStream {
            _stream: stream,
            sample_rate,
            channels,
        },
        ring,
    ))
}

fn select_input_device(host: &cpal::Host, device_name: Option<&str>) -> Result<cpal::Device> {
    if let Some(needle) = device_name.map(str::trim).filter(|s| !s.is_empty()) {
        let needle_lower = needle.to_lowercase();
        let devices = host
            .input_devices()
            .map_err(|e| AudioError::StreamBuild(e.to_string()))?;
        for dev in devices {
            if let Ok(name) = dev.name() {
                if name.to_lowercase().contains(&needle_lower) {
                    return Ok(dev);
                }
            }
        }
        return Err(AudioError::DeviceNotFound(needle.to_string()));
    }

    host.default_input_device().ok_or(AudioError::NoInputDevice)
}

/// Trims, drops empty entries, and deduplicates audio device names while preserving first-seen order.
pub fn deduplicate_device_names<I, S>(names: I) -> Vec<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for raw in names {
        let trimmed = raw.as_ref().trim();
        if trimmed.is_empty() {
            continue;
        }
        let owned = trimmed.to_string();
        if seen.insert(owned.clone()) {
            result.push(owned);
        }
    }
    result
}

/// Lists available audio input device names from the default `cpal` host.
pub fn list_input_devices() -> Result<Vec<String>> {
    let host = cpal::default_host();
    let devices = host
        .input_devices()
        .map_err(|e| AudioError::StreamBuild(e.to_string()))?;
    let names = devices.filter_map(|dev| dev.name().ok());
    Ok(deduplicate_device_names(names))
}

fn build_typed_stream<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    channels: usize,
    ring: &Arc<DropOldestRingBuffer>,
    stream_errors: Arc<AtomicU64>,
) -> Result<cpal::Stream>
where
    T: Sample + cpal::SizedSample,
    f32: FromSample<T>,
{
    let ring_cb = Arc::clone(ring);
    device
        .build_input_stream(
            config,
            move |data: &[T], _: &cpal::InputCallbackInfo| {
                // O(1) real-time callback: no heap allocations, no locks, no blocking, no logging.
                for slice in data.chunks_exact(channels) {
                    let frame = SampleFrame::from_cpal_slice(slice);
                    ring_cb.push_frame(frame);
                }
            },
            move |_err| {
                stream_errors.fetch_add(1, Ordering::Relaxed);
            },
            None,
        )
        .map_err(|e| AudioError::StreamBuild(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::deduplicate_device_names;

    #[test]
    fn deduplicate_device_names_preserves_order_trims_and_skips_blank() {
        let input = [
            "  Microphone (Realtek)  ",
            "",
            "   ",
            "Headset Mic",
            "Microphone (Realtek)",
            "USB Condenser",
            "  Headset Mic ",
        ];
        assert_eq!(
            deduplicate_device_names(input),
            vec![
                "Microphone (Realtek)".to_string(),
                "Headset Mic".to_string(),
                "USB Condenser".to_string(),
            ]
        );
    }
}
