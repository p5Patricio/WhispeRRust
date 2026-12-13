use std::{
    f32::consts::TAU,
    sync::{atomic::AtomicU64, Arc},
};

use wk_audio::{
    downmix_to_mono,
    ring::{DropOldestRingBuffer, SampleFrame, MAX_CHANNELS},
    AudioChunk, AudioChunker, AudioConfig, AudioError, ChunkerConfig, LinearResampler, Recorder,
    TARGET_SAMPLE_RATE,
};

fn sine_wave(sample_rate: u32, duration_ms: u32, freq_hz: f32, amplitude: f32) -> Vec<f32> {
    let count = ((u64::from(sample_rate) * u64::from(duration_ms)) / 1000) as usize;
    (0..count)
        .map(|i| {
            let t = i as f32 / sample_rate as f32;
            amplitude * (TAU * freq_hz * t).sin()
        })
        .collect()
}

fn silence(sample_rate: u32, duration_ms: u32) -> Vec<f32> {
    let count = ((u64::from(sample_rate) * u64::from(duration_ms)) / 1000) as usize;
    vec![0.0; count]
}

#[test]
fn silence_only_produces_no_chunks() {
    let mut chunker = AudioChunker::new(ChunkerConfig::default());
    let buf = silence(TARGET_SAMPLE_RATE, 5_000);
    let chunks = chunker.push_samples(&buf);
    assert!(chunks.is_empty(), "pure silence must not emit chunks");
    assert_eq!(chunker.flush_final(), None);
}

#[test]
fn speech_then_300ms_silence_emits_one_non_final_chunk() {
    let mut chunker = AudioChunker::new(ChunkerConfig::default());

    let speech = sine_wave(TARGET_SAMPLE_RATE, 1_000, 440.0, 0.25);
    assert!(chunker.push_samples(&speech).is_empty());

    // 200 ms silence is below the 300 ms hangover threshold -> still buffering.
    let partial_silence = silence(TARGET_SAMPLE_RATE, 200);
    assert!(chunker.push_samples(&partial_silence).is_empty());

    // Another 100 ms reaches 300 ms -> chunk is emitted with is_final = false.
    let rest_silence = silence(TARGET_SAMPLE_RATE, 100);
    let emitted = chunker.push_samples(&rest_silence);
    assert_eq!(emitted.len(), 1);
    assert_eq!(emitted[0].seq, 0);
    assert!(!emitted[0].is_final);
    assert!(!emitted[0].samples.is_empty());

    // Nothing left in the speech buffer afterward.
    assert_eq!(chunker.flush_final(), None);
}

#[test]
fn continuous_10s_speech_cuts_at_8s_and_keeps_rest() {
    let mut chunker = AudioChunker::new(ChunkerConfig::default());
    let speech_10s = sine_wave(TARGET_SAMPLE_RATE, 10_000, 440.0, 0.25);

    let emitted = chunker.push_samples(&speech_10s);
    assert_eq!(emitted.len(), 1, "10 s continuous speech must hard-cut once at 8 s");
    assert_eq!(emitted[0].seq, 0);
    assert!(!emitted[0].is_final);
    assert_eq!(emitted[0].samples.len(), 8 * TARGET_SAMPLE_RATE as usize);

    // Remaining 2 s stay buffered until flushed or followed by hangover silence.
    assert_eq!(chunker.buffered_samples(), 2 * TARGET_SAMPLE_RATE as usize);

    let final_chunk = chunker
        .flush_final()
        .expect("remaining 2 s of speech should flush as final chunk");
    assert_eq!(final_chunk.seq, 1);
    assert!(final_chunk.is_final);
    assert_eq!(final_chunk.samples.len(), 2 * TARGET_SAMPLE_RATE as usize);
}

#[test]
fn stop_mid_speech_emits_final_chunk() {
    let mut chunker = AudioChunker::new(ChunkerConfig::default());
    let speech = sine_wave(TARGET_SAMPLE_RATE, 1_200, 330.0, 0.25);

    assert!(chunker.push_samples(&speech).is_empty());

    let final_chunk = chunker
        .flush_final()
        .expect("stop mid-speech must emit a final chunk");
    assert_eq!(final_chunk.seq, 0);
    assert!(final_chunk.is_final);
    assert_eq!(final_chunk.samples.len(), (1_200 * TARGET_SAMPLE_RATE as usize) / 1000);
}

#[test]
fn pre_roll_included_before_speech_onset() {
    let mut chunker = AudioChunker::new(ChunkerConfig::default());

    // 500 ms quiet marker below the 0.015 RMS threshold.
    let marker_val = 0.002_f32;
    let quiet_marker = vec![marker_val; (500 * TARGET_SAMPLE_RATE as usize) / 1000];
    assert!(chunker.push_samples(&quiet_marker).is_empty());

    // 400 ms speech + 300 ms silence.
    let speech = sine_wave(TARGET_SAMPLE_RATE, 400, 440.0, 0.30);
    assert!(chunker.push_samples(&speech).is_empty());

    let trailing_silence = silence(TARGET_SAMPLE_RATE, 300);
    let emitted = chunker.push_samples(&trailing_silence);
    assert_eq!(emitted.len(), 1);

    let pre_roll_samples = (200 * TARGET_SAMPLE_RATE as usize) / 1000;
    let speech_samples = (400 * TARGET_SAMPLE_RATE as usize) / 1000;
    let hangover_samples = (300 * TARGET_SAMPLE_RATE as usize) / 1000;
    assert_eq!(
        emitted[0].samples.len(),
        pre_roll_samples + speech_samples + hangover_samples
    );

    // First 200 ms of the emitted chunk must be the retained pre-roll marker.
    for (idx, &s) in emitted[0].samples[..pre_roll_samples].iter().enumerate() {
        assert!(
            (s - marker_val).abs() < 1e-6,
            "expected pre-roll marker at sample {idx}, got {s}"
        );
    }
}

#[test]
fn resampler_48khz_to_16khz_exact_length() {
    let input_48k = sine_wave(48_000, 1_000, 440.0, 0.5);
    assert_eq!(input_48k.len(), 48_000);

    // Single-shot resample: 48,000 -> 16,000 samples.
    let mut resampler = LinearResampler::new(48_000, TARGET_SAMPLE_RATE);
    let mut out = Vec::new();
    resampler.process(&input_48k, &mut out);
    assert_eq!(out.len(), 16_000);

    // Streaming chunked resample: 100 blocks of 480 samples -> 16,000 samples total.
    let mut streaming = LinearResampler::new(48_000, TARGET_SAMPLE_RATE);
    let mut streamed_out = Vec::new();
    for block in input_48k.chunks(480) {
        streaming.process(block, &mut streamed_out);
    }
    assert_eq!(streamed_out.len(), 16_000);

    // 44.1 kHz -> 16 kHz (1 s = 44,100 -> 16,000 samples).
    let input_44k = sine_wave(44_100, 1_000, 440.0, 0.5);
    let mut r44 = LinearResampler::new(44_100, TARGET_SAMPLE_RATE);
    let mut out44 = Vec::new();
    r44.process(&input_44k, &mut out44);
    assert_eq!(out44.len(), 16_000);

    // 16 kHz passthrough.
    let input_16k = sine_wave(16_000, 250, 440.0, 0.5);
    let mut r16 = LinearResampler::new(16_000, TARGET_SAMPLE_RATE);
    let mut out16 = Vec::new();
    r16.process(&input_16k, &mut out16);
    assert_eq!(out16, input_16k);

    // Stereo -> mono downmix.
    let interleaved = [0.2_f32, 0.6, -0.4, 0.4];
    let mut mono = Vec::new();
    downmix_to_mono(&interleaved, 2, &mut mono);
    assert_eq!(mono.len(), 2);
    assert!((mono[0] - 0.4).abs() < 1e-6);
    assert!(mono[1].abs() < 1e-6);
}

#[test]
fn ring_buffer_drops_oldest_and_counts_drops() {
    let dropped = Arc::new(AtomicU64::new(0));
    let ring = DropOldestRingBuffer::new(4, Arc::clone(&dropped));

    for i in 0..7u8 {
        let mut samples = [0.0_f32; MAX_CHANNELS];
        samples[0] = f32::from(i);
        samples[1] = f32::from(i) + 10.0;
        let frame = SampleFrame {
            samples,
            channels: 2,
        };
        let evicted = ring.push_frame(frame);
        assert_eq!(evicted, i >= 4);
    }

    // 3 stereo frames evicted = 6 dropped samples.
    assert_eq!(ring.dropped_samples(), 6);

    let mut popped = Vec::new();
    while let Some(f) = ring.pop_frame() {
        popped.push(f.samples[0] as u8);
    }
    assert_eq!(popped, vec![3, 4, 5, 6]);
}

#[test]
fn recorder_api_send_sync_and_config_validation() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<Recorder>();

    let bad_cfg = AudioConfig {
        vad_frame_ms: 0,
        ..AudioConfig::default()
    };
    let err = Recorder::new(bad_cfg).err().expect("invalid config must fail");
    assert!(matches!(err, AudioError::InvalidConfig(_)));

    let rec = Recorder::new(AudioConfig::default()).expect("valid config must construct Recorder");
    assert_eq!(rec.dropped_samples(), 0);
    let _rx: crossbeam_channel::Receiver<AudioChunk> = rec.chunks();
}

#[test]
fn chunker_with_epoch_stamps_all_emitted_and_final_chunks() {
    let mut chunker = AudioChunker::with_epoch(ChunkerConfig::default(), 7);
    let speech = sine_wave(TARGET_SAMPLE_RATE, 400, 440.0, 0.25);
    assert!(chunker.push_samples(&speech).is_empty());

    let hangover = silence(TARGET_SAMPLE_RATE, 300);
    let emitted = chunker.push_samples(&hangover);
    assert_eq!(emitted.len(), 1);
    assert_eq!(emitted[0].epoch, 7);

    let speech2 = sine_wave(TARGET_SAMPLE_RATE, 300, 440.0, 0.25);
    assert!(chunker.push_samples(&speech2).is_empty());
    let final_chunk = chunker.flush_final().expect("expected final chunk");
    assert_eq!(final_chunk.epoch, 7);
}
