#!/usr/bin/env python3
import bisect
import csv
import json
import os
import threading
import urllib.request
from datetime import datetime, timedelta

import gi

gi.require_version("Gtk", "3.0")
gi.require_version("AyatanaAppIndicator3", "0.1")
from gi.repository import AyatanaAppIndicator3 as AppIndicator
from gi.repository import Gdk, GLib, Gtk

URL = "https://p2p.binance.com/bapi/c2c/v2/friendly/c2c/adv/search"
FIAT = os.environ.get("P2P_FIAT", "USD")
PAY = os.environ.get("P2P_PAY", "Wise")
COUNTRY = os.environ.get("P2P_COUNTRY", "UA")
INTERVALS_MIN = (1, 5, 10, 15)
DEFAULT_MIN = 1
SETTINGS = os.path.join(
    os.environ.get("XDG_CONFIG_HOME", os.path.expanduser("~/.config")),
    "p2p-usdt-wise", "settings.json",
)


def load_interval():
    try:
        with open(SETTINGS) as f:
            m = int(json.load(f)["refresh_min"])
        return m if m in INTERVALS_MIN else DEFAULT_MIN
    except (OSError, ValueError, KeyError, TypeError):
        return DEFAULT_MIN


def save_interval(m):
    os.makedirs(os.path.dirname(SETTINGS), exist_ok=True)
    with open(SETTINGS, "w") as f:
        json.dump({"refresh_min": m}, f)

HISTORY = os.path.join(
    os.environ.get("XDG_DATA_HOME", os.path.expanduser("~/.local/share")),
    "p2p-usdt-wise", "history.csv",
)
HISTORY_FIELDS = ("ts", "fiat", "pay", "price", "merchant")
RANGES = (
    ("Last hour", timedelta(hours=1)),
    ("Last 6 hours", timedelta(hours=6)),
    ("Last 24 hours", timedelta(hours=24)),
    ("Last 7 days", timedelta(days=7)),
    ("Last 30 days", timedelta(days=30)),
    ("All time", None),
    ("Custom…", "custom"),
)
DEFAULT_RANGE = 2
ROWS = 5

ICON = os.path.join(os.path.dirname(os.path.abspath(__file__)), "icon.png")


def make_icon(path, n=22):
    import struct
    import zlib

    rows = b""
    c = (n - 1) / 2
    for y in range(n):
        rows += b"\x00"
        for x in range(n):
            inside = (x - c) ** 2 + (y - c) ** 2 <= (n / 2 - 2) ** 2
            rows += bytes((0x2E, 0xCC, 0x71, 255)) if inside else bytes(4)

    def chunk(t, d):
        return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))

    png = (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", n, n, 8, 6, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(rows))
        + chunk(b"IEND", b"")
    )
    with open(path, "wb") as f:
        f.write(png)


def fetch_offers():
    body = json.dumps({
        "fiat": FIAT, "asset": "USDT", "tradeType": "BUY", "payTypes": [PAY],
        "page": 1, "rows": 20, "publisherType": "merchant",
        "countries": [COUNTRY] if COUNTRY else [], "filterType": "tradable",
        "proMerchantAds": False, "shieldMerchantAds": False,
    }).encode()
    req = urllib.request.Request(
        URL, body, {"Content-Type": "application/json", "User-Agent": "Mozilla/5.0"}
    )
    with urllib.request.urlopen(req, timeout=15) as r:
        data = json.load(r)["data"] or []
    offers = [o for o in data if o["adv"].get("isTradable", True)]
    # API order is not a documented guarantee; sort explicitly.
    offers.sort(key=lambda o: float(o["adv"]["price"]))
    return offers[:ROWS]


def append_history(price, merchant):
    os.makedirs(os.path.dirname(HISTORY), exist_ok=True)
    new = not os.path.exists(HISTORY) or os.path.getsize(HISTORY) == 0
    with open(HISTORY, "a", newline="") as f:
        w = csv.writer(f)
        if new:
            w.writerow(HISTORY_FIELDS)
        w.writerow((
            datetime.now().astimezone().isoformat(timespec="seconds"),
            FIAT, PAY, price, merchant or "",
        ))


def load_history():
    """Return [(datetime, price)] for the current FIAT/PAY, oldest first."""
    pts = []
    try:
        with open(HISTORY, newline="") as f:
            for row in csv.DictReader(f):
                if row.get("fiat") != FIAT or row.get("pay") != PAY:
                    continue
                try:
                    pts.append((datetime.fromisoformat(row["ts"]), float(row["price"])))
                except (ValueError, KeyError, TypeError):
                    continue
    except OSError:
        pass
    pts.sort(key=lambda p: p[0])
    return pts


def parse_dt(text):
    for fmt in ("%Y-%m-%d %H:%M", "%Y-%m-%d"):
        try:
            return datetime.strptime(text.strip(), fmt).astimezone()
        except ValueError:
            pass
    return None


def bold(text):
    out = []
    for ch in str(text):
        if "A" <= ch <= "Z":
            out.append(chr(0x1D5D4 + ord(ch) - 65))
        elif "a" <= ch <= "z":
            out.append(chr(0x1D5EE + ord(ch) - 97))
        elif "0" <= ch <= "9":
            out.append(chr(0x1D7EC + ord(ch) - 48))
        else:
            out.append(ch)
    return "".join(out)


def money(x):
    return f"{float(x):,.0f}"


def rate_dot(r):
    if r is None:
        return "⚪", "?"
    pct = float(r) * 100
    return ("🟢" if pct >= 98 else "🟡" if pct >= 95 else "🔴"), f"{pct:.1f}%"


class Chart(Gtk.DrawingArea):
    ML, MR, MT, MB = 62, 18, 18, 34

    def __init__(self):
        super().__init__()
        self.pts = []
        self.hover = None
        self.set_size_request(560, 300)
        self.add_events(Gdk.EventMask.POINTER_MOTION_MASK | Gdk.EventMask.LEAVE_NOTIFY_MASK)
        self.connect("draw", self.on_draw)
        self.connect("motion-notify-event", self.on_motion)
        self.connect("leave-notify-event", self.on_leave)

    def set_points(self, pts):
        self.pts = [(t.timestamp(), p) for t, p in pts]
        self.hover = None
        self.queue_draw()

    def bounds(self):
        xs = [p[0] for p in self.pts]
        ys = [p[1] for p in self.pts]
        x0, x1 = xs[0], xs[-1]
        y0, y1 = min(ys), max(ys)
        if x1 == x0:
            x0, x1 = x0 - 30, x1 + 30
        pad = (y1 - y0) * 0.08 or max(y1 * 0.001, 0.0005)
        return x0, x1, y0 - pad, y1 + pad

    def to_px(self, x, y, b, w, h):
        x0, x1, y0, y1 = b
        px = self.ML + (x - x0) / (x1 - x0) * (w - self.ML - self.MR)
        py = h - self.MB - (y - y0) / (y1 - y0) * (h - self.MT - self.MB)
        return px, py

    def on_motion(self, _w, ev):
        if not self.pts:
            return
        b = self.bounds()
        w = self.get_allocated_width()
        pw = w - self.ML - self.MR
        if pw <= 0:
            return
        x = b[0] + (ev.x - self.ML) / pw * (b[1] - b[0])
        xs = [p[0] for p in self.pts]
        i = bisect.bisect_left(xs, x)
        cands = [j for j in (i - 1, i) if 0 <= j < len(xs)]
        self.hover = min(cands, key=lambda j: abs(xs[j] - x))
        self.queue_draw()

    def on_leave(self, *_):
        self.hover = None
        self.queue_draw()

    def on_draw(self, widget, cr):
        w, h = self.get_allocated_width(), self.get_allocated_height()
        sc = self.get_style_context()
        Gtk.render_background(sc, cr, 0, 0, w, h)
        fg = sc.get_color(Gtk.StateFlags.NORMAL)
        cr.select_font_face("sans-serif")
        cr.set_font_size(11)

        if not self.pts:
            cr.set_source_rgba(fg.red, fg.green, fg.blue, 0.6)
            msg = "No data for this range"
            ext = cr.text_extents(msg)
            cr.move_to((w - ext.width) / 2, h / 2)
            cr.show_text(msg)
            return

        b = self.bounds()
        x0, x1, y0, y1 = b
        span = x1 - x0
        xfmt = "%H:%M" if span <= 36 * 3600 else "%d.%m %H:%M" if span <= 3 * 86400 else "%d.%m"

        cr.set_line_width(1)
        for k in range(6):
            y = y0 + (y1 - y0) * k / 5
            _, py = self.to_px(x0, y, b, w, h)
            cr.set_source_rgba(fg.red, fg.green, fg.blue, 0.12)
            cr.move_to(self.ML, py + 0.5)
            cr.line_to(w - self.MR, py + 0.5)
            cr.stroke()
            cr.set_source_rgba(fg.red, fg.green, fg.blue, 0.75)
            label = f"{y:.4f}"
            ext = cr.text_extents(label)
            cr.move_to(self.ML - ext.width - 6, py + 4)
            cr.show_text(label)
        for k in range(5):
            x = x0 + span * k / 4
            px, _ = self.to_px(x, y0, b, w, h)
            cr.set_source_rgba(fg.red, fg.green, fg.blue, 0.75)
            label = datetime.fromtimestamp(x).strftime(xfmt)
            ext = cr.text_extents(label)
            tx = min(max(px - ext.width / 2, 0), w - ext.width)
            cr.move_to(tx, h - self.MB + 16)
            cr.show_text(label)

        cr.set_source_rgb(0.18, 0.8, 0.44)
        cr.set_line_width(1.6)
        cr.set_line_join(1)
        for n, (x, y) in enumerate(self.pts):
            px, py = self.to_px(x, y, b, w, h)
            (cr.move_to if n == 0 else cr.line_to)(px, py)
        if len(self.pts) == 1:
            px, py = self.to_px(*self.pts[0], b, w, h)
            cr.arc(px, py, 3, 0, 6.2832)
            cr.fill()
        else:
            cr.stroke()

        if self.hover is not None:
            x, y = self.pts[self.hover]
            px, py = self.to_px(x, y, b, w, h)
            cr.set_source_rgba(fg.red, fg.green, fg.blue, 0.35)
            cr.set_line_width(1)
            cr.move_to(px + 0.5, self.MT)
            cr.line_to(px + 0.5, h - self.MB)
            cr.stroke()
            cr.set_source_rgb(0.18, 0.8, 0.44)
            cr.arc(px, py, 4, 0, 6.2832)
            cr.fill()
            text = f"{y:.4f}   {datetime.fromtimestamp(x).strftime('%Y-%m-%d %H:%M')}"
            ext = cr.text_extents(text)
            bx = min(max(px - ext.width / 2 - 6, 2), w - ext.width - 14)
            by = max(py - 30, 2)
            cr.set_source_rgba(0, 0, 0, 0.8)
            cr.rectangle(bx, by, ext.width + 12, 20)
            cr.fill()
            cr.set_source_rgb(1, 1, 1)
            cr.move_to(bx + 6, by + 14)
            cr.show_text(text)


class HistoryWindow(Gtk.Window):
    def __init__(self):
        super().__init__(title=f"P2P history · USDT/{FIAT} · {PAY}")
        self.set_default_size(820, 460)
        self.connect("delete-event", lambda w, e: w.hide() or True)

        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8)
        box.set_border_width(10)
        self.add(box)

        bar = Gtk.Box(spacing=8)
        bar.pack_start(Gtk.Label(label="Range:"), False, False, 0)
        self.combo = Gtk.ComboBoxText()
        for name, _ in RANGES:
            self.combo.append_text(name)
        self.combo.set_active(DEFAULT_RANGE)
        self.combo.connect("changed", self.on_range_changed)
        bar.pack_start(self.combo, False, False, 0)

        self.custom = Gtk.Box(spacing=6)
        self.e_from = Gtk.Entry(placeholder_text="from YYYY-MM-DD [HH:MM]", width_chars=22)
        self.e_to = Gtk.Entry(placeholder_text="to YYYY-MM-DD [HH:MM]", width_chars=22)
        for e in (self.e_from, self.e_to):
            e.connect("changed", lambda _: self.update())
            self.custom.pack_start(e, False, False, 0)
        bar.pack_start(self.custom, False, False, 0)
        box.pack_start(bar, False, False, 0)

        self.chart = Chart()
        box.pack_start(self.chart, True, True, 0)
        self.stats = Gtk.Label(xalign=0)
        box.pack_start(self.stats, False, False, 0)
        box.show_all()
        self.custom.hide()

    def on_range_changed(self, combo):
        self.custom.set_visible(RANGES[combo.get_active()][1] == "custom")
        self.update()

    def window(self):
        span = RANGES[self.combo.get_active()][1]
        if span == "custom":
            lo, hi = parse_dt(self.e_from.get_text()), parse_dt(self.e_to.get_text())
            if hi and len(self.e_to.get_text().strip()) <= 10:
                hi += timedelta(days=1)
            return lo, hi
        if span is None:
            return None, None
        return datetime.now().astimezone() - span, None

    def update(self):
        lo, hi = self.window()
        pts = [p for p in load_history() if (not lo or p[0] >= lo) and (not hi or p[0] <= hi)]
        self.chart.set_points(pts)
        if not pts:
            self.stats.set_text("0 points")
            return
        prices = [p for _, p in pts]
        lowest = min(pts, key=lambda p: p[1])
        self.stats.set_text(
            f"{len(pts)} points   ·   min {lowest[1]:.4f} ({lowest[0]:%m-%d %H:%M})"
            f"   ·   max {max(prices):.4f}   ·   avg {sum(prices) / len(prices):.4f}"
            f"   ·   last {prices[-1]:.4f}"
        )

    def popup(self):
        self.update()
        self.present()


class App:
    def __init__(self):
        make_icon(ICON)
        self.ind = AppIndicator.Indicator.new(
            "p2p-usdt", ICON, AppIndicator.IndicatorCategory.APPLICATION_STATUS
        )
        self.ind.set_status(AppIndicator.IndicatorStatus.ACTIVE)
        self.ind.set_label("…", "$0.000/USDT")
        self.interval_min = load_interval()
        self.timer = None
        self.history_win = None
        self.set_menu("Loading…", [])
        self.refresh()
        self.restart_timer()

    def restart_timer(self):
        if self.timer:
            GLib.source_remove(self.timer)
        self.timer = GLib.timeout_add_seconds(self.interval_min * 60, self.refresh)

    def set_interval(self, minutes):
        if minutes == self.interval_min:
            return
        self.interval_min = minutes
        save_interval(minutes)
        self.restart_timer()
        self.refresh()

    def set_menu(self, best, others):
        menu = Gtk.Menu()

        def add(text, cb=None):
            item = Gtk.MenuItem(label=text)
            item.connect("activate", cb or (lambda _: None))
            menu.append(item)

        add(best)
        if others:
            menu.append(Gtk.SeparatorMenuItem())
            for line in others:
                add(line)
        menu.append(Gtk.SeparatorMenuItem())
        add("⟳ Refresh now", lambda _: self.refresh())
        add("📈 History", lambda _: self.show_history())

        settings = Gtk.MenuItem(label="⚙ Settings")
        sub = Gtk.Menu()
        sub.append(Gtk.MenuItem(label="Auto-refresh every:"))
        group = None
        for m in INTERVALS_MIN:
            r = Gtk.RadioMenuItem.new_with_label_from_widget(group, f"{m} min")
            group = group or r
            r.set_active(m == self.interval_min)
            r.connect("activate", lambda w, m=m: w.get_active() and self.set_interval(m))
            sub.append(r)
        settings.set_submenu(sub)
        menu.append(settings)
        add("✕ Quit", lambda _: Gtk.main_quit())
        menu.show_all()
        self.ind.set_menu(menu)

    def show_history(self):
        if self.history_win is None:
            self.history_win = HistoryWindow()
        self.history_win.popup()

    def refresh(self):
        threading.Thread(target=self._work, daemon=True).start()
        return True

    def _work(self):
        try:
            GLib.idle_add(self._show, fetch_offers(), None)
        except Exception as e:
            GLib.idle_add(self._show, None, e)

    def _show(self, offers, err):
        if err or not offers:
            self.ind.set_label("n/a", "$0.000/USDT")
            self.set_menu(f"⚠ {err}" if err else "No offers", [])
            return
        a, u = offers[0]["adv"], offers[0]["advertiser"]
        try:
            append_history(a["price"], u.get("nickName"))
        except OSError:
            pass
        if self.history_win and self.history_win.get_visible():
            self.history_win.update()
        sym = a.get("fiatSymbol") or "$"
        self.ind.set_label(f"{sym}{a['price']}/USDT", "$0.000/USDT")
        dot, pct = rate_dot(u.get("monthFinishRate"))
        best = (
            f"★  {bold(sym + a['price'])}  per USDT  ·  {bold(PAY)}\n"
            f"👤  {bold(u.get('nickName'))}   {dot} {pct}   ·   {u.get('monthOrderCount')} orders/30d\n"
            f"↔  {money(a['minSingleTransAmount'])}–{money(a['dynamicMaxSingleTransAmount'])} {FIAT}"
            f"   ·   {money(a['tradableQuantity'])} USDT   ·   ⏱ {a.get('payTimeLimit')}m"
        )
        others = []
        for o in offers[1:5]:
            d, _ = rate_dot(o["advertiser"].get("monthFinishRate"))
            oa = o["adv"]
            others.append(
                f"{d}  {bold(sym + oa['price'])}   {o['advertiser'].get('nickName')}"
                f"   ·   {money(oa['minSingleTransAmount'])}–{money(oa['dynamicMaxSingleTransAmount'])}"
            )
        self.set_menu(best, others)


if __name__ == "__main__":
    App()
    Gtk.main()
