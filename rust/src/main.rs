use std::cell::{Cell, RefCell};
use std::env;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::rc::Rc;
use std::thread;
use std::time::Duration;

use chrono::{DateTime, Duration as ChronoDuration, Local, NaiveDate, NaiveDateTime, TimeZone};
use gtk::cairo;
use gtk::gdk;
use gtk::glib;
use gtk::prelude::*;
use libayatana_appindicator::{AppIndicator, AppIndicatorStatus};
use serde_json::{json, Value};

const URL: &str = "https://p2p.binance.com/bapi/c2c/v2/friendly/c2c/adv/search";
const INTERVALS_MIN: [u32; 4] = [1, 5, 10, 15];
const DEFAULT_MIN: u32 = 1;
const ROWS: usize = 5;
const HISTORY_HEADER: &str = "ts,fiat,pay,price,merchant";
const GREEN: (f64, f64, f64) = (0.18, 0.8, 0.44);
const TAU: f64 = std::f64::consts::TAU;

const RANGES: [(&str, Option<i64>); 7] = [
    ("Last hour", Some(3600)),
    ("Last 6 hours", Some(6 * 3600)),
    ("Last 24 hours", Some(24 * 3600)),
    ("Last 7 days", Some(7 * 86400)),
    ("Last 30 days", Some(30 * 86400)),
    ("All time", None),
    ("Custom…", None),
];
const RANGE_CUSTOM: u32 = 6;
const DEFAULT_RANGE: u32 = 2;

struct Config {
    fiat: String,
    pay: String,
    country: String,
}

fn config() -> Config {
    let var = |k: &str, d: &str| env::var(k).unwrap_or_else(|_| d.to_string());
    Config { fiat: var("P2P_FIAT", "USD"), pay: var("P2P_PAY", "Wise"), country: var("P2P_COUNTRY", "UA") }
}

fn home() -> PathBuf {
    PathBuf::from(env::var("HOME").unwrap_or_else(|_| ".".into()))
}

fn xdg(var: &str, fallback: &str) -> PathBuf {
    env::var_os(var).map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home().join(fallback))
}

fn settings_path() -> PathBuf {
    xdg("XDG_CONFIG_HOME", ".config").join("p2p-usdt-wise").join("settings.json")
}

fn history_path() -> PathBuf {
    xdg("XDG_DATA_HOME", ".local/share").join("p2p-usdt-wise").join("history.csv")
}

fn icon_path() -> PathBuf {
    xdg("XDG_CACHE_HOME", ".cache").join("p2p-usdt-wise").join("icon.png")
}

/// Held for the whole process lifetime; the OS releases it on exit, even on a crash.
/// Returns None when another instance already holds it.
fn single_instance_lock() -> Option<fs::File> {
    let dir = env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| xdg("XDG_CACHE_HOME", ".cache").join("p2p-usdt-wise"));
    let _ = fs::create_dir_all(&dir);
    let path = dir.join("p2p-usdt-wise.lock");
    let file = match fs::OpenOptions::new().create(true).truncate(false).write(true).open(&path) {
        Ok(f) => f,
        // Can't create the lock file: run anyway rather than refuse to start.
        Err(e) => {
            eprintln!("p2p-usdt-wise: cannot open {}: {e}; skipping single-instance check", path.display());
            return Some(fs::File::open("/dev/null").expect("/dev/null"));
        }
    };
    match file.try_lock() {
        Ok(()) => Some(file),
        Err(fs::TryLockError::WouldBlock) => None,
        Err(fs::TryLockError::Error(e)) => {
            eprintln!("p2p-usdt-wise: cannot lock {}: {e}; skipping single-instance check", path.display());
            Some(file)
        }
    }
}

fn load_interval() -> u32 {
    fs::read_to_string(settings_path())
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v["refresh_min"].as_u64())
        .map(|m| m as u32)
        .filter(|m| INTERVALS_MIN.contains(m))
        .unwrap_or(DEFAULT_MIN)
}

fn save_interval(m: u32) {
    let p = settings_path();
    if let Some(dir) = p.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let _ = fs::write(p, json!({ "refresh_min": m }).to_string());
}

fn make_icon(path: &PathBuf) {
    const N: i32 = 22;
    let Some(pb) = gdk::gdk_pixbuf::Pixbuf::new(gdk::gdk_pixbuf::Colorspace::Rgb, true, 8, N, N) else { return };
    pb.fill(0);
    let c = (N as f64 - 1.0) / 2.0;
    let r2 = (N as f64 / 2.0 - 2.0).powi(2);
    for y in 0..N {
        for x in 0..N {
            if (x as f64 - c).powi(2) + (y as f64 - c).powi(2) <= r2 {
                pb.put_pixel(x as u32, y as u32, 0x2E, 0xCC, 0x71, 255);
            }
        }
    }
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let _ = pb.savev(path, "png", &[]);
}

fn num(v: &Value) -> f64 {
    match v {
        Value::String(s) => s.parse().unwrap_or(0.0),
        Value::Number(n) => n.as_f64().unwrap_or(0.0),
        _ => 0.0,
    }
}

fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "?".into(),
        other => other.to_string(),
    }
}

fn fetch_offers(cfg: &Config) -> Result<Vec<Value>, String> {
    let body = json!({
        "fiat": cfg.fiat, "asset": "USDT", "tradeType": "BUY", "payTypes": [cfg.pay],
        "page": 1, "rows": 20, "publisherType": "merchant",
        "countries": if cfg.country.is_empty() { vec![] } else { vec![cfg.country.clone()] },
        "filterType": "tradable", "proMerchantAds": false, "shieldMerchantAds": false,
    });
    let resp: Value = ureq::post(URL)
        .set("User-Agent", "Mozilla/5.0")
        .timeout(Duration::from_secs(15))
        .send_json(body)
        .map_err(|e| e.to_string())?
        .into_json()
        .map_err(|e| e.to_string())?;
    let mut offers: Vec<Value> = resp["data"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|o| o["adv"]["isTradable"].as_bool().unwrap_or(true))
        .collect();
    // API order is not a documented guarantee; sort explicitly.
    offers.sort_by(|a, b| num(&a["adv"]["price"]).total_cmp(&num(&b["adv"]["price"])));
    offers.truncate(ROWS);
    Ok(offers)
}

fn bold(s: &str) -> String {
    s.chars()
        .map(|ch| match ch {
            'A'..='Z' => char::from_u32(0x1D5D4 + ch as u32 - 'A' as u32).unwrap(),
            'a'..='z' => char::from_u32(0x1D5EE + ch as u32 - 'a' as u32).unwrap(),
            '0'..='9' => char::from_u32(0x1D7EC + ch as u32 - '0' as u32).unwrap(),
            _ => ch,
        })
        .collect()
}

fn money(x: &Value) -> String {
    let s = format!("{:.0}", num(x));
    let (sign, digits) = s.strip_prefix('-').map_or(("", s.as_str()), |d| ("-", d));
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    format!("{sign}{out}")
}

fn rate_dot(r: &Value) -> (&'static str, String) {
    if r.is_null() {
        return ("⚪", "?".into());
    }
    let pct = num(r) * 100.0;
    (if pct >= 98.0 { "🟢" } else if pct >= 95.0 { "🟡" } else { "🔴" }, format!("{pct:.1}%"))
}

fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

fn csv_split(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, quoted) {
            ('"', true) if chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            }
            ('"', _) => quoted = !quoted,
            (',', false) => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out
}

fn append_history(cfg: &Config, price: &str, merchant: &str) -> std::io::Result<()> {
    let p = history_path();
    if let Some(dir) = p.parent() {
        fs::create_dir_all(dir)?;
    }
    let new = fs::metadata(&p).map(|m| m.len() == 0).unwrap_or(true);
    let mut f = fs::OpenOptions::new().create(true).append(true).open(&p)?;
    if new {
        writeln!(f, "{HISTORY_HEADER}")?;
    }
    let ts = Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false);
    writeln!(f, "{},{},{},{},{}", ts, csv_field(&cfg.fiat), csv_field(&cfg.pay), csv_field(price), csv_field(merchant))
}

/// Oldest-first `(timestamp, price)` pairs for the current fiat/pay method.
fn load_history(cfg: &Config) -> Vec<(DateTime<Local>, f64)> {
    let Ok(raw) = fs::read_to_string(history_path()) else { return Vec::new() };
    let mut pts: Vec<_> = raw
        .lines()
        .skip(1)
        .filter_map(|line| {
            let f = csv_split(line);
            if f.len() < 4 || f[1] != cfg.fiat || f[2] != cfg.pay {
                return None;
            }
            let ts = DateTime::parse_from_rfc3339(&f[0]).ok()?.with_timezone(&Local);
            Some((ts, f[3].parse::<f64>().ok()?))
        })
        .collect();
    pts.sort_by_key(|p| p.0);
    pts
}

fn parse_dt(s: &str) -> Option<DateTime<Local>> {
    let s = s.trim();
    let naive = NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M")
        .ok()
        .or_else(|| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok().and_then(|d| d.and_hms_opt(0, 0, 0)))?;
    Local.from_local_datetime(&naive).earliest()
}

#[derive(Default)]
struct ChartState {
    pts: Vec<(f64, f64)>,
    hover: Option<usize>,
}

const ML: f64 = 62.0;
const MR: f64 = 18.0;
const MT: f64 = 18.0;
const MB: f64 = 34.0;

#[derive(Clone, Copy)]
struct Bounds {
    x0: f64,
    x1: f64,
    y0: f64,
    y1: f64,
}

impl Bounds {
    fn of(pts: &[(f64, f64)]) -> Bounds {
        let (mut x0, mut x1) = (pts[0].0, pts[pts.len() - 1].0);
        let y0 = pts.iter().map(|p| p.1).fold(f64::MAX, f64::min);
        let y1 = pts.iter().map(|p| p.1).fold(f64::MIN, f64::max);
        if x1 == x0 {
            x0 -= 30.0;
            x1 += 30.0;
        }
        let pad = if y1 > y0 { (y1 - y0) * 0.08 } else { (y1 * 0.001).max(0.0005) };
        Bounds { x0, x1, y0: y0 - pad, y1: y1 + pad }
    }

    fn px(&self, x: f64, y: f64, w: f64, h: f64) -> (f64, f64) {
        (
            ML + (x - self.x0) / (self.x1 - self.x0) * (w - ML - MR),
            h - MB - (y - self.y0) / (self.y1 - self.y0) * (h - MT - MB),
        )
    }
}

fn fmt_ts(ts: f64, f: &str) -> String {
    Local.timestamp_opt(ts as i64, 0).single().map(|d| d.format(f).to_string()).unwrap_or_default()
}

fn draw_chart(widget: &gtk::DrawingArea, cr: &cairo::Context, st: &ChartState) {
    let (w, h) = (widget.allocated_width() as f64, widget.allocated_height() as f64);
    let sc = widget.style_context();
    gtk::render_background(&sc, cr, 0.0, 0.0, w, h);
    let fg = sc.color(gtk::StateFlags::NORMAL);
    let (fr, fgc, fb) = (fg.red(), fg.green(), fg.blue());
    cr.select_font_face("sans-serif", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
    cr.set_font_size(11.0);

    if st.pts.is_empty() {
        cr.set_source_rgba(fr, fgc, fb, 0.6);
        let msg = "No data for this range";
        let ext = cr.text_extents(msg).unwrap();
        cr.move_to((w - ext.width) / 2.0, h / 2.0);
        let _ = cr.show_text(msg);
        return;
    }

    let b = Bounds::of(&st.pts);
    let span = b.x1 - b.x0;
    let xfmt = if span <= 36.0 * 3600.0 { "%H:%M" } else if span <= 3.0 * 86400.0 { "%d.%m %H:%M" } else { "%d.%m" };

    cr.set_line_width(1.0);
    for k in 0..6 {
        let y = b.y0 + (b.y1 - b.y0) * k as f64 / 5.0;
        let (_, py) = b.px(b.x0, y, w, h);
        cr.set_source_rgba(fr, fgc, fb, 0.12);
        cr.move_to(ML, py + 0.5);
        cr.line_to(w - MR, py + 0.5);
        let _ = cr.stroke();
        cr.set_source_rgba(fr, fgc, fb, 0.75);
        let label = format!("{y:.4}");
        let ext = cr.text_extents(&label).unwrap();
        cr.move_to(ML - ext.width - 6.0, py + 4.0);
        let _ = cr.show_text(&label);
    }
    for k in 0..5 {
        let x = b.x0 + span * k as f64 / 4.0;
        let (px, _) = b.px(x, b.y0, w, h);
        cr.set_source_rgba(fr, fgc, fb, 0.75);
        let label = fmt_ts(x, xfmt);
        let ext = cr.text_extents(&label).unwrap();
        cr.move_to((px - ext.width / 2.0).clamp(0.0, (w - ext.width).max(0.0)), h - MB + 16.0);
        let _ = cr.show_text(&label);
    }

    cr.set_source_rgb(GREEN.0, GREEN.1, GREEN.2);
    cr.set_line_width(1.6);
    cr.set_line_join(cairo::LineJoin::Round);
    for (n, &(x, y)) in st.pts.iter().enumerate() {
        let (px, py) = b.px(x, y, w, h);
        if n == 0 { cr.move_to(px, py) } else { cr.line_to(px, py) }
    }
    if st.pts.len() == 1 {
        let (px, py) = b.px(st.pts[0].0, st.pts[0].1, w, h);
        cr.arc(px, py, 3.0, 0.0, TAU);
        let _ = cr.fill();
    } else {
        let _ = cr.stroke();
    }

    if let Some(&(x, y)) = st.hover.and_then(|i| st.pts.get(i)) {
        let (px, py) = b.px(x, y, w, h);
        cr.set_source_rgba(fr, fgc, fb, 0.35);
        cr.set_line_width(1.0);
        cr.move_to(px + 0.5, MT);
        cr.line_to(px + 0.5, h - MB);
        let _ = cr.stroke();
        cr.set_source_rgb(GREEN.0, GREEN.1, GREEN.2);
        cr.arc(px, py, 4.0, 0.0, TAU);
        let _ = cr.fill();
        let label = format!("{y:.4}   {}", fmt_ts(x, "%Y-%m-%d %H:%M"));
        let ext = cr.text_extents(&label).unwrap();
        let bx = (px - ext.width / 2.0 - 6.0).clamp(2.0, (w - ext.width - 14.0).max(2.0));
        let by = (py - 30.0).max(2.0);
        cr.set_source_rgba(0.0, 0.0, 0.0, 0.8);
        cr.rectangle(bx, by, ext.width + 12.0, 20.0);
        let _ = cr.fill();
        cr.set_source_rgb(1.0, 1.0, 1.0);
        cr.move_to(bx + 6.0, by + 14.0);
        let _ = cr.show_text(&label);
    }
}

#[derive(Clone)]
struct HistoryWindow {
    win: gtk::Window,
    combo: gtk::ComboBoxText,
    custom: gtk::Box,
    e_from: gtk::Entry,
    e_to: gtk::Entry,
    chart: gtk::DrawingArea,
    state: Rc<RefCell<ChartState>>,
    stats: gtk::Label,
    cfg: Rc<Config>,
}

impl HistoryWindow {
    fn new(cfg: Rc<Config>) -> Self {
        let win = gtk::Window::new(gtk::WindowType::Toplevel);
        win.set_title(&format!("P2P history · USDT/{} · {}", cfg.fiat, cfg.pay));
        win.set_default_size(820, 460);
        win.connect_delete_event(|w, _| {
            w.hide();
            gtk::Inhibit(true)
        });

        let vbox = gtk::Box::new(gtk::Orientation::Vertical, 8);
        vbox.set_border_width(10);
        win.add(&vbox);

        let bar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        bar.pack_start(&gtk::Label::new(Some("Range:")), false, false, 0);
        let combo = gtk::ComboBoxText::new();
        for (name, _) in RANGES {
            combo.append_text(name);
        }
        combo.set_active(Some(DEFAULT_RANGE));
        bar.pack_start(&combo, false, false, 0);

        let custom = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let mk_entry = |ph: &str| {
            let e = gtk::Entry::new();
            e.set_placeholder_text(Some(ph));
            e.set_width_chars(22);
            custom.pack_start(&e, false, false, 0);
            e
        };
        let e_from = mk_entry("from YYYY-MM-DD [HH:MM]");
        let e_to = mk_entry("to YYYY-MM-DD [HH:MM]");
        bar.pack_start(&custom, false, false, 0);
        vbox.pack_start(&bar, false, false, 0);

        let state = Rc::new(RefCell::new(ChartState::default()));
        let chart = gtk::DrawingArea::new();
        chart.set_size_request(560, 300);
        chart.add_events(gdk::EventMask::POINTER_MOTION_MASK | gdk::EventMask::LEAVE_NOTIFY_MASK);
        {
            let st = state.clone();
            chart.connect_draw(move |w, cr| {
                draw_chart(w, cr, &st.borrow());
                gtk::Inhibit(false)
            });
        }
        {
            let st = state.clone();
            chart.connect_motion_notify_event(move |w, ev| {
                let mut s = st.borrow_mut();
                if s.pts.is_empty() {
                    return gtk::Inhibit(false);
                }
                let b = Bounds::of(&s.pts);
                let pw = w.allocated_width() as f64 - ML - MR;
                if pw > 0.0 {
                    let x = b.x0 + (ev.position().0 - ML) / pw * (b.x1 - b.x0);
                    s.hover = (0..s.pts.len()).min_by(|&i, &j| (s.pts[i].0 - x).abs().total_cmp(&(s.pts[j].0 - x).abs()));
                    w.queue_draw();
                }
                gtk::Inhibit(false)
            });
        }
        {
            let st = state.clone();
            chart.connect_leave_notify_event(move |w, _| {
                st.borrow_mut().hover = None;
                w.queue_draw();
                gtk::Inhibit(false)
            });
        }
        vbox.pack_start(&chart, true, true, 0);

        let stats = gtk::Label::new(None);
        stats.set_xalign(0.0);
        vbox.pack_start(&stats, false, false, 0);
        vbox.show_all();
        custom.hide();

        let hw = HistoryWindow { win, combo, custom, e_from, e_to, chart, state, stats, cfg };
        {
            let hw2 = hw.clone();
            hw.combo.connect_changed(move |c| {
                hw2.custom.set_visible(c.active() == Some(RANGE_CUSTOM));
                hw2.update();
            });
        }
        for e in [&hw.e_from, &hw.e_to] {
            let hw2 = hw.clone();
            e.connect_changed(move |_| hw2.update());
        }
        hw
    }

    fn bounds(&self) -> (Option<DateTime<Local>>, Option<DateTime<Local>>) {
        let idx = self.combo.active().unwrap_or(DEFAULT_RANGE);
        if idx == RANGE_CUSTOM {
            let lo = parse_dt(&self.e_from.text());
            let to_txt = self.e_to.text();
            let mut hi = parse_dt(&to_txt);
            if to_txt.trim().len() <= 10 {
                hi = hi.map(|h| h + ChronoDuration::days(1));
            }
            return (lo, hi);
        }
        match RANGES[idx as usize].1 {
            Some(secs) => (Some(Local::now() - ChronoDuration::seconds(secs)), None),
            None => (None, None),
        }
    }

    fn update(&self) {
        let (lo, hi) = self.bounds();
        let pts: Vec<_> = load_history(&self.cfg)
            .into_iter()
            .filter(|p| lo.map_or(true, |l| p.0 >= l) && hi.map_or(true, |h| p.0 <= h))
            .collect();
        {
            let mut s = self.state.borrow_mut();
            s.pts = pts.iter().map(|(t, p)| (t.timestamp() as f64, *p)).collect();
            s.hover = None;
        }
        self.chart.queue_draw();
        let Some(last) = pts.last() else {
            self.stats.set_text("0 points");
            return;
        };
        let lowest = pts.iter().min_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
        let max = pts.iter().map(|p| p.1).fold(f64::MIN, f64::max);
        let avg = pts.iter().map(|p| p.1).sum::<f64>() / pts.len() as f64;
        self.stats.set_text(&format!(
            "{} points   ·   min {:.4} ({})   ·   max {:.4}   ·   avg {:.4}   ·   last {:.4}",
            pts.len(),
            lowest.1,
            lowest.0.format("%m-%d %H:%M"),
            max,
            avg,
            last.1
        ));
    }

    fn popup(&self) {
        self.update();
        self.win.present();
    }
}

type Fetched = Result<Vec<Value>, String>;

struct App {
    cfg: Rc<Config>,
    ind: RefCell<AppIndicator>,
    interval_min: Cell<u32>,
    timer: RefCell<Option<glib::SourceId>>,
    history_win: RefCell<Option<HistoryWindow>>,
    tx: glib::Sender<Fetched>,
}

impl App {
    fn refresh(&self) {
        let tx = self.tx.clone();
        let (fiat, pay, country) = (self.cfg.fiat.clone(), self.cfg.pay.clone(), self.cfg.country.clone());
        thread::spawn(move || {
            let _ = tx.send(fetch_offers(&Config { fiat, pay, country }));
        });
    }

    fn restart_timer(self: &Rc<Self>) {
        if let Some(id) = self.timer.borrow_mut().take() {
            id.remove();
        }
        let app = self.clone();
        let id = glib::timeout_add_seconds_local(self.interval_min.get() * 60, move || {
            app.refresh();
            glib::Continue(true)
        });
        *self.timer.borrow_mut() = Some(id);
    }

    fn set_interval(self: &Rc<Self>, minutes: u32) {
        if minutes == self.interval_min.get() {
            return;
        }
        self.interval_min.set(minutes);
        save_interval(minutes);
        self.restart_timer();
        self.refresh();
    }

    fn show_history(&self) {
        let mut slot = self.history_win.borrow_mut();
        slot.get_or_insert_with(|| HistoryWindow::new(self.cfg.clone())).popup();
    }

    fn set_menu(self: &Rc<Self>, best: &str, others: &[String]) {
        let menu = gtk::Menu::new();
        let add = |text: &str, cb: Option<Box<dyn Fn()>>| {
            let item = gtk::MenuItem::with_label(text);
            if let Some(cb) = cb {
                item.connect_activate(move |_| cb());
            }
            menu.append(&item);
        };

        add(best, None);
        if !others.is_empty() {
            menu.append(&gtk::SeparatorMenuItem::new());
            for line in others {
                add(line, None);
            }
        }
        menu.append(&gtk::SeparatorMenuItem::new());
        let app = self.clone();
        add("⟳ Refresh now", Some(Box::new(move || app.refresh())));
        let app = self.clone();
        add("📈 History", Some(Box::new(move || app.show_history())));

        let settings = gtk::MenuItem::with_label("⚙ Settings");
        let sub = gtk::Menu::new();
        sub.append(&gtk::MenuItem::with_label("Auto-refresh every:"));
        let mut group: Option<gtk::RadioMenuItem> = None;
        for m in INTERVALS_MIN {
            let label = format!("{m} min");
            let r = match &group {
                Some(g) => gtk::RadioMenuItem::with_label_from_widget(g, Some(&label)),
                None => gtk::RadioMenuItem::with_label(&label),
            };
            r.set_active(m == self.interval_min.get());
            let app = self.clone();
            r.connect_activate(move |w| {
                if w.is_active() {
                    app.set_interval(m);
                }
            });
            sub.append(&r);
            group.get_or_insert(r);
        }
        settings.set_submenu(Some(&sub));
        menu.append(&settings);
        add("✕ Quit", Some(Box::new(gtk::main_quit)));
        menu.show_all();
        let mut menu = menu;
        self.ind.borrow_mut().set_menu(&mut menu);
    }

    fn show(self: &Rc<Self>, res: Fetched) {
        let offers = match res {
            Ok(o) if !o.is_empty() => o,
            other => {
                self.ind.borrow_mut().set_label("n/a", "$0.000/USDT");
                let msg = match other {
                    Err(e) => format!("⚠ {e}"),
                    _ => "No offers".into(),
                };
                self.set_menu(&msg, &[]);
                return;
            }
        };
        let (a, u) = (&offers[0]["adv"], &offers[0]["advertiser"]);
        let sym = a["fiatSymbol"].as_str().filter(|s| !s.is_empty()).unwrap_or("$");
        let price = text(&a["price"]);
        self.ind.borrow_mut().set_label(&format!("{sym}{price}/USDT"), "$0.000/USDT");
        let _ = append_history(&self.cfg, &price, u["nickName"].as_str().unwrap_or(""));
        if let Some(hw) = self.history_win.borrow().as_ref() {
            if hw.win.is_visible() {
                hw.update();
            }
        }
        let (dot, pct) = rate_dot(&u["monthFinishRate"]);
        let best = format!(
            "★  {}  per USDT  ·  {}\n👤  {}   {dot} {pct}   ·   {} orders/30d\n↔  {}–{} {}   ·   {} USDT   ·   ⏱ {}m",
            bold(&format!("{sym}{price}")),
            bold(&self.cfg.pay),
            bold(&text(&u["nickName"])),
            text(&u["monthOrderCount"]),
            money(&a["minSingleTransAmount"]),
            money(&a["dynamicMaxSingleTransAmount"]),
            self.cfg.fiat,
            money(&a["tradableQuantity"]),
            text(&a["payTimeLimit"]),
        );
        let others: Vec<String> = offers
            .iter()
            .skip(1)
            .take(4)
            .map(|o| {
                let (d, _) = rate_dot(&o["advertiser"]["monthFinishRate"]);
                let oa = &o["adv"];
                format!(
                    "{d}  {}   {}   ·   {}–{}",
                    bold(&format!("{sym}{}", text(&oa["price"]))),
                    text(&o["advertiser"]["nickName"]),
                    money(&oa["minSingleTransAmount"]),
                    money(&oa["dynamicMaxSingleTransAmount"]),
                )
            })
            .collect();
        self.set_menu(&best, &others);
    }
}

fn main() {
    let Some(_lock) = single_instance_lock() else {
        eprintln!("p2p-usdt-wise is already running");
        return;
    };
    gtk::init().expect("failed to initialise GTK");
    let icon = icon_path();
    make_icon(&icon);

    let (tx, rx) = glib::MainContext::channel::<Fetched>(glib::PRIORITY_DEFAULT);
    let mut ind = AppIndicator::new("p2p-usdt", &icon.to_string_lossy());
    ind.set_status(AppIndicatorStatus::Active);
    ind.set_label("…", "$0.000/USDT");

    let app = Rc::new(App {
        cfg: Rc::new(config()),
        ind: RefCell::new(ind),
        interval_min: Cell::new(load_interval()),
        timer: RefCell::new(None),
        history_win: RefCell::new(None),
        tx,
    });
    {
        let app = app.clone();
        rx.attach(None, move |res| {
            app.show(res);
            glib::Continue(true)
        });
    }
    app.set_menu("Loading…", &[]);
    app.refresh();
    app.restart_timer();
    gtk::main();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_roundtrip() {
        for s in ["plain", "a,b", "say \"hi\"", ""] {
            assert_eq!(csv_split(&csv_field(s)), vec![s.to_string()]);
        }
        assert_eq!(csv_split("a,\"b,c\",d"), vec!["a", "b,c", "d"]);
    }

    #[test]
    fn money_groups_thousands() {
        assert_eq!(money(&json!("1234567.6")), "1,234,568");
        assert_eq!(money(&json!("999")), "999");
        assert_eq!(money(&Value::Null), "0");
    }

    #[test]
    fn dates() {
        assert!(parse_dt("2026-12-01 10:30").is_some());
        assert!(parse_dt("2026-12-01").is_some());
        assert!(parse_dt("bad").is_none());
    }

    /// Needs a display; run with `cargo test -- --ignored` and RENDER_OUT=path.png.
    #[test]
    #[ignore]
    fn render_history_window() {
        gtk::init().unwrap();
        let hw = HistoryWindow::new(Rc::new(config()));
        hw.combo.set_active(Some(3));
        hw.update();
        let mid = hw.state.borrow().pts.len() / 2;
        hw.state.borrow_mut().hover = Some(mid);
        let content = hw.win.child().unwrap();
        hw.win.remove(&content);
        let off = gtk::OffscreenWindow::new();
        off.set_default_size(820, 460);
        off.add(&content);
        off.show_all();
        hw.custom.hide();
        let ctx = glib::MainContext::default();
        let end = std::time::Instant::now() + Duration::from_millis(800);
        while std::time::Instant::now() < end {
            ctx.iteration(false);
        }
        let out = env::var("RENDER_OUT").unwrap();
        off.pixbuf().unwrap().savev(out, "png", &[]).unwrap();
        println!("{}", hw.stats.text());
    }
}
