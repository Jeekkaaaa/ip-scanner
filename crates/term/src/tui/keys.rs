//! Клавиши. Всё, что требует терминала целиком (SSH) или рантайма (новый скан),
//! уходит наружу как [`Effect`], остальное меняет состояние на месте.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::actions::{self, Action};
use super::app::{App, Input, Tab, Tone};

pub enum Effect {
    None,
    Quit,
    Rescan,
    /// Программа и аргументы: запустить в этом терминале и вернуться.
    Run(Vec<String>),
}

pub fn handle(app: &mut App, k: KeyEvent) -> Effect {
    if k.modifiers.contains(KeyModifiers::CONTROL) && k.code == KeyCode::Char('c') {
        return Effect::Quit;
    }
    match app.input {
        Input::Filter => {
            filter_key(app, k);
            Effect::None
        }
        Input::User => {
            user_key(app, k);
            Effect::None
        }
        Input::None => normal_key(app, k),
    }
}

fn filter_key(app: &mut App, k: KeyEvent) {
    match k.code {
        KeyCode::Enter => app.input = Input::None,
        KeyCode::Esc => {
            app.filter.clear();
            app.input = Input::None;
        }
        KeyCode::Backspace => {
            app.filter.pop();
        }
        KeyCode::Char(c) => app.filter.push(c),
        _ => return,
    }
    app.refresh();
}

fn user_key(app: &mut App, k: KeyEvent) {
    match k.code {
        KeyCode::Enter => {
            if scanner_actions::valid_user(&app.draft) {
                app.user = std::mem::take(&mut app.draft);
                app.input = Input::None;
                let text = format!("SSH под пользователем {}", app.user);
                app.say(text, Tone::Ok);
            } else {
                app.say("Имя: латиница, цифры, точка, дефис", Tone::Error);
            }
        }
        KeyCode::Esc => app.input = Input::None,
        KeyCode::Backspace => {
            app.draft.pop();
        }
        KeyCode::Char(c) => app.draft.push(c),
        _ => {}
    }
}

fn normal_key(app: &mut App, k: KeyEvent) -> Effect {
    let page = 15;
    match k.code {
        KeyCode::Char('q') => return Effect::Quit,
        KeyCode::Esc if app.help => app.help = false,
        KeyCode::Esc if app.card => app.card = false,
        KeyCode::Esc if !app.filter.is_empty() => {
            app.filter.clear();
            app.refresh();
        }
        KeyCode::Char('?') => app.help = !app.help,
        KeyCode::Char('1') => app.tab = Tab::Table,
        KeyCode::Char('2') => app.tab = Tab::Map,
        KeyCode::Char('3') => app.tab = Tab::Scheme,
        KeyCode::Tab | KeyCode::BackTab => {
            app.tab = match app.tab {
                Tab::Table => Tab::Map,
                Tab::Map => Tab::Scheme,
                Tab::Scheme => Tab::Table,
            }
        }
        KeyCode::Char('/') => app.input = Input::Filter,
        KeyCode::Char('u') => {
            app.draft = app.user.clone();
            app.input = Input::User;
        }
        KeyCode::Char('o') => app.next_sort(),
        KeyCode::Char('O') => {
            app.asc = !app.asc;
            app.refresh();
        }
        KeyCode::Char('R') => return Effect::Rescan,
        KeyCode::Char('p') => app.next_ports(),
        KeyCode::Char('Z') => app.export_zabbix(),
        KeyCode::Up | KeyCode::Char('k') => app.move_by(-1),
        KeyCode::Down | KeyCode::Char('j') => app.move_by(1),
        KeyCode::PageUp => app.move_by(-page),
        KeyCode::PageDown => app.move_by(page),
        KeyCode::Home | KeyCode::Char('g') => app.move_by(isize::MIN / 2),
        KeyCode::End | KeyCode::Char('G') => app.move_by(isize::MAX / 2),
        KeyCode::Left | KeyCode::Char('h') if app.tab == Tab::Map => app.fold(Some(false)),
        KeyCode::Right | KeyCode::Char('l') if app.tab == Tab::Map => app.fold(Some(true)),
        KeyCode::Char(' ') if app.tab == Tab::Map => app.fold(None),
        KeyCode::Enter => {
            if app.current().is_some() {
                app.card = !app.card;
            } else if app.tab == Tab::Map {
                app.fold(None);
            }
        }
        KeyCode::Char('s') => return actions::run(app, Action::Ssh),
        KeyCode::Char('w') => return actions::run(app, Action::Web),
        KeyCode::Char('r') => return actions::run(app, Action::Rdp),
        KeyCode::Char('f') => return actions::run(app, Action::Shares),
        KeyCode::Char('W') => return actions::run(app, Action::Wake),
        KeyCode::Char('c') => return actions::run(app, Action::CopyIp),
        KeyCode::Char('m') => return actions::run(app, Action::CopyMac),
        _ => {}
    }
    Effect::None
}
