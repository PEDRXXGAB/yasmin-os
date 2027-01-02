use alloc::vec::Vec;
use core::sync::atomic::{Ordering, fence};
use spin::Mutex;
use x86_64::instructions::port::Port;

use crate::drivers::pci;
use crate::memory::pmm::{PAGE_SIZE, PMM};
use crate::memory::vmm;
use crate::serial_println;

#[derive(Clone, Copy, Debug)]
pub struct WavInfo {
    pub sample_rate: u32,
    pub channels: u16,
    pub bits_per_sample: u16,
    pub duration_ms: u32,
    pub data_offset: usize,
    pub data_len: usize,
}

enum AudioBackend {
    Ac97 {
        nam_io: u16,
        nabm_io: u16,
        bdl_phys: u64,
        bdl_virt: u64,
        pcm_phys: u64,
        pcm_virt: u64,
    },
    IntelHda {
        mmio: u64,
        codecs: u16,
    },
    PcSpeaker,
}

struct AudioState {
    backend: AudioBackend,
    name: &'static str,
    volume: u8,
    muted: bool,
    mic_muted: bool,
    system_playing: bool,
    login_dma: Option<(u64, usize)>,
}

static AUDIO: Mutex<Option<AudioState>> = Mutex::new(None);

fn alloc_dma_pages(pages: usize) -> Option<(u64, u64)> {
    super::dma::alloc_zeroed_pages_below(pages, 0x1_0000_0000)
}

fn delay_loops(n: u32) {
    for _ in 0..n {
        core::hint::spin_loop();
    }
}

static AUDIO_PROBE: spin::Mutex<(&str, &str)> = spin::Mutex::new(("ausente", "ausente"));
/// Returns detected Intel HDA codec bitmask and count when HDA backend is active.
#[allow(dead_code)]
pub fn hda_codec_summary() -> Option<(u16, u32)> {
    let guard = AUDIO.lock();
    match guard.as_ref()?.backend {
        AudioBackend::IntelHda { codecs, .. } => Some((codecs, codecs.count_ones())),
        _ => None,
    }
}

/// Per-application virtual audio stream descriptor for software PCM mixing.
#[derive(Clone, Copy, Debug)]
#[allow(dead_code)]
pub struct AppAudioStream {
    pub pid: u64,
    pub volume: u8,
    pub muted: bool,
}

static APP_AUDIO_STREAMS: Mutex<Vec<AppAudioStream>> = Mutex::new(Vec::new());

/// Registers or updates per-app volume/mute state in the software audio mixer.
#[allow(dead_code)]
pub fn set_app_stream_volume(pid: u64, volume: u8, muted: bool) {
    let vol = volume.min(100);
    let mut list = APP_AUDIO_STREAMS.lock();
    if let Some(s) = list.iter_mut().find(|s| s.pid == pid) {
        s.volume = vol;
        s.muted = muted;
    } else if list.len() < 32 {
        list.push(AppAudioStream { pid, volume: vol, muted });
    }
}

/// Returns a snapshot of per-app audio mixer channels.
#[allow(dead_code)]
pub fn app_audio_streams() -> Vec<AppAudioStream> {
    APP_AUDIO_STREAMS.lock().clone()
}

/// Saturating software mixer for two 16-bit signed PCM slices scaled by `gain_pct` (0..=100).
#[allow(dead_code)]
pub fn mix_pcm_i16(dst: &mut [i16], src: &[i16], gain_pct: u8) {
    let gain = gain_pct.min(100) as i32;
    let n = dst.len().min(src.len());
    for i in 0..n {
        let scaled = (src[i] as i32 * gain) / 100;
        dst[i] = (dst[i] as i32 + scaled).clamp(i16::MIN as i32, i16::MAX as i32) as i16;
    }
}

/// ALSA/Pulse-compatible real PCM submission mixing per-PID streams into the AC'97 DMA buffer.
#[allow(dead_code)]
pub fn alsa_pcm_write(pid: u64, pcm_i16_le: &[u8]) -> usize {
    let valid_bytes = pcm_i16_le.len() & !1;
    if valid_bytes == 0 {
        return 0;
    }
    let stream_vol = APP_AUDIO_STREAMS
        .lock()
        .iter()
        .find(|s| s.pid == pid)
        .map(|s| if s.muted { 0 } else { s.volume })
        .unwrap_or(100);
    if stream_vol == 0 {
        return valid_bytes;
    }

    let mut guard = AUDIO.lock();
    let Some(ref mut st) = *guard else {
        return valid_bytes;
    };
    if st.muted || st.volume == 0 {
        return valid_bytes;
    }
    let gain_pct = ((st.volume as u32 * stream_vol as u32) / 100).min(100) as u8;
    if gain_pct == 0 {
        return valid_bytes;
    }

    if let AudioBackend::Ac97 { nabm_io, bdl_phys, bdl_virt, pcm_phys, pcm_virt, .. } = st.backend {
        let max_samples = (16 * PAGE_SIZE as usize) / 2;
        let sample_count = (valid_bytes / 2).min(max_samples);
        let dma_active = unsafe {
            (Port::<u8>::new(nabm_io + 0x1B).read() & 1) != 0
                && (Port::<u16>::new(nabm_io + 0x16).read() & 1) == 0
        };
        let dst = unsafe { core::slice::from_raw_parts_mut(pcm_virt as *mut i16, sample_count) };
        if !dma_active {
            dst.fill(0);
        }
        // Mixa em blocos fixos na pilha para evitar alocacao no caminho de audio.
        let mut chunk = [0i16; 256];
        let mut offset = 0usize;
        while offset < sample_count {
            let n = (sample_count - offset).min(chunk.len());
            for i in 0..n {
                let bi = (offset + i) * 2;
                chunk[i] = i16::from_le_bytes([pcm_i16_le[bi], pcm_i16_le[bi + 1]]);
            }
            mix_pcm_i16(&mut dst[offset..offset + n], &chunk[..n], gain_pct);
            offset += n;
        }
        st.system_playing = false;
        if !dma_active {
            ac97_play_dma(nabm_io, bdl_phys, bdl_virt, pcm_phys, sample_count);
        }
    }
    valid_bytes
}

/// Minimal PulseAudio/PipeWire protocol greeting descriptor for Linux audio clients.
#[allow(dead_code)]
pub fn pulse_server_info() -> &'static str {
    "YasminAudio (PulseCompat 16.0 / 48000Hz s16le 2ch)"
}

pub fn probe_result() -> (&'static str, &'static str) {
    *AUDIO_PROBE.lock()
}

pub fn init() -> Option<&'static str> {
    let devs = pci::devices_snapshot();

    // 1. Tenta Intel AC'97 (Class 04, Subclass 01) — DMA PCM 48kHz 16-bit estereo!
    if let Some(dev) = devs.iter().copied().find(|d| d.class_code == 0x04 && d.subclass == 0x01) {
        pci::enable_bus_master(&dev);
        let cmd = pci::read_u32(dev.bus, dev.dev, dev.func, 0x04);
        pci::write_u32(dev.bus, dev.dev, dev.func, 0x04, cmd | 0x05); // I/O + Bus Master
        let bar0 = pci::read_u32(dev.bus, dev.dev, dev.func, 0x10);
        AUDIO_PROBE.lock().0="detectado, BAR de E/S indisponivel";
        let bar1 = pci::read_u32(dev.bus, dev.dev, dev.func, 0x14);
        if (bar0 & 1) != 0 && (bar1 & 1) != 0 {
            AUDIO_PROBE.lock().0="BAR pronto, alocacao DMA falhou";
            let nam = (bar0 & 0xFFFC) as u16;
            let nabm = (bar1 & 0xFFFC) as u16;
            if let (Some((bdl_p, bdl_v)), Some((pcm_p, pcm_v))) = (alloc_dma_pages(1), alloc_dma_pages(32)) {
                unsafe {
                    let mut glob_cnt: Port<u32> = Port::new(nabm + 0x2C);
                    glob_cnt.write(0x02); // Cold Reset
                    delay_loops(500_000);
                    let mut nam_reset: Port<u16> = Port::new(nam + 0x00);
                    nam_reset.write(0);
                    let mut master_vol: Port<u16> = Port::new(nam + 0x02);
                    master_vol.write(0x0404); // Volume alto, sem mudo
                    let mut pcm_vol: Port<u16> = Port::new(nam + 0x18);
                    pcm_vol.write(0x0404);
                }
                serial_println!("[AUDIO] Intel AC'97 DMA ativo! (NAM={:#x}, NABM={:#x})", nam, nabm);
                *AUDIO.lock() = Some(AudioState {
                    backend: AudioBackend::Ac97 {
                        nam_io: nam,
                        nabm_io: nabm,
                        bdl_phys: bdl_p,
                        bdl_virt: bdl_v,
                        pcm_phys: pcm_p,
                        pcm_virt: pcm_v,
                    },
                    name: "Intel AC'97 Audio (DMA)",
                    volume: 80,
                    muted: false,
                    mic_muted: false,
                    system_playing: false,
                    login_dma: None,
                });
                *AUDIO_PROBE.lock()=("DMA inicializado","nao sondado");
                return Some("Intel AC'97 Audio (DMA)");
            }
        }
    }

    // 2. Tenta Intel HD Audio (Class 04, Subclass 03)
    if let Some(dev) = devs.iter().copied().find(|d| d.class_code == 0x04 && d.subclass == 0x03) {
        pci::enable_bus_master(&dev);
        AUDIO_PROBE.lock().1="detectado, BAR ausente";
        let bar0_phys = dev.bar0_phys();
        if bar0_phys != 0 {
            AUDIO_PROBE.lock().1="BAR pronto, mapeamento MMIO falhou";
            if let Some(mmio) = vmm::map_mmio_region(bar0_phys, 0x4000) {
                unsafe {
                    let gctl = (mmio + 0x08) as *mut u32;
                    gctl.write_volatile(0);
                    delay_loops(200_000);
                    gctl.write_volatile(1); // CRST = 1
                    for _ in 0..2_000_000u32 {
                        if (gctl.read_volatile() & 1) != 0 { break; }
                        core::hint::spin_loop();
                    }
                    delay_loops(400_000);
                }
                let statests = unsafe { core::ptr::read_volatile((mmio + 0x0E) as *const u16) };
                // Configura Output Stream Descriptor 0 (offset 0x80 + num_iss*0x20) para 48kHz 16-bit Stereo
                let gcap = unsafe { core::ptr::read_volatile(mmio as *const u16) };
                let num_iss = ((gcap >> 8) & 0x0F) as u64;
                let num_oss = ((gcap >> 12) & 0x0F) as u64;
                if num_oss > 0 {
                    let sd_base = mmio + 0x80 + num_iss * 0x20;
                    unsafe {
                        // Reset stream descriptor (SRST bit 0)
                        core::ptr::write_volatile(sd_base as *mut u8, 0x01);
                        delay_loops(10_000);
                        core::ptr::write_volatile(sd_base as *mut u8, 0x00);
                        // Format: 48kHz, 16-bit, 2 channels (0x0011)
                        core::ptr::write_volatile((sd_base + 0x12) as *mut u16, 0x0011);
                    }
                }
                serial_println!(
                    "[AUDIO] Intel HD Audio (HDA) ativo! (BAR0={:#x}, Codecs={:#x}, OutStreams={})",
                    bar0_phys, statests, num_oss
                );
                *AUDIO.lock() = Some(AudioState {
                    backend: AudioBackend::IntelHda { mmio, codecs: statests },
                    name: "Intel HD Audio (HDA)",
                    volume: 80,
                    muted: false,
                    mic_muted: false,
                    system_playing: false,
                    login_dma: None,
                });
                AUDIO_PROBE.lock().1=if statests==0 {"controlador ativo, sem codec"} else {"controlador e codec detectados"};
                return Some("Intel HD Audio (HDA)");
            }
        }
    }

    // 3. Fallback universal: PC Speaker PIT Ch2
    serial_println!("[AUDIO] PC Speaker (PIT Ch2) pronto como dispositivo de som.");
    *AUDIO.lock() = Some(AudioState {
        backend: AudioBackend::PcSpeaker,
        name: "PC Speaker (PIT)",
        volume: 80,
        muted: false,
        mic_muted: false,
                    system_playing: false,
                    login_dma: None,
    });
    Some("PC Speaker (PIT)")
}

pub fn device_name() -> &'static str {
    AUDIO.lock().as_ref().map(|a| a.name).unwrap_or("Sem dispositivo")
}

pub fn volume() -> u8 {
    AUDIO.lock().as_ref().map(|a| a.volume).unwrap_or(80)
}

pub fn is_muted() -> bool {
    AUDIO.lock().as_ref().map(|a| a.muted).unwrap_or(false)
}

pub fn is_mic_muted() -> bool {
    AUDIO.lock().as_ref().map(|a| a.mic_muted).unwrap_or(false)
}

pub fn set_volume(pct: u8) {
    let pct = pct.min(100);
    let mut guard = AUDIO.lock();
    if let Some(ref mut st) = *guard {
        st.volume = pct;
        st.muted = pct == 0;
        apply_ac97_mixer(st);
    }
}

pub fn toggle_mute() {
    let mut guard = AUDIO.lock();
    if let Some(ref mut st) = *guard {
        st.muted = !st.muted;
        apply_ac97_mixer(st);
    }
}

pub fn toggle_mic_mute() {
    let mut guard = AUDIO.lock();
    if let Some(ref mut st) = *guard {
        st.mic_muted = !st.mic_muted;
        apply_ac97_mixer(st);
    }
}

fn apply_ac97_mixer(st: &AudioState) {
    if let AudioBackend::Ac97 { nam_io, .. } = st.backend {
        let atten = ((100 - st.volume as u16) * 31) / 100;
        let mute_bit: u16 = if st.muted { 0x8000 } else { 0 };
        let val = mute_bit | (atten << 8) | atten;
        let mic_val: u16 = if st.mic_muted { 0x8008 } else { 0x0008 };
        unsafe {
            let mut master_vol: Port<u16> = Port::new(nam_io + 0x02);
            let mut pcm_vol: Port<u16> = Port::new(nam_io + 0x18);
            let mut mic_vol: Port<u16> = Port::new(nam_io + 0x0E);
            master_vol.write(val);
            pcm_vol.write(val);
            mic_vol.write(mic_val);
        }
    }
}

fn pc_speaker_beep(freq_hz: u32, duration_ms: u32) {
    if freq_hz < 40 || freq_hz > 12000 || duration_ms == 0 {
        return;
    }
    let div = (1_193_180u32 / freq_hz).clamp(1, 65535) as u16;
    unsafe {
        let mut p43: Port<u8> = Port::new(0x43);
        let mut p42: Port<u8> = Port::new(0x42);
        let mut p61: Port<u8> = Port::new(0x61);
        p43.write(0xB6);
        p42.write((div & 0xFF) as u8);
        p42.write((div >> 8) as u8);
        let tmp = p61.read();
        p61.write(tmp | 0x03);
        delay_loops(duration_ms.min(200) * 6000);
        let tmp2 = p61.read();
        p61.write(tmp2 & !0x03);
    }
}

pub fn play_tone(freq_hz: u32, duration_ms: u32) {
    let mut guard = AUDIO.lock();
    let Some(ref mut st) = *guard else { return; };
    if st.muted || st.volume == 0 { return; }
    st.system_playing = false;
    match st.backend {
        AudioBackend::Ac97 { nabm_io, bdl_phys, bdl_virt, pcm_phys, pcm_virt, .. } => {
            let max_frames = (16 * PAGE_SIZE as usize) / 4; // 16384 frames stereo 16-bit (~340ms @ 48kHz)
            let frames = ((duration_ms as usize * 48).min(max_frames)).max(256);
            let period = (48_000 / freq_hz.max(60)) as usize;
            let pcm = unsafe { core::slice::from_raw_parts_mut(pcm_virt as *mut i16, frames * 2) };
            for i in 0..frames {
                let half = (period / 2).max(1);
                let sample: i16 = if (i % period.max(2)) < half { 6500 } else { -6500 };
                // Envelope suave de ataque/queda
                let env = if i < 200 { (i as i32 * 255) / 200 } else if i + 200 > frames { ((frames - i) as i32 * 255) / 200 } else { 255 };
                let s = ((sample as i32 * env) / 255) as i16;
                pcm[i * 2] = s;
                pcm[i * 2 + 1] = s;
            }
            ac97_play_dma(nabm_io, bdl_phys, bdl_virt, pcm_phys, frames * 2);
        }
        AudioBackend::IntelHda { mmio, codecs } => {
            let _ = (mmio, codecs);
            pc_speaker_beep(freq_hz, duration_ms.min(60));
        }
        AudioBackend::PcSpeaker => {
            pc_speaker_beep(freq_hz, duration_ms.min(60));
        }
    }
}

/// Reproduz um bloco PCM stereo 16-bit LE diretamente no AC'97 DMA (usado por `/dev/dsp` e `/dev/audio`).
pub fn play_pcm_bytes(bytes: &[u8]) {
    if bytes.len() < 4 { return; }
    let mut guard = AUDIO.lock();
    let Some(ref mut st) = *guard else { return; };
    if st.muted || st.volume == 0 { return; }
    if let AudioBackend::Ac97 { nabm_io, bdl_phys, bdl_virt, pcm_phys, pcm_virt, .. } = st.backend {
        let max_bytes = (16 * PAGE_SIZE as usize).min(65_534 * 2);
        let n = (bytes.len().min(max_bytes)) & !3;
        if n == 0 { return; }
        let vol = st.volume as i32;
        if vol >= 100 {
            unsafe {
                core::ptr::copy_nonoverlapping(bytes.as_ptr(), pcm_virt as *mut u8, n);
            }
        } else {
            let dst = pcm_virt as *mut i16;
            for (i, ch) in bytes[..n].chunks_exact(2).enumerate() {
                let s = i16::from_le_bytes([ch[0], ch[1]]) as i32;
                let scaled = (s * vol / 100).clamp(i16::MIN as i32, i16::MAX as i32) as i16;
                unsafe { dst.add(i).write(scaled); }
            }
        }
        ac97_play_dma(nabm_io, bdl_phys, bdl_virt, pcm_phys, n / 2);
    }
}

fn ac97_play_dma(nabm_io: u16, bdl_phys: u64, bdl_virt: u64, pcm_phys: u64, total_samples_u16: usize) {
    // Each AC'97 descriptor holds at most 65,534 samples, aligned to stereo frames.
    const CHUNK: usize = 65_534;
    let descriptors = total_samples_u16.div_ceil(CHUNK);
    debug_assert!((1..=32).contains(&descriptors));
    unsafe {
        let mut po_cr: Port<u8> = Port::new(nabm_io + 0x1B);
        let mut po_bdb: Port<u32> = Port::new(nabm_io + 0x10);
        let mut po_lvi: Port<u8> = Port::new(nabm_io + 0x15);
        po_cr.write(0x02);
        delay_loops(50_000);

        let bdl = bdl_virt as *mut u32;
        for index in 0..descriptors {
            let offset = index * CHUNK;
            let count = (total_samples_u16 - offset).min(CHUNK);
            bdl.add(index * 2).write_volatile((pcm_phys + (offset * 2) as u64) as u32);
            let flags = if index + 1 == descriptors { 1 << 31 } else { 0 };
            bdl.add(index * 2 + 1).write_volatile(count as u32 | flags);
        }
        fence(Ordering::SeqCst);
        po_bdb.write(bdl_phys as u32);
        po_lvi.write((descriptors - 1) as u8);
        po_cr.write(0x01);
    }
}

pub fn play_login_sound() {
    // Signed 16-bit little-endian PCM, mono at 24 kHz.
    const SOURCE: &[u8] = include_bytes!("../../assets/sounds/login.pcm");
    let mut guard = AUDIO.lock();
    let Some(st) = guard.as_mut() else { return; };
    if st.muted || st.volume == 0 || st.login_dma.is_some() {
        return;
    }
    let AudioBackend::Ac97 { nabm_io, bdl_phys, bdl_virt, .. } = st.backend else {
        pc_speaker_beep(698, 35);
        return;
    };
    let pages = (SOURCE.len() * 4).div_ceil(PAGE_SIZE as usize);
    let Some((phys, virt)) = alloc_dma_pages(pages) else { return; };
    if phys + SOURCE.len() as u64 * 4 > 1u64 << 32 {
        free_login_pages(phys, pages);
        return;
    }

    // Duplicate each mono sample into two stereo frames at 48 kHz.
    let output = unsafe { core::slice::from_raw_parts_mut(virt as *mut u8, SOURCE.len() * 4) };
    for (frame, sample) in output.chunks_exact_mut(8).zip(SOURCE.chunks_exact(2)) {
        for channel in frame.chunks_exact_mut(2) {
            channel.copy_from_slice(sample);
        }
    }
    ac97_play_dma(nabm_io, bdl_phys, bdl_virt, phys, output.len() / 2);
    st.login_dma = Some((phys, pages));
    st.system_playing = true;
}

pub fn reclaim_login_sound() {
    let mut guard = AUDIO.lock();
    let Some(st) = guard.as_mut() else { return; };
    let Some((phys, pages)) = st.login_dma else { return; };
    let AudioBackend::Ac97 { nabm_io, .. } = st.backend else { return; };
    let halted = unsafe { Port::<u16>::new(nabm_io + 0x16).read() & 1 != 0 };
    if halted {
        st.login_dma = None;
        free_login_pages(phys, pages);
    }
}

fn free_login_pages(phys: u64, pages: usize) {
    if let Some(pmm) = PMM.lock().as_mut() {
        for page in 0..pages {
            pmm.free_frame(phys + page as u64 * PAGE_SIZE);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SystemSound { Start, Notice, Confirm, Warning, Alarm, Exit }

impl SystemSound {
    pub fn file(self) -> &'static str {
        match self {
            Self::Start => "START.WAV",
            Self::Notice => "NOTICE.WAV",
            Self::Confirm => "CONFIRM.WAV",
            Self::Warning => "WARNING.WAV",
            Self::Alarm => "ALARM.WAV",
            Self::Exit => "EXIT.WAV",
        }
    }

    fn samples(self) -> &'static [u8] {
        match self {
            Self::Start => include_bytes!("../../assets/sounds/start.wav"),
            Self::Notice => include_bytes!("../../assets/sounds/notice.wav"),
            Self::Confirm => include_bytes!("../../assets/sounds/confirm.wav"),
            Self::Warning => include_bytes!("../../assets/sounds/warning.wav"),
            Self::Alarm => include_bytes!("../../assets/sounds/alarm.wav"),
            Self::Exit => include_bytes!("../../assets/sounds/exit.wav"),
        }
    }

    fn frequency(self) -> u32 {
        match self {
            Self::Start => 698, Self::Notice => 987, Self::Confirm => 784,
            Self::Warning => 330, Self::Alarm => 880, Self::Exit => 392,
        }
    }
}

pub fn stop_system_sound() {
    let mut guard = AUDIO.lock();
    let Some(st) = guard.as_mut() else { return; };
    if st.system_playing {
        if let AudioBackend::Ac97 { nabm_io, .. } = st.backend {
            unsafe { Port::<u8>::new(nabm_io + 0x1B).write(0); }
        }
        st.system_playing = false;
    }
}

pub fn play_system_sound(sound: SystemSound, custom: Option<&[u8]>) -> u64 {
    let mut guard = AUDIO.lock();
    let Some(st) = guard.as_mut() else { return 0; };
    if st.muted || st.volume == 0 { return 0; }
    let AudioBackend::Ac97 { nabm_io, bdl_phys, bdl_virt, pcm_phys, pcm_virt, .. } = st.backend else {
        pc_speaker_beep(sound.frequency(), 35);
        return 0;
    };
    unsafe {
        let active = Port::<u8>::new(nabm_io + 0x1B).read() & 1 != 0
            && Port::<u16>::new(nabm_io + 0x16).read() & 1 == 0;
        if active && sound != SystemSound::Exit { return 0; }
    }
    let (pcm, info) = custom.and_then(pcm16)
        .or_else(|| pcm16(sound.samples())).expect("built-in system sound");
    let source_frames = pcm.len() / (2 * info.channels as usize);
    let frames = ((source_frames as u64 * 48_000 / u64::from(info.sample_rate)) as usize)
        .clamp(1, 32_767);
    unsafe { Port::<u8>::new(nabm_io + 0x1B).write(0); }
    let out = unsafe { core::slice::from_raw_parts_mut(pcm_virt as *mut i16, frames * 2) };
    let fade = frames.min(960);
    for (i, stereo) in out.chunks_exact_mut(2).enumerate() {
        let pos = i as u64 * u64::from(info.sample_rate);
        let index = ((pos / 48_000) as usize).min(source_frames - 1);
        let next = (index + 1).min(source_frames - 1);
        let rem = (pos % 48_000) as i32;
        for (channel, sample) in stereo.iter_mut().enumerate() {
            let ch = channel.min(info.channels as usize - 1);
            let read = |frame: usize| {
                let a = (frame * info.channels as usize + ch) * 2;
                i32::from(i16::from_le_bytes([pcm[a], pcm[a + 1]]))
            };
            let start = read(index);
            let interpolated = start + ((read(next) - start) as i64 * i64::from(rem) / 48_000) as i32;
            let env = (frames - 1 - i).min(fade);
            *sample = (interpolated * env as i32 / fade as i32) as i16;
        }
    }
    ac97_play_dma(nabm_io, bdl_phys, bdl_virt, pcm_phys, frames * 2);
    st.system_playing = true;
    (frames as u64).div_ceil(480)
}

fn pcm16(bytes: &[u8]) -> Option<(&[u8], WavInfo)> {
    let info = parse_wav(bytes)?;
    if info.bits_per_sample != 16 || !matches!(info.channels, 1 | 2)
        || !(8000..=96_000).contains(&info.sample_rate)
        || info.data_len < usize::from(info.channels) * 2 {
        return None;
    }
    // Allow integer PCM only. WAV format and chunk bounds are validated separately.
    let mut off = 12;
    while off + 8 <= bytes.len() {
        let size = u32::from_le_bytes(bytes[off + 4..off + 8].try_into().ok()?) as usize;
        if &bytes[off..off + 4] == b"fmt " {
            if size < 16 || bytes.get(off + 8..off + 10)? != [1, 0] { return None; }
            return Some((&bytes[info.data_offset..info.data_offset + info.data_len], info));
        }
        let step = size.checked_add(size & 1)?.checked_add(8)?;
        off = off.checked_add(step)?;
    }
    None
}

pub fn parse_wav(bytes: &[u8]) -> Option<WavInfo> {
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return None;
    }
    let mut off = 12usize;
    let mut sample_rate = 44100u32;
    let mut channels = 2u16;
    let mut bits_per_sample = 16u16;
    let mut data_offset = 0usize;
    let mut data_len = 0usize;

    while off + 8 <= bytes.len() {
        let id = &bytes[off..off + 4];
        let sz = u32::from_le_bytes([bytes[off + 4], bytes[off + 5], bytes[off + 6], bytes[off + 7]]) as usize;
        off += 8;
        if id == b"fmt " && sz >= 16 && off + 16 <= bytes.len() {
            channels = u16::from_le_bytes([bytes[off + 2], bytes[off + 3]]).max(1);
            sample_rate = u32::from_le_bytes([bytes[off + 4], bytes[off + 5], bytes[off + 6], bytes[off + 7]]).max(8000);
            bits_per_sample = u16::from_le_bytes([bytes[off + 14], bytes[off + 15]]).max(8);
        } else if id == b"data" {
            data_offset = off;
            data_len = sz.min(bytes.len().saturating_sub(off));
            break;
        }
        let Some(step) = sz.checked_add(sz & 1) else { break; };
        let Some(next_off) = off.checked_add(step) else { break; };
        off = next_off;
    }
    if data_len == 0 { return None; }
    let bytes_per_sec = (sample_rate as usize) * (channels as usize) * ((bits_per_sample as usize) / 8).max(1);
    let duration_ms = ((data_len as u64 * 1000) / (bytes_per_sec.max(1) as u64)) as u32;
    Some(WavInfo { sample_rate, channels, bits_per_sample, duration_ms, data_offset, data_len })
}

pub fn play_wav(bytes: &[u8]) -> Result<WavInfo, &'static str> {
    let info = parse_wav(bytes).ok_or("Arquivo WAV invalido")?;
    let mut guard = AUDIO.lock();
    let Some(ref mut st) = *guard else { return Ok(info); };
    if st.muted || st.volume == 0 { return Ok(info); }
    st.system_playing = false;
    if let AudioBackend::Ac97 { nabm_io, bdl_phys, bdl_virt, pcm_phys, pcm_virt, .. } = st.backend {
        let raw = &bytes[info.data_offset..info.data_offset + info.data_len];
        let max_bytes = 16 * PAGE_SIZE as usize;
        let copy_len = raw.len().min(max_bytes);
        unsafe {
            core::ptr::copy_nonoverlapping(raw.as_ptr(), pcm_virt as *mut u8, copy_len);
        }
        ac97_play_dma(nabm_io, bdl_phys, bdl_virt, pcm_phys, copy_len / 2);
    } else {
        // Fallback: toca breve confirmacao sonora
        let _ = guard;
        pc_speaker_beep(660, 45);
    }
    Ok(info)
}

/// Gera mini forma de onda (32 barras de 0..100) para o Media Player visual
pub fn wav_waveform(bytes: &[u8], info: &WavInfo) -> Vec<u8> {
    let raw = &bytes[info.data_offset..info.data_offset + info.data_len];
    let bars = 32usize;
    let mut out = Vec::with_capacity(bars);
    let step = (raw.len() / bars).max(2);
    for i in 0..bars {
        let idx = (i * step).min(raw.len().saturating_sub(2));
        let amp = if info.bits_per_sample >= 16 {
            i16::from_le_bytes([raw[idx], raw[idx + 1]]).unsigned_abs() as u32 * 100 / 32768
        } else {
            (raw[idx] as i32 - 128).unsigned_abs() * 100 / 128
        };
        out.push(amp.clamp(8, 100) as u8);
    }
    out
}
