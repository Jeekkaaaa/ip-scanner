//! `ipscan` — сканер сети в терминале. Без окна и без графических библиотек,
//! поэтому работает и на сервере по SSH.

mod args;
mod labels;
mod print;
mod scheme;
mod source;
mod tui;
mod update;

use std::io::IsTerminal;
use std::process::ExitCode;

use args::{Mode, Parsed};

fn main() -> ExitCode {
    let parsed = args::parse(std::env::args().skip(1), std::io::stdout().is_terminal());
    let args = match parsed {
        Ok(Parsed::Run(a)) => *a,
        Ok(Parsed::Help) => {
            print!("{}", args::HELP);
            return ExitCode::SUCCESS;
        }
        Ok(Parsed::Version) => {
            println!("ipscan {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        Ok(Parsed::Update) => return update::run(),
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .thread_name("scan")
        .build()
        .expect("не удалось запустить рантайм tokio");

    let result = match args.mode {
        Mode::Tui => tui::run(&args, &rt),
        Mode::Table | Mode::Json | Mode::Csv | Mode::Scheme | Mode::Zabbix(_) => {
            print::run(&args, &rt)
        }
    };
    rt.shutdown_background();
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
