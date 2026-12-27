//! Своя полоса заголовка (ui/views/title-bar.slint): окно без рамки системы —
//! перенос, края, свернуть, развернуть, закрыть, — клавиши Ctrl+K и Ctrl+B, ширина
//! левой колонки и плашка «этот компьютер».

use super::*;
use crate::Chrome;
use slint::platform::{PointerEventButton, WindowEvent as SlintEvent};
use slint::winit_030::{EventResult, WinitWindowAccessor, winit};
use winit::event::{ElementState, WindowEvent};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::window::ResizeDirection;

/// Порядок — как номера краёв в `Chrome.resize` (chrome-state.slint).
const EDGES: [ResizeDirection; 8] = [
    ResizeDirection::East,
    ResizeDirection::North,
    ResizeDirection::NorthEast,
    ResizeDirection::NorthWest,
    ResizeDirection::South,
    ResizeDirection::SouthEast,
    ResizeDirection::SouthWest,
    ResizeDirection::West,
];

const SIDE_DEFAULT: u32 = 272;

/// Ширина колонки из настроек: 0 — не меняли, остальное — в пределах окна.
fn side_width(saved: u32) -> u32 {
    if saved == 0 {
        SIDE_DEFAULT
    } else {
        saved.clamp(240, 480)
    }
}

/// Отдать окно системе: тянуть за полосу (`edge` = None) или за край. Отпускание
/// кнопки система забирает себе, поэтому окну сообщаем о нём сами — иначе полоса
/// считает себя нажатой и наведение не работает до следующего щелчка.
fn os_drag(ui: &AppWindow, edge: Option<ResizeDirection>) {
    ui.window().with_winit_window(|w| {
        #[cfg(windows)]
        crate::win_drag::start(w, edge);
        #[cfg(not(windows))]
        let _ = match edge {
            Some(dir) => w.drag_resize_window(dir),
            None => w.drag_window(),
        };
    });
    let weak = ui.as_weak();
    Timer::single_shot(Duration::ZERO, move || {
        if let Some(ui) = weak.upgrade() {
            ui.window().dispatch_event(SlintEvent::PointerReleased {
                position: slint::LogicalPosition::new(-10.0, -10.0),
                button: PointerEventButton::Left,
            });
            ui.window().dispatch_event(SlintEvent::PointerExited);
        }
    });
}

pub(super) fn wire(ui: &AppWindow, ctl: &Rc<Ctl>) {
    let g = ui.global::<Chrome>();
    {
        let s = ctl.settings.borrow();
        g.set_side_hidden(s.sidebar_hidden);
        g.set_side_width(side_width(s.sidebar_width) as f32);
    }
    let w = Rc::downgrade(ctl);
    g.on_side_saved(move || {
        if let Some(c) = w.upgrade() {
            c.save_side();
        }
    });
    let w = Rc::downgrade(ctl);
    ui.on_show_this_pc(move || {
        if let (Some(c), Some(ui)) = (w.upgrade(), w.upgrade().and_then(|c| c.ui())) {
            c.show_this_pc(&ui.global::<Chrome>().get_this_ip());
        }
    });
    wire_window(ui, ctl);
}

fn wire_window(ui: &AppWindow, ctl: &Rc<Ctl>) {
    let g = ui.global::<Chrome>();
    let weak = ui.as_weak();
    g.on_drag(move || {
        if let Some(ui) = weak.upgrade() {
            os_drag(&ui, None);
        }
    });
    let weak = ui.as_weak();
    g.on_resize(move |edge| {
        if let (Some(ui), Some(&dir)) = (weak.upgrade(), EDGES.get(edge as usize)) {
            os_drag(&ui, Some(dir));
        }
    });
    let weak = ui.as_weak();
    g.on_minimize(move || {
        if let Some(ui) = weak.upgrade() {
            ui.window().set_minimized(true);
        }
    });
    let weak = ui.as_weak();
    g.on_toggle_max(move || {
        let Some(ui) = weak.upgrade() else { return };
        let w = ui.window();
        w.set_maximized(!w.is_maximized());
        ui.global::<Chrome>().set_maximized(w.is_maximized());
    });
    let weak = ui.as_weak();
    g.on_close(move || {
        if let Some(ui) = weak.upgrade() {
            ui.window().dispatch_event(SlintEvent::CloseRequested);
        }
    });

    // Клавиши — по месту на клавиатуре, а не по букве: работают в любой раскладке.
    let weak = ui.as_weak();
    let ctl = Rc::downgrade(ctl);
    let mut mods = ModifiersState::empty();
    let mut shown = false;
    ui.window().on_winit_window_event(move |w, ev| {
        // На первом событии: до показа winit-окна ещё нет.
        if !shown {
            shown = true;
            w.with_winit_window(|w| {
                // Тень окна без рамки.
                #[cfg(windows)]
                {
                    use winit::platform::windows::WindowExtWindows;
                    w.set_undecorated_shadow(true);
                }
                crate::window_place::keep_on_screen(w);
            });
        }
        let Some(ui) = weak.upgrade() else {
            return EventResult::Propagate;
        };
        let g = ui.global::<Chrome>();
        match ev {
            WindowEvent::ModifiersChanged(m) => mods = m.state(),
            // Развернули двойным щелчком, Win+↑ или прилипанием к краю.
            WindowEvent::Resized(_) => {
                g.set_maximized(w.is_maximized());
                crate::window_place::changed(&ui);
            }
            WindowEvent::Moved(_) => crate::window_place::changed(&ui),
            WindowEvent::KeyboardInput { event, .. }
                if event.state == ElementState::Pressed && mods == ModifiersState::CONTROL =>
            {
                match event.physical_key {
                    // Под окном настроек или Zabbix поиска не видно.
                    PhysicalKey::Code(KeyCode::KeyK)
                        if !ui.get_settings_open() && !ui.global::<Zbx>().get_dialog() =>
                    {
                        g.set_focus_search(g.get_focus_search() + 1);
                        return EventResult::PreventDefault;
                    }
                    PhysicalKey::Code(KeyCode::KeyB) => {
                        g.set_side_hidden(!g.get_side_hidden());
                        if let Some(c) = ctl.upgrade() {
                            c.save_side();
                        }
                        return EventResult::PreventDefault;
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        EventResult::Propagate
    });
}

impl Ctl {
    fn save_side(&self) {
        let Some(ui) = self.ui() else { return };
        let g = ui.global::<Chrome>();
        g.set_rail_tip("".into());
        let (hidden, width) = (g.get_side_hidden(), g.get_side_width().round() as u32);
        let mut s = self.settings.borrow_mut();
        if (s.sidebar_hidden, side_width(s.sidebar_width)) != (hidden, width) {
            s.sidebar_hidden = hidden;
            s.sidebar_width = width;
            s.save();
        }
    }

    /// «OFFICE-PC · 192.168.0.10»: адрес — в сети, через которую идёт интернет.
    pub(super) fn refresh_this_pc(&self) {
        let Some(ui) = self.ui() else { return };
        let st = self.st.borrow();
        let own = || st.nets.iter().filter(|n| !n.is_routed());
        let ip = own()
            .find(|n| n.is_default)
            .or(own().next())
            .map(|n| n.addr.to_string());
        let text = match (computer_name(), &ip) {
            (Some(n), Some(ip)) => format!("{n} · {ip}"),
            (n, ip) => n.or(ip.clone()).unwrap_or_default(),
        };
        let g = ui.global::<Chrome>();
        g.set_this_pc(text.into());
        g.set_this_ip(ip.unwrap_or_default().into());
    }

    /// Открыть карточку этого компьютера; до скана её ещё нет.
    fn show_this_pc(&self, ip: &str) {
        let known = ip
            .parse::<Ipv4Addr>()
            .is_ok_and(|ip| self.st.borrow().hosts.contains_key(&ip));
        if known {
            self.select(ip);
        } else if !ip.is_empty() {
            self.copy(ip);
        }
    }
}

fn computer_name() -> Option<String> {
    std::env::var("COMPUTERNAME")
        .ok()
        .or_else(|| std::fs::read_to_string("/etc/hostname").ok())
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn side_width_has_default_and_limits() {
        assert_eq!(side_width(0), 272);
        assert_eq!(side_width(300), 300);
        assert_eq!((side_width(10), side_width(9000)), (240, 480));
    }
}
