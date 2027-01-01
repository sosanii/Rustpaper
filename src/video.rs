use crate::{scene::Layer, Result};
use std::path::{Path, PathBuf};
use windows::{
    core::HSTRING,
    Win32::{Media::MediaFoundation::*, System::Com::*},
};
const STREAM: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

pub struct Video {
    reader: IMFSourceReader,
    w: usize,
    h: usize,
    step: f32,
    flip: bool,
    stride: usize,
}
impl Video {
    pub fn open(path: &Path) -> Result<Self> {
        unsafe {
            thread_local! {static READY:bool=unsafe{
            let _=CoInitializeEx(None,COINIT_MULTITHREADED);
            MFStartup(MF_VERSION,MFSTARTUP_FULL).is_ok()
            };}
            if !READY.with(|b| *b) {
                return Err("Media Foundation недоступна".into());
            }
            let mut attrs = None;
            MFCreateAttributes(&mut attrs, 1)?;
            let attrs = attrs.unwrap();
            attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
            let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path.as_os_str()), &attrs)?;
            reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as _, false)?;
            reader.SetStreamSelection(STREAM, true)?;
            let mt = MFCreateMediaType()?;
            mt.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            mt.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
            reader.SetCurrentMediaType(STREAM, None, &mt)?;
            let fmt = reader.GetCurrentMediaType(STREAM)?;
            let size = fmt.GetUINT64(&MF_MT_FRAME_SIZE)?;
            let w = (size >> 32) as usize;
            let h = size as u32 as usize;
            if w == 0 || h == 0 || w > 8192 || h > 8192 {
                return Err("Некорректное разрешение".into());
            }
            let fps = fmt.GetUINT64(&MF_MT_FRAME_RATE).unwrap_or((30 << 32) | 1);
            let step = (fps as u32 as f32 / (fps >> 32).max(1) as f32).clamp(0.004, 1.);
            let flip = (fmt.GetUINT32(&MF_MT_DEFAULT_STRIDE).unwrap_or(0) as i32) < 0;
            Ok(Self {
                reader,
                w,
                h,
                step,
                flip,
                stride: (fmt.GetUINT32(&MF_MT_DEFAULT_STRIDE).unwrap_or(0) as i32).unsigned_abs()
                    as usize,
            })
        }
    }
    fn read(&self) -> Result<Option<Layer>> {
        unsafe {
            for _ in 0..64 {
                let mut flags = 0;
                let mut sample = None;
                self.reader.ReadSample(
                    STREAM,
                    0,
                    None,
                    Some(&mut flags),
                    None,
                    Some(&mut sample),
                )?;
                if flags & 2 != 0 {
                    return Ok(None);
                }
                let Some(sample) = sample else { continue };
                let buf = sample.ConvertToContiguousBuffer()?;
                let (mut ptr, mut len) = (std::ptr::null_mut(), 0);
                buf.Lock(&mut ptr, None, Some(&mut len))?;
                let count = self.w * self.h * 4;
                if (len as usize) < count || ptr.is_null() {
                    buf.Unlock()?;
                    return Err(format!("Размер видеокадра {len}, ожидалось {count}").into());
                }
                let row = self.w * 4;
                let stride = self.stride.max(row);
                let mut data = if stride > row && stride * self.h <= len as usize {
                    let mut pixels = Vec::with_capacity(count);
                    for line in
                        std::slice::from_raw_parts(ptr, stride * self.h).chunks_exact(stride)
                    {
                        pixels.extend_from_slice(&line[..row]);
                    }
                    pixels
                } else {
                    std::slice::from_raw_parts(ptr, count).to_vec()
                };
                buf.Unlock()?;
                if self.flip {
                    let row = self.w * 4;
                    for y in 0..self.h / 2 {
                        let (a, b) = data.split_at_mut((self.h - 1 - y) * row);
                        a[y * row..(y + 1) * row].swap_with_slice(&mut b[..row]);
                    }
                }
                return Ok(Some(Layer {
                    data,
                    w: self.w as _,
                    h: self.h as _,
                    format: glow::BGRA,
                }));
            }
            Err("Ошибка декодирования".into())
        }
    }
    pub fn first(&self) -> Result<Layer> {
        let mut frame = self.read()?.ok_or("Пустое видео")?;
        for px in frame.data.chunks_exact_mut(4) {
            px.swap(0, 2);
            px[3] = 255;
        }
        frame.format = glow::RGBA;
        Ok(frame)
    }
}

use image::AnimationDecoder;
enum Stream {
    Movie(Video),
    Gif(image::Frames<'static>),
}
pub struct Animation {
    file: PathBuf,
    stream: Stream,
    next: f32,
}
impl Animation {
    pub fn open(item: &crate::library::Item) -> Result<Option<Self>> {
        let file = item.file();
        let stream = match item.kind.as_str() {
            "video" => Stream::Movie(Video::open(&file)?),
            "gif" => Stream::Gif(Self::gif(&file)?),
            _ => return Ok(None),
        };
        Ok(Some(Self {
            file,
            stream,
            next: 0.,
        }))
    }
    fn gif(p: &Path) -> Result<image::Frames<'static>> {
        Ok(
            image::codecs::gif::GifDecoder::new(std::io::BufReader::new(std::fs::File::open(p)?))?
                .into_frames(),
        )
    }
    pub fn frame(&mut self, t: f32) -> Result<Option<Layer>> {
        let mut result = None;
        for _ in 0..8 {
            if t < self.next {
                break;
            }
            match &mut self.stream {
                Stream::Movie(movie) => {
                    let layer = match movie.read()? {
                        Some(l) => l,
                        None => {
                            *movie = Video::open(&self.file)?;
                            movie.read()?.ok_or("Пустое видео")?
                        }
                    };
                    self.next += movie.step;
                    result = Some(layer);
                }
                Stream::Gif(gif) => {
                    let f = match gif.next() {
                        Some(f) => f?,
                        None => {
                            *gif = Self::gif(&self.file)?;
                            gif.next().ok_or("Пустой GIF")??
                        }
                    };
                    let (a, b) = f.delay().numer_denom_ms();
                    self.next += (a as f32 / b as f32 / 1000.).max(0.02);
                    let img = f.into_buffer();
                    result = Some(Layer {
                        w: img.width() as _,
                        h: img.height() as _,
                        format: glow::RGBA,
                        data: img.into_raw(),
                    });
                }
            }
        }
        if self.next < t {
            self.next = t
        }
        Ok(result)
    }
}
