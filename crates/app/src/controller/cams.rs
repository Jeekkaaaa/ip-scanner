//! Вкладка «Камеры»: стена кадров. Кадры спрашиваем, только пока она открыта,
//! не чаще раза в 2 с на камеру. Пароль — только в памяти. Камеру, которая
//! отказала в пароле, больше не спрашиваем до нового входа: регистраторы
//! блокируют учётную запись после нескольких неудачных попыток.

use std::collections::HashMap;

use super::*;
use crate::{CamTile, Cams};
use scanner_core::DeviceKind;
use scanner_core::camera::CamInfo;
use scanner_probes::camsnap::{self, Creds, SnapError, Where};
use slint::{Image, Rgb8Pixel, SharedPixelBuffer};

/// Номер вкладки в `view`.
pub(super) const VIEW: i32 = 2;
const EVERY: Duration = Duration::from_secs(2);
const PARALLEL: usize = 4;
/// Ширина кадра в плитке; крупно — как отдала камера.
const TILE_W: usize = 960;

pub(crate) struct Frame {
    w: usize,
    h: usize,
    rgb: Vec<u8>,
}

enum Msg {
    Frame {
        ip: Ipv4Addr,
        big: bool,
        got: Result<(Frame, Where), SnapError>,
    },
    Video(String),
}

pub(super) struct CamState {
    tiles: Rc<VecModel<CamTile>>,
    creds: RefCell<Arc<Creds>>,
    known: RefCell<HashMap<Ipv4Addr, Where>>,
    failed: RefCell<HashMap<Ipv4Addr, SnapError>>,
    busy: RefCell<HashSet<Ipv4Addr>>,
    asked: RefCell<HashMap<Ipv4Addr, Instant>>,
    frames: RefCell<HashMap<Ipv4Addr, Image>>,
    tx: mpsc::UnboundedSender<Msg>,
    rx: RefCell<mpsc::UnboundedReceiver<Msg>>,
    sem: Arc<tokio::sync::Semaphore>,
}

impl CamState {
    pub(super) fn new() -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        Self {
            tiles: Rc::new(VecModel::default()),
            creds: RefCell::new(Arc::new(Creds {
                user: String::new(),
                pass: String::new(),
            })),
            known: RefCell::default(),
            failed: RefCell::default(),
            busy: RefCell::default(),
            asked: RefCell::default(),
            frames: RefCell::default(),
            tx,
            rx: RefCell::new(rx),
            sem: Arc::new(tokio::sync::Semaphore::new(PARALLEL)),
        }
    }
}

pub(super) fn wire(ui: &AppWindow, ctl: &Rc<Ctl>) {
    let g = ui.global::<Cams>();
    g.set_tiles(ModelRc::from(ctl.cams.tiles.clone()));
    let user = ctl.settings.borrow().camera_user.clone();
    if !user.is_empty() {
        g.set_user(user.into());
    }
    let w = Rc::downgrade(ctl);
    g.on_login(move || {
        if let Some(c) = w.upgrade() {
            c.cams_login();
        }
    });
    let w = Rc::downgrade(ctl);
    g.on_open(move |ip| {
        if let Some(c) = w.upgrade() {
            c.cams_open(&ip);
        }
    });
    let w = Rc::downgrade(ctl);
    g.on_video(move |ip| {
        if let Some(c) = w.upgrade() {
            c.cams_video(&ip);
        }
    });
}

fn is_cam(h: &Host) -> bool {
    matches!(h.kind, DeviceKind::Camera | DeviceKind::Recorder) && !h.offline
}

impl Ctl {
    /// Камеры из списка устройств: число для вкладки и плитки стены.
    pub(super) fn sync_cams(&self) {
        let st = self.st.borrow();
        let mut cams: Vec<&Host> = st.hosts.values().filter(|h| is_cam(h)).collect();
        cams.sort_by_key(|h| h.ip);
        let frames = self.cams.frames.borrow();
        let failed = self.cams.failed.borrow();
        let tiles: Vec<CamTile> = cams
            .iter()
            .map(|h| {
                let f = frames.get(&h.ip);
                CamTile {
                    ip: h.ip.to_string().into(),
                    name: h.display_name().unwrap_or("").into(),
                    kind: h.kind.key().into(),
                    frame: f.cloned().unwrap_or_default(),
                    has_frame: f.is_some(),
                    state: match failed.get(&h.ip) {
                        Some(SnapError::Auth) => "auth",
                        Some(SnapError::NoSnapshot) => "none",
                        None if f.is_some() => "",
                        None => "wait",
                    }
                    .into(),
                }
            })
            .collect();
        drop((frames, failed));
        let count = tiles.len() as i32;
        self.cams.tiles.set_vec(tiles);
        if let Some(ui) = self.ui() {
            ui.set_cam_count(count);
            if count == 0 && ui.get_view() == VIEW {
                ui.set_view(0);
            }
        }
    }

    fn cams_login(&self) {
        let Some(ui) = self.ui() else { return };
        let g = ui.global::<Cams>();
        let user = g.get_user().trim().to_string();
        if !user.is_empty() && !scanner_core::camera::media::valid_user(&user) {
            return self.toast(
                "error",
                "имя пользователя: латиница, цифры, точка, дефис",
                true,
            );
        }
        let pass = g.get_pass().to_string();
        if self.settings.borrow().camera_user != user {
            let mut s = self.settings.borrow_mut();
            s.camera_user = user.clone();
            s.save();
        }
        self.remember_key(crate::secrets::Key::Camera, &pass);
        *self.cams.creds.borrow_mut() = Arc::new(Creds { user, pass });
        self.cams.failed.borrow_mut().clear();
        self.cams.asked.borrow_mut().clear();
        self.sync_cams();
    }

    /// Пароль камер из хранилища системы при запуске.
    pub(super) fn restore_cam_pass(&self, pass: &str) {
        if let Some(ui) = self.ui() {
            ui.global::<Cams>().set_pass(pass.into());
        }
        self.cams_login();
    }

    pub(super) fn cam_pass(&self) -> String {
        self.cams.creds.borrow().pass.clone()
    }

    fn cams_open(&self, ip: &str) {
        let Some(ui) = self.ui() else { return };
        let g = ui.global::<Cams>();
        g.set_big(ip.into());
        let name = ip.parse().ok().and_then(|ip| {
            self.st
                .borrow()
                .hosts
                .get(&ip)
                .and_then(|h| h.display_name().map(str::to_owned))
        });
        g.set_big_name(name.unwrap_or_default().into());
        let f = ip
            .parse()
            .ok()
            .and_then(|ip| self.cams.frames.borrow().get(&ip).cloned());
        g.set_big_has_frame(f.is_some());
        g.set_big_frame(f.unwrap_or_default());
        if let Ok(ip) = ip.parse() {
            // Крупный кадр — сразу, не ждать очереди.
            self.cams.asked.borrow_mut().remove(&ip);
        }
    }

    fn cams_video(&self, ip: &str) {
        let Ok(ip) = ip.parse::<Ipv4Addr>() else {
            return;
        };
        let info = self.cam_info(ip);
        let creds = self.cams.creds.borrow().clone();
        if self.is_demo() {
            let url = scanner_core::camera::media::stream_url(&info, ip, &creds.user);
            return self.toast("video", &url, false);
        }
        let tx = self.cams.tx.clone();
        self.rt.spawn(async move {
            let url = camsnap::stream(ip, &info, &creds).await;
            let _ = tx.send(Msg::Video(url));
        });
    }

    fn cam_info(&self, ip: Ipv4Addr) -> CamInfo {
        let st = self.st.borrow();
        st.hosts
            .get(&ip)
            .and_then(|h| h.camera.clone())
            .unwrap_or_default()
    }

    /// Из `on_tick`: принять кадры и спросить новые, если вкладка открыта.
    pub(super) fn tick_cams(&self) {
        self.take_cams();
        let Some(ui) = self.ui() else { return };
        if ui.get_view() != VIEW {
            return;
        }
        let big: Option<Ipv4Addr> = ui.global::<Cams>().get_big().parse().ok();
        let due: Vec<Ipv4Addr> = {
            let st = self.st.borrow();
            let asked = self.cams.asked.borrow();
            let busy = self.cams.busy.borrow();
            let failed = self.cams.failed.borrow();
            st.hosts
                .values()
                .filter(|h| is_cam(h) && big.is_none_or(|b| b == h.ip))
                .map(|h| h.ip)
                .filter(|ip| !busy.contains(ip) && !failed.contains_key(ip))
                .filter(|ip| asked.get(ip).is_none_or(|t| t.elapsed() >= EVERY))
                .collect()
        };
        for ip in due {
            self.ask_frame(ip, big == Some(ip));
        }
    }

    fn ask_frame(&self, ip: Ipv4Addr, big: bool) {
        self.cams.asked.borrow_mut().insert(ip, Instant::now());
        if self.is_demo() {
            let f = crate::demo::camera_frame(ip, unix_now());
            let w = Where {
                port: 80,
                path: "/demo".into(),
            };
            return self.put_frame(ip, big, Ok((f, w)));
        }
        self.cams.busy.borrow_mut().insert(ip);
        let info = self.cam_info(ip);
        let creds = self.cams.creds.borrow().clone();
        let known = self.cams.known.borrow().get(&ip).cloned();
        let (tx, sem) = (self.cams.tx.clone(), self.cams.sem.clone());
        self.rt.spawn(async move {
            let _permit = sem.acquire().await;
            let got = match camsnap::snapshot(ip, &info, &creds, known.as_ref()).await {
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
            let _ = tx.send(Msg::Frame { ip, big, got });
        });
    }

    fn take_cams(&self) {
        let msgs: Vec<Msg> = {
            let mut rx = self.cams.rx.borrow_mut();
            std::iter::from_fn(|| rx.try_recv().ok()).collect()
        };
        for m in msgs {
            match m {
                Msg::Frame { ip, big, got } => {
                    self.cams.busy.borrow_mut().remove(&ip);
                    self.put_frame(ip, big, got);
                }
                Msg::Video(url) => match scanner_actions::video(&url) {
                    Ok(()) => self.toast("video", &url, false),
                    Err(e) => self.toast("error", &e.to_string(), true),
                },
            }
        }
    }

    fn put_frame(&self, ip: Ipv4Addr, big: bool, got: Result<(Frame, Where), SnapError>) {
        match got {
            Ok((f, w)) => {
                self.cams.known.borrow_mut().insert(ip, w);
                let img = Image::from_rgb8(SharedPixelBuffer::<Rgb8Pixel>::clone_from_slice(
                    &f.rgb, f.w as u32, f.h as u32,
                ));
                if let Some(ui) = self.ui() {
                    let g = ui.global::<Cams>();
                    if big && g.get_big() == ip.to_string().as_str() {
                        g.set_big_frame(img.clone());
                        g.set_big_has_frame(true);
                    }
                }
                self.cams.frames.borrow_mut().insert(ip, img);
            }
            Err(e) => {
                self.cams.failed.borrow_mut().insert(ip, e);
            }
        }
        self.update_tile(ip);
    }

    fn update_tile(&self, ip: Ipv4Addr) {
        let key = ip.to_string();
        let Some(i) = (0..self.cams.tiles.row_count()).find(|&i| {
            self.cams
                .tiles
                .row_data(i)
                .is_some_and(|t| t.ip == key.as_str())
        }) else {
            return self.sync_cams();
        };
        let Some(mut t) = self.cams.tiles.row_data(i) else {
            return;
        };
        if let Some(img) = self.cams.frames.borrow().get(&ip) {
            t.frame = img.clone();
            t.has_frame = true;
        }
        t.state = match self.cams.failed.borrow().get(&ip) {
            Some(SnapError::Auth) => "auth".into(),
            Some(SnapError::NoSnapshot) if !t.has_frame => "none".into(),
            _ => "".into(),
        };
        self.cams.tiles.set_row_data(i, t);
    }
}

/// JPEG в RGB; шире `max_w` — уменьшить (каждый n-й пиксель).
fn decode(jpeg: &[u8], max_w: usize) -> Option<Frame> {
    use zune_core::bytestream::ZCursor;
    use zune_core::colorspace::ColorSpace;
    use zune_core::options::DecoderOptions;
    let opts = DecoderOptions::default()
        .jpeg_set_out_colorspace(ColorSpace::RGB)
        .set_max_width(8192)
        .set_max_height(8192);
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
}
