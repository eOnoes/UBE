use super::*;
use std::time::Instant;
fn wait(mut predicate: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(5);
    while !predicate() {
        assert!(Instant::now() < end, "stream transition timeout");
        thread::sleep(Duration::from_millis(1));
    }
}
fn wave(samples: &[i16]) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend(b"RIFF");
    b.extend((36 + samples.len() as u32 * 2).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    b.extend(1u16.to_le_bytes());
    b.extend(1u16.to_le_bytes());
    b.extend(48000u32.to_le_bytes());
    b.extend(96000u32.to_le_bytes());
    b.extend(2u16.to_le_bytes());
    b.extend(16u16.to_le_bytes());
    b.extend(b"data");
    b.extend((samples.len() as u32 * 2).to_le_bytes());
    for v in samples {
        b.extend(v.to_le_bytes());
    }
    b
}
fn drain(stream: &AudioStream) -> Vec<[f32; 2]> {
    let mut all = Vec::new();
    loop {
        wait(|| {
            let s = stream.stats().unwrap();
            s.buffered_frames >= 128
                || matches!(s.state, AudioStreamState::Ended | AudioStreamState::Failed)
                || s.info
                    .and_then(|i| i.total_frames)
                    .is_some_and(|n| s.produced_frames >= n)
        });
        let mut block = [[0.; 2]; 128];
        let read = stream.read_frames(&mut block).unwrap();
        assert!(!read.failed, "{:?}", stream.handle().last_error());
        all.extend_from_slice(&block[..read.frames]);
        if read.ended {
            break;
        }
    }
    all
}
#[test]
fn actual_wav_stream_matches_the_short_decoder_and_releases_the_owned_worker() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/audio/footstep.wav");
    let clip = crate::AudioClip::load(&path).unwrap();
    let mut stream = AudioStream::start(AudioStreamSource::file(path), Default::default()).unwrap();
    let h = stream.handle();
    let pcm = drain(&stream);
    assert_eq!(pcm.len(), clip.frames());
    assert_eq!(
        pcm.iter().map(|f| f[0]).collect::<Vec<_>>(),
        clip.buffer.data.as_ref()
    );
    assert!(pcm.iter().all(|f| f[0] == f[1]));
    stream.close().unwrap();
    assert!(h.stats().unwrap().worker_exited);
    drop(stream);
    assert!(matches!(h.stats(), Err(StreamError::Stopped)));
}
#[test]
fn bounded_queue_seek_generations_looping_and_underflow_never_replay_old_queued_pcm() {
    let samples: Vec<_> = (0..4096).map(|i| i as i16).collect();
    let bytes = wave(&samples);
    let mut stream = AudioStream::start(
        AudioStreamSource::shared(bytes),
        AudioStreamSettings {
            ring_frames: 1024,
            prefill_frames: 256,
            ..Default::default()
        },
    )
    .unwrap();
    let h = stream.handle();
    wait(|| h.stats().unwrap().buffered_frames == 1024);
    let epoch = h.seek_frame(3000).unwrap();
    wait(|| {
        let s = h.stats().unwrap();
        s.applied_epoch == epoch && s.state == AudioStreamState::Ready
    });
    let mut out = [[0.; 2]; 16];
    assert_eq!(stream.read_frames(&mut out).unwrap().frames, 16);
    assert_eq!(out[0], [3000. / 32768.; 2]);
    let first = h.seek_frame(4000).unwrap();
    let last = h.seek_frame(10).unwrap();
    assert!(last > first);
    wait(|| {
        let s = h.stats().unwrap();
        s.applied_epoch == last && s.state == AudioStreamState::Ready
    });
    stream.read_frames(&mut out).unwrap();
    assert_eq!(out[0], [10. / 32768.; 2]);
    h.seek_frame(2000).unwrap();
    h.set_looping(true).unwrap();
    let epoch = h.stats().unwrap().requested_epoch;
    wait(|| {
        let s = h.stats().unwrap();
        s.applied_epoch == epoch && s.state == AudioStreamState::Ready
    });
    stream.read_frames(&mut out).unwrap();
    assert_eq!(out[0], [2000. / 32768.; 2]);
    assert!(h.stats().unwrap().peak_buffered_frames <= 1024);
    stream.close().unwrap();
    assert!(h.seek_frame(0).is_err());
    let tiny = wave(&[8192, 16384]);
    let mut stream = AudioStream::start(
        AudioStreamSource::shared(tiny),
        AudioStreamSettings {
            looping: true,
            ..Default::default()
        },
    )
    .unwrap();
    wait(|| stream.stats().unwrap().buffered_frames >= 1024);
    let mut data = [[0.; 2]; 8];
    let read = stream.read_frames(&mut data).unwrap();
    assert_eq!(read.frames, 8);
    assert_eq!(
        data,
        [
            [0.25; 2], [0.5; 2], [0.25; 2], [0.5; 2], [0.25; 2], [0.5; 2], [0.25; 2], [0.5; 2]
        ]
    );
    assert!(stream.stats().unwrap().decoded_loops > 0);
    let h = stream.handle();
    let mut one = [[0.; 2]; 1];
    stream.read_frames(&mut one).unwrap();
    assert_eq!(one, [[0.25; 2]; 1]);
    h.set_looping(false).unwrap();
    let epoch = h.stats().unwrap().requested_epoch;
    wait(|| {
        let s = h.stats().unwrap();
        s.applied_epoch == epoch && s.state == AudioStreamState::Ready
    });
    let mut end = [[0.; 2]; 8];
    let read = stream.read_frames(&mut end).unwrap();
    assert_eq!(read.frames, 1);
    assert_eq!(end[0], [0.5; 2]);
    assert!(read.ended);
    h.set_looping(true).unwrap();
    let epoch = h.stats().unwrap().requested_epoch;
    wait(|| {
        let s = h.stats().unwrap();
        s.applied_epoch == epoch && s.state == AudioStreamState::Ready
    });
    stream.read_frames(&mut one).unwrap();
    assert_eq!(one, [[0.25; 2]; 1]);
    stream.close().unwrap();
}
#[test]
fn invalid_settings_and_late_container_errors_are_observable_without_hardware() {
    assert!(
        AudioStream::start(
            AudioStreamSource::shared(vec![]),
            AudioStreamSettings {
                ring_frames: 0,
                ..Default::default()
            }
        )
        .is_err()
    );
    let mut bad = wave(&[1; 20]);
    bad.truncate(bad.len() - 1);
    let mut stream =
        AudioStream::start(AudioStreamSource::shared(bad), Default::default()).unwrap();
    wait(|| stream.stats().unwrap().state == AudioStreamState::Failed);
    assert!(stream.handle().last_error().unwrap().contains("WAV"));
    let mut out = [[1.; 2]; 8];
    let read = stream.read_frames(&mut out).unwrap();
    assert!(read.failed && read.ended);
    assert_eq!(out, [[0.; 2]; 8]);
    stream.close().unwrap();
}
#[test]
fn checked_in_vorbis_stream_matches_actual_packet_decoder_and_exact_seek() {
    let bytes = include_bytes!("../../tests/fixtures/stream-footstep.ogg").to_vec();
    let clip =
        crate::AudioClip::decode_bytes_limited(&bytes, "original-cooked-fixture.ogg", 1024 * 1024)
            .unwrap();
    let mut stream =
        AudioStream::start(AudioStreamSource::shared(bytes), Default::default()).unwrap();
    let all = drain(&stream);
    assert_eq!(all.len(), clip.frames());
    let expected: Vec<_> = clip
        .buffer
        .data
        .chunks(usize::from(clip.channels()))
        .map(|v| [v[0], *v.get(1).unwrap_or(&v[0])])
        .collect();
    assert_eq!(all, expected);
    let epoch = stream.handle().seek_frame(1337).unwrap();
    wait(|| {
        let s = stream.stats().unwrap();
        s.applied_epoch == epoch
            && matches!(s.state, AudioStreamState::Ready | AudioStreamState::Ended)
    });
    let mut samples = [[0.; 2]; 32];
    let n = stream.read_frames(&mut samples).unwrap().frames;
    assert_eq!(n, 32);
    assert_eq!(samples, expected[1337..1369]);
    stream.close().unwrap();
}

struct Files {
    root: PathBuf,
}
impl Files {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
            "../../artifacts/phase-6c/stream-test-{}-{stamp}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(root.parent().unwrap()).unwrap();
        std::fs::create_dir(&root).unwrap();
        Self {
            root: root.canonicalize().unwrap(),
        }
    }
    fn path(&self, name: &str) -> PathBuf {
        assert!(matches!(
            name,
            "short.wav" | "long.wav" | "pin.wav" | "old.wav"
        ));
        self.root.join(name)
    }
    fn wave(&self, name: &str, frames: u32, sample: Option<i16>) -> PathBuf {
        use std::io::Write;
        let path = self.path(name);
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap();
        let mut header = wave(&[]);
        header[4..8].copy_from_slice(&(36 + frames * 2).to_le_bytes());
        header[40..44].copy_from_slice(&(frames * 2).to_le_bytes());
        file.write_all(&header).unwrap();
        if let Some(value) = sample {
            let bytes = value.to_le_bytes().repeat(4096);
            let mut left = frames as usize * 2;
            while left > 0 {
                let n = left.min(bytes.len());
                file.write_all(&bytes[..n]).unwrap();
                left -= n;
            }
        } else {
            file.set_len(44 + u64::from(frames) * 2).unwrap();
        }
        drop(file);
        path
    }
}
impl Drop for Files {
    fn drop(&mut self) {
        let parent = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../artifacts/phase-6c")
            .canonicalize()
            .unwrap();
        assert_eq!(self.root.parent(), Some(parent.as_path()));
        assert!(
            self.root
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("stream-test-")
        );
        for name in ["short.wav", "long.wav", "pin.wav", "old.wav"] {
            let path = self.path(name);
            if path.exists() {
                std::fs::remove_file(path).unwrap();
            }
        }
        std::fs::remove_dir(&self.root).unwrap();
    }
}

#[test]
fn real_short_and_ten_minute_files_use_identical_bounded_queues_and_pin_the_open_version() {
    let files = Files::new();
    let short = files.wave("short.wav", 48000, None);
    let long = files.wave("long.wav", 48000 * 600, None);
    let mut receipts = Vec::new();
    for path in [&short, &long] {
        let mut stream = AudioStream::start(
            AudioStreamSource::file(path),
            AudioStreamSettings {
                ring_frames: 1024,
                prefill_frames: 256,
                ..Default::default()
            },
        )
        .unwrap();
        wait(|| stream.stats().unwrap().buffered_frames == 1024);
        let stats = stream.stats().unwrap();
        assert_eq!(stats.shared_input_bytes, 0);
        assert!(!stats.reader_memory_untracked);
        assert!(stats.produced_frames <= 1280);
        assert!(stats.ring_capacity_bytes <= 1024 * size_of::<Frame>());
        let mut out = [[1.; 2]; 128];
        assert_eq!(stream.read_frames(&mut out).unwrap().frames, 128);
        assert_eq!(out, [[0.; 2]; 128]);
        receipts.push((
            stats.ring_capacity_bytes,
            stats.io_buffer_bytes,
            stats.codec_working_reservation,
        ));
        stream.close().unwrap();
    }
    assert_eq!(receipts[0], receipts[1]);
    let path = files.wave("pin.wav", 131072, Some(8192));
    let mut stream = AudioStream::start(
        AudioStreamSource::file(&path),
        AudioStreamSettings {
            ring_frames: 1024,
            prefill_frames: 256,
            ..Default::default()
        },
    )
    .unwrap();
    wait(|| stream.stats().unwrap().buffered_frames == 1024);
    #[cfg(windows)]
    assert!(OpenOptions::new().write(true).open(&path).is_err());
    // Both resolved paths are explicit members of this newly-created owned fixture directory.
    let old = files.path("old.wav");
    assert_eq!(path.parent(), old.parent());
    std::fs::rename(&path, &old).unwrap();
    files.wave("pin.wav", 131072, Some(16384));
    let epoch = stream.handle().seek_frame(100000).unwrap();
    wait(|| {
        let s = stream.stats().unwrap();
        s.applied_epoch == epoch && s.state == AudioStreamState::Ready
    });
    let mut out = [[0.; 2]; 16];
    assert_eq!(stream.read_frames(&mut out).unwrap().frames, 16);
    assert_eq!(out, [[0.25; 2]; 16]);
    stream.close().unwrap();
}

#[test]
fn blocked_reader_proves_pcm_reads_do_not_perform_io_and_underflow_does_not_advance() {
    use std::sync::{atomic::AtomicUsize, mpsc};
    struct Gated {
        cursor: std::io::Cursor<Vec<u8>>,
        gate: Arc<AtomicBool>,
        entered: mpsc::Sender<()>,
        release: mpsc::Receiver<()>,
        reads: Arc<AtomicUsize>,
    }
    impl Read for Gated {
        fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
            assert_eq!(thread::current().name(), Some("ube-audio-stream"));
            if self.gate.swap(false, Ordering::AcqRel) {
                self.entered.send(()).unwrap();
                self.release.recv_timeout(Duration::from_secs(5)).unwrap();
            }
            self.reads.fetch_add(1, Ordering::Relaxed);
            let n = bytes.len().min(128);
            self.cursor.read(&mut bytes[..n])
        }
    }
    impl Seek for Gated {
        fn seek(&mut self, p: SeekFrom) -> io::Result<u64> {
            assert_eq!(thread::current().name(), Some("ube-audio-stream"));
            self.cursor.seek(p)
        }
    }
    let gate = Arc::new(AtomicBool::new(false));
    let reads = Arc::new(AtomicUsize::new(0));
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let source = Gated {
        cursor: std::io::Cursor::new(wave(&vec![8192; 10000])),
        gate: gate.clone(),
        entered: entered_tx,
        release: release_rx,
        reads: reads.clone(),
    };
    let mut stream = AudioStream::start(
        AudioStreamSource::reader(source),
        AudioStreamSettings {
            ring_frames: 1024,
            prefill_frames: 256,
            ..Default::default()
        },
    )
    .unwrap();
    wait(|| stream.stats().unwrap().buffered_frames == 1024);
    gate.store(true, Ordering::Release);
    let mut out = [[0.; 2]; 1024];
    stream.read_frames(&mut out).unwrap();
    entered_rx.recv_timeout(Duration::from_secs(3)).unwrap();
    let remaining = stream.stats().unwrap().buffered_frames;
    let mut tail = vec![[0.; 2]; remaining];
    stream.read_frames(&mut tail).unwrap();
    let position = stream.stats().unwrap().position_frame;
    let io_before = reads.load(Ordering::Relaxed);
    let read = stream.read_frames(&mut out).unwrap();
    assert_eq!(read.frames, 0);
    assert_eq!(out, [[0.; 2]; 1024]);
    assert_eq!(reads.load(Ordering::Relaxed), io_before);
    assert_eq!(stream.stats().unwrap().position_frame, position);
    assert!(stream.stats().unwrap().underflow_frames >= 1024);
    stream.handle().stop();
    let stopped = stream.read_frames(&mut out).unwrap();
    assert!(stopped.ended);
    assert_eq!(stopped.frames, 0);
    assert!(stream.handle().seek_frame(0).is_err());
    release_tx.send(()).unwrap();
    stream.close().unwrap();
}

#[test]
fn unexpected_worker_exit_is_observable_and_join_failure_is_propagated() {
    struct Broken;
    impl Read for Broken {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            panic!("intentional stream worker fault injection")
        }
    }
    impl Seek for Broken {
        fn seek(&mut self, _: SeekFrom) -> io::Result<u64> {
            Ok(100)
        }
    }
    let mut stream =
        AudioStream::start(AudioStreamSource::reader(Broken), Default::default()).unwrap();
    let handle = stream.handle();
    wait(|| {
        let s = handle.stats().unwrap();
        s.worker_exited && s.state == AudioStreamState::Failed
    });
    let mut output = [[1.; 2]; 4];
    assert!(stream.read_frames(&mut output).unwrap().failed);
    assert_eq!(output, [[0.; 2]; 4]);
    assert!(stream.close().is_err());
    drop(stream);
    assert!(handle.stats().is_err());
}

#[test]
fn late_ogg_error_flushes_pending_pcm_and_stale_handles_keep_no_shared_source() {
    let mut bytes = include_bytes!("../../tests/fixtures/stream-footstep.ogg").to_vec();
    let mut pos = 0;
    while pos < bytes.len() {
        let n = usize::from(bytes[pos + 26]);
        let body: usize = bytes[pos + 27..pos + 27 + n]
            .iter()
            .map(|v| usize::from(*v))
            .sum();
        let end = pos + 27 + n + body;
        if bytes[pos + 5] & 4 != 0 {
            bytes[pos + 5] &= !4;
            bytes[pos + 22..pos + 26].fill(0);
            let mut crc = 0u32;
            for &v in &bytes[pos..end] {
                crc = (crc << 8) ^ ogg::CRC[((crc >> 24) as u8 ^ v) as usize];
            }
            bytes[pos + 22..pos + 26].copy_from_slice(&crc.to_le_bytes());
        }
        pos = end;
    }
    bytes.extend([0; 27]);
    let shared: Arc<[u8]> = bytes.into();
    let weak = Arc::downgrade(&shared);
    let mut stream = AudioStream::start(
        AudioStreamSource::shared(shared),
        AudioStreamSettings {
            ring_frames: 1024,
            prefill_frames: 256,
            ..Default::default()
        },
    )
    .unwrap();
    let h = stream.handle();
    wait(|| stream.stats().unwrap().buffered_frames == 1024);
    let mut data = [[0.; 2]; 512];
    stream.read_frames(&mut data).unwrap();
    assert!(data.iter().any(|v| v[0] != 0.));
    wait(|| {
        let s = stream.stats().unwrap();
        if s.state == AudioStreamState::Failed {
            true
        } else {
            stream.read_frames(&mut data).unwrap();
            false
        }
    });
    assert!(h.last_error().is_some());
    assert!(h.stats().unwrap().consumed_frames > 0);
    let read = stream.read_frames(&mut data).unwrap();
    assert!(read.failed);
    assert_eq!(data, [[0.; 2]; 512]);
    stream.close().unwrap();
    drop(stream);
    assert!(weak.upgrade().is_none());
    assert!(h.stats().is_err());
}

#[test]
#[ignore = "explicit actual long-file WAV/Ogg stream proof; UBE_STREAM_INPUT/SECONDS/OUT; no devices"]
fn offline_bounded_streaming_file_proof() {
    let input = PathBuf::from(std::env::var_os("UBE_STREAM_INPUT").expect("stream input"));
    let seconds: u64 = std::env::var("UBE_STREAM_SECONDS")
        .unwrap()
        .parse()
        .unwrap();
    assert!([1, 120].contains(&seconds));
    let out = PathBuf::from(std::env::var_os("UBE_STREAM_OUT").expect("fresh output"));
    std::fs::create_dir(&out).unwrap();
    let begin = Instant::now();
    let mut stream = AudioStream::start(
        AudioStreamSource::file(&input),
        AudioStreamSettings {
            ring_frames: 2048,
            prefill_frames: 256,
            ..Default::default()
        },
    )
    .unwrap();
    let until = |predicate: &mut dyn FnMut() -> bool| {
        let end = Instant::now() + Duration::from_secs(90);
        while !predicate() {
            assert!(Instant::now() < end, "long-file proof timeout");
            thread::sleep(Duration::from_millis(1));
        }
    };
    until(&mut || stream.stats().unwrap().state == AudioStreamState::Ready);
    let ready_ms = begin.elapsed().as_secs_f64() * 1000.;
    let info = stream.stats().unwrap().info.unwrap();
    assert_eq!(info.sample_rate, 48000);
    let take = |count: usize| {
        let mut values = Vec::with_capacity(count);
        while values.len() < count {
            let size = (count - values.len()).min(256);
            until(&mut || {
                let s = stream.stats().unwrap();
                assert_ne!(
                    s.state,
                    AudioStreamState::Failed,
                    "{:?}",
                    stream.handle().last_error()
                );
                s.buffered_frames >= size
            });
            let mut block = vec![[0.; 2]; size];
            let read = stream.read_frames(&mut block).unwrap();
            assert_eq!(read.frames, size);
            assert!(!read.failed);
            values.extend(block);
        }
        values
    };
    let first = take(4096);
    let seek_frame = if seconds == 1 { 24000 } else { 48000 * 100 };
    let start_seek = Instant::now();
    let epoch = stream.handle().seek_frame(seek_frame).unwrap();
    until(&mut || {
        let s = stream.stats().unwrap();
        assert_ne!(
            s.state,
            AudioStreamState::Failed,
            "{:?}",
            stream.handle().last_error()
        );
        s.applied_epoch == epoch && s.state == AudioStreamState::Ready
    });
    let seek_ms = start_seek.elapsed().as_secs_f64() * 1000.;
    let after = take(4096);
    let mut squared = 0f64;
    for (index, frame) in after.iter().enumerate() {
        let expected = 0.2
            * (std::f64::consts::TAU * 440. * (seek_frame + index as u64) as f64 / 48000.).sin();
        assert!(frame.iter().all(|v| v.is_finite()));
        squared += (f64::from(frame[0]) - expected).powi(2);
    }
    let rms = (squared / after.len() as f64).sqrt();
    assert!(rms < 0.02, "seek waveform RMS {rms}");
    let clip = crate::AudioClip::load_limited(&input, 8 * 1024 * 1024);
    if seconds == 1 {
        let clip = clip.unwrap();
        assert_eq!(clip.frames(), 48000);
        let channels = usize::from(clip.channels());
        let expected: Vec<_> = clip
            .buffer
            .data
            .chunks(channels)
            .take(4096)
            .map(|v| [v[0], *v.get(1).unwrap_or(&v[0])])
            .collect();
        assert_eq!(first, expected);
    } else {
        assert!(matches!(clip, Err(crate::AudioError::TooLarge { .. })));
    }
    let stats = stream.stats().unwrap();
    assert!(stats.peak_buffered_frames <= 2048);
    assert!(stats.ring_capacity_bytes <= 2048 * size_of::<Frame>());
    assert!(stats.peak_decoded_packet_bytes <= 8192 * 8 * 4);
    assert_eq!(stats.shared_input_bytes, 0);
    assert!(!stats.reader_memory_untracked);
    let h = stream.handle();
    stream.close().unwrap();
    assert!(h.stats().unwrap().worker_exited);
    drop(stream);
    assert!(h.stats().is_err());
    let mut wave = Vec::new();
    let bytes = first.len() as u32 * 4;
    wave.extend(b"RIFF");
    wave.extend((36 + bytes).to_le_bytes());
    wave.extend(b"WAVEfmt ");
    wave.extend(16u32.to_le_bytes());
    wave.extend(1u16.to_le_bytes());
    wave.extend(2u16.to_le_bytes());
    wave.extend(48000u32.to_le_bytes());
    wave.extend(192000u32.to_le_bytes());
    wave.extend(4u16.to_le_bytes());
    wave.extend(16u16.to_le_bytes());
    wave.extend(b"data");
    wave.extend(bytes.to_le_bytes());
    for frame in &first {
        for sample in frame {
            wave.extend(((sample.clamp(-1., 1.) * 32767.).round() as i16).to_le_bytes());
        }
    }
    std::fs::write(out.join("prefix.wav"), wave).unwrap();
    std::fs::write(out.join("report.json"),serde_json::to_vec_pretty(&serde_json::json!({
        "passed":true,"seconds":seconds,"sample_rate":info.sample_rate,"input_channels":info.channels,
        "input_bytes":stats.input_bytes,"resident_input_bytes":stats.shared_input_bytes,"reader_memory_untracked":stats.reader_memory_untracked,
        "ring_capacity_frames":stats.ring_capacity_frames,"ring_capacity_bytes":stats.ring_capacity_bytes,"peak_buffered_frames":stats.peak_buffered_frames,
        "io_buffer_bytes":stats.io_buffer_bytes,"compressed_packet_limit":stats.compressed_packet_limit,"codec_working_reservation":stats.codec_working_reservation,"peak_decoded_packet_bytes":stats.peak_decoded_packet_bytes,
        "produced_frames":stats.produced_frames,"consumed_frames":stats.consumed_frames,"seek_frame":seek_frame,"applied_epoch":stats.applied_epoch,"seek_waveform_rms":rms,"ready_ms":ready_ms,"seek_ms":seek_ms,
        "prefix_frames":first.len(),"worker_joined":true,"stale_handle_released":true,"full_clip_rejected_by_8mib_budget":seconds==120,
        "window_created":false,"output_device_opened":false,"managed_voice_runtime_integration":"NOT YET IMPLEMENTED","physical_and_listening_acceptance":"NOT RUN"
    })).unwrap()).unwrap();
    println!(
        "BOUNDED_STREAM_PASS seconds={seconds} ring={} peak_packet={} seek_rms={rms} worker_joined=true hardware=false",
        stats.ring_capacity_bytes, stats.peak_decoded_packet_bytes
    );
}
