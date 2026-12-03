mod ffi;
mod tracker;

use gdk::prelude::*;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::fs;
use std::rc::Rc;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc, Mutex,
};
use std::time::Duration;
use tracker::{
    compute_snapshot, data_dir, load_cache, resolve_wine_prefix_demos, scan_once, CounterSnapshot,
    Settings,
};

const CHEST_SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="30" height="30">
  <path fill="#9A5B2E" d="M2,10 L2,8 C2,4.7 4.7,3 8,3 L16,3 C19.3,3 22,4.7 22,8 L22,10 Z"/>
  <rect x="2" y="10" width="20" height="11" rx="1.2" ry="1.2" fill="#7A4322"/>
  <rect x="2" y="9.2" width="20" height="2" fill="#FFC83D"/>
  <rect x="5" y="3.4" width="1.6" height="17.6" fill="#E8A92A"/>
  <rect x="17.4" y="3.4" width="1.6" height="17.6" fill="#E8A92A"/>
  <rect x="10" y="8" width="4" height="5.4" rx="0.8" ry="0.8" fill="#FFE07A" stroke="#7A4322" stroke-width="0.6"/>
</svg>"##;

fn build_css(scale: f64) -> String {
    let s = scale.clamp(0.5, 3.0);
    let pad_v = (7.0 * s).round() as i32;
    let pad_r = (14.0 * s).round() as i32;
    let pad_l = (10.0 * s).round() as i32;
    let radius = (10.0 * s).round() as i32;
    let total_px = (22.0 * s).round() as i32;
    let details_px = (11.0 * s).round() as i32;
    let status_px = (10.0 * s).round() as i32;
    format!(
        r#"
window.overlay-win {{
    background-color: transparent;
}}
.card {{
    background-color: rgba(16, 19, 24, 0.72);
    border: 1px solid rgba(255, 200, 61, 0.35);
    border-radius: {radius}px;
    padding: {pad_v}px {pad_r}px {pad_v}px {pad_l}px;
}}
.total {{
    color: #FFFFFF;
    font-family: "Segoe UI", "Inter", sans-serif;
    font-size: {total_px}px;
    font-weight: 700;
}}
.details {{
    color: #C9D1D9;
    font-family: "Segoe UI", "Inter", sans-serif;
    font-size: {details_px}px;
    font-weight: 500;
}}
.status {{
    color: #FFC83D;
    font-family: "Segoe UI", "Inter", sans-serif;
    font-size: {status_px}px;
    font-weight: 600;
}}
"#
    )
}

fn load_chest_pixbuf(scale: f64) -> Option<gdk_pixbuf::Pixbuf> {
    let px = (30.0 * scale.clamp(0.5, 3.0)).round() as i32;
    let loader = gdk_pixbuf::PixbufLoader::with_type("svg").ok()?;
    loader.set_size(px, px);
    loader.write(CHEST_SVG.as_bytes()).ok()?;
    loader.close().ok()?;
    loader.pixbuf()
}

struct OverlayUi {
    window: gtk::Window,
    card: gtk::Box,
    icon: gtk::Image,
    css_provider: gtk::CssProvider,
    total_label: gtk::Label,
    details_label: gtk::Label,
    status_label: gtk::Label,
}

impl OverlayUi {
    fn new(settings: &Settings) -> Self {
        let window = gtk::Window::new(gtk::WindowType::Toplevel);
        window.set_title("Fortnite Chest Counter");
        window.style_context().add_class("overlay-win");
        window.set_decorated(false);
        window.set_app_paintable(true);
        window.set_accept_focus(false);

        let css_provider = gtk::CssProvider::new();
        if let Some(screen) = WidgetExt::screen(&window) {
            if let Some(visual) = screen.rgba_visual() {
                window.set_visual(Some(&visual));
            }
            let _ = css_provider.load_from_data(build_css(settings.scale).as_bytes());
            gtk::StyleContext::add_provider_for_screen(
                &screen,
                &css_provider,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }

        ffi::init_overlay_window(&window);

        let card = gtk::Box::new(gtk::Orientation::Horizontal, 9);
        card.style_context().add_class("card");

        let icon = gtk::Image::from_pixbuf(load_chest_pixbuf(settings.scale).as_ref());
        icon.set_valign(gtk::Align::Center);
        card.pack_start(&icon, false, false, 0);

        let text_box = gtk::Box::new(gtk::Orientation::Vertical, 1);
        let total_label = gtk::Label::new(Some("..."));
        total_label.set_xalign(0.0);
        total_label.style_context().add_class("total");

        let details_label = gtk::Label::new(Some("Starting..."));
        details_label.set_xalign(0.0);
        details_label.style_context().add_class("details");
        details_label.set_no_show_all(true);

        let status_label = gtk::Label::new(None);
        status_label.set_xalign(0.0);
        status_label.style_context().add_class("status");
        status_label.set_no_show_all(true);

        text_box.pack_start(&total_label, false, false, 0);
        text_box.pack_start(&details_label, false, false, 0);
        text_box.pack_start(&status_label, false, false, 0);
        card.pack_start(&text_box, false, false, 0);

        window.set_can_focus(false);
        window.add(&card);
        fn make_click_through(w: &gtk::Window) {
            if let Some(gdk_win) = w.window() {
                gdk_win.set_pass_through(true);
                let empty = cairo::Region::create();
                gdk_win.input_shape_combine_region(&empty, 0, 0);
            }
        }
        window.connect_realize(|w| make_click_through(w));
        window.connect_map_event(|w, _| {
            make_click_through(w);
            glib::Propagation::Proceed
        });
        window.connect_size_allocate(|w, _| make_click_through(w));

        let ui = Self {
            window,
            card,
            icon,
            css_provider,
            total_label,
            details_label,
            status_label,
        };
        ui.apply_settings(settings);
        ui
    }

    fn apply_settings(&self, s: &Settings) {
        let scale = s.scale.clamp(0.5, 3.0);
        let _ = self.css_provider.load_from_data(build_css(scale).as_bytes());
        self.card.set_spacing((9.0 * scale).round() as i32);
        if let Some(pb) = load_chest_pixbuf(scale) {
            self.icon.set_from_pixbuf(Some(&pb));
        }
        ffi::set_overlay_margins(&self.window, s.left as i32, s.top as i32);
        WidgetExt::set_opacity(&self.window, s.opacity.clamp(0.2, 1.0));
        if s.show_details {
            self.details_label.show();
        } else {
            self.details_label.hide();
        }
        if s.hidden {
            self.window.hide();
        } else {
            self.window.show_all();
            if let Some(gdk_win) = self.window.window() {
                gdk_win.set_pass_through(true);
                let empty = cairo::Region::create();
                gdk_win.input_shape_combine_region(&empty, 0, 0);
            }
        }
    }

    fn update_snapshot(&self, s: &CounterSnapshot) {
        self.total_label.set_text(&s.total.to_string());
        self.details_label.set_text(&format!(
            "today {} · last {} · best {}",
            s.today, s.last_match, s.best_match
        ));
        if s.in_match {
            self.status_label.set_text("● in match");
            self.status_label.show();
        } else if s.pending > 0 {
            self.status_label.set_text(&format!("scanning ({})...", s.pending));
            self.status_label.show();
        } else if let Some(ref prob) = s.problem {
            self.status_label.set_text(prob);
            self.status_label.show();
        } else {
            self.status_label.hide();
        }
    }
}

fn update_demos_preview(prefix_text: &str, label: &gtk::Label) {
    match resolve_wine_prefix_demos(Some(prefix_text)) {
        None => label.set_markup("<small><i>Not set — replays will not be scanned</i></small>"),
        Some(p) if p.is_dir() => {
            let esc = glib::markup_escape_text(&p.display().to_string());
            label.set_markup(&format!("<small>✓ Demos: {esc}</small>"));
        }
        Some(p) => {
            let esc = glib::markup_escape_text(&p.display().to_string());
            label.set_markup(&format!("<small>Pending (not created yet): {esc}</small>"));
        }
    }
}

fn open_settings_window<P: Fn(Settings) + Clone + 'static, F: Fn(Settings) + 'static>(
    current: Settings,
    on_preview: P,
    on_saved: F,
) -> gtk::Window {
    let win = gtk::Window::new(gtk::WindowType::Toplevel);
    win.set_title("Fortnite Chest Counter — Settings");
    win.set_default_size(520, -1);
    win.set_border_width(14);

    let grid = gtk::Grid::new();
    grid.set_column_spacing(10);
    grid.set_row_spacing(10);
    win.add(&grid);

    let lbl_prefix = gtk::Label::new(Some("Wine / Proton Prefix:"));
    lbl_prefix.set_xalign(0.0);
    grid.attach(&lbl_prefix, 0, 0, 1, 1);

    let prefix_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let prefix_entry = gtk::Entry::new();
    prefix_entry.set_hexpand(true);
    prefix_entry.set_placeholder_text(Some("e.g. ~/Games/Heroic/Prefixes/Fortnite"));
    prefix_entry.set_text(current.wine_prefix.as_deref().unwrap_or(""));
    prefix_box.pack_start(&prefix_entry, true, true, 0);

    let browse_btn = gtk::Button::with_label("Browse...");
    prefix_box.pack_start(&browse_btn, false, false, 0);
    grid.attach(&prefix_box, 1, 0, 1, 1);

    let demos_preview = gtk::Label::new(None);
    demos_preview.set_xalign(0.0);
    demos_preview.set_line_wrap(true);
    update_demos_preview(&prefix_entry.text(), &demos_preview);
    grid.attach(&demos_preview, 1, 1, 1, 1);

    {
        let preview = demos_preview.clone();
        prefix_entry.connect_changed(move |e| {
            update_demos_preview(&e.text(), &preview);
        });
    }
    {
        let win_clone = win.clone();
        let entry_clone = prefix_entry.clone();
        browse_btn.connect_clicked(move |_| {
            let dlg = gtk::FileChooserDialog::with_buttons(
                Some("Select Fortnite Wine/Proton Prefix"),
                Some(&win_clone),
                gtk::FileChooserAction::SelectFolder,
                &[
                    ("Cancel", gtk::ResponseType::Cancel),
                    ("Open", gtk::ResponseType::Accept),
                ],
            );
            if dlg.run() == gtk::ResponseType::Accept {
                if let Some(p) = dlg.filename() {
                    entry_clone.set_text(&p.display().to_string());
                }
            }
            dlg.close();
        });
    }

    let lbl_pos = gtk::Label::new(Some("Position (Left / Top):"));
    lbl_pos.set_xalign(0.0);
    grid.attach(&lbl_pos, 0, 2, 1, 1);
    let pos_box = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let left_spin = gtk::SpinButton::with_range(0.0, 3840.0, 2.0);
    left_spin.set_value(current.left);
    let top_spin = gtk::SpinButton::with_range(0.0, 2160.0, 2.0);
    top_spin.set_value(current.top);
    pos_box.pack_start(&left_spin, false, false, 0);
    pos_box.pack_start(&top_spin, false, false, 0);
    grid.attach(&pos_box, 1, 2, 1, 1);

    let lbl_op = gtk::Label::new(Some("Opacity (0.2 - 1.0):"));
    lbl_op.set_xalign(0.0);
    grid.attach(&lbl_op, 0, 3, 1, 1);
    let opacity_spin = gtk::SpinButton::with_range(0.2, 1.0, 0.05);
    opacity_spin.set_digits(2);
    opacity_spin.set_value(current.opacity);
    grid.attach(&opacity_spin, 1, 3, 1, 1);

    let lbl_scale = gtk::Label::new(Some("Size / Scale:"));
    lbl_scale.set_xalign(0.0);
    grid.attach(&lbl_scale, 0, 4, 1, 1);
    let scale_slider = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.5, 3.0, 0.1);
    scale_slider.set_digits(1);
    scale_slider.set_value(current.scale.clamp(0.5, 3.0));
    scale_slider.set_hexpand(true);
    grid.attach(&scale_slider, 1, 4, 1, 1);

    let lbl_cf = gtk::Label::new(Some("Count From (YYYY-MM-DD):"));
    lbl_cf.set_xalign(0.0);
    grid.attach(&lbl_cf, 0, 5, 1, 1);
    let cf_entry = gtk::Entry::new();
    cf_entry.set_placeholder_text(Some("Blank = count all matches"));
    let cf_init = current
        .count_from
        .as_deref()
        .map(|s| if s.len() >= 10 { &s[..10] } else { s })
        .unwrap_or("");
    cf_entry.set_text(cf_init);
    grid.attach(&cf_entry, 1, 5, 1, 1);

    let show_details_chk = gtk::CheckButton::with_label("Show details (today · last · best)");
    show_details_chk.set_active(current.show_details);
    grid.attach(&show_details_chk, 1, 6, 1, 1);

    let hidden_chk = gtk::CheckButton::with_label("Hide overlay");
    hidden_chk.set_active(current.hidden);
    grid.attach(&hidden_chk, 1, 7, 1, 1);

    let saved = Rc::new(Cell::new(false));
    let original = current.clone();
    let emit_preview = {
        let orig = original.clone();
        let left_s = left_spin.clone();
        let top_s = top_spin.clone();
        let op_s = opacity_spin.clone();
        let sc_s = scale_slider.clone();
        let det_c = show_details_chk.clone();
        let hid_c = hidden_chk.clone();
        let on_p = on_preview.clone();
        Rc::new(move || {
            let mut p = orig.clone();
            p.left = left_s.value();
            p.top = top_s.value();
            p.opacity = (op_s.value() * 100.0).round() / 100.0;
            p.scale = (sc_s.value() * 10.0).round() / 10.0;
            p.show_details = det_c.is_active();
            p.hidden = hid_c.is_active();
            on_p(p);
        })
    };

    {
        let f = Rc::clone(&emit_preview);
        left_spin.connect_value_changed(move |_| f());
    }
    {
        let f = Rc::clone(&emit_preview);
        top_spin.connect_value_changed(move |_| f());
    }
    {
        let f = Rc::clone(&emit_preview);
        opacity_spin.connect_value_changed(move |_| f());
    }
    {
        let f = Rc::clone(&emit_preview);
        scale_slider.connect_value_changed(move |_| f());
    }
    {
        let f = Rc::clone(&emit_preview);
        show_details_chk.connect_toggled(move |_| f());
    }
    {
        let f = Rc::clone(&emit_preview);
        hidden_chk.connect_toggled(move |_| f());
    }

    let btn_box = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    btn_box.set_halign(gtk::Align::End);
    let cancel_btn = gtk::Button::with_label("Cancel");
    {
        let w = win.clone();
        cancel_btn.connect_clicked(move |_| w.close());
    }
    let save_btn = gtk::Button::with_label("Save & Apply");
    save_btn.style_context().add_class("suggested-action");
    {
        let w = win.clone();
        let saved_flag = Rc::clone(&saved);
        save_btn.connect_clicked(move |_| {
            let mut s = current.clone();
            let p_txt = prefix_entry.text().trim().to_string();
            s.wine_prefix = if p_txt.is_empty() { None } else { Some(p_txt) };
            s.demos_folder = None;
            s.left = left_spin.value();
            s.top = top_spin.value();
            s.opacity = (opacity_spin.value() * 100.0).round() / 100.0;
            s.scale = (scale_slider.value() * 10.0).round() / 10.0;
            s.show_details = show_details_chk.is_active();
            s.hidden = hidden_chk.is_active();

            let cf_txt = cf_entry.text().trim().to_string();
            s.count_from = if cf_txt.is_empty() {
                None
            } else if cf_txt.len() == 10 {
                Some(format!("{cf_txt}T00:00:00-04:00"))
            } else {
                Some(cf_txt)
            };

            saved_flag.set(true);
            s.save();
            on_saved(s.clone());
            w.close();
        });
    }
    {
        let saved_flag = Rc::clone(&saved);
        let orig = original.clone();
        let on_p = on_preview;
        win.connect_destroy(move |_| {
            if !saved_flag.get() {
                on_p(orig.clone());
            }
        });
    }
    btn_box.pack_start(&cancel_btn, false, false, 0);
    btn_box.pack_start(&save_btn, false, false, 0);
    grid.attach(&btn_box, 0, 8, 2, 1);

    win.show_all();
    win
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--once") {
        let s = Settings::load();
        let mut entries = load_cache();
        let (pending, problem) = scan_once(&mut entries, &s, false, |_, _, _| {});
        let snap = compute_snapshot(&entries, &s, pending, problem);
        println!("=== Fortnite Chest Counter (Rust) ===");
        println!("Total Chests : {}", snap.total);
        println!("Today        : {}", snap.today);
        println!("Last Match   : {}", snap.last_match);
        println!("Best Match   : {}", snap.best_match);
        println!("Matches      : {}", snap.matches);
        if let Some(p) = snap.problem {
            println!("Warning      : {p}");
        }
        return;
    }

    gtk::init().expect("Failed to initialize GTK");

    let _ = fs::create_dir_all(data_dir());
    let icon_path = data_dir().join("chest.svg");
    let _ = fs::write(&icon_path, CHEST_SVG);

    let settings = Settings::load();
    if args.iter().any(|a| a == "--settings") {
        let w = open_settings_window(settings, |_| {}, |_| {});
        w.connect_destroy(|_| gtk::main_quit());
        gtk::main();
        return;
    }

    let shared_settings = Arc::new(Mutex::new(settings.clone()));
    let ui = Rc::new(OverlayUi::new(&settings));
    let rescan_flag = Arc::new(AtomicBool::new(false));
    let stop_flag = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel::<CounterSnapshot>();

    {
        let shared_settings = Arc::clone(&shared_settings);
        let rescan_flag = Arc::clone(&rescan_flag);
        let stop_flag = Arc::clone(&stop_flag);
        std::thread::spawn(move || {
            let mut entries = load_cache();
            loop {
                if stop_flag.load(Ordering::Relaxed) {
                    break;
                }
                let s = shared_settings.lock().unwrap().clone();
                let force = rescan_flag.swap(false, Ordering::SeqCst);
                if force {
                    let snap = compute_snapshot(&entries, &s, 1, Some("rescanning...".to_string()));
                    let _ = tx.send(snap);
                    std::thread::sleep(Duration::from_millis(450));
                }
                let (pending, problem) = scan_once(&mut entries, &s, force, |ents, rem, prob| {
                    let snap = compute_snapshot(ents, &s, rem, prob);
                    let _ = tx.send(snap);
                });
                let final_prob = if force && problem.is_none() {
                    Some("✓ rescan complete".to_string())
                } else {
                    problem
                };
                let snap = compute_snapshot(&entries, &s, pending, final_prob);
                let _ = tx.send(snap);
                if force {
                    std::thread::sleep(Duration::from_secs(2));
                    let (_, p2) = scan_once(&mut entries, &s, false, |_, _, _| {});
                    let _ = tx.send(compute_snapshot(&entries, &s, 0, p2));
                }

                let poll_secs = s.poll_seconds.max(1);
                for _ in 0..(poll_secs * 5) {
                    if stop_flag.load(Ordering::Relaxed) || rescan_flag.load(Ordering::Relaxed) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(200));
                }
            }
        });
    }

    {
        let ui = Rc::clone(&ui);
        glib::timeout_add_local(Duration::from_millis(200), move || {
            let mut latest = None;
            while let Ok(s) = rx.try_recv() {
                latest = Some(s);
            }
            if let Some(snap) = latest {
                ui.update_snapshot(&snap);
            }
            glib::ControlFlow::Continue
        });
    }

    // Tray icon & menu
    let menu = gtk::Menu::new();
    let toggle_item = gtk::MenuItem::with_label(if settings.hidden {
        "Show Overlay"
    } else {
        "Hide Overlay"
    });
    let settings_item = gtk::MenuItem::with_label("Settings...");
    let rescan_item = gtk::MenuItem::with_label("Rescan Replays");
    let sep = gtk::SeparatorMenuItem::new();
    let quit_item = gtk::MenuItem::with_label("Quit");

    menu.append(&toggle_item);
    menu.append(&settings_item);
    menu.append(&rescan_item);
    menu.append(&sep);
    menu.append(&quit_item);
    menu.show_all();

    let _indicator = ffi::TrayIndicator::new(
        "fortnite-chest-counter",
        &icon_path.display().to_string(),
        &menu,
    );

    {
        let shared_settings = Arc::clone(&shared_settings);
        let ui = Rc::clone(&ui);
        let toggle = toggle_item.clone();
        toggle_item.connect_activate(move |_| {
            let mut guard = shared_settings.lock().unwrap();
            guard.hidden = !guard.hidden;
            guard.save();
            ui.apply_settings(&guard);
            toggle.set_label(if guard.hidden {
                "Show Overlay"
            } else {
                "Hide Overlay"
            });
        });
    }

    let settings_win: Rc<RefCell<Option<gtk::Window>>> = Rc::new(RefCell::new(None));
    {
        let shared_settings = Arc::clone(&shared_settings);
        let ui = Rc::clone(&ui);
        let toggle = toggle_item.clone();
        let rescan_flag = Arc::clone(&rescan_flag);
        let sw = Rc::clone(&settings_win);
        settings_item.connect_activate(move |_| {
            if let Some(ref existing) = *sw.borrow() {
                existing.present();
                return;
            }
            let cur = shared_settings.lock().unwrap().clone();
            let old_prefix = cur.wine_prefix.clone();
            let shared2 = Arc::clone(&shared_settings);
            let ui2 = Rc::clone(&ui);
            let ui_prev = Rc::clone(&ui);
            let toggle2 = toggle.clone();
            let rescan2 = Arc::clone(&rescan_flag);
            let sw2 = Rc::clone(&sw);
            let w = open_settings_window(
                cur,
                move |preview_s| {
                    ui_prev.apply_settings(&preview_s);
                },
                move |new_s| {
                    *shared2.lock().unwrap() = new_s.clone();
                    ui2.apply_settings(&new_s);
                    toggle2.set_label(if new_s.hidden {
                        "Show Overlay"
                    } else {
                        "Hide Overlay"
                    });
                    if new_s.wine_prefix != old_prefix {
                        rescan2.store(true, Ordering::SeqCst);
                    }
                },
            );
            let sw3 = Rc::clone(&sw);
            w.connect_destroy(move |_| {
                *sw3.borrow_mut() = None;
            });
            *sw2.borrow_mut() = Some(w);
        });
    }

    {
        let rescan_flag = Arc::clone(&rescan_flag);
        let ui = Rc::clone(&ui);
        rescan_item.connect_activate(move |_| {
            ui.status_label.set_text("rescanning...");
            ui.status_label.show();
            rescan_flag.store(true, Ordering::SeqCst);
        });
    }

    {
        let stop_flag = Arc::clone(&stop_flag);
        quit_item.connect_activate(move |_| {
            stop_flag.store(true, Ordering::Relaxed);
            gtk::main_quit();
        });
    }

    gtk::main();
}
