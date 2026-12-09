//! Кадры стены: когда спросить, принять, разжать JPEG.

use super::*;
use slint::{Rgb8Pixel, SharedPixelBuffer};

/// Ширина кадра в плитке; крупно — как отдала камера.
const TILE_W: usize = 960;

pub(crate) struct Frame {
    w: usize,
    h: usize,
    rgb: Vec<u8>,
}

impl Ctl {
    /// Из `on_tick`: принять кадры и спросить новые, если вкладка открыта.
    pub(in crate::controller) fn tick_cams(&self) {
        self.take_cams();
        let Some(ui) = self.ui() else { return };
        if ui.get_view() != VIEW {
            return;
        }
        self.ask_channels();
        let big = Key::parse(&ui.global::<Cams>().get_big());
        let due: Vec<Key> = {
            let asked = self.cams.asked.borrow();
            let busy = self.cams.busy.borrow();
            let failed = self.cams.failed.borrow();
            let denied = self.cams.denied.borrow();
            let trusted = self.cams.trusted.borrow();
            let chans = self.cams.chans.borrow();
            // Адрес, ещё не отдавший кадр, — по одному запросу: неверный пароль
            // не должен уйти сразу с нескольких каналов.
            let mut probing: HashSet<Ipv4Addr> = busy
                .iter()
                .map(|k| k.ip)
                .chain(
                    chans
                        .iter()
                        .filter(|(_, c)| matches!(c, Chans::Asking))
                        .map(|(ip, _)| *ip),
                )
                .filter(|ip| !trusted.contains(ip))
                .collect();
            (0..self.cams.tiles.row_count())
                .filter_map(|i| self.cams.tiles.row_data(i))
                .filter_map(|t| Key::parse(&t.id))
                .filter(|k| big.is_none_or(|b| b == *k))
                .filter(|k| !busy.contains(k) && !failed.contains_key(k))
                .filter(|k| !denied.contains_key(&k.ip))
                .filter(|k| {
                    let every = if big == Some(*k) { BIG_EVERY } else { EVERY };
                    asked.get(k).is_none_or(|t| t.elapsed() >= every)
                })
                .filter(|k| trusted.contains(&k.ip) || probing.insert(k.ip))
                .collect()
        };
        for key in due {
            self.ask_frame(key, big == Some(key));
        }
    }

    fn ask_frame(&self, key: Key, big: bool) {
        self.cams.asked.borrow_mut().insert(key, Instant::now());
        if self.is_demo() {
            // У каналов регистратора — свои картинки.
            let seed = Ipv4Addr::from(u32::from(key.ip).wrapping_add(u32::from(key.ch) * 7));
            let f = crate::demo::camera_frame(seed, unix_now());
            let w = Where {
                port: 80,
                path: "/demo".into(),
            };
            return self.put_frame(key, big, Ok((f, w)));
        }
        let ch = self.channel(key);
        if key.ch != 0 && ch.is_none() {
            return;
        }
        self.cams.busy.borrow_mut().insert(key);
        let info = self.cam_info(key.ip);
        let creds = self.creds_for(key.ip, &info);
        let known = self.cams.known.borrow().get(&key).cloned();
        let (tx, sem) = (self.cams.tx.clone(), self.cams.sem.clone());
        self.rt.spawn(async move {
            let _permit = sem.acquire().await;
            let snap = match &ch {
                Some(c) => recorder::snapshot(key.ip, &info, c, &creds, known.as_ref()).await,
                None => camsnap::snapshot(key.ip, &info, &creds, known.as_ref()).await,
            };
            let got = match snap {
                Ok((jpeg, w)) => {
                    let max = if big { usize::MAX } else { TILE_W };
                    tokio::task::spawn_blocking(move || decode(&jpeg, max))
                        .await
                        .ok()
                        .flatten()
                        .map(|f| (f, w))
                        .ok_or(SnapError::NoSnapshot)
                }
                Err(e) => Err(e),
            };
            let _ = tx.send(Msg::Frame { key, big, got });
        });
    }

    fn take_cams(&self) {
        let msgs: Vec<Msg> = {
            let mut rx = self.cams.rx.borrow_mut();
            std::iter::from_fn(|| rx.try_recv().ok()).collect()
        };
        for m in msgs {
            match m {
                Msg::Frame { key, big, got } => {
                    self.cams.busy.borrow_mut().remove(&key);
                    self.put_frame(key, big, got);
                }
                Msg::Channels { ip, got } => self.put_channels(ip, got),
                Msg::Video(None) => self.toast("error", "регистратор не дал ссылку на поток", true),
                Msg::Video(Some(url)) => match scanner_actions::video(&url) {
                    Ok(()) => self.toast("video", &url, false),
                    Err(e) => self.toast("error", &e.to_string(), true),
                },
            }
        }
    }

    fn put_frame(&self, key: Key, big: bool, got: Result<(Frame, Where), SnapError>) {
        match got {
            Ok((f, w)) => {
                self.cams.trusted.borrow_mut().insert(key.ip);
                self.cams.known.borrow_mut().insert(key, w);
                let img = Image::from_rgb8(SharedPixelBuffer::<Rgb8Pixel>::clone_from_slice(
                    &f.rgb, f.w as u32, f.h as u32,
                ));
                if let Some(ui) = self.ui() {
                    let g = ui.global::<Cams>();
                    if big && g.get_big() == key.id().as_str() {
                        g.set_big_frame(img.clone());
                        g.set_big_has_frame(true);
                    }
                }
                self.cams.frames.borrow_mut().insert(key, img);
            }
            Err(e) => {
                if matches!(e, SnapError::Auth | SnapError::Plain) {
                    self.cams.denied.borrow_mut().insert(key.ip, e.clone());
                }
                self.cams.failed.borrow_mut().insert(key, e);
            }
        }
        self.update_tile(key);
    }

    fn update_tile(&self, key: Key) {
        let id = key.id();
        let Some(i) = (0..self.cams.tiles.row_count()).find(|&i| {
            self.cams
                .tiles
                .row_data(i)
                .is_some_and(|t| t.id == id.as_str())
        }) else {
            return self.sync_cams();
        };
        let Some(mut t) = self.cams.tiles.row_data(i) else {
            return;
        };
        if let Some(img) = self.cams.frames.borrow().get(&key) {
            t.frame = img.clone();
            t.has_frame = true;
        }
        let denied = self.cams.denied.borrow().get(&key.ip).cloned();
        t.state = match denied.or_else(|| self.cams.failed.borrow().get(&key).cloned()) {
            Some(SnapError::NoSnapshot) if t.has_frame => "".into(),
            Some(e) => state_name(&e).into(),
            None => "".into(),
        };
        self.cams.tiles.set_row_data(i, t);
    }
}

/// JPEG в RGB; шире `max_w` — уменьшить (каждый n-й пиксель).
fn decode(jpeg: &[u8], max_w: usize) -> Option<Frame> {
    use zune_core::bytestream::ZCursor;
    use zune_core::colorspace::ColorSpace;
    use zune_core::options::DecoderOptions;
    // Уменьшать при разжатии zune-jpeg не умеет, поэтому для плитки предел
    // меньше: кадр больше 4096 px (12 Мп и выше) не займёт память на стене.
    let side = if max_w == usize::MAX { 8192 } else { 4096 };
    let opts = DecoderOptions::default()
        .jpeg_set_out_colorspace(ColorSpace::RGB)
        .set_max_width(side)
        .set_max_height(side);
    let mut d = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(jpeg), opts);
    let rgb = d.decode().ok()?;
    let (w, h) = d.dimensions()?;
    if rgb.len() != w * h * 3 {
        return None;
    }
    Some(shrink(Frame { w, h, rgb }, max_w))
}

fn shrink(f: Frame, max_w: usize) -> Frame {
    if f.w <= max_w {
        return f;
    }
    let step = f.w.div_ceil(max_w);
    let (w, h) = (f.w / step, f.h / step);
    let mut rgb = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        for x in 0..w {
            let i = ((y * step) * f.w + x * step) * 3;
            rgb.extend_from_slice(&f.rgb[i..i + 3]);
        }
    }
    Frame { w, h, rgb }
}

/// Кадр из готовых пикселей (демо).
pub(crate) fn frame(w: usize, h: usize, rgb: Vec<u8>) -> Frame {
    Frame { w, h, rgb }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shrinks_wide_frames() {
        let f = Frame {
            w: 4,
            h: 2,
            rgb: (0..24).collect(),
        };
        let s = shrink(f, 2);
        assert_eq!((s.w, s.h), (2, 1));
        assert_eq!(s.rgb, vec![0, 1, 2, 6, 7, 8]);
        assert!(decode(b"not a jpeg", 100).is_none());
    }

    #[test]
    fn tile_keys() {
        let k = Key::parse("10.0.0.9/3").unwrap();
        assert_eq!((k.ip, k.ch), (Ipv4Addr::new(10, 0, 0, 9), 3));
        assert_eq!(k.id(), "10.0.0.9/3");
        assert_eq!(Key::parse("10.0.0.9").unwrap().id(), "10.0.0.9");
        assert!(Key::parse("").is_none());
    }
}
