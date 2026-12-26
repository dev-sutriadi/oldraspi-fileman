//! rfm: pengelola berkas ringan gaya Explorer NT. Render CPU ke framebuffer, tampil lewat X11 (x11rb murni Rust).
mod filesystem;
mod text;
mod ruztpi;
mod ui;
mod watch;

use std::os::unix::io::AsRawFd;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use ui::{present, App, Fb, Out, Ui};
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;
use x11rb::wrapper::ConnectionExt as _;

const W0: u16 = 720;
const H0: u16 = 480;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let start = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
        .unwrap_or_else(|| "/".into());
    let start = std::fs::canonicalize(start).unwrap_or_else(|_| "/".into());

    let (conn, sn) = x11rb::connect(None)?;
    let screen = &conn.setup().roots[sn];
    let depth = screen.root_depth;
    let out = Out::detect(&conn, sn);
    let maxreq = conn.maximum_request_bytes();
    let (win, gc) = (conn.generate_id()?, conn.generate_id()?);
    conn.create_window(
        depth, win, screen.root, 0, 0, W0, H0, 0, WindowClass::INPUT_OUTPUT, 0,
        &CreateWindowAux::new().background_pixel(screen.white_pixel).event_mask(
            EventMask::EXPOSURE
                | EventMask::KEY_PRESS
                | EventMask::BUTTON_PRESS
                | EventMask::BUTTON_RELEASE
                | EventMask::POINTER_MOTION
                | EventMask::STRUCTURE_NOTIFY,
        ),
    )?;
    conn.create_gc(gc, win, &CreateGCAux::new())?;
    // petunjuk ukuran minimum agar tata letak tidak runtuh
    let mut hints = [0u32; 18];
    hints[0] = 1 << 4; // PMinSize
    hints[5] = 360;
    hints[6] = 240;
    conn.change_property32(PropMode::REPLACE, win, AtomEnum::WM_NORMAL_HINTS, AtomEnum::WM_SIZE_HINTS, &hints)?;
    conn.change_property8(PropMode::REPLACE, win, AtomEnum::WM_CLASS, AtomEnum::STRING, b"rfm\0rfm\0")?;
    let wm_protocols = conn.intern_atom(false, b"WM_PROTOCOLS")?.reply()?.atom;
    let wm_delete = conn.intern_atom(false, b"WM_DELETE_WINDOW")?.reply()?.atom;
    conn.change_property32(PropMode::REPLACE, win, wm_protocols, AtomEnum::ATOM, &[wm_delete])?;
    let net_wm_icon = conn.intern_atom(false, b"_NET_WM_ICON")?.reply()?.atom;
    let net_wm_name = conn.intern_atom(false, b"_NET_WM_NAME")?.reply()?.atom;
    let utf8_string = conn.intern_atom(false, b"UTF8_STRING")?.reply()?.atom;
    conn.change_property32(PropMode::REPLACE, win, net_wm_icon, AtomEnum::CARDINAL, &ruztpi::net_wm_icon())?;
    conn.map_window(win)?;
    // Beberapa window manager ringan tidak langsung memberi fokus saat jendela muncul.
    // Minta fokus secara eksplisit agar navigasi panah langsung bekerja.
    conn.set_input_focus(InputFocus::PARENT, win, 0u32)?;
    conn.flush()?;

    // Tanpa ini server tidak menyertakan nomor tata letak keyboard pada tombol.
    let _ = x11rb::protocol::xkb::ConnectionExt::xkb_use_extension(&conn, 1, 0)?.reply();
    let (kmin, kmax) = (conn.setup().min_keycode, conn.setup().max_keycode);
    let km = conn.get_keyboard_mapping(kmin, kmax - kmin + 1)?.reply()?;
    let per = km.keysyms_per_keycode as usize;
    let keysym = |code: u8, shift: bool| -> u32 {
        let base = (code.saturating_sub(kmin)) as usize * per;
        let at = |col: usize| km.keysyms.get(base + col).copied().unwrap_or(0);
        // Konvensi X11: bila kolom Shift kosong (NoSymbol), pakai kolom biasa (mis. Shift+Delete).
        match if shift && per > 1 { at(1) } else { 0 } {
            0 => at(0),
            sym => sym,
        }
    };

    // Tata letak kedua (mis. Arab) ada di kolom 2 dan 3; dipakai hanya saat mengetik teks.
    let second = |code: u8, shift: bool| -> u32 {
        let base = (code.saturating_sub(kmin)) as usize * per;
        let at = |col: usize| if col < per { km.keysyms.get(base + col).copied().unwrap_or(0) } else { 0 };
        match if shift { at(3) } else { 0 } {
            0 => at(2),
            sym => sym,
        }
    };

    let mut ui = Ui::new();
    let mut fb = Fb::new(W0 as i32, H0 as i32);
    let mut app = App::new(start, W0 as i32, H0 as i32);
    let mut title = String::new();

    // Pantau folder yang sedang dibuka supaya berkas baru (mis. dari rpad) langsung muncul.
    let mut watcher = watch::Watcher::new();
    let xfd = conn.stream().as_raw_fd();
    let mut reload_at: Option<Instant> = None;

    'main: loop {
        let mut dirty = false;
        while let Some(e) = conn.poll_for_event()? {
            match e {
                Event::Expose(_) => dirty = true,
                Event::ConfigureNotify(c) => {
                    let (w, h) = (c.width as i32, c.height as i32);
                    if (w, h) != (fb.w, fb.h) {
                        fb = Fb::new(w, h);
                        app.w = fb.w;
                        app.h = fb.h;
                    }
                    dirty = true;
                }
                Event::ClientMessage(m) if m.data.as_data32()[0] == wm_delete => break 'main,
                Event::ButtonPress(b) => {
                    let st = u16::from(b.state);
                    let (x, y) = (b.event_x as i32, b.event_y as i32);
                    match b.detail {
                        1 => app.click(x, y, st & 1 != 0, st & 4 != 0, b.time),
                        3 => app.right_click(x, y),
                        4 => app.wheel(x, true),
                        5 => app.wheel(x, false),
                        _ => {}
                    }
                    dirty = true;
                }
                Event::ButtonRelease(b) => {
                    if b.detail == 1 {
                        app.release();
                    }
                }
                Event::MotionNotify(m) => {
                    let b1 = u16::from(m.state) & 0x100 != 0;
                    dirty |= app.motion(m.event_x as i32, m.event_y as i32, b1);
                }
                Event::KeyPress(k) => {
                    let st = u16::from(k.state);
                    let (shift, ctrl, alt) = (st & 1 != 0, st & 4 != 0, st & 8 != 0);
                    let typed = (!ctrl && !alt && ruztpi_bidi::keys::group(st) > 0 && app.wants_text())
                        .then(|| second(k.detail, shift))
                        .filter(|&s| s != 0);
                    app.key(typed.unwrap_or_else(|| keysym(k.detail, shift)), shift, ctrl, alt);
                    dirty = true;
                }
                _ => {}
            }
        }
        if let Some(w) = watcher.as_mut() {
            let want = app.watch_path();
            if want.as_deref() != w.path() {
                w.set(want.as_deref());
            }
            if w.drain() && reload_at.is_none() {
                reload_at = Some(Instant::now() + Duration::from_millis(150)); // gabung kejadian beruntun
            }
        }
        if app.busy() {
            dirty |= app.tick();
        }
        // selama menyalin, muat ulang daftar ditunda sampai pekerjaan selesai
        if !app.busy() && reload_at.is_some_and(|t| Instant::now() >= t) {
            reload_at = None;
            app.reload_keep();
            dirty = true;
        }
        if app.quit {
            break;
        }
        let t = app.title();
        if t != title {
            conn.change_property8(PropMode::REPLACE, win, AtomEnum::WM_NAME, AtomEnum::STRING, t.as_bytes())?;
            // The title again as UTF-8, for names outside Latin-1.
            conn.change_property8(PropMode::REPLACE, win, net_wm_name, utf8_string, t.as_bytes())?;
            title = t;
        }
        if dirty {
            app.draw(&mut ui, &mut fb);
            present(&conn, win, gc, &fb, out, maxreq)?;
        }
        // Tidur sampai ada kejadian X, kejadian berkas, atau batas debounce. Tidak ada polling.
        let mut fds = [
            libc::pollfd { fd: xfd, events: libc::POLLIN, revents: 0 },
            libc::pollfd { fd: watcher.as_ref().map_or(-1, |w| w.fd()), events: libc::POLLIN, revents: 0 },
        ];
        let timeout = if app.busy() { 0 } else { reload_at.map_or(-1, |t| t.saturating_duration_since(Instant::now()).as_millis().clamp(1, 1000) as i32) };
        unsafe { libc::poll(fds.as_mut_ptr(), 2, timeout) };
    }
    filesystem::cleanup_temp();
    Ok(())
}
