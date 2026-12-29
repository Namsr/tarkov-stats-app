//! One short local UI sound. Gain is applied only to these PCM samples.
#[link(name = "winmm")]
unsafe extern "system" {
    fn PlaySoundW(data: *const u16, module: *mut std::ffi::c_void, flags: u32) -> i32;
}
pub fn notify() {
    if crate::windows::notify_enabled() {
        play(crate::windows::notify_volume());
    }
}
pub fn play(volume: u32) {
    let _ = std::thread::Builder::new()
        .name("saved-chime".into())
        .spawn(move || {
            let wav = wave(volume);
            // SND_MEMORY | SND_NODEFAULT. Synchronous on this worker keeps the buffer alive.
            unsafe {
                PlaySoundW(wav.as_ptr().cast(), std::ptr::null_mut(), 0x0004 | 0x0002);
            }
        });
}
fn wave(volume: u32) -> Vec<u8> {
    const RATE: u32 = 24000;
    let n = RATE * 38 / 100;
    let mut wav = Vec::with_capacity((44 + 2 * n) as usize);
    wav.extend(b"RIFF");
    wav.extend((36 + 2 * n).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    for v in [16u32, 0x00010001, RATE, 2 * RATE, 0x00100002] {
        wav.extend(v.to_le_bytes());
    }
    wav.extend(b"data");
    wav.extend((2 * n).to_le_bytes());
    let gain = volume.min(100) as f32 * 230.;
    for i in 0..n {
        let t = i as f32 / RATE as f32;
        let phase = t * std::f32::consts::TAU * 960.;
        let envelope = (t * 250.).min(1.) * (-15. * t).exp() * ((n - i) as f32 / 240.).min(1.);
        let tone = phase.sin() + 0.22 * (phase * 2.013).sin() + 0.08 * (phase * 3.1).sin();
        wav.extend(((gain * envelope * tone) as i16).to_le_bytes());
    }
    wav
}
#[test]
fn volume_only_scales_samples() {
    let peak = |v| {
        let w = wave(v);
        assert_eq!(&w[..4], b"RIFF");
        assert_eq!(w.len(), 44 + 9120 * 2);
        w[44..]
            .chunks_exact(2)
            .map(|p| i16::from_le_bytes([p[0], p[1]]).unsigned_abs())
            .max()
            .unwrap()
    };
    assert_eq!(peak(0), 0);
    assert!(peak(15) > 0 && peak(15) < peak(100) / 5);
    assert!(peak(100) < 32767);
}
