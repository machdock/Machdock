#![windows_subsystem = "windows"]

mod brainclient;
mod airdrop;
mod bundle;
mod catalog;
mod chrome;
mod coreapp;
mod dmg;
mod dmgfs;
mod freefall;
mod icon;
mod install;
mod macrt;
mod model;
mod oss;
mod pybrain;
mod runcmd;
mod ui;
mod update;
#[macro_use]
mod i18n;
mod winget;

#[cfg(test)]
mod tests;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    // MACHDOCK_LANG picks the language for one start (tests, pictures)
    i18n::set(&std::env::var("MACHDOCK_LANG").unwrap_or_else(|_| ui::language_setting()));
    if args.get(1).map(String::as_str) == Some("--run") {
        std::process::exit(runcmd::run_cli(&args[2..]));
    }
    // the texts of the "Entdecken" page, for the translators
    if args.get(1).map(String::as_str) == Some("--catalog-texts") {
        let mut all: Vec<&str> = Vec::new();
        for c in catalog::CATEGORIES {
            all.push(c.name);
            all.extend(c.apps.iter().map(|a| a.about));
        }
        println!("{}", serde_json::to_string(&all).unwrap_or_default());
        return;
    }
    if args.get(1).map(String::as_str) == Some("--survey") {
        for f in &args[2..] {
            if let Err(e) = macrt::survey(std::path::Path::new(f)) {
                println!("{f}\tfehler\t\t{e:#}");
            }
        }
        return;
    }
    if args.get(1).map(String::as_str) == Some("--install") {
        std::process::exit(install::install_cli(&args[2..]));
    }
    if args.get(1).map(String::as_str) == Some("--core-app") {
        let Some(dir) = args.get(2) else { std::process::exit(2) };
        if let Err(e) = coreapp::run(std::path::PathBuf::from(dir)) {
            rfd::MessageDialog::new()
                .set_title("Machdock")
                .set_level(rfd::MessageLevel::Error)
                .set_description(format!("Die App konnte nicht starten:\n{e}"))
                .show();
        }
        return;
    }
    if args.get(1).map(String::as_str) == Some("--brain-app") {
        let Some(dir) = args.get(2) else { std::process::exit(2) };
        if let Err(e) = freefall::run(std::path::PathBuf::from(dir)) {
            rfd::MessageDialog::new()
                .set_title("Machdock")
                .set_level(rfd::MessageLevel::Error)
                .set_description(format!("Die App konnte nicht starten:\n{e}"))
                .show();
        }
        return;
    }
    if let Err(e) = ui::run() {
        rfd::MessageDialog::new()
            .set_title("Machdock")
            .set_level(rfd::MessageLevel::Error)
            .set_description(format!("Machdock konnte nicht starten:\n{e}\n\nBitte aktualisiere den Grafiktreiber (DirectX 12 oder Vulkan wird benötigt)."))
            .show();
    }
}
