//! Headless render check used by CI and by `cargo run -- --selftest`.
//! Renders key frames, verifies pixel content, writes PPMs for eyeballing.

use std::fs;
use std::path::Path;
use std::time::Duration;

use anyhow::{bail, Result};

use crate::canvas::Canvas;
use crate::device;
use crate::font::{self, Fonts};
use crate::screens::{boot, card, library};
use crate::theme::pal;

pub fn run() -> Result<()> {
    // Render at the fresh-card text size, which is what the console runs.
    crate::theme::set_ui_scale(crate::defaults::Defaults::TEXT_SCALE);
    let dev = device::detect();
    let mut cv = Canvas::new(dev.width, dev.height);
    let mut fonts = Fonts::new(font::FONT_DATA)?;

    let out = Path::new("target/selftest");
    fs::create_dir_all(out)?;

    // Boot splash: the GEHIRN ignition pulse, then the activated roles.
    boot::draw(&mut cv, &mut fonts, 0.7);
    let s = stats(&cv);
    write_ppm(&out.join("boot.ppm"), &cv)?;
    println!(
        "boot:    accent={} warm={} signal={} nonbg={} ({:.1}%)",
        s.accent,
        s.warm,
        s.signal,
        s.nonbg,
        pct(&cv, &s)
    );
    if s.warm < 300 {
        bail!("boot ignition looks wrong (warm {})", s.warm);
    }
    boot::draw(&mut cv, &mut fonts, 4.5);
    let s = stats(&cv);
    write_ppm(&out.join("boot-on.ppm"), &cv)?;
    println!(
        "boot-on: accent={} warm={} signal={} nonbg={} ({:.1}%)",
        s.accent,
        s.warm,
        s.signal,
        s.nonbg,
        pct(&cv, &s)
    );
    if s.signal < 100 {
        bail!("boot role lights look wrong (signal {})", s.signal);
    }

    // The bootloader splash: the same linework at the larger size, with the
    // wordmark over it.
    boot::render_bootlogo(&mut cv, &mut fonts);
    let s = stats(&cv);
    write_ppm(&out.join("bootlogo.ppm"), &cv)?;
    println!(
        "bootlogo: warm={} nonbg={} ({:.1}%)",
        s.warm,
        s.nonbg,
        pct(&cv, &s)
    );
    if s.warm < 400 || s.nonbg < 3000 {
        bail!("bootlogo looks blank (warm {}, nonbg {})", s.warm, s.nonbg);
    }

    // The read-only card alert and its repair hint.
    card::draw(
        &mut cv,
        &mut fonts,
        0.0,
        card::CardView::Notice { repair: true },
    );
    let s = stats(&cv);
    write_ppm(&out.join("card.ppm"), &cv)?;
    println!(
        "card:    warm={} signal={} nonbg={} ({:.1}%)",
        s.warm,
        s.signal,
        s.nonbg,
        pct(&cv, &s)
    );
    if s.nonbg < 5000 {
        bail!("card alert looks blank (nonbg {})", s.nonbg);
    }

    // Library, first frame, with a small fake game list.
    let mut lib = library::LibraryState::load(Path::new("."));
    // The fresh-card default is now Art; render the Simple shelf first.
    lib.prefs.interface = 0;
    lib.battery = Some(87);
    lib.clock = Some("19:07".into());
    lib.headphones = true;
    lib.games.insert(
        "gb".into(),
        vec![
            crate::games::GameEntry {
                path: "Games/GB/Game 2.gb".into(),
                title: "GAME 2".into(),
            },
            crate::games::GameEntry {
                path: "Games/GB/SUPER MARIO LAND (USA).gb".into(),
                title: "SUPER MARIO LAND".into(),
            },
            crate::games::GameEntry {
                path: "Games/GB/Tetris.gb".into(),
                title: "TETRIS".into(),
            },
            crate::games::GameEntry {
                path: "Games/GB/THE LEGEND OF ZELDA - LINK'S AWAKENING.gb".into(),
                title: "THE LEGEND OF ZELDA - LINK'S AWAKENING".into(),
            },
        ],
    );
    lib.favorites.insert("Games/GB/Tetris.gb".into());
    lib.refresh_favorites();
    library::draw(&mut cv, &mut fonts, &mut lib, 0.0);
    let s = stats(&cv);
    write_ppm(&out.join("library.ppm"), &cv)?;
    println!(
        "library: warm={} signal={} nonbg={} ({:.1}%)",
        s.warm,
        s.signal,
        s.nonbg,
        pct(&cv, &s)
    );
    if s.warm < 300 || s.nonbg < 5000 {
        bail!(
            "library frame looks wrong (warm {}, nonbg {})",
            s.warm,
            s.nonbg
        );
    }
    if lib.catalogue.systems.is_empty() {
        bail!("no systems in catalogue");
    }

    // The CONTROLS panel.
    lib.controls_open = true;
    library::draw(&mut cv, &mut fonts, &mut lib, 0.0);
    let s = stats(&cv);
    write_ppm(&out.join("controls.ppm"), &cv)?;
    println!(
        "controls: warm={} signal={} nonbg={} ({:.1}%)",
        s.warm,
        s.signal,
        s.nonbg,
        pct(&cv, &s)
    );
    if s.warm < 300 {
        bail!("controls panel looks wrong (warm {})", s.warm);
    }

    // The same list with the ART interface. No covers exist on a dev machine,
    // so this exercises the placeholder and the narrower list. A few more
    // systems populate the top strip.
    lib.controls_open = false;
    for (id, path, title) in [
        ("gba", "Games/GBA/Metroid Fusion.gba", "METROID FUSION"),
        ("nes", "Games/NES/Super Mario Bros.nes", "SUPER MARIO BROS."),
        ("snes", "Games/SNES/Super Metroid.sfc", "SUPER METROID"),
        (
            "psx",
            "Games/PS1/Final Fantasy VII.cue",
            "FINAL FANTASY VII",
        ),
        ("genesis", "Games/GENESIS/Sonic.md", "SONIC THE HEDGEHOG"),
        ("n64", "Games/N64/Mario/rom.z64", "SUPER MARIO 64"),
    ] {
        lib.games.insert(
            id.into(),
            vec![crate::games::GameEntry {
                path: path.into(),
                title: title.into(),
            }],
        );
    }
    lib.prefs.interface = 1;
    // The default config shows the backdrop on the shelf; check it against
    // the strip and the cover panel.
    crate::status::show("ART 12 SAVED");
    crate::theme::set_shelf_bg(true);
    library::draw(&mut cv, &mut fonts, &mut lib, 0.0);
    crate::theme::set_shelf_bg(false);
    let s = stats(&cv);
    write_ppm(&out.join("library-art.ppm"), &cv)?;
    println!(
        "library-art: warm={} signal={} nonbg={} ({:.1}%)",
        s.warm,
        s.signal,
        s.nonbg,
        pct(&cv, &s)
    );
    if s.warm < 300 || s.nonbg < 2000 {
        bail!(
            "art interface looks blank (warm {}, nonbg {})",
            s.warm,
            s.nonbg
        );
    }

    // SHOW CLOCK OFF removes the top-bar clock.
    let clock_color = pal().clock.to_u32();
    let top = cv.w as usize * 40;
    let clock_on = cv.px[..top].iter().filter(|&&p| p == clock_color).count();
    if clock_on == 0 {
        bail!("clock missing before hiding it");
    }
    lib.prefs.show_clock = false;
    crate::theme::set_shelf_bg(true);
    library::draw(&mut cv, &mut fonts, &mut lib, 0.0);
    crate::theme::set_shelf_bg(false);
    let clock_off = cv.px[..top].iter().filter(|&&p| p == clock_color).count();
    if clock_off != 0 {
        bail!("clock pixels remain after hiding it ({clock_off})");
    }
    let s = stats(&cv);
    write_ppm(&out.join("library-no-clock.ppm"), &cv)?;
    println!(
        "library-no-clock: warm={} signal={} nonbg={} ({:.1}%)",
        s.warm,
        s.signal,
        s.nonbg,
        pct(&cv, &s)
    );
    lib.prefs.show_clock = true;

    // Battery display modes.
    for (mode, name) in [
        (1, "library-battery-percent"),
        (2, "library-battery-both"),
        (3, "library-battery-off"),
    ] {
        lib.prefs.show_battery = mode;
        crate::theme::set_shelf_bg(true);
        library::draw(&mut cv, &mut fonts, &mut lib, 0.0);
        crate::theme::set_shelf_bg(false);
        let s = stats(&cv);
        write_ppm(&out.join(format!("{name}.ppm")), &cv)?;
        println!(
            "{name}: warm={} signal={} nonbg={} ({:.1}%)",
            s.warm,
            s.signal,
            s.nonbg,
            pct(&cv, &s)
        );
    }
    lib.prefs.show_battery = 0;

    // STRIP BOTTOM: status bar at the bottom, no top bar.
    lib.prefs.strip = 1;
    crate::theme::set_shelf_bg(true);
    library::draw(&mut cv, &mut fonts, &mut lib, 0.0);
    crate::theme::set_shelf_bg(false);
    let s = stats(&cv);
    write_ppm(&out.join("library-strip-bottom.ppm"), &cv)?;
    println!(
        "library-strip-bottom: warm={} signal={} nonbg={} ({:.1}%)",
        s.warm,
        s.signal,
        s.nonbg,
        pct(&cv, &s)
    );
    lib.prefs.strip = 0;

    // STRIP BOTH: original top and bottom bars.
    lib.prefs.strip = 3;
    crate::theme::set_shelf_bg(true);
    library::draw(&mut cv, &mut fonts, &mut lib, 0.0);
    crate::theme::set_shelf_bg(false);
    let s = stats(&cv);
    write_ppm(&out.join("library-strip-both.ppm"), &cv)?;
    println!(
        "library-strip-both: warm={} signal={} nonbg={} ({:.1}%)",
        s.warm,
        s.signal,
        s.nonbg,
        pct(&cv, &s)
    );
    lib.prefs.strip = 0;

    // STRIP OFF: no status strip; notices float.
    lib.prefs.strip = 2;
    crate::status::show("STRIP OFF");
    crate::theme::set_shelf_bg(true);
    library::draw(&mut cv, &mut fonts, &mut lib, 0.0);
    crate::theme::set_shelf_bg(false);
    let s = stats(&cv);
    write_ppm(&out.join("library-strip-off.ppm"), &cv)?;
    println!(
        "library-strip-off: warm={} signal={} nonbg={} ({:.1}%)",
        s.warm,
        s.signal,
        s.nonbg,
        pct(&cv, &s)
    );
    lib.prefs.strip = 0;

    // The FAVORITES tab: the virtual system gathering starred games.
    lib.move_system(-1);
    library::draw(&mut cv, &mut fonts, &mut lib, 0.0);
    let s = stats(&cv);
    write_ppm(&out.join("library-favorites.ppm"), &cv)?;
    println!(
        "favorites: warm={} signal={} nonbg={} ({:.1}%)",
        s.warm,
        s.signal,
        s.nonbg,
        pct(&cv, &s)
    );
    if s.warm < 300 || s.nonbg < 2000 {
        bail!(
            "favorites tab looks blank (warm {}, nonbg {})",
            s.warm,
            s.nonbg
        );
    }
    lib.move_system(1);
    lib.prefs.interface = 0;

    // On-screen keyboard, cursor on the action row.
    let mut kb = crate::screens::keyboard::KeyboardState::new(
        "HOSTNAME",
        crate::screens::keyboard::Target::Hostname,
    );
    kb.set_text("magi");
    kb.row = 4;
    kb.col = 0;
    crate::screens::keyboard::draw(&mut cv, &mut fonts, &kb, 0.6);
    let s = stats(&cv);
    write_ppm(&out.join("keyboard.ppm"), &cv)?;
    println!(
        "keyboard: warm={} signal={} nonbg={} ({:.1}%)",
        s.warm,
        s.signal,
        s.nonbg,
        pct(&cv, &s)
    );
    if s.warm < 200 {
        bail!("keyboard frame looks wrong (warm {})", s.warm);
    }
    // The action row must show the cursor: its top-left corner differs from
    // an unselected button's.
    let gx = (cv.w - 52 * 10) / 2;
    let ky = 120 + 4 * 44;
    let cursor = cv.px[(ky * cv.w + gx + 10) as usize];
    let plain = cv.px[(ky * cv.w + gx + 110) as usize];
    if cursor == plain {
        bail!("keyboard action row shows no cursor");
    }

    // OTA update screen, mid-download.
    crate::screens::update::draw_state(
        &mut cv,
        &mut fonts,
        crate::update::Phase::Downloading,
        "1.4.0",
        "1.5.0",
        "1.6.0",
        "1.7.2",
        "BASEOS 1.7.2  4.2 / 64.8 MB",
        0.43,
        0.8,
    );
    let s = stats(&cv);
    write_ppm(&out.join("update.ppm"), &cv)?;
    println!(
        "update:  warm={} signal={} nonbg={} ({:.1}%)",
        s.warm,
        s.signal,
        s.nonbg,
        pct(&cv, &s)
    );
    if s.warm < 150 || s.nonbg < 2000 {
        bail!(
            "update screen looks wrong (warm {}, nonbg {})",
            s.warm,
            s.nonbg
        );
    }

    // The X menu: INFO, GAME, SYSTEM and CLOSE tabs on the left.
    let info = library::GameMenuInfo {
        title: "SUPER MARIO 64",
        system: "NINTENDO 64",
        core: "mupen64plus_next",
        path: "Games/N64/Super Mario 64.z64",
        play_secs: 3725,
        tracking: true,
        favorite: true,
        art_type: 1,
        swap_ab: Some(true),
        swap_l1r1: Some(true),
        analog_dpad: Some(true),
    };
    for (name, tab, sel, focus, confirm) in [
        ("game-menu-info", 0, 0, false, false),
        ("game-menu", 1, 0, false, false),
        ("game-menu-focus", 1, 0, true, false),
        ("game-menu-delete", 1, 2, true, false),
        ("game-menu-system-analog", 2, 3, true, false),
        ("game-menu-confirm", 1, 2, true, true),
        ("game-menu-system", 2, 0, false, false),
        ("game-menu-system-focus", 2, 0, true, false),
        ("game-menu-system-swap", 2, 1, true, false),
        ("game-menu-system-swap-l1r1", 2, 2, true, false),
        ("game-menu-close", 3, 0, false, false),
    ] {
        library::draw(&mut cv, &mut fonts, &mut lib, 0.0);
        library::draw_game_menu(&mut cv, &mut fonts, &info, tab, sel, focus, confirm, 0.4);
        let s = stats(&cv);
        write_ppm(&out.join(format!("{name}.ppm")), &cv)?;
        println!(
            "{name}: warm={} signal={} nonbg={} ({:.1}%)",
            s.warm,
            s.signal,
            s.nonbg,
            pct(&cv, &s)
        );
        if s.warm < 100 || s.nonbg < 3000 {
            bail!("{name} looks wrong (warm {}, nonbg {})", s.warm, s.nonbg);
        }
    }

    // The pause dashboard: state preview, core options, video and disc panes.
    for (name, sel, focus) in [
        ("pause-resume", 0, false),
        ("pause-save", 1, false),
        ("pause-core", 3, false),
        ("pause-core-focus", 3, true),
        ("pause-video", 4, false),
        ("pause-netplay", 5, false),
        ("pause-disc", 6, false),
        ("pause-exit", 7, false),
    ] {
        library::draw(&mut cv, &mut fonts, &mut lib, 0.0);
        crate::run::draw_menu_preview(&mut cv, &mut fonts, sel, focus, None, 0.4);
        let s = stats(&cv);
        write_ppm(&out.join(format!("{name}.ppm")), &cv)?;
        println!(
            "{name}: warm={} signal={} nonbg={} ({:.1}%)",
            s.warm,
            s.signal,
            s.nonbg,
            pct(&cv, &s)
        );
        if s.warm < 100 || s.nonbg < 5000 {
            bail!("{name} looks wrong (warm {}, nonbg {})", s.warm, s.nonbg);
        }
    }

    // The VIDEO tab opens the old overlay page so the art is visible behind it.
    let files = [
        vec![
            "CRT/Perfect_CRT.png".to_string(),
            "CRT/Perfect_CRT-240p.png".to_string(),
        ],
        vec![
            "GBA/mugwomp93/Perfect_GBA.png".to_string(),
            "GB/mugwomp93/Perfect_GBP-EX.png".to_string(),
        ],
    ];
    library::draw(&mut cv, &mut fonts, &mut lib, 0.0);
    crate::run::draw_overlay_menu_preview(&mut cv, &mut fonts, 3, [1, 1], &files, 0.4);
    let s = stats(&cv);
    write_ppm(&out.join("overlays.ppm"), &cv)?;
    println!(
        "overlays: warm={} signal={} nonbg={} ({:.1}%)",
        s.warm,
        s.signal,
        s.nonbg,
        pct(&cv, &s)
    );
    if s.warm < 100 || s.nonbg < 2000 {
        bail!(
            "overlay page looks wrong (warm {}, nonbg {})",
            s.warm,
            s.nonbg
        );
    }

    library::draw(&mut cv, &mut fonts, &mut lib, 0.0);
    crate::run::draw_menu_preview(&mut cv, &mut fonts, 1, false, Some(0.65), 0.4);
    let s = stats(&cv);
    write_ppm(&out.join("pause-hold.ppm"), &cv)?;
    println!(
        "pause-hold: warm={} signal={} nonbg={} ({:.1}%)",
        s.warm,
        s.signal,
        s.nonbg,
        pct(&cv, &s)
    );
    if s.warm < 100 || s.signal < 100 || s.nonbg < 5000 {
        bail!(
            "hold panel looks wrong (warm {}, signal {}, nonbg {})",
            s.warm,
            s.signal,
            s.nonbg
        );
    }

    // Screenshot gallery: the list, then the full-screen zoom.
    crate::screens::shots::draw_preview(&mut cv, &mut fonts, false, 0.4);
    let s = stats(&cv);
    write_ppm(&out.join("shots.ppm"), &cv)?;
    println!(
        "shots:   warm={} signal={} nonbg={} ({:.1}%)",
        s.warm,
        s.signal,
        s.nonbg,
        pct(&cv, &s)
    );
    if s.warm < 100 || s.nonbg < 5000 {
        bail!(
            "screenshot gallery looks wrong (warm {}, nonbg {})",
            s.warm,
            s.nonbg
        );
    }

    crate::screens::shots::draw_preview(&mut cv, &mut fonts, true, 0.4);
    let s = stats(&cv);
    write_ppm(&out.join("shots-zoom.ppm"), &cv)?;
    println!(
        "shots2:  warm={} signal={} nonbg={} ({:.1}%)",
        s.warm,
        s.signal,
        s.nonbg,
        pct(&cv, &s)
    );
    if s.nonbg < 10_000 {
        bail!("screenshot zoom looks blank (nonbg {})", s.nonbg);
    }

    // Settings and the clock wizard.
    let mut settings = crate::screens::settings::SettingsState::default();
    crate::screens::settings::draw(&mut cv, &mut fonts, &settings, 0.4);
    let s = stats(&cv);
    write_ppm(&out.join("settings.ppm"), &cv)?;
    println!(
        "settings: warm={} signal={} nonbg={} ({:.1}%)",
        s.warm,
        s.signal,
        s.nonbg,
        pct(&cv, &s)
    );
    if s.warm < 200 {
        bail!("settings screen looks wrong (warm {})", s.warm);
    }

    // The THEME sub-page.
    settings.page = crate::screens::settings::Page::Theme;
    settings.sel = 0;
    crate::screens::settings::draw(&mut cv, &mut fonts, &settings, 0.4);
    let s = stats(&cv);
    write_ppm(&out.join("theme.ppm"), &cv)?;
    println!(
        "theme:   warm={} signal={} nonbg={} ({:.1}%)",
        s.warm,
        s.signal,
        s.nonbg,
        pct(&cv, &s)
    );
    if s.warm < 100 {
        bail!("theme page looks wrong (warm {})", s.warm);
    }

    // The SHELF sub-page: interface and art options.
    settings.page = crate::screens::settings::Page::Shelf;
    settings.sel = 0;
    crate::screens::settings::draw(&mut cv, &mut fonts, &settings, 0.4);
    let s = stats(&cv);
    write_ppm(&out.join("shelf.ppm"), &cv)?;
    println!(
        "shelf:   warm={} signal={} nonbg={} ({:.1}%)",
        s.warm,
        s.signal,
        s.nonbg,
        pct(&cv, &s)
    );
    if s.warm < 100 {
        bail!("shelf page looks wrong (warm {})", s.warm);
    }
    settings.page = crate::screens::settings::Page::Main;

    // Network page: same header and wide rows as SETTINGS.
    crate::screens::net::draw_index(&mut cv, &mut fonts, 0, "MAGI", 0.4);
    let s = stats(&cv);
    write_ppm(&out.join("network.ppm"), &cv)?;
    println!(
        "network: warm={} signal={} nonbg={} ({:.1}%)",
        s.warm,
        s.signal,
        s.nonbg,
        pct(&cv, &s)
    );
    if s.warm < 100 {
        bail!("network page looks wrong (warm {})", s.warm);
    }

    settings.clock = Some(crate::screens::settings::ClockEdit {
        v: [2026, 10, 17, 14, 3],
        field: 2,
    });
    let clock = settings.clock.unwrap();
    println!("clock stamp: {}", clock.stamp());
    crate::screens::settings::draw_clock(&mut cv, &mut fonts, &clock, true, 0.4);
    let s = stats(&cv);
    write_ppm(&out.join("clock.ppm"), &cv)?;
    println!(
        "clock: warm={} signal={} nonbg={} ({:.1}%)",
        s.warm,
        s.signal,
        s.nonbg,
        pct(&cv, &s)
    );
    if s.warm < 200 {
        bail!("clock wizard looks wrong (warm {})", s.warm);
    }

    // The shutdown countdown (POWER hold).
    crate::theme::draw_shutdown(
        &mut cv,
        &mut fonts,
        Duration::from_millis(3231),
        Duration::from_secs(5),
        0.7,
    );
    let s = stats(&cv);
    write_ppm(&out.join("shutdown.ppm"), &cv)?;
    println!(
        "shutdown: warm={} alert={} nonbg={} ({:.1}%)",
        s.warm,
        s.alert,
        s.nonbg,
        pct(&cv, &s)
    );
    if s.warm < 200 {
        bail!("shutdown countdown looks wrong (warm {})", s.warm);
    }

    // Read-only info screens.
    let lines = vec![
        ("MODEL".to_string(), "ANBERNIC RG35XXSP".to_string()),
        ("FIRMWARE".to_string(), "BaseOS 1.4.0".to_string()),
        ("KERNEL".to_string(), "5.15.147".to_string()),
        ("MEMORY".to_string(), "1024 MB".to_string()),
        (
            "STORAGE".to_string(),
            "12000 MB free / 29000 MB".to_string(),
        ),
    ];
    crate::screens::info::draw(&mut cv, &mut fonts, "ABOUT", &lines, &[], 0, 0.4);
    let s = stats(&cv);
    write_ppm(&out.join("info.ppm"), &cv)?;
    println!(
        "info:    warm={} signal={} nonbg={} ({:.1}%)",
        s.warm,
        s.signal,
        s.nonbg,
        pct(&cv, &s)
    );
    if s.warm < 200 {
        bail!("info screen looks wrong (warm {})", s.warm);
    }

    println!("selftest ok ({} {}x{})", dev.id, dev.width, dev.height);
    Ok(())
}

struct Stats {
    accent: usize,
    warm: usize,
    signal: usize,
    alert: usize,
    nonbg: usize,
}

fn stats(cv: &Canvas) -> Stats {
    let a = pal().accent.to_u32();
    let g = pal().signal.to_u32();
    let r = pal().alert.to_u32();
    let bg = pal().bg0.to_u32();
    let mut s = Stats {
        accent: 0,
        warm: 0,
        signal: 0,
        alert: 0,
        nonbg: 0,
    };
    for &p in &cv.px {
        let (rr, gg, b) = ((p >> 16) & 0xff, (p >> 8) & 0xff, p & 0xff);
        if p == a {
            s.accent += 1;
        }
        // The warm family: accent, text, text_dim, clock — and their
        // antialiased blends against the dark surfaces.
        if rr >= 150 && (40..=210).contains(&gg) && b <= 90 {
            s.warm += 1;
        }
        if p == g {
            s.signal += 1;
        }
        if p == r {
            s.alert += 1;
        }
        if p != bg {
            s.nonbg += 1;
        }
    }
    s
}

fn pct(cv: &Canvas, s: &Stats) -> f64 {
    s.nonbg as f64 / (cv.px.len() as f64) * 100.0
}

fn write_ppm(path: &Path, cv: &Canvas) -> Result<()> {
    let mut bytes = Vec::with_capacity(cv.px.len() * 3 + 32);
    bytes.extend_from_slice(format!("P6\n{} {}\n255\n", cv.w, cv.h).as_bytes());
    for &p in &cv.px {
        bytes.push((p >> 16) as u8);
        bytes.push((p >> 8) as u8);
        bytes.push(p as u8);
    }
    fs::write(path, bytes)?;
    Ok(())
}
