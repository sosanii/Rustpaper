use crate::Result;
use rustfft::{num_complex::Complex32, Fft, FftPlanner};
use std::sync::Arc;
use windows::Win32::{Media::Audio::*, System::Com::*};
const N: usize = 2048;
#[derive(Clone)]
pub struct Bands {
    pub channels: [[f32; 64]; 3],
}
impl Default for Bands {
    fn default() -> Self {
        Self {
            channels: [[0.; 64]; 3],
        }
    }
}
impl Bands {
    pub fn bass(&self) -> f32 {
        self.channels[2][..16].iter().copied().fold(0., f32::max)
    }
    pub fn values(&self, c: usize, n: usize) -> Vec<f32> {
        self.channels[c]
            .chunks(64 / n)
            .map(|a| a.iter().copied().fold(0., f32::max))
            .collect()
    }
}
struct Analyzer {
    fft: Arc<dyn Fft<f32>>,
    samples: [[f32; N]; 2],
    pos: usize,
    rate: f32,
    buf: Vec<Complex32>,
    scratch: Vec<Complex32>,
    window: Vec<f32>,
    bands: Bands,
}
impl Analyzer {
    fn new(rate: f32) -> Self {
        let fft = FftPlanner::new().plan_fft_forward(N);
        Self {
            scratch: vec![Complex32::default(); fft.get_inplace_scratch_len()],
            fft,
            samples: [[0.; N]; 2],
            pos: 0,
            rate,
            buf: vec![Complex32::default(); N],
            window: (0..N)
                .map(|i| 0.5 - 0.5 * (i as f32 * std::f32::consts::TAU / N as f32).cos())
                .collect(),
            bands: Bands::default(),
        }
    }
    fn push(&mut self, l: f32, r: f32) {
        self.samples[0][self.pos] = l;
        self.samples[1][self.pos] = r;
        self.pos = (self.pos + 1) % N;
    }
    fn analyze(&mut self, active: bool) {
        for c in 0..2 {
            let mut peaks = [0f32; 64];
            if active {
                for i in 0..N {
                    self.buf[i] =
                        Complex32::new(self.samples[c][(self.pos + i) % N] * self.window[i], 0.);
                }
                self.fft
                    .process_with_scratch(&mut self.buf, &mut self.scratch);
                for i in 1..N / 2 {
                    let freq = i as f32 * self.rate / N as f32;
                    if freq > 20000. {
                        break;
                    }
                    let bin = ((freq / 20.).log10() * 64. / 3.).clamp(0., 63.) as usize;
                    let amp = (self.buf[i].norm() * 4. / N as f32).sqrt().min(1.);
                    peaks[bin] = peaks[bin].max(amp);
                }
            }
            for (i, p) in peaks.iter().enumerate() {
                self.bands.channels[c][i] = p.max(self.bands.channels[c][i] * 0.83);
            }
        }
        for i in 0..64 {
            self.bands.channels[2][i] =
                (self.bands.channels[0][i] + self.bands.channels[1][i]) * 0.5;
        }
    }
}
pub struct Loopback {
    client: IAudioClient,
    cap: IAudioCaptureClient,
    analyzer: Analyzer,
    stride: usize,
    channels: usize,
    bits: usize,
}
impl Loopback {
    pub fn open() -> Result<Self> {
        unsafe {
            thread_local! {static COM:bool=unsafe{CoInitializeEx(None,COINIT_MULTITHREADED).is_ok()};}
            let _ = COM.with(|ready| *ready);
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = devices.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            let fmt = client.GetMixFormat()?;
            let f = fmt.read_unaligned();
            let tag = if f.wFormatTag == 65534 && f.cbSize >= 22 {
                (fmt as *const WAVEFORMATEXTENSIBLE)
                    .read_unaligned()
                    .SubFormat
                    .data1 as u16
            } else {
                f.wFormatTag
            };
            let init = client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK,
                2_000_000,
                0,
                fmt,
                None,
            );
            CoTaskMemFree(Some(fmt.cast()));
            init?;
            let bits = f.wBitsPerSample as usize;
            let stride = f.nBlockAlign as usize;
            let channels = f.nChannels as usize;
            if !matches!((tag, bits), (3, 32) | (1, 16))
                || channels == 0
                || stride < channels * bits / 8
            {
                return Err("Формат системного звука не поддержан".into());
            }
            let cap: IAudioCaptureClient = client.GetService()?;
            client.Start()?;
            Ok(Self {
                client,
                cap,
                analyzer: Analyzer::new(f.nSamplesPerSec as f32),
                stride,
                channels,
                bits,
            })
        }
    }
    pub fn poll(&mut self) -> Result<&Bands> {
        unsafe {
            let mut active = false;
            for _ in 0..64 {
                if self.cap.GetNextPacketSize()? == 0 {
                    break;
                }
                let mut ptr = std::ptr::null_mut();
                let mut frames = 0;
                let mut flags = 0;
                self.cap
                    .GetBuffer(&mut ptr, &mut frames, &mut flags, None, None)?;
                if frames > 0 && !ptr.is_null() && flags & 2 == 0 {
                    active = true;
                    for i in 0..frames as usize {
                        let frame = ptr.add(i * self.stride);
                        let sample = |j: usize| {
                            if self.bits == 32 {
                                frame.cast::<f32>().add(j).read_unaligned()
                            } else {
                                frame.cast::<i16>().add(j).read_unaligned() as f32 / 32768.
                            }
                        };
                        self.analyzer
                            .push(sample(0), sample(1.min(self.channels - 1)));
                    }
                }
                self.cap.ReleaseBuffer(frames)?;
            }
            self.analyzer.analyze(active);
            Ok(&self.analyzer.bands)
        }
    }
}
impl Drop for Loopback {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
        }
    }
}
#[test]
fn separates_channels() {
    let mut a = Analyzer::new(48000.);
    for i in 0..N {
        let x = i as f32 * std::f32::consts::TAU / N as f32;
        a.push((4. * x).sin(), (128. * x).sin());
    }
    a.analyze(true);
    for n in [16, 32, 64] {
        let l = a.bands.values(0, n);
        let r = a.bands.values(1, n);
        assert!(l[..n / 4].iter().any(|&v| v > 0.95) && r[..n / 4].iter().all(|&v| v < 0.05));
        assert!(r[n / 2..].iter().any(|&v| v > 0.95));
    }
    assert!(a.bands.bass() > 0.45);
}
