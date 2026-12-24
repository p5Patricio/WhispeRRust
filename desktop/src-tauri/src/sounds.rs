//! Synthesized WAV notification cues played on dedicated non-blocking `"wk-sounds-*"` worker threads.

use std::sync::Mutex;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crossbeam_channel::{bounded, Sender};

use crate::injection::UtteranceGate;
use crate::state::{EngineStatus, RecordingEvent};

/// Maximum number of queued sound cues allowed before new requests are dropped.
pub const MAX_PENDING_SOUNDS: usize = 4;

/// Number of concurrent playback worker threads so rapid cues can overlap naturally.
pub const VOICES: usize = 3;

/// Logical notification sound cues triggered by application events.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundCue {
    Start,
    Stop,
    Ready,
    Done,
    Error,
}

const START_WAV: &[u8] = include_bytes!("../sounds/start.wav");
const STOP_WAV: &[u8] = include_bytes!("../sounds/stop.wav");
const READY_WAV: &[u8] = include_bytes!("../sounds/ready.wav");
const DONE_WAV: &[u8] = include_bytes!("../sounds/done.wav");
const ERROR_WAV: &[u8] = include_bytes!("../sounds/error.wav");

/// Returns the embedded WAV bytes for a given [`SoundCue`].
pub fn wav_for(cue: SoundCue) -> &'static [u8] {
    match cue {
        SoundCue::Start => START_WAV,
        SoundCue::Stop => STOP_WAV,
        SoundCue::Ready => READY_WAV,
        SoundCue::Done => DONE_WAV,
        SoundCue::Error => ERROR_WAV,
    }
}

/// Parsed PCM WAV format metadata and borrowed sample bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParsedWav<'a> {
    pub channels: u16,
    pub sample_rate: u32,
    pub bits_per_sample: u16,
    pub pcm_data: &'a [u8],
}

impl ParsedWav<'_> {
    /// Returns the playback duration of the PCM payload, rounded up to the next millisecond.
    pub fn duration(&self) -> Duration {
        let bytes_per_sec = u128::from(self.sample_rate)
            * u128::from(self.channels)
            * u128::from(self.bits_per_sample / 8);
        let millis = ((self.pcm_data.len() as u128) * 1000).div_ceil(bytes_per_sec);
        Duration::from_millis(u64::try_from(millis).unwrap_or(u64::MAX))
    }
}

/// Errors produced when parsing a RIFF/WAVE buffer.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WavError {
    #[error("WAV data is truncated")]
    Truncated,
    #[error("invalid RIFF/WAVE header")]
    InvalidHeader,
    #[error("unsupported WAV audio format tag: {0}")]
    UnsupportedFormat(u16),
    #[error("invalid WAV format parameters")]
    InvalidFormat,
    #[error("missing fmt chunk")]
    MissingFmtChunk,
    #[error("missing data chunk")]
    MissingDataChunk,
}

/// Parses an uncompressed PCM RIFF/WAVE buffer by walking its chunks without panicking.
pub fn parse_wav(bytes: &[u8]) -> Result<ParsedWav<'_>, WavError> {
    if bytes.len() < 12 {
        return Err(WavError::InvalidHeader);
    }
    if &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(WavError::InvalidHeader);
    }

    let riff_size = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
    if riff_size < 4 {
        return Err(WavError::InvalidHeader);
    }
    let declared_end = 8usize
        .checked_add(riff_size as usize)
        .ok_or(WavError::Truncated)?;
    if declared_end > bytes.len() {
        return Err(WavError::Truncated);
    }

    let mut fmt: Option<(u16, u32, u16)> = None;
    let mut pcm_data: Option<&[u8]> = None;
    let mut offset = 12usize;

    while offset < declared_end {
        if declared_end - offset < 8 {
            return Err(WavError::Truncated);
        }
        let chunk_id = &bytes[offset..offset + 4];
        let chunk_size = u32::from_le_bytes([
            bytes[offset + 4],
            bytes[offset + 5],
            bytes[offset + 6],
            bytes[offset + 7],
        ]);
        let data_start = offset + 8;
        let data_end = data_start
            .checked_add(chunk_size as usize)
            .ok_or(WavError::Truncated)?;
        if data_end > declared_end {
            return Err(WavError::Truncated);
        }
        let chunk_data = &bytes[data_start..data_end];

        match chunk_id {
            b"fmt " => {
                if chunk_data.len() < 16 {
                    return Err(WavError::InvalidFormat);
                }
                let audio_format = u16::from_le_bytes([chunk_data[0], chunk_data[1]]);
                if audio_format != 1 {
                    return Err(WavError::UnsupportedFormat(audio_format));
                }
                let channels = u16::from_le_bytes([chunk_data[2], chunk_data[3]]);
                let sample_rate = u32::from_le_bytes([
                    chunk_data[4],
                    chunk_data[5],
                    chunk_data[6],
                    chunk_data[7],
                ]);
                let bits_per_sample = u16::from_le_bytes([chunk_data[14], chunk_data[15]]);

                if channels == 0
                    || sample_rate == 0
                    || bits_per_sample == 0
                    || !bits_per_sample.is_multiple_of(8)
                {
                    return Err(WavError::InvalidFormat);
                }
                let block_align = channels
                    .checked_mul(bits_per_sample / 8)
                    .ok_or(WavError::InvalidFormat)?;
                sample_rate
                    .checked_mul(u32::from(block_align))
                    .ok_or(WavError::InvalidFormat)?;

                fmt = Some((channels, sample_rate, bits_per_sample));
            }
            b"data" => {
                pcm_data = Some(chunk_data);
            }
            _ => {}
        }

        // RIFF chunks are padded to 2-byte boundaries when their payload size is odd.
        offset = data_end
            .checked_add((chunk_size as usize) & 1)
            .ok_or(WavError::Truncated)?
            .min(declared_end);
    }

    let (channels, sample_rate, bits_per_sample) = fmt.ok_or(WavError::MissingFmtChunk)?;
    let pcm_data = pcm_data.ok_or(WavError::MissingDataChunk)?;

    let frame_bytes = usize::from(channels) * usize::from(bits_per_sample / 8);
    if pcm_data.is_empty()
        || !pcm_data.len().is_multiple_of(frame_bytes)
        || u32::try_from(pcm_data.len()).is_err()
    {
        return Err(WavError::InvalidFormat);
    }

    Ok(ParsedWav {
        channels,
        sample_rate,
        bits_per_sample,
        pcm_data,
    })
}

/// Platform audio cue output abstraction. Implementations block until playback completes.
pub trait CueOutput: Send + 'static {
    fn play(&mut self, cue: SoundCue);
}

/// Windows notification cue output using WinMM `waveOut*` APIs with `CALLBACK_EVENT`.
///
/// Opens a fresh `WAVE_MAPPER` handle per cue so playback automatically follows default output
/// device changes and overlapping cues are mixed by Windows.
#[cfg(windows)]
#[derive(Default)]
pub struct WaveOutput;

#[cfg(windows)]
impl CueOutput for WaveOutput {
    fn play(&mut self, cue: SoundCue) {
        if let Err(err) = win_wave::play_wav_bytes(wav_for(cue)) {
            eprintln!("[whisperkey] failed to play notification sound ({cue:?}): {err}");
        }
    }
}

#[cfg(windows)]
mod win_wave {
    use std::marker::PhantomData;
    use std::mem::size_of;
    use std::ptr::addr_of;
    use std::time::{Duration, Instant};

    use windows::core::{PCWSTR, PSTR};
    use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
    use windows::Win32::Media::Audio::{
        waveOutClose, waveOutOpen, waveOutPrepareHeader, waveOutReset, waveOutUnprepareHeader,
        waveOutWrite, CALLBACK_EVENT, HWAVEOUT, WAVEFORMATEX, WAVEHDR, WAVERR_STILLPLAYING,
        WAVE_FORMAT_PCM, WAVE_MAPPER, WHDR_DONE,
    };
    use windows::Win32::Media::MMSYSERR_NOERROR;
    use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

    use super::parse_wav;

    struct EventGuard {
        handle: HANDLE,
    }

    impl EventGuard {
        fn new() -> Result<Self, String> {
            // SAFETY: Creating an unnamed auto-reset event with default security attributes.
            let handle = unsafe { CreateEventW(None, false, false, PCWSTR::null()) }
                .map_err(|err| format!("CreateEventW failed: {err}"))?;
            Ok(Self { handle })
        }
    }

    impl Drop for EventGuard {
        fn drop(&mut self) {
            if !self.handle.is_invalid() {
                // SAFETY: `self.handle` is an owned event handle created by `CreateEventW`,
                // and `WaveOutGuard` is declared after `EventGuard` so it closes before this drops.
                unsafe {
                    let _ = CloseHandle(self.handle);
                }
            }
        }
    }

    struct WaveOutGuard {
        hwo: Option<HWAVEOUT>,
    }

    impl WaveOutGuard {
        fn open(format: &WAVEFORMATEX, event: &EventGuard) -> Result<Self, String> {
            let mut hwo = HWAVEOUT::default();
            // SAFETY: `hwo` and `format` are valid pointers for the duration of `waveOutOpen`,
            // and `event.handle` stays alive until after `waveOutClose` due to declaration order.
            let res = unsafe {
                waveOutOpen(
                    Some(&mut hwo),
                    WAVE_MAPPER,
                    format,
                    Some(event.handle.0 as usize),
                    None,
                    CALLBACK_EVENT,
                )
            };
            if res != MMSYSERR_NOERROR {
                return Err(format!("waveOutOpen failed with MMRESULT {res}"));
            }
            if hwo.is_invalid() {
                return Err("waveOutOpen returned an invalid handle".to_string());
            }
            Ok(Self { hwo: Some(hwo) })
        }

        fn handle(&self) -> HWAVEOUT {
            self.hwo.expect("waveOut handle already closed")
        }

        fn close(mut self) -> Result<(), String> {
            let Some(hwo) = self.hwo.take() else {
                return Ok(());
            };
            // SAFETY: All prepared headers have been unprepared before `close` is called.
            let res = unsafe { waveOutClose(hwo) };
            if res != MMSYSERR_NOERROR {
                return Err(format!("waveOutClose failed with MMRESULT {res}"));
            }
            Ok(())
        }
    }

    impl Drop for WaveOutGuard {
        fn drop(&mut self) {
            if let Some(hwo) = self.hwo.take() {
                // SAFETY: `PreparedHeaderGuard` is declared after `WaveOutGuard` and drops first,
                // so no header remains prepared when closing on an error path.
                unsafe {
                    let _ = waveOutClose(hwo);
                }
            }
        }
    }

    struct PreparedHeaderGuard<'a> {
        hwo: HWAVEOUT,
        hdr: Option<*mut WAVEHDR>,
        needs_reset: bool,
        _pcm: PhantomData<&'a [u8]>,
    }

    impl<'a> PreparedHeaderGuard<'a> {
        fn prepare(hwo: HWAVEOUT, pcm: &'a [u8]) -> Result<Self, String> {
            let len = u32::try_from(pcm.len()).map_err(|_| "PCM buffer exceeds u32".to_string())?;
            let header = WAVEHDR {
                // SAFETY: `waveOutPrepareHeader` and `waveOutWrite` only read from `lpData` during
                // playback and never write through it. `PhantomData<&'a [u8]>` guarantees `pcm`
                // stays alive until this guard is unprepared and dropped.
                lpData: PSTR(pcm.as_ptr().cast_mut()),
                dwBufferLength: len,
                ..WAVEHDR::default()
            };
            // Heap-allocate so the `WAVEHDR` address remains stable until `waveOutUnprepareHeader`.
            let hdr = Box::into_raw(Box::new(header));

            // SAFETY: `hwo` is a live output handle and `hdr` points to a valid, unmoved `WAVEHDR`.
            let res = unsafe { waveOutPrepareHeader(hwo, hdr, size_of::<WAVEHDR>() as u32) };
            if res != MMSYSERR_NOERROR {
                // SAFETY: `waveOutPrepareHeader` failed so WinMM does not retain `hdr`.
                unsafe {
                    drop(Box::from_raw(hdr));
                }
                return Err(format!("waveOutPrepareHeader failed with MMRESULT {res}"));
            }

            Ok(Self {
                hwo,
                hdr: Some(hdr),
                needs_reset: false,
                _pcm: PhantomData,
            })
        }

        fn write(&mut self) -> Result<(), String> {
            let hdr = self.hdr.expect("WAVEHDR already unprepared");
            // SAFETY: `hdr` is prepared on `self.hwo`, and no Rust reference to `*hdr` exists.
            let res = unsafe { waveOutWrite(self.hwo, hdr, size_of::<WAVEHDR>() as u32) };
            if res != MMSYSERR_NOERROR {
                return Err(format!("waveOutWrite failed with MMRESULT {res}"));
            }
            self.needs_reset = true;
            Ok(())
        }

        fn is_done(&self) -> bool {
            let hdr = self.hdr.expect("WAVEHDR already unprepared");
            // SAFETY: `WAVEHDR` is `#[repr(C, packed(1))]`, so `addr_of!` + `read_unaligned`
            // avoids creating an unaligned reference while WinMM updates `dwFlags`.
            let flags = unsafe { addr_of!((*hdr).dwFlags).read_unaligned() };
            (flags & WHDR_DONE) != 0
        }

        fn mark_done(&mut self) {
            self.needs_reset = false;
        }

        fn cleanup(&mut self) -> Result<(), String> {
            let Some(hdr) = self.hdr.take() else {
                return Ok(());
            };

            let mut first_err: Option<String> = None;
            if self.needs_reset {
                // SAFETY: `self.hwo` is still open; resetting stops playback and marks buffers done.
                let reset_res = unsafe { waveOutReset(self.hwo) };
                if reset_res != MMSYSERR_NOERROR {
                    first_err = Some(format!("waveOutReset failed with MMRESULT {reset_res}"));
                }
                self.needs_reset = false;
            }

            // SAFETY: `hdr` was prepared on `self.hwo` and must be unprepared before freeing.
            let unprepare_res =
                unsafe { waveOutUnprepareHeader(self.hwo, hdr, size_of::<WAVEHDR>() as u32) };
            if unprepare_res == WAVERR_STILLPLAYING {
                let err = "waveOutUnprepareHeader returned WAVERR_STILLPLAYING".to_string();
                return Err(first_err.map_or(err.clone(), |prev| format!("{prev}; {err}")));
            }
            // SAFETY: WinMM no longer holds `hdr` once `waveOutUnprepareHeader` stops reporting
            // `WAVERR_STILLPLAYING`.
            unsafe {
                drop(Box::from_raw(hdr));
            }
            if unprepare_res != MMSYSERR_NOERROR {
                let err = format!("waveOutUnprepareHeader failed with MMRESULT {unprepare_res}");
                return Err(first_err.map_or(err.clone(), |prev| format!("{prev}; {err}")));
            }

            if let Some(err) = first_err {
                return Err(err);
            }
            Ok(())
        }

        fn unprepare(mut self) -> Result<(), String> {
            self.cleanup()
        }
    }

    impl Drop for PreparedHeaderGuard<'_> {
        fn drop(&mut self) {
            let _ = self.cleanup();
        }
    }

    pub(super) fn play_wav_bytes(bytes: &'static [u8]) -> Result<(), String> {
        let wav = parse_wav(bytes).map_err(|err| format!("failed to parse WAV: {err}"))?;
        let block_align = wav.channels * (wav.bits_per_sample / 8);
        let avg_bytes_per_sec = wav.sample_rate * u32::from(block_align);
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: wav.channels,
            nSamplesPerSec: wav.sample_rate,
            nAvgBytesPerSec: avg_bytes_per_sec,
            nBlockAlign: block_align,
            wBitsPerSample: wav.bits_per_sample,
            cbSize: 0,
        };

        // Guard declaration order ensures teardown happens in reverse:
        // PreparedHeaderGuard (reset + unprepare) -> WaveOutGuard (close) -> EventGuard (CloseHandle).
        let event = EventGuard::new()?;
        let wave_out = WaveOutGuard::open(&format, &event)?;
        let mut prepared = PreparedHeaderGuard::prepare(wave_out.handle(), wav.pcm_data)?;
        prepared.write()?;

        let timeout = wav.duration() + Duration::from_secs(2);
        let deadline = Instant::now() + timeout;

        loop {
            if prepared.is_done() {
                prepared.mark_done();
                break;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(format!("playback timed out after {timeout:?}"));
            }
            let wait_ms = u32::try_from(remaining.as_millis())
                .unwrap_or(u32::MAX)
                .max(1);
            // SAFETY: `event.handle` is a valid owned auto-reset event handle.
            let wait_res = unsafe { WaitForSingleObject(event.handle, wait_ms) };
            if wait_res == WAIT_OBJECT_0 {
                // `WOM_OPEN` can signal the event before playback finishes; re-check `WHDR_DONE`.
                continue;
            }
            if wait_res == WAIT_TIMEOUT {
                if prepared.is_done() {
                    prepared.mark_done();
                    break;
                }
                return Err(format!("playback timed out after {timeout:?}"));
            }
            return Err(format!("WaitForSingleObject returned {}", wait_res.0));
        }

        prepared.unprepare()?;
        wave_out.close()?;
        Ok(())
    }
}

/// No-op cue output for non-Windows targets.
#[cfg(not(windows))]
#[derive(Default)]
pub struct NoopOutput;

#[cfg(not(windows))]
impl CueOutput for NoopOutput {
    fn play(&mut self, _cue: SoundCue) {}
}

/// Non-blocking sound player backed by a pool of `"wk-sounds-*"` worker threads.
///
/// Note: `audio.notification_sounds` is read from the managed configuration at startup;
/// changing it requires restarting the application (matching hotkey configuration).
pub struct SoundPlayer {
    enabled: bool,
    tx: Option<Sender<SoundCue>>,
    handles: Mutex<Vec<JoinHandle<()>>>,
}

impl SoundPlayer {
    /// Creates a [`SoundPlayer`] using [`VOICES`] instances of the platform's native output.
    pub fn new(enabled: bool) -> Self {
        #[cfg(windows)]
        {
            let outputs = (0..VOICES).map(|_| WaveOutput).collect();
            Self::with_outputs(enabled, outputs)
        }
        #[cfg(not(windows))]
        {
            let outputs = (0..VOICES).map(|_| NoopOutput).collect();
            Self::with_outputs(enabled, outputs)
        }
    }

    /// Creates a [`SoundPlayer`] backed by one worker thread per provided [`CueOutput`].
    pub fn with_outputs<O: CueOutput>(enabled: bool, outputs: Vec<O>) -> Self {
        if !enabled || outputs.is_empty() {
            return Self {
                enabled,
                tx: None,
                handles: Mutex::new(Vec::new()),
            };
        }

        let (tx, rx) = bounded::<SoundCue>(MAX_PENDING_SOUNDS);
        let mut handles = Vec::with_capacity(outputs.len());
        for (idx, mut output) in outputs.into_iter().enumerate() {
            let worker_rx = rx.clone();
            let handle = thread::Builder::new()
                .name(format!("wk-sounds-{idx}"))
                .spawn(move || {
                    while let Ok(cue) = worker_rx.recv() {
                        output.play(cue);
                    }
                })
                .expect("failed to spawn sounds worker thread");
            handles.push(handle);
        }
        drop(rx);

        Self {
            enabled: true,
            tx: Some(tx),
            handles: Mutex::new(handles),
        }
    }

    /// Returns whether notification sounds are enabled.
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Attempts to enqueue a [`SoundCue`] without blocking. Returns `false` if disabled or full.
    pub fn try_play(&self, cue: SoundCue) -> bool {
        let Some(tx) = &self.tx else {
            return false;
        };
        tx.try_send(cue).is_ok()
    }

    /// Enqueues a [`SoundCue`] without blocking, dropping it if disabled or if the queue is full.
    pub fn play(&self, cue: SoundCue) {
        let _ = self.try_play(cue);
    }
}

impl Drop for SoundPlayer {
    fn drop(&mut self) {
        drop(self.tx.take());
        if let Ok(mut guard) = self.handles.lock() {
            for handle in guard.drain(..) {
                let _ = handle.join();
            }
        }
    }
}

/// Maps engine, recording, injection, and error events to notification sounds with transition gating.
pub struct SoundController {
    player: SoundPlayer,
    last_status: Mutex<Option<String>>,
}

impl SoundController {
    /// Creates a [`SoundController`] using the platform's native audio outputs.
    pub fn new(enabled: bool) -> Self {
        Self {
            player: SoundPlayer::new(enabled),
            last_status: Mutex::new(None),
        }
    }

    /// Creates a [`SoundController`] backed by custom [`CueOutput`] workers.
    pub fn with_outputs<O: CueOutput>(enabled: bool, outputs: Vec<O>) -> Self {
        Self {
            player: SoundPlayer::with_outputs(enabled, outputs),
            last_status: Mutex::new(None),
        }
    }

    /// Returns whether notification sounds are enabled.
    pub fn is_enabled(&self) -> bool {
        self.player.is_enabled()
    }

    /// Plays `Ready` or `Error` only when `status.state` transitions into `"ready"` or `"error"`.
    pub fn on_status(&self, status: &EngineStatus) {
        let changed = {
            let mut guard = self
                .last_status
                .lock()
                .expect("sound controller status mutex poisoned");
            if guard.as_deref() == Some(status.state.as_str()) {
                false
            } else {
                *guard = Some(status.state.clone());
                true
            }
        };
        if !changed {
            return;
        }
        match status.state.as_str() {
            "ready" => self.player.play(SoundCue::Ready),
            "error" => self.player.play(SoundCue::Error),
            _ => {}
        }
    }

    /// Plays `Start` when recording becomes active and `Stop` when recording stops.
    pub fn on_recording(&self, event: RecordingEvent) {
        if event.active {
            self.player.play(SoundCue::Start);
        } else {
            self.player.play(SoundCue::Stop);
        }
    }

    /// Explicit no-op on cancel: Python's `_cancel_recording` plays only `stop`, already emitted on `active = false`.
    pub fn on_recording_cancelled(&self) {}

    /// Plays `Done` when a non-cancelled utterance finishes injection.
    pub fn on_utterance_done(&self) {
        self.player.play(SoundCue::Done);
    }

    /// Plays `Error` when a hotkey rejection or error occurs.
    pub fn on_hotkey_error(&self) {
        self.player.play(SoundCue::Error);
    }

    /// Plays `Error` for a transcription failure belonging to a non-cancelled utterance.
    pub fn on_transcription_error(&self, chunk_id: u64, gate: &UtteranceGate) {
        if !gate.is_cancelled(chunk_id) {
            self.player.play(SoundCue::Error);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Condvar, Mutex};
    use std::time::Duration;

    use crossbeam_channel::{bounded, unbounded};

    use super::*;
    use crate::injection::{
        run_injection_loop_with_callbacks, Clipboard, Clock, InjectionError, PasteKeys,
    };
    use crate::state::TranscriptEvent;

    type CueLog = Arc<(Mutex<Vec<SoundCue>>, Condvar)>;

    #[derive(Clone, Default)]
    struct RecordingOutput {
        inner: CueLog,
    }

    impl RecordingOutput {
        fn snapshot(&self) -> Vec<SoundCue> {
            self.inner.0.lock().unwrap().clone()
        }

        fn wait_for_len(&self, expected: usize) {
            let mut guard = self.inner.0.lock().unwrap();
            while guard.len() < expected {
                let (next, res) = self
                    .inner
                    .1
                    .wait_timeout(guard, Duration::from_secs(2))
                    .unwrap();
                guard = next;
                assert!(!res.timed_out(), "timed out waiting for {expected} cues");
            }
        }
    }

    impl CueOutput for RecordingOutput {
        fn play(&mut self, cue: SoundCue) {
            let mut guard = self.inner.0.lock().unwrap();
            guard.push(cue);
            self.inner.1.notify_all();
        }
    }

    fn status(state: &str) -> EngineStatus {
        EngineStatus {
            state: state.to_string(),
            model: None,
            gpu: None,
            message: None,
            percent: None,
        }
    }

    #[test]
    fn each_trigger_maps_to_exact_cue_sequence() {
        let output = RecordingOutput::default();
        let controller = SoundController::with_outputs(true, vec![output.clone()]);
        let gate = UtteranceGate::new();
        let active_epoch = gate.begin_utterance();
        let active_id = UtteranceGate::encode_chunk_id(active_epoch, 0);

        controller.on_recording(RecordingEvent::started(
            crate::state::RecordingMode::Ptt,
            1,
        ));
        output.wait_for_len(1);
        controller.on_recording(RecordingEvent::stopped());
        output.wait_for_len(2);
        controller.on_status(&status("ready"));
        output.wait_for_len(3);
        controller.on_utterance_done();
        output.wait_for_len(4);
        controller.on_status(&status("error"));
        output.wait_for_len(5);
        controller.on_hotkey_error();
        output.wait_for_len(6);
        controller.on_transcription_error(active_id, &gate);
        output.wait_for_len(7);

        drop(controller);

        assert_eq!(
            output.snapshot(),
            vec![
                SoundCue::Start,
                SoundCue::Stop,
                SoundCue::Ready,
                SoundCue::Done,
                SoundCue::Error, // engine status error
                SoundCue::Error, // hotkey reject/error
                SoundCue::Error, // transcription error
            ]
        );
    }

    #[test]
    fn cancel_plays_only_stop_without_extra_cancel_cue() {
        let output = RecordingOutput::default();
        let controller = SoundController::with_outputs(true, vec![output.clone()]);

        controller.on_recording(RecordingEvent::stopped());
        controller.on_recording_cancelled();
        drop(controller);

        assert_eq!(output.snapshot(), vec![SoundCue::Stop]);
    }

    #[test]
    fn disabled_config_plays_nothing() {
        let output = RecordingOutput::default();
        let controller = SoundController::with_outputs(false, vec![output.clone()]);
        let gate = UtteranceGate::new();
        let active_id = UtteranceGate::encode_chunk_id(gate.begin_utterance(), 0);

        assert!(!controller.is_enabled());
        controller.on_recording(RecordingEvent::started(
            crate::state::RecordingMode::Ptt,
            1,
        ));
        controller.on_recording(RecordingEvent::stopped());
        controller.on_recording_cancelled();
        controller.on_status(&status("ready"));
        controller.on_utterance_done();
        controller.on_status(&status("error"));
        controller.on_hotkey_error();
        controller.on_transcription_error(active_id, &gate);
        drop(controller);

        assert!(output.snapshot().is_empty());
    }

    #[test]
    fn ready_and_error_fire_only_on_transitions() {
        let output = RecordingOutput::default();
        let controller = SoundController::with_outputs(true, vec![output.clone()]);

        controller.on_status(&status("stopped"));
        controller.on_status(&status("loading"));
        controller.on_status(&status("ready"));
        controller.on_status(&status("ready"));
        controller.on_status(&status("ready"));
        controller.on_status(&status("stopped"));
        controller.on_status(&status("loading"));
        controller.on_status(&status("ready"));

        controller.on_status(&status("error"));
        controller.on_status(&status("error"));
        controller.on_status(&status("loading"));
        controller.on_status(&status("error"));
        drop(controller);

        assert_eq!(
            output.snapshot(),
            vec![
                SoundCue::Ready,
                SoundCue::Ready,
                SoundCue::Error,
                SoundCue::Error,
            ]
        );
    }

    #[test]
    fn cancelled_utterance_transcription_error_plays_nothing() {
        let output = RecordingOutput::default();
        let controller = SoundController::with_outputs(true, vec![output.clone()]);
        let gate = UtteranceGate::new();

        let epoch = gate.begin_utterance();
        let chunk_id = UtteranceGate::encode_chunk_id(epoch, 0);
        gate.cancel_current();

        controller.on_transcription_error(chunk_id, &gate);
        drop(controller);

        assert!(output.snapshot().is_empty());
    }

    #[test]
    fn queue_bound_drops_requests_when_more_than_four_pending() {
        struct BlockingFirstOutput {
            enter_tx: crossbeam_channel::Sender<()>,
            release_rx: crossbeam_channel::Receiver<()>,
            cues: Arc<Mutex<Vec<SoundCue>>>,
            first: bool,
        }

        impl CueOutput for BlockingFirstOutput {
            fn play(&mut self, cue: SoundCue) {
                self.cues.lock().unwrap().push(cue);
                if self.first {
                    self.first = false;
                    let _ = self.enter_tx.send(());
                    let _ = self.release_rx.recv();
                }
            }
        }

        let (enter_tx, enter_rx) = bounded(1);
        let (release_tx, release_rx) = bounded(1);
        let cues = Arc::new(Mutex::new(Vec::new()));
        let output = BlockingFirstOutput {
            enter_tx,
            release_rx,
            cues: Arc::clone(&cues),
            first: true,
        };

        let player = SoundPlayer::with_outputs(true, vec![output]);

        // Cue #1 enters the worker and blocks inside `play`.
        assert!(player.try_play(SoundCue::Start));
        enter_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("worker should enter first cue");

        // Up to MAX_PENDING_SOUNDS (4) pending cues fit in the bounded channel.
        assert!(player.try_play(SoundCue::Stop));
        assert!(player.try_play(SoundCue::Done));
        assert!(player.try_play(SoundCue::Error));
        assert!(player.try_play(SoundCue::Start));

        // Additional cues beyond 4 pending are dropped immediately without blocking.
        assert!(!player.try_play(SoundCue::Ready));
        assert!(!player.try_play(SoundCue::Error));

        release_tx.send(()).unwrap();
        drop(player);

        assert_eq!(
            *cues.lock().unwrap(),
            vec![
                SoundCue::Start,
                SoundCue::Stop,
                SoundCue::Done,
                SoundCue::Error,
                SoundCue::Start,
            ]
        );
    }

    #[test]
    fn cancelled_utterance_produces_no_done_sound_during_injection() {
        struct MemClipboard(Option<String>);
        impl Clipboard for MemClipboard {
            fn get_text(&mut self) -> Option<String> {
                self.0.clone()
            }
            fn set_text(&mut self, text: &str) -> Result<(), InjectionError> {
                self.0 = Some(text.to_string());
                Ok(())
            }
        }
        struct NoopPaste;
        impl PasteKeys for NoopPaste {
            fn send_paste(&mut self) -> Result<(), InjectionError> {
                Ok(())
            }
        }
        struct InstantClock(Duration);
        impl Clock for InstantClock {
            fn now_monotonic(&self) -> Duration {
                self.0
            }
            fn sleep(&mut self, d: Duration) {
                self.0 += d;
            }
        }

        let output = RecordingOutput::default();
        let controller = Arc::new(SoundController::with_outputs(true, vec![output.clone()]));
        let gate = UtteranceGate::new();

        let e1 = gate.begin_utterance();
        let id_e1 = UtteranceGate::encode_chunk_id(e1, 0);
        gate.cancel_current();

        let e2 = gate.begin_utterance();
        let id_e2 = UtteranceGate::encode_chunk_id(e2, 0);

        let (tx, rx) = unbounded();
        tx.send(TranscriptEvent {
            id: id_e1,
            text: "cancelled text".to_string(),
            inference_ms: 10,
            is_final: true,
        })
        .unwrap();
        tx.send(TranscriptEvent {
            id: id_e2,
            text: "kept text".to_string(),
            inference_ms: 10,
            is_final: true,
        })
        .unwrap();
        drop(tx);

        let mut clipboard = MemClipboard(Some("keep".to_string()));
        let mut paste = NoopPaste;
        let mut clock = InstantClock(Duration::ZERO);
        let controller_cb = Arc::clone(&controller);

        run_injection_loop_with_callbacks(
            rx,
            &mut clipboard,
            &mut paste,
            &mut clock,
            &gate,
            move |_full_text| {
                controller_cb.on_utterance_done();
            },
        );

        drop(controller);
        assert_eq!(output.snapshot(), vec![SoundCue::Done]);
    }

    #[test]
    fn embedded_wavs_are_48khz_16bit_stereo_and_end_in_silence() {
        let cues = [
            SoundCue::Start,
            SoundCue::Stop,
            SoundCue::Ready,
            SoundCue::Done,
            SoundCue::Error,
        ];
        // 5 ms * 48_000 Hz * 2 channels = 480 i16 samples.
        const TAIL_ZERO_SAMPLES: usize = 5 * 48_000 / 1000 * 2;

        for cue in cues {
            let wav = parse_wav(wav_for(cue))
                .unwrap_or_else(|err| panic!("{cue:?} WAV failed to parse: {err}"));
            assert_eq!(wav.sample_rate, 48_000, "{cue:?}: sample rate");
            assert_eq!(wav.bits_per_sample, 16, "{cue:?}: bit depth");
            assert_eq!(wav.channels, 2, "{cue:?}: channels");

            let samples: Vec<i16> = wav
                .pcm_data
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| i16::from_le_bytes(*pair))
                .collect();
            assert!(
                samples.len() >= TAIL_ZERO_SAMPLES,
                "{cue:?}: expected at least {TAIL_ZERO_SAMPLES} samples, got {}",
                samples.len()
            );
            assert_eq!(&samples[0..2], &[0, 0], "{cue:?}: first frame must be zero");
            assert_eq!(
                &samples[samples.len() - 2..],
                &[0, 0],
                "{cue:?}: last frame must be zero"
            );
            assert!(
                samples[samples.len() - TAIL_ZERO_SAMPLES..]
                    .iter()
                    .all(|&sample| sample == 0),
                "{cue:?}: last 5 ms must be digital silence"
            );
        }
    }

    fn build_wav(fmt_chunk: Option<&[u8]>, data_chunk: Option<&[u8]>) -> Vec<u8> {
        let mut body = Vec::new();
        body.extend_from_slice(b"WAVE");
        if let Some(fmt) = fmt_chunk {
            body.extend_from_slice(b"fmt ");
            body.extend_from_slice(&(fmt.len() as u32).to_le_bytes());
            body.extend_from_slice(fmt);
            if fmt.len() % 2 == 1 {
                body.push(0);
            }
        }
        if let Some(data) = data_chunk {
            body.extend_from_slice(b"data");
            body.extend_from_slice(&(data.len() as u32).to_le_bytes());
            body.extend_from_slice(data);
            if data.len() % 2 == 1 {
                body.push(0);
            }
        }

        let mut out = Vec::with_capacity(8 + body.len());
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(&body);
        out
    }

    #[test]
    fn parse_wav_rejects_malformed_inputs() {
        let valid_fmt = [
            1u8, 0, // PCM
            2, 0, // stereo
            0x80, 0xbb, 0, 0, // 48_000 Hz
            0, 0xee, 2, 0, // byte rate
            4, 0, // block align
            16, 0, // bits per sample
        ];
        let valid_data = [0u8; 4];

        assert!(parse_wav(&[]).is_err(), "empty");
        assert!(parse_wav(b"RIFF\x04\x00\x00\x00").is_err(), "truncated header");
        assert!(
            parse_wav(b"XXXX\x04\x00\x00\x00WAVE").is_err(),
            "bad RIFF magic"
        );
        assert!(
            parse_wav(b"RIFF\x04\x00\x00\x00XXXX").is_err(),
            "bad WAVE magic"
        );
        assert!(
            parse_wav(&build_wav(None, Some(&valid_data))).is_err(),
            "missing fmt chunk"
        );
        assert!(
            parse_wav(&build_wav(Some(&valid_fmt), None)).is_err(),
            "missing data chunk"
        );

        let mut truncated_payload = build_wav(Some(&valid_fmt), Some(&valid_data));
        truncated_payload.pop();
        assert!(parse_wav(&truncated_payload).is_err(), "truncated payload");

        let mut float_fmt = valid_fmt;
        float_fmt[0] = 3; // IEEE float
        assert!(
            parse_wav(&build_wav(Some(&float_fmt), Some(&valid_data))).is_err(),
            "non-PCM format tag"
        );

        let mut zero_channels = valid_fmt;
        zero_channels[2] = 0;
        assert!(
            parse_wav(&build_wav(Some(&zero_channels), Some(&valid_data))).is_err(),
            "zero channels"
        );

        let mut zero_rate = valid_fmt;
        zero_rate[4..8].copy_from_slice(&0u32.to_le_bytes());
        assert!(
            parse_wav(&build_wav(Some(&zero_rate), Some(&valid_data))).is_err(),
            "zero sample rate"
        );

        let mut zero_bits = valid_fmt;
        zero_bits[14..16].copy_from_slice(&0u16.to_le_bytes());
        assert!(
            parse_wav(&build_wav(Some(&zero_bits), Some(&valid_data))).is_err(),
            "zero bits per sample"
        );

        assert!(
            parse_wav(&build_wav(Some(&valid_fmt), Some(&[0u8; 3]))).is_err(),
            "frame-misaligned PCM payload"
        );
    }

    #[test]
    fn multiple_outputs_overlap_without_waiting_for_first_cue() {
        struct Coordinator {
            start_entered_tx: crossbeam_channel::Sender<()>,
            release_start_rx: crossbeam_channel::Receiver<()>,
            stop_entered_tx: crossbeam_channel::Sender<()>,
            cues: Mutex<Vec<SoundCue>>,
        }

        struct CoordinatedOutput(Arc<Coordinator>);

        impl CueOutput for CoordinatedOutput {
            fn play(&mut self, cue: SoundCue) {
                self.0.cues.lock().unwrap().push(cue);
                match cue {
                    SoundCue::Start => {
                        let _ = self.0.start_entered_tx.send(());
                        let _ = self.0.release_start_rx.recv();
                    }
                    SoundCue::Stop => {
                        let _ = self.0.stop_entered_tx.send(());
                    }
                    _ => {}
                }
            }
        }

        let (start_entered_tx, start_entered_rx) = bounded(1);
        let (release_start_tx, release_start_rx) = bounded(1);
        let (stop_entered_tx, stop_entered_rx) = bounded(1);
        let coord = Arc::new(Coordinator {
            start_entered_tx,
            release_start_rx,
            stop_entered_tx,
            cues: Mutex::new(Vec::new()),
        });

        let player = SoundPlayer::with_outputs(
            true,
            vec![
                CoordinatedOutput(Arc::clone(&coord)),
                CoordinatedOutput(Arc::clone(&coord)),
            ],
        );

        assert!(player.try_play(SoundCue::Start));
        start_entered_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("first worker should block on Start");

        assert!(player.try_play(SoundCue::Stop));
        stop_entered_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("second worker should start Stop while Start is still blocked");

        release_start_tx.send(()).unwrap();
        drop(player);

        let recorded = coord.cues.lock().unwrap();
        assert!(recorded.contains(&SoundCue::Start));
        assert!(recorded.contains(&SoundCue::Stop));
        assert_eq!(recorded.len(), 2);
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "plays audio through the real Windows default output device"]
    fn play_all_cues_through_real_wave_output() {
        let mut out = WaveOutput;
        for cue in [
            SoundCue::Start,
            SoundCue::Stop,
            SoundCue::Ready,
            SoundCue::Done,
            SoundCue::Error,
        ] {
            out.play(cue);
        }
    }
}
