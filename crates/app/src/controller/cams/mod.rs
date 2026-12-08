//! Вкладка «Камеры»: стена кадров. Кадры спрашиваем, только пока она открыта,
//! не чаще раза в 2 с на камеру. Пароль — только в памяти. Камеру, которая
//! отказала в пароле, больше не спрашиваем до нового входа: регистраторы
//! блокируют учётную запись после нескольких неудачных попыток. Отказ — по
//! адресу, не по плитке: каналы регистратора не дают по попытке каждый, и к
//! адресу, который ещё не отдал кадр, идёт один запрос за раз.
//!
//! Пароль по Basic через обычный HTTP уходит открытым текстом: его получают
//! только камеры, найденные по ONVIF или RTSP, остальные — по кнопке на плитке.
//!
//! У регистратора спрашиваем список каналов: каждый канал — своя плитка, а
//! камера, которую нашёл скан, встаёт на карте под регистратор.

mod chans;
mod frames;

use std::collections::HashMap;

use super::*;
use crate::{CamTile, Cams};
use scanner_core::DeviceKind;
use scanner_core::camera::CamInfo;
use scanner_core::camera::recorder::{self as rec, Channel};
use scanner_probes::camsnap::{self, Creds, SnapError, Where};
use scanner_probes::recorder;
use slint::Image;

pub(crate) use frames::{Frame, frame};

/// Номер вкладки в `view`.
pub(super) const VIEW: i32 = 2;
const EVERY: Duration = Duration::from_secs(2);
/// Крупный кадр — чаще: почти живое видео без декодера.
const BIG_EVERY: Duration = Duration::from_secs(1);
const PARALLEL: usize = 4;

/// Плитка: устройство (`ch` = 0) или канал регистратора.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Key {
    ip: Ipv4Addr,
    ch: u16,
}

impl Key {
    fn id(self) -> String {
        match self.ch {
            0 => self.ip.to_string(),
            ch => format!("{}/{ch}", self.ip),
        }
    }

    fn parse(s: &str) -> Option<Self> {
        let (ip, ch) = s.split_once('/').unwrap_or((s, "0"));
        Some(Self {
            ip: ip.parse().ok()?,
            ch: ch.parse().ok()?,
        })
    }
}

enum Msg {
    Frame {
        key: Key,
        big: bool,
        got: Result<(Frame, Where), SnapError>,
    },
    Channels {
        ip: Ipv4Addr,
        got: Result<Vec<Channel>, SnapError>,
    },
    Video(Option<String>),
}

/// Что известно о каналах регистратора.
enum Chans {
    Asking,
    Got(Vec<Channel>),
    Failed,
}

pub(super) struct CamState {
    tiles: Rc<VecModel<CamTile>>,
    creds: RefCell<Arc<Creds>>,
    known: RefCell<HashMap<Key, Where>>,
    failed: RefCell<HashMap<Key, SnapError>>,
    /// Отказ в пароле по адресу (`Auth`, `Plain`): до нового входа не спрашиваем.
    denied: RefCell<HashMap<Ipv4Addr, SnapError>>,
    /// Адреса, которые уже отдали кадр: им можно несколько запросов сразу.
    trusted: RefCell<HashSet<Ipv4Addr>>,
    /// Человек разрешил Basic по HTTP этим адресам.
    plain_ok: RefCell<HashSet<Ipv4Addr>>,
    busy: RefCell<HashSet<Key>>,
    asked: RefCell<HashMap<Key, Instant>>,
    frames: RefCell<HashMap<Key, Image>>,
    chans: RefCell<HashMap<Ipv4Addr, Chans>>,
    tx: mpsc::UnboundedSender<Msg>,
    rx: RefCell<mpsc::UnboundedReceiver<Msg>>,
    sem: Arc<tokio::sync::Semaphore>,
}

impl CamState {
    pub(super) fn new() -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        Self {
            tiles: Rc::new(VecModel::default()),
            creds: RefCell::new(Arc::new(Creds::default())),
            known: RefCell::default(),
            failed: RefCell::default(),
            denied: RefCell::default(),
            trusted: RefCell::default(),
            plain_ok: RefCell::default(),
            busy: RefCell::default(),
            asked: RefCell::default(),
            frames: RefCell::default(),
            chans: RefCell::default(),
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
    g.on_open(move |id| {
        if let Some(c) = w.upgrade() {
            c.cams_open(&id);
        }
    });
    let w = Rc::downgrade(ctl);
    g.on_allow_plain(move |id| {
        if let Some(c) = w.upgrade() {
            c.cams_allow_plain(&id);
        }
    });
    let w = Rc::downgrade(ctl);
    g.on_video(move |id| {
        if let Some(c) = w.upgrade() {
            c.cams_video(&id);
        }
    });
}

/// Состояние плитки по ошибке: «auth», «plain», «none».
fn state_name(e: &SnapError) -> &'static str {
    match e {
        SnapError::Auth => "auth",
        SnapError::Plain => "plain",
        SnapError::NoSnapshot => "none",
    }
}

fn is_cam(h: &Host) -> bool {
    matches!(h.kind, DeviceKind::Camera | DeviceKind::Recorder) && !h.offline
}

fn is_recorder(h: &Host) -> bool {
    h.kind == DeviceKind::Recorder || h.camera.as_ref().is_some_and(|c| c.recorder)
}

impl Ctl {
    /// Камеры из списка устройств: число для вкладки и плитки стены.
    pub(super) fn sync_cams(&self) {
        self.apply_links();
        let frames = self.cams.frames.borrow();
        let failed = self.cams.failed.borrow();
        let denied = self.cams.denied.borrow();
        let tiles: Vec<CamTile> = self
            .cam_tiles()
            .into_iter()
            .map(|mut t| {
                let key = Key::parse(&t.id);
                let f = key.and_then(|k| frames.get(&k));
                t.frame = f.cloned().unwrap_or_default();
                t.has_frame = f.is_some();
                let err = key.and_then(|k| denied.get(&k.ip).or_else(|| failed.get(&k)));
                t.state = match err {
                    Some(e) => state_name(e),
                    None if f.is_some() => "",
                    None => "wait",
                }
                .into();
                t
            })
            .collect();
        drop((frames, failed, denied));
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
        *self.cams.creds.borrow_mut() = Arc::new(Creds {
            user,
            pass,
            basic: false,
        });
        self.cams.failed.borrow_mut().clear();
        self.cams.denied.borrow_mut().clear();
        self.cams.asked.borrow_mut().clear();
        self.cams
            .chans
            .borrow_mut()
            .retain(|_, c| !matches!(c, Chans::Failed));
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

    fn cams_open(&self, id: &str) {
        let Some(ui) = self.ui() else { return };
        let g = ui.global::<Cams>();
        g.set_big(id.into());
        let tile = (0..self.cams.tiles.row_count())
            .filter_map(|i| self.cams.tiles.row_data(i))
            .find(|t| t.id == id)
            .unwrap_or_default();
        g.set_big_ip(tile.ip);
        g.set_big_channel(tile.channel);
        g.set_big_name(tile.name);
        let key = Key::parse(id);
        let f = key.and_then(|k| self.cams.frames.borrow().get(&k).cloned());
        g.set_big_has_frame(f.is_some());
        g.set_big_frame(f.unwrap_or_default());
        if let Some(k) = key {
            // Крупный кадр — сразу, не ждать очереди.
            self.cams.asked.borrow_mut().remove(&k);
        }
    }

    /// Согласие отправить пароль этой камере по Basic через обычный HTTP.
    fn cams_allow_plain(&self, id: &str) {
        let Some(key) = Key::parse(id) else { return };
        let ip = key.ip;
        self.cams.plain_ok.borrow_mut().insert(ip);
        self.cams.denied.borrow_mut().remove(&ip);
        self.cams.failed.borrow_mut().retain(|k, _| k.ip != ip);
        self.cams.asked.borrow_mut().retain(|k, _| k.ip != ip);
        self.cams
            .chans
            .borrow_mut()
            .retain(|k, c| *k != ip || !matches!(c, Chans::Failed));
        self.sync_cams();
    }

    /// Пароль для запросов к этой камере: Basic по HTTP — только найденной по
    /// ONVIF или RTSP или с согласия человека.
    fn creds_for(&self, ip: Ipv4Addr, info: &CamInfo) -> Arc<Creds> {
        let creds = self.cams.creds.borrow().clone();
        let basic = info.onvif.is_some() || info.rtsp || self.cams.plain_ok.borrow().contains(&ip);
        if basic == creds.basic {
            return creds;
        }
        Arc::new(Creds {
            basic,
            ..(*creds).clone()
        })
    }

    fn cams_video(&self, id: &str) {
        let Some(key) = Key::parse(id) else { return };
        let info = self.cam_info(key.ip);
        let creds = self.creds_for(key.ip, &info);
        let ch = self.channel(key);
        if self.is_demo() {
            let url = match &ch {
                Some(c) => {
                    let path = rec::stream_path(rec::family(info.brand.as_deref()), c.no);
                    format!("rtsp://{}:554{}", key.ip, path.unwrap_or_default())
                }
                None => scanner_core::camera::media::stream_url(&info, key.ip, &creds.user),
            };
            return self.toast("video", &url, false);
        }
        let tx = self.cams.tx.clone();
        self.rt.spawn(async move {
            let url = match ch {
                Some(c) => recorder::stream(key.ip, &info, &c, &creds).await,
                None => Some(camsnap::stream(key.ip, &info, &creds).await),
            };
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

    /// Канал регистратора по плитке; у устройства — нет.
    fn channel(&self, key: Key) -> Option<Channel> {
        if key.ch == 0 {
            return None;
        }
        match self.cams.chans.borrow().get(&key.ip) {
            Some(Chans::Got(list)) => list.iter().find(|c| c.no == key.ch).cloned(),
            _ => None,
        }
    }
}
