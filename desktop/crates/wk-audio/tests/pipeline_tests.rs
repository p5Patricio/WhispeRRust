use std::{
    f32::consts::TAU,
    sync::{atomic::AtomicU64, Arc},
    time::{Duration, Instant},
};

use wk_audio::{
    compute_rms, downmix_to_mono,
    ring::{DropOldestRingBuffer, SampleFrame, MAX_CHANNELS},
    AudioChunk, AudioChunker, AudioConfig, AudioError, AudioLevelThrottle, ChunkerConfig,
    LinearResampler, Recorder, RmsVad, VadConfig, VadDecision, AUDIO_LEVEL_INTERVAL,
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
fn silent_quick_press_emits_single_final_chunk() {
    let mut empty_chunker = AudioChunker::new(ChunkerConfig::default());
    assert!(empty_chunker.push_samples(&[]).is_empty());
    let empty_final = empty_chunker.flush_final();
    assert_eq!(empty_final.epoch, 0);
    assert_eq!(empty_final.seq, 0);
    assert!(empty_final.samples.is_empty());
    assert!(empty_final.is_final);

    let mut silent_chunker = AudioChunker::new(ChunkerConfig::default());
    let buf = silence(TARGET_SAMPLE_RATE, 5_000);
    let chunks = silent_chunker.push_samples(&buf);
    assert!(chunks.is_empty(), "5 s silence must not emit mid-stream chunks");
    let final_chunk = silent_chunker.flush_final();
    assert_eq!(final_chunk.epoch, 0);
    assert_eq!(final_chunk.seq, 0);
    assert!(final_chunk.is_final);
    assert_eq!(final_chunk.samples.len(), 5 * TARGET_SAMPLE_RATE as usize);
}

#[test]
fn short_utterance_with_1500ms_thinking_pause_emits_single_final_chunk_on_stop() {
    let mut chunker = AudioChunker::new(ChunkerConfig::default());

    let part1 = sine_wave(TARGET_SAMPLE_RATE, 2_000, 440.0, 0.25);
    let pause = silence(TARGET_SAMPLE_RATE, 1_500);
    let part2 = sine_wave(TARGET_SAMPLE_RATE, 2_500, 440.0, 0.25);

    assert!(chunker.push_samples(&part1).is_empty());
    assert!(chunker.push_samples(&pause).is_empty());
    assert!(chunker.push_samples(&part2).is_empty());

    let final_chunk = chunker.flush_final();
    assert_eq!(final_chunk.seq, 0);
    assert!(final_chunk.is_final);
    assert_eq!(final_chunk.samples.len(), 6 * TARGET_SAMPLE_RATE as usize);
}

#[test]
fn long_40s_with_pause_at_27s_splits_at_pause_then_emits_final() {
    let mut chunker = AudioChunker::new(ChunkerConfig::default());

    let speech1 = sine_wave(TARGET_SAMPLE_RATE, 27_000, 440.0, 0.25);
    let pause = silence(TARGET_SAMPLE_RATE, 500);
    let speech2 = sine_wave(TARGET_SAMPLE_RATE, 12_500, 440.0, 0.25);

    let mut emitted = Vec::new();
    emitted.extend(chunker.push_samples(&speech1));
    emitted.extend(chunker.push_samples(&pause));
    emitted.extend(chunker.push_samples(&speech2));

    assert_eq!(emitted.len(), 1, "expected 1 non-final pause split for 40 s audio");
    assert_eq!(emitted[0].seq, 0);
    assert!(!emitted[0].is_final);
    assert!(
        emitted[0].samples.len() >= 27 * TARGET_SAMPLE_RATE as usize
            && emitted[0].samples.len() < 28 * TARGET_SAMPLE_RATE as usize,
        "expected split near 27 s pause, got {} samples",
        emitted[0].samples.len()
    );

    let final_chunk = chunker.flush_final();
    assert_eq!(final_chunk.seq, 1);
    assert!(final_chunk.is_final);
    assert_eq!(
        emitted[0].samples.len() + final_chunk.samples.len(),
        40 * TARGET_SAMPLE_RATE as usize
    );
}

#[test]
fn long_40s_without_pause_hard_cuts_at_30s_at_quietest_frame() {
    let mut chunker = AudioChunker::new(ChunkerConfig::default());

    let almost_30s = sine_wave(TARGET_SAMPLE_RATE, 29_900, 440.0, 0.25);
    assert!(
        chunker.push_samples(&almost_30s).is_empty(),
        "continuous speech below 30 s without pause must keep accumulating"
    );

    let trigger_30s = sine_wave(TARGET_SAMPLE_RATE, 100, 440.0, 0.25);
    let emitted = chunker.push_samples(&trigger_30s);
    assert_eq!(emitted.len(), 1, "reaching 30 s without pause must hard-cut");
    assert_eq!(emitted[0].seq, 0);
    assert!(!emitted[0].is_final);
    assert!(
        emitted[0].samples.len() > 24 * TARGET_SAMPLE_RATE as usize
            && emitted[0].samples.len() <= 30 * TARGET_SAMPLE_RATE as usize,
        "hard cut length out of (24s..=30s): {}",
        emitted[0].samples.len()
    );

    let rest_10s = sine_wave(TARGET_SAMPLE_RATE, 10_000, 440.0, 0.25);
    assert!(chunker.push_samples(&rest_10s).is_empty());

    let final_chunk = chunker.flush_final();
    assert_eq!(final_chunk.seq, 1);
    assert!(final_chunk.is_final);
    assert_eq!(
        emitted[0].samples.len() + final_chunk.samples.len(),
        40 * TARGET_SAMPLE_RATE as usize
    );

    // Also verify the hard cut picks the quietest frame (even if > 0.015) inside the last 6 s.
    let mut dip_chunker = AudioChunker::new(ChunkerConfig::default());
    let before_dip = sine_wave(TARGET_SAMPLE_RATE, 27_500, 440.0, 0.25);
    let quiet_dip = sine_wave(TARGET_SAMPLE_RATE, 100, 440.0, 0.05); // RMS ~0.035 > 0.015
    let after_dip = sine_wave(TARGET_SAMPLE_RATE, 12_400, 440.0, 0.25);

    let mut dip_emitted = Vec::new();
    dip_emitted.extend(dip_chunker.push_samples(&before_dip));
    dip_emitted.extend(dip_chunker.push_samples(&quiet_dip));
    dip_emitted.extend(dip_chunker.push_samples(&after_dip));

    assert_eq!(dip_emitted.len(), 1);
    let expected_dip_start = (27_500 * TARGET_SAMPLE_RATE as usize) / 1000;
    let expected_dip_end = (27_600 * TARGET_SAMPLE_RATE as usize) / 1000;
    assert!(
        (expected_dip_start..expected_dip_end).contains(&dip_emitted[0].samples.len()),
        "expected hard cut inside quiet dip [{expected_dip_start}..{expected_dip_end}), got {}",
        dip_emitted[0].samples.len()
    );
    let dip_final = dip_chunker.flush_final();
    assert_eq!(
        dip_emitted[0].samples.len() + dip_final.samples.len(),
        40 * TARGET_SAMPLE_RATE as usize
    );
}

#[test]
fn stop_mid_speech_emits_final_chunk() {
    let mut chunker = AudioChunker::new(ChunkerConfig::default());
    let speech = sine_wave(TARGET_SAMPLE_RATE, 1_200, 330.0, 0.25);

    assert!(chunker.push_samples(&speech).is_empty());

    let final_chunk = chunker.flush_final();
    assert_eq!(final_chunk.seq, 0);
    assert!(final_chunk.is_final);
    assert_eq!(final_chunk.samples.len(), (1_200 * TARGET_SAMPLE_RATE as usize) / 1000);
}

#[test]
fn leading_quiet_audio_is_preserved_in_utterance() {
    let mut chunker = AudioChunker::new(ChunkerConfig::default());

    let marker_val = 0.002_f32;
    let quiet_marker = vec![marker_val; (500 * TARGET_SAMPLE_RATE as usize) / 1000];
    assert!(chunker.push_samples(&quiet_marker).is_empty());

    let speech = sine_wave(TARGET_SAMPLE_RATE, 400, 440.0, 0.30);
    assert!(chunker.push_samples(&speech).is_empty());

    let trailing_silence = silence(TARGET_SAMPLE_RATE, 300);
    assert!(chunker.push_samples(&trailing_silence).is_empty());

    let final_chunk = chunker.flush_final();
    assert!(final_chunk.is_final);
    assert_eq!(final_chunk.seq, 0);
    assert_eq!(
        final_chunk.samples.len(),
        (1_200 * TARGET_SAMPLE_RATE as usize) / 1000
    );

    let marker_len = (500 * TARGET_SAMPLE_RATE as usize) / 1000;
    for (idx, &s) in final_chunk.samples[..marker_len].iter().enumerate() {
        assert!(
            (s - marker_val).abs() < 1e-6,
            "expected leading quiet marker at sample {idx}, got {s}"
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
        frame_ms: 0,
        ..AudioConfig::default()
    };
    let err = Recorder::new(bad_cfg).err().expect("invalid config must fail");
    assert!(matches!(err, AudioError::InvalidConfig(_)));

    let rec = Recorder::new(AudioConfig::default()).expect("valid config must construct Recorder");
    assert_eq!(rec.dropped_samples(), 0);
    let _rx: crossbeam_channel::Receiver<AudioChunk> = rec.chunks();
    let _lvl_rx: crossbeam_channel::Receiver<f32> = rec.audio_levels();
}

#[test]
fn chunker_with_epoch_stamps_all_emitted_and_final_chunks() {
    let mut chunker = AudioChunker::with_epoch(ChunkerConfig::default(), 7);
    let speech = sine_wave(TARGET_SAMPLE_RATE, 27_000, 440.0, 0.25);
    assert!(chunker.push_samples(&speech).is_empty());

    let pause = silence(TARGET_SAMPLE_RATE, 500);
    let emitted = chunker.push_samples(&pause);
    assert_eq!(emitted.len(), 1);
    assert_eq!(emitted[0].epoch, 7);
    assert_eq!(emitted[0].seq, 0);
    assert!(!emitted[0].is_final);

    let speech2 = sine_wave(TARGET_SAMPLE_RATE, 300, 440.0, 0.25);
    assert!(chunker.push_samples(&speech2).is_empty());
    let final_chunk = chunker.flush_final();
    assert_eq!(final_chunk.epoch, 7);
    assert_eq!(final_chunk.seq, 1);
    assert!(final_chunk.is_final);
}

#[test]
fn vad_process_frame_with_rms_matches_compute_rms_and_decision() {
    let cfg = VadConfig {
        sample_rate: TARGET_SAMPLE_RATE,
        frame_ms: 20,
        rms_threshold: 0.015,
        hangover_ms: 300,
    };
    let mut vad_plain = RmsVad::new(cfg.clone());
    let mut vad_rms = RmsVad::new(cfg);

    let quiet = silence(TARGET_SAMPLE_RATE, 20);
    let expected_quiet_rms = compute_rms(&quiet);
    let (dec1, rms1) = vad_rms.process_frame_with_rms(&quiet);
    assert_eq!(dec1, vad_plain.process_frame(&quiet));
    assert_eq!(dec1, VadDecision::Silence);
    assert!((rms1 - expected_quiet_rms).abs() < 1e-6);

    let speech = sine_wave(TARGET_SAMPLE_RATE, 20, 440.0, 0.25);
    let expected_speech_rms = compute_rms(&speech);
    let (dec2, rms2) = vad_rms.process_frame_with_rms(&speech);
    assert_eq!(dec2, vad_plain.process_frame(&speech));
    assert_eq!(dec2, VadDecision::SpeechStart);
    assert!((rms2 - expected_speech_rms).abs() < 1e-6);
}

#[test]
fn chunker_push_samples_with_rms_reports_peak_frame_rms() {
    let mut chunker = AudioChunker::new(ChunkerConfig::default());

    // Fewer samples than one 20 ms frame (320 samples at 16 kHz) -> None.
    let partial = vec![0.1_f32; 100];
    let (chunks_partial, rms_partial) = chunker.push_samples_with_rms(&partial);
    assert!(chunks_partial.is_empty());
    assert_eq!(rms_partial, None);

    // Complete first frame + two more frames with differing amplitudes -> peak RMS returned.
    let mut batch = vec![0.05_f32; 220];
    let frame2 = sine_wave(TARGET_SAMPLE_RATE, 20, 440.0, 0.4);
    let frame3 = sine_wave(TARGET_SAMPLE_RATE, 20, 440.0, 0.1);
    let expected_peak = compute_rms(&frame2);
    batch.extend_from_slice(&frame2);
    batch.extend_from_slice(&frame3);

    let (chunks, peak) = chunker.push_samples_with_rms(&batch);
    assert!(chunks.is_empty());
    let peak = peak.expect("expected Some(peak_rms) when >=1 VAD frame processed");
    assert!((peak - expected_peak).abs() < 1e-5, "got {peak}, expected {expected_peak}");
}

#[test]
fn audio_level_throttle_emits_at_interval_retains_peak_and_clamps() {
    assert_eq!(AUDIO_LEVEL_INTERVAL, Duration::from_millis(50));
    let mut throttle = AudioLevelThrottle::new(AUDIO_LEVEL_INTERVAL);
    let t0 = Instant::now();

    // Emits immediately on first call, clamped to [0.0, 1.0].
    assert_eq!(throttle.observe(0.25, t0), Some(0.25));

    // Suppressed inside 50 ms window, retaining peak RMS.
    assert_eq!(throttle.observe(0.10, t0 + Duration::from_millis(10)), None);
    assert_eq!(throttle.observe(0.72, t0 + Duration::from_millis(25)), None);
    assert_eq!(throttle.observe(0.30, t0 + Duration::from_millis(40)), None);

    // At >= 50 ms, emits the peak (0.72) observed during the window.
    assert_eq!(throttle.observe(0.15, t0 + Duration::from_millis(50)), Some(0.72));

    // Clamping and sanitization (> 1.0, < 0.0, NaN, INFINITY).
    assert_eq!(throttle.observe(1.8, t0 + Duration::from_millis(75)), None);
    assert_eq!(throttle.observe(0.2, t0 + Duration::from_millis(100)), Some(1.0));

    assert_eq!(throttle.observe(-0.5, t0 + Duration::from_millis(120)), None);
    assert_eq!(throttle.observe(f32::NAN, t0 + Duration::from_millis(130)), None);
    assert_eq!(throttle.observe(f32::INFINITY, t0 + Duration::from_millis(150)), Some(0.0));

    // Reset clears throttle state so next call emits immediately.
    throttle.reset();
    assert_eq!(throttle.observe(0.4, t0 + Duration::from_millis(155)), Some(0.4));
}
